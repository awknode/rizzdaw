//! Compare the stopped return with identical rolling DSP. Test-only until
//! verified against the Studio monitor, including stop and reset transitions.
use super::*;

const RATE: usize = 48_000;

// Worker-side trial for built-in echoes. Derive the longest *reachable*
// chain, not the total number of inserts. Detector edges conservatively
// count as dependencies. Global PDC already covers all lookahead once.
// No claim for unknown plug-in storage or for an echo beyond the hard cap.
pub(super) fn echo_gap(plan: &crate::RenderPlan, doc: &Document, owner: TrackId) -> Option<usize> {
    return_gap(plan, doc, owner, false)
}

// A parked graph has never rolled and cannot be reset by a transport Stop.
// Only that owner can admit channel Echo and Room history in this trial.
pub(super) fn parked_gap(
    plan: &crate::RenderPlan,
    doc: &Document,
    owner: TrackId,
) -> Option<usize> {
    return_gap(plan, doc, owner, true)
}

fn return_gap(
    plan: &crate::RenderPlan,
    doc: &Document,
    owner: TrackId,
    parked: bool,
) -> Option<usize> {
    use crate::plan::DeviceSig;
    use rizz_core::TimeMap;
    let rate = plan.config.sample_rate as usize;
    let mut gaps = Vec::<Option<usize>>::with_capacity(plan.nodes().len());
    for node in plan.nodes() {
        let (devices, start) = match node.kind {
            crate::NodeKind::Track(id) => (&plan.tracks[plan.find_track(id)?].devices, id == owner),
            crate::NodeKind::Master => (&plan.master.devices, false),
        };
        let mut gap = if start {
            Some(0)
        } else {
            node.deps.iter().filter_map(|&i| gaps[i]).max()
        };
        if let Some(frames) = &mut gap {
            if let crate::NodeKind::Track(id) = node.kind {
                match Patch::read(doc.track(id)?).ok()?.role {
                    // One traversal of the longest tap + diffuser pair is
                    // 36.79 + 4.39 + 6.73 ms. Budget 50 ms per serial Room
                    // before the first wet sample. This is not a decay time:
                    // subsequent above-threshold reflections renew quiet time.
                    Role::Room if parked => *frames = frames.checked_add(rate.div_ceil(20))?,
                    Role::Echo if parked => {
                        // Balance follows feedback. A one-sided impulse can
                        // be muted on its first pass but cross on the next.
                        // Double the rounded line length, not the beat time.
                        let delay = plan.time_map().ticks_to_samples(Ticks(rizz_core::PPQ / 2));
                        let line = usize::try_from(delay.get().max(1)).ok()?;
                        *frames = frames.checked_add(line.checked_mul(2)?)?;
                    }
                    Role::Room | Role::Echo => return None,
                    _ => {}
                }
            }
            for device in devices.iter().filter(|device| device.enabled) {
                match device.sig {
                    DeviceSig::Builtin(BuiltinKind::Delay) => {
                        *frames = frames.checked_add(6 * rate)?
                    }
                    DeviceSig::Builtin(BuiltinKind::Limiter) => {}
                    // Unknown predelay, feedback and plugin storage are not
                    // bounded by reported latency. Decline the whole path.
                    _ => return None,
                }
            }
        }
        gaps.push(gap);
    }
    let gap = gaps
        .last()
        .copied()
        .flatten()?
        .max(6 * rate)
        .checked_add(plan.output_latency())?;
    (gap < 30 * rate - rate / 200).then_some(gap)
}

// The longest supported single tempo delay is two beats at 20 BPM. Hold
// through a full silent gap, even on a completely wet return. The absolute
// budget never refreshes from output, even for a continuously noisy insert.
#[derive(Default)]
pub(super) struct Drain {
    quiet: usize,
    quiet_limit: usize,
    remaining: usize,
}

impl Drain {
    pub(super) fn arm(&mut self, rate: usize, quiet_limit: usize) {
        self.remaining = 30 * rate;
        self.quiet_limit = quiet_limit;
        self.quiet = 0;
    }

    pub(super) fn finished(&self) -> bool {
        self.remaining == 0
    }

    pub(super) fn observe(&mut self, rate: usize, left: &mut [f32], right: &mut [f32]) {
        let fade = (rate / 200).max(1);
        for (l, r) in left.iter_mut().zip(right) {
            if self.remaining == 0 {
                *l = 0.;
                *r = 0.;
                continue;
            }
            if l.abs().max(r.abs()) > 1e-6 {
                self.quiet = 0;
            } else {
                self.quiet += 1;
            }
            if self.quiet > self.quiet_limit {
                self.remaining = self.remaining.min(fade);
            }
            self.remaining -= 1;
            if self.remaining < fade {
                let gain = self.remaining as f32 / fade as f32;
                *l *= gain;
                *r *= gain;
            }
        }
    }
}

#[test]
fn activity_cannot_keep_a_noisy_return_alive_or_resurrect_it() {
    let mut drain = Drain::default();
    let mut left = [0.25; 257];
    let mut right = [-0.5; 257];
    drain.arm(RATE, 288_000);
    assert_eq!(drain.remaining, 1_440_000);
    drain.remaining = 241;
    alloc_guard::assert_no_alloc(|| drain.observe(RATE, &mut left, &mut right));
    assert_eq!(left[0], 0.25);
    assert_eq!(right[120], -0.25);
    assert!(left[..=240].windows(2).all(|w| w[1] < w[0]));
    assert!(left[240..].iter().chain(&right[240..]).all(|&x| x == 0.));
    assert_eq!(drain.remaining, 0);
    drain.observe(RATE, &mut left, &mut right);
    assert!(left.iter().chain(&right).all(|&x| x == 0.));
}

#[test]
fn quiet_deadline_accepts_a_right_only_echo_then_retires_without_rearming() {
    for gap in [288_000, 288_128, 576_128] {
        let mut drain = Drain::default();
        drain.arm(RATE, gap);
        drain.quiet = gap - 1;
        drain.observe(RATE, &mut [0.], &mut [0.]);
        assert_eq!(drain.remaining, 1_439_999);
        drain.observe(RATE, &mut [0.], &mut [-0.25]);
        assert_eq!((drain.quiet, drain.remaining), (0, 1_439_998));
        drain.quiet = gap;
        drain.observe(RATE, &mut [0.], &mut [0.]);
        assert_eq!(drain.remaining, 239);
        let mut left = [0.5; 257];
        let mut right = [-0.25; 257];
        alloc_guard::assert_no_alloc(|| drain.observe(RATE, &mut left, &mut right));
        assert_eq!(drain.remaining, 0);
        assert!(left[237] > 0. && right[237] < 0.);
        assert!(left[238..].iter().chain(&right[238..]).all(|&x| x == 0.));
    }
}

struct Pulse {
    target: (TrackId, DeviceId),
    sent: bool,
    open: bool,
    parked: usize,
}

impl TrackMonitor for Pulse {
    fn target(&self) -> (TrackId, DeviceId) {
        self.target
    }

    fn mix(&mut self, positions: &[i64], _: i64, left: &mut [f32], right: &mut [f32]) -> bool {
        self.parked += positions.iter().filter(|&&position| position == -1).count();
        if !self.sent
            && let (Some(l), Some(r)) = (left.first_mut(), right.first_mut())
        {
            *l += 0.75;
            *r -= 0.375;
            self.sent = true;
        }
        self.open
    }
}

pub(super) fn delay(feedback: f32) -> Arc<DeviceSlot> {
    Arc::new(
        DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Delay)).with_params(
            ParamValues::new()
                .with("sync", 1.)
                .with("division", 7.)
                .with("mix", 100.)
                .with("feedback", feedback),
        ),
    )
}

#[test]
fn parallel_delays_use_longest_path_and_over_budget_chains_are_declined() {
    let bus = |count: usize| {
        Patch {
            role: Role::Return,
            ..Default::default()
        }
        .apply(&track().with_devices((0..count).map(|_| delay(0.)).collect()))
        .unwrap()
    };
    let buses = [bus(1), bus(2)];
    let (live, _) = direct(track());
    let sends = buses
        .iter()
        .map(|b| Send {
            target: b.id(),
            db: 0.,
            tap: Tap::PostFader,
        })
        .collect();
    let live = Patch {
        sends,
        ..Default::default()
    }
    .apply(&live)
    .unwrap();
    let other = track().with_devices((0..5).map(|_| delay(0.)).collect());
    let doc = project()
        .with_track(Arc::new(live.clone()))
        .with_track(Arc::new(other.clone()))
        .with_track(Arc::new(buses[0].clone()))
        .with_track(Arc::new(buses[1].clone()))
        .with_master(Arc::new(
            rizz_core::MasterBus::new().with_devices(vec![delay(0.)]),
        ));
    let plan = compile(
        &doc,
        &RampMedia,
        &DspProcessorFactory,
        &NoPlugins,
        EngineConfig::new(48_000, 193),
    )
    .unwrap();
    assert_eq!(echo_gap(&plan, &doc, live.id()), Some(864_000));
    assert_eq!(echo_gap(&plan, &doc, other.id()), None);
    assert_eq!(echo_gap(&plan, &doc, TrackId::new()), None);
    let mut tracks = doc.tracks().to_vec();
    tracks.swap(2, 3);
    let reversed = doc.with_tracks(tracks);
    let plan = compile(
        &reversed,
        &RampMedia,
        &DspProcessorFactory,
        &NoPlugins,
        EngineConfig::new(48_000, 193),
    )
    .unwrap();
    assert_eq!(echo_gap(&plan, &reversed, live.id()), Some(864_000));
}

#[test]
fn channel_echo_and_room_are_not_covered_by_insert_delay_budget() {
    for role in [Role::Echo, Role::Room] {
        let bus = Patch {
            role,
            ..Default::default()
        }
        .apply(&track().with_devices(vec![delay(0.)]))
        .unwrap();
        let (live, source) = direct(track());
        let live = Patch {
            sends: vec![Send {
                target: bus.id(),
                db: 0.,
                tap: Tap::PostFader,
            }],
            ..Default::default()
        }
        .apply(&live)
        .unwrap();
        let doc = project()
            .with_track(Arc::new(live))
            .with_track(Arc::new(bus));
        let plan = compile(
            &doc,
            &RampMedia,
            &DspProcessorFactory,
            &NoPlugins,
            EngineConfig::new(48_000, 193),
        )
        .unwrap();
        assert_eq!(echo_gap(&plan, &doc, source.target.0), None);
        let isolated = if role == Role::Room { 290_400 } else { 312_000 };
        assert_eq!(parked_gap(&plan, &doc, source.target.0), Some(isolated));
    }
}

#[test]
#[ignore = "serialized release; three graphs, first echo and two repeats"]
fn stopped_return_catches_six_second_first_echo_and_repeat() {
    compare_echo(false, false);
    compare_echo(true, false);
    compare_echo(true, true);
}

fn compare_echo(lookahead: bool, cascade: bool) {
    const N: usize = 257;
    let strip = if cascade {
        track().with_devices(vec![delay(0.)])
    } else {
        track()
    };
    let (live, source) = direct(strip);
    let mut slots = vec![delay(50.)];
    if lookahead {
        slots.push(Arc::new(DeviceSlot::new(
            DeviceId::new(),
            DeviceKind::Builtin(BuiltinKind::Limiter),
        )));
    }
    let doc = project()
        .with_track(Arc::new(live))
        .with_tempo(rizz_core::TempoBpm::new(20.).unwrap())
        .with_master(Arc::new(rizz_core::MasterBus::new().with_devices(slots)));
    let latency = if lookahead { 128 } else { 0 };
    let expected_first = if cascade { 576_000 } else { 288_000 } + latency;
    let mut drain = Drain::default();
    let mut engines = std::array::from_fn::<_, 3, _>(|_| {
        let mut p = Engine::create(EngineConfig::new(RATE as u32, 193)).unwrap();
        let plan = compile(
            &doc,
            &RampMedia,
            &DspProcessorFactory,
            &NoPlugins,
            p.engine.config(),
        )
        .unwrap();
        assert_eq!(plan.output_latency(), latency);
        let gap = echo_gap(&plan, &doc, source.target.0).unwrap();
        assert_eq!(gap, expected_first);
        drain.arm(RATE, gap);
        p.handle.submit_plan(Arc::new(plan)).unwrap();
        p
    });
    engines[0].engine.start_without_fade();
    // Stop 257 frames into a rolling pulse. At 48 kHz the 5 ms fade
    // ends 240 frames into the second callback, across a 193-frame split.
    if cascade {
        engines[2].engine.start_without_fade();
    }
    let mut pulses = std::array::from_fn::<_, 3, _>(|_| Pulse {
        target: source.target,
        sent: false,
        open: true,
        parked: 0,
    });
    let mut blocks = [[[0.; N]; 2]; 3];
    let mut peaks = [0_f32; 3];
    let mut missed = 0;
    let mut first = None;
    assert!(alloc_guard::is_installed());
    for at in (0..expected_first + 13 * RATE).step_by(N) {
        if cascade && at == N {
            engines[2].handle.transport(TransportCmd::Stop).unwrap();
        }
        pulses[1].open = at < 2 * RATE;
        pulses[2].open = drain.remaining > 0;
        let ok = alloc_guard::assert_no_alloc(|| {
            let mut ok = true;
            for ((p, pulse), [l, r]) in engines.iter_mut().zip(&mut pulses).zip(&mut blocks) {
                ok &= p.engine.process_block_with_monitor(&mut [l, r], N, pulse);
            }
            let [l, r] = &mut blocks[2];
            drain.observe(RATE, l, r);
            ok
        });
        assert!(ok);
        if cascade && at == N {
            assert_eq!(pulses[2].parked, 17);
        }
        let [reference, fixed, adaptive] = &blocks;
        for ch in 0..2 {
            for (i, &sample) in reference[ch].iter().enumerate() {
                let frame = at + i;
                if sample.abs() > 1e-6 {
                    first.get_or_insert(frame);
                }
                assert_eq!(sample, adaptive[ch][i], "channel {ch}, frame {frame}");
                if frame >= 2 * RATE && sample != fixed[ch][i] {
                    missed += 1;
                }
                if frame >= expected_first {
                    let peak = &mut peaks[(frame - expected_first) / (6 * RATE)];
                    *peak = peak.max(sample.abs());
                }
            }
        }
    }
    assert_eq!(first, Some(expected_first));
    assert!(peaks.iter().all(|&x| x > 0.001));
    assert!(peaks.windows(2).all(|pair| pair[0] > pair[1]));
    assert!(missed > 0);
    println!(
        "first={first:?} rolling peaks={peaks:?} fixed mismatches={missed} adaptive mismatches=0"
    );
}
