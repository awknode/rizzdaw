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
