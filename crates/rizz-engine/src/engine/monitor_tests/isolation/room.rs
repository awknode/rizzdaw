//! Completely wet pre-fader send. A six-second Delay after Room can have
//! no master activity at all until after a delay-only drain has retired.
use super::*;

const PERIOD: usize = 288_000;
const LIMIT: usize = 1_440_000;
const LATENCY: usize = 128;

fn session(feedback: Option<f32>) -> (Document, Target) {
    let bus = Patch {
        role: Role::Room,
        ..Default::default()
    }
    .apply(&track())
    .unwrap();
    let (live, source) = direct(track().with_volume_db(Db::new(-150.).unwrap()).unwrap());
    let live = Patch {
        sends: vec![Send {
            target: bus.id(),
            db: 0.,
            tap: Tap::PreFader,
        }],
        ..Default::default()
    }
    .apply(&live)
    .unwrap();
    let mut slots: Vec<_> = feedback.into_iter().map(returns::delay).collect();
    slots.push(Arc::new(DeviceSlot::new(
        DeviceId::new(),
        DeviceKind::Builtin(BuiltinKind::Limiter),
    )));
    let doc = project()
        .with_track(Arc::new(live))
        .with_track(Arc::new(bus))
        .with_tempo(rizz_core::TempoBpm::new(20.).unwrap())
        .with_master(Arc::new(rizz_core::MasterBus::new().with_devices(slots)));
    (doc, source.target)
}

// One event per callback start; single-frame blocks also permit a contiguous
// burst without changing the parked trial's input ownership protocol.
fn schedule(end: usize, burst: usize) -> impl Iterator<Item = (usize, usize)> {
    (0..burst)
        .map(|i| (i, 1))
        .chain(SHAPES.into_iter().cycle().scan(burst, move |at, size| {
            let start = *at;
            let n = size.min(end - start);
            *at += n;
            (n != 0).then_some((start, n))
        }))
}

fn rolling(
    doc: &Document,
    target: Target,
    hit: [f32; 2],
    burst: usize,
    end: usize,
) -> Vec<[f32; 2]> {
    let mut reference = prepare(doc);
    reference.engine.start_without_fade();
    let mut input = Pulse {
        epoch: 1,
        target,
        next: None,
    };
    let mut result = Vec::with_capacity(end);
    let mut block = [[0.; N]; 2];
    for (at, n) in schedule(end, burst) {
        input.next = (at < burst).then_some(hit);
        let [l, r] = &mut block;
        assert!(alloc_guard::assert_no_alloc(|| reference
            .engine
            .process_block_with_monitor(
                &mut [&mut l[..n], &mut r[..n]],
                n,
                &mut input
            )));
        result.extend((0..n).map(|i| [l[i], r[i]]));
    }
    result
}

fn compare(feedback: Option<f32>, hit: [f32; 2], burst: usize, reflections: [usize; 2]) {
    assert!(alloc_guard::is_installed());
    let (doc, target) = session(feedback);
    let end = if feedback.is_some() {
        LIMIT + 4800
    } else {
        480_000
    };
    let pcm = rolling(&doc, target, hit, burst, end);
    let gap = PERIOD + LATENCY + if feedback.is_some() { 2400 } else { 0 };
    let offset = LATENCY + if feedback.is_some() { PERIOD } else { 0 };
    for (ch, first) in reflections.into_iter().enumerate() {
        assert_eq!(
            pcm.iter().position(|s| s[ch].abs() > 1e-6),
            Some(offset + first)
        );
    }
    let active = |s: &[f32; 2]| s[0].abs().max(s[1].abs()) > 1e-6;
    let cap = LIMIT + burst - 1;
    let last = pcm[..cap.min(end)].iter().rposition(active).unwrap();
    let stop = (last + 1 + gap + 240).min(cap);
    assert!(stop < end);
    if feedback.is_some() {
        // A delay-only timeout would already have faded to zero when the
        // first return arrives. The fifth repeat falls outside our budget.
        assert!(pcm[..PERIOD + LATENCY + 240].iter().all(|s| !active(s)));
        assert_eq!(stop, cap);
        for repeat in 1..=5 {
            let start = repeat * PERIOD + LATENCY;
            assert!(pcm[start..start + 4000].iter().any(active));
        }
    } else {
        assert!((24_000..144_000).contains(&last));
        assert!(pcm[stop..].iter().all(|s| !active(s)));
    }

    let mut transport = prepare(&doc);
    let (mut control, mut parked) = pair();
    let epoch = control.cancel();
    assert!(control.publish(epoch, &doc, target));
    let mut key = Pulse {
        epoch,
        target,
        next: None,
    };
    let mut out = [[0.; N]; 2];
    for (at, n) in schedule(end, burst) {
        key.next = (at < burst).then_some(hit);
        let rendered = alloc_guard::assert_no_alloc(|| {
            parked.process_frames(&mut transport.engine, &mut out, &mut key, n)
        });
        assert_eq!(rendered, at < stop, "at {at}, stop {stop}");
        if at == 0 {
            assert_eq!(parked.active.as_ref().unwrap().gap, gap);
        }
        for (i, s) in pcm[at..at + n].iter().enumerate() {
            let gain = (stop - 1).saturating_sub(at + i).min(240) as f32 / 240.;
            assert_eq!(
                [out[0][i], out[1][i]],
                s.map(|x| x * gain),
                "frame {}",
                at + i
            );
        }
    }
    assert_eq!(control.retired.pop().unwrap().epoch, epoch);
    let lost: f64 = pcm[stop..]
        .iter()
        .flatten()
        .map(|&x| f64::from(x).powi(2))
        .sum();
    if feedback.is_some() {
        // Independent double-precision filter model: 1.0764e-4 stereo
        // sample energy over the first 100 ms omitted by the hard cap.
        assert!((0.0001..0.00012).contains(&lost), "{lost:e}");
    } else {
        assert!(lost < 1e-12);
    }
    println!(
        "room feedback={feedback:?} burst={burst} first={offset}+{reflections:?} gap={gap} last={last} stop={stop} omitted_energy={lost:e}"
    );
}

#[test]
#[ignore = "serialized release: parked Room, continuous reference and late feedback"]
fn isolated_return_room_quiet_gap_and_hard_limit() {
    compare(None, [0., -0.5], 1, [1445, 1138]);
    compare(None, [0.125, 0.], 300, [830, 1766]);
    compare(Some(50.), [0., -0.5], 1, [1445, 1138]);
}

// All dry faders closed. Two consecutive pre-fader sends must carry the
// channel DSP, including the Echo's opposite-side feedback into Room.
fn chain(bpm: f64) -> (Document, Target) {
    let send = |target| Send {
        target,
        db: 0.,
        tap: Tap::PreFader,
    };
    let silent = || track().with_volume_db(Db::new(-150.).unwrap()).unwrap();
    let room = Patch {
        role: Role::Room,
        ..Default::default()
    }
    .apply(&track())
    .unwrap();
    let echo = Patch {
        role: Role::Echo,
        sends: vec![send(room.id())],
        ..Default::default()
    }
    .apply(&silent())
    .unwrap();
    let (live, source) = direct(silent());
    let live = Patch {
        sends: vec![send(echo.id())],
        ..Default::default()
    }
    .apply(&live)
    .unwrap();
    let limiter = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Limiter));
    let master =
        rizz_core::MasterBus::new().with_devices(vec![returns::delay(0.), Arc::new(limiter)]);
    // Deliberately list sinks first to exercise the compiled dependency order.
    let doc = project()
        .with_track(Arc::new(room))
        .with_track(Arc::new(echo))
        .with_track(Arc::new(live))
        .with_tempo(rizz_core::TempoBpm::new(bpm).unwrap())
        .with_master(Arc::new(master));
    (doc, source.target)
}

#[test]
fn channel_echo_and_room_charge_two_separately_rounded_traversals() {
    for (rate, bpm, echo) in [
        (44_100, 137., 9657),
        (48_000, 20., 72000),
        (96_000, 999., 2883),
    ] {
        let (doc, target) = chain(bpm);
        let plan = compile(
            &doc,
            &RampMedia,
            &DspProcessorFactory,
            &NoPlugins,
            EngineConfig::new(rate, 193),
        )
        .unwrap();
        let expected = 6 * rate as usize + rate as usize / 20 + 2 * echo + plan.output_latency();
        assert_eq!(returns::echo_gap(&plan, &doc, target.0), None);
        assert_eq!(parked_gap(&plan, &doc, target.0), Some(expected));
    }
}

#[test]
#[ignore = "serialized release: serial Echo/Room, six-second insert, master compensation and veto"]
fn isolated_return_room_echo_chain_cross_feedback_and_cancellation() {
    assert!(alloc_guard::is_installed());
    let (doc, target) = chain(20.);
    let hit = [0.5, 0.];
    const END: usize = 440_000;
    const FIRST: usize = 360_958;
    const CROSS: usize = 433_266;
    let pcm = rolling(&doc, target, hit, 1, END);
    // 288000 insert + 72000 echo + 128 lookahead. Left's shortest Room
    // arrival is 830; the other side takes 1766. On the next traversal
    // cross-feedback instead drives the 1138-frame right reflection.
    assert_eq!(pcm.iter().position(|s| s[0].abs() > 1e-6), Some(FIRST));
    assert_eq!(pcm.iter().position(|s| s[1].abs() > 1e-6), Some(361_894));
    let first = pcm[FIRST][0];
    let cross = pcm[CROSS][1];
    // Independent impulse coefficients: input/2, two 0.62 diffusers,
    // 6500 Hz master delay LP; second return adds a 5200 Hz LP and 0.43.
    assert!((first - 0.055_08).abs() < 0.0001, "{first}");
    assert!((cross / first - 0.212_30).abs() < 0.0001, "{cross}");
    assert!(pcm[CROSS - 64..CROSS].iter().all(|s| s[1].abs() < 1e-5));

    for cut in [FIRST, CROSS, END] {
        let mut transport = prepare(&doc);
        let (mut control, mut parked) = pair();
        let epoch = control.cancel();
        assert!(control.publish(epoch, &doc, target));
        let mut input = Pulse {
            epoch,
            target,
            next: Some(hit),
        };
        let mut out = [[0.; N]; 2];
        for (at, n) in schedule(cut, 1) {
            assert!(alloc_guard::assert_no_alloc(|| parked.process_frames(
                &mut transport.engine,
                &mut out,
                &mut input,
                n
            )));
            if at == 0 {
                assert_eq!(parked.active.as_ref().unwrap().gap, 434_528);
            }
            for (i, expected) in pcm[at..at + n].iter().enumerate() {
                assert_eq!([out[0][i], out[1][i]], *expected, "frame {}", at + i);
            }
        }
        control.cancel();
        assert!(!alloc_guard::assert_no_alloc(|| parked.process(
            &mut transport.engine,
            &mut out,
            &mut input
        )));
        assert_eq!(out, [[0.; N]; 2]);
        assert_eq!(control.retired.pop().unwrap().epoch, epoch);
    }
    println!("echo/room gap=434528 first={FIRST}:{first} cross={CROSS}:{cross}");
}

#[test]
#[ignore = "serialized release: hard balance hides the first traversal, crossed repeats renew quiet time"]
fn isolated_return_room_echo_hidden_first_traversal_and_natural_retirement() {
    assert!(alloc_guard::is_installed());
    let echo = Patch {
        role: Role::Echo,
        ..Default::default()
    }
    .apply(&track().with_pan(1.).unwrap())
    .unwrap();
    let (live, source) = direct(track().with_volume_db(Db::new(-150.).unwrap()).unwrap());
    let live = Patch {
        sends: vec![Send {
            target: echo.id(),
            db: 0.,
            tap: Tap::PreFader,
        }],
        ..Default::default()
    }
    .apply(&live)
    .unwrap();
    let limiter = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Limiter));
    let master =
        rizz_core::MasterBus::new().with_devices(vec![returns::delay(0.), Arc::new(limiter)]);
    let doc = project()
        .with_track(Arc::new(live))
        .with_track(Arc::new(echo))
        .with_tempo(rizz_core::TempoBpm::new(20.).unwrap())
        .with_master(Arc::new(master));
    let target = source.target;
    // At this level only traversals 2, 4 and 6 exceed the quiet threshold
    // on the audible side. The timer must renew twice before retiring.
    let hit = [0.005, 0.];
    const GAP: usize = 432_128;
    let pcm = rolling(&doc, target, hit, 1, LIMIT);
    let audible = |s: &[f32; 2]| s[1].abs() > 1e-6;
    assert!(pcm.iter().all(|s| s[0] == 0.));
    assert_eq!(pcm.iter().position(audible), Some(GAP));
    assert!((pcm[GAP][1] - 0.000_608_19).abs() < 1e-7);
    assert!(pcm[576_128..576_192].iter().any(audible));
    let last = pcm.iter().rposition(audible).unwrap();
    assert!((720_128..720_192).contains(&last), "{last}");
    let stop = last + 1 + GAP + 240;
    let mut transport = prepare(&doc);
    let (mut control, mut parked) = pair();
    let epoch = control.cancel();
    assert!(control.publish(epoch, &doc, target));
    let mut input = Pulse {
        epoch,
        target,
        next: Some(hit),
    };
    let mut out = [[0.; N]; 2];
    for (at, n) in schedule(LIMIT, 1) {
        let rendered = alloc_guard::assert_no_alloc(|| {
            parked.process_frames(&mut transport.engine, &mut out, &mut input, n)
        });
        assert_eq!(rendered, at < stop, "{at} stop={stop}");
        if at == 0 {
            assert_eq!(parked.active.as_ref().unwrap().gap, GAP);
        }
        for (i, s) in pcm[at..at + n].iter().enumerate() {
            let gain = (stop - 1).saturating_sub(at + i).min(240) as f32 / 240.;
            assert_eq!(
                [out[0][i], out[1][i]],
                s.map(|x| x * gain),
                "frame {}",
                at + i
            );
        }
    }
    assert_eq!(control.retired.pop().unwrap().epoch, epoch);
    println!("hard balance first={GAP} last={last} stop={stop}");
}
