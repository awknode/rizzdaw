//! Compare the stopped return with identical rolling DSP. Test-only until
//! verified against the Studio monitor, including stop and reset transitions.
use super::*;

const RATE: usize = 48_000;

// The longest supported single tempo delay is two beats at 20 BPM. Hold
// through a full silent gap, even on a completely wet return. The absolute
// budget never refreshes from output, even for a continuously noisy insert.
#[derive(Default)]
struct Drain {
    quiet: usize,
    quiet_limit: usize,
    remaining: usize,
}

impl Drain {
    fn arm(&mut self, rate: usize, latency: usize) {
        self.remaining = 30 * rate;
        // A fully wet echo can spend its entire delay in silence *before*
        // entering the lookahead. Capture latency once, outside rendering.
        self.quiet_limit = (6 * rate).saturating_add(latency);
        self.quiet = 0;
    }

    fn observe(&mut self, rate: usize, left: &mut [f32], right: &mut [f32]) {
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
    drain.arm(RATE, 0);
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

struct Pulse {
    target: (TrackId, DeviceId),
    sent: bool,
    open: bool,
}

impl TrackMonitor for Pulse {
    fn target(&self) -> (TrackId, DeviceId) {
        self.target
    }

    fn mix(&mut self, _: &[i64], _: i64, left: &mut [f32], right: &mut [f32]) -> bool {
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

#[test]
#[ignore = "serialized release; three full graphs for 19 seconds each"]
fn stopped_return_catches_six_second_first_echo_and_repeat() {
    for lookahead in [false, true] {
        compare_echo(lookahead);
    }
}

fn compare_echo(lookahead: bool) {
    const N: usize = 257;
    let (live, source) = direct(track());
    let delay = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Delay))
        .with_params(
            ParamValues::new()
                .with("sync", 1.)
                .with("division", 7.)
                .with("mix", 100.)
                .with("feedback", 50.),
        );
    let mut slots = vec![Arc::new(delay)];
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
        p.handle.submit_plan(Arc::new(plan)).unwrap();
        p
    });
    engines[0].engine.start_without_fade();
    let mut pulses = std::array::from_fn::<_, 3, _>(|_| Pulse {
        target: source.target,
        sent: false,
        open: true,
    });
    let mut drain = Drain::default();
    drain.arm(RATE, latency);
    let mut blocks = [[[0.; N]; 2]; 3];
    let mut peaks = [0_f32; 3];
    let mut missed = 0;
    let mut first = None;
    assert!(alloc_guard::is_installed());
    for at in (0..19 * RATE).step_by(N) {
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
                if frame >= 6 * RATE {
                    let peak = &mut peaks[frame / (6 * RATE) - 1];
                    *peak = peak.max(sample.abs());
                }
            }
        }
    }
    assert_eq!(first, Some(288_000 + latency));
    assert!(peaks.iter().all(|&x| x > 0.001));
    assert!(peaks.windows(2).all(|pair| pair[0] > pair[1]));
    assert!(missed > 0);
    println!(
        "first={first:?} rolling peaks={peaks:?} fixed mismatches={missed} adaptive mismatches=0"
    );
}
