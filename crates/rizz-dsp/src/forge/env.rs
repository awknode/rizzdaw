#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retrigger {
    Restart,
    Legato,
    ResetToZero,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Adsr {
    pub attack_s: f32,
    pub decay_s: f32,
    pub sustain: f32,
    pub release_s: f32,
    pub curves: [f32; 3],
}

pub trait Envelope: Send {
    fn gate_on(&mut self, mode: Retrigger);
    fn gate_off(&mut self);
    fn next(&mut self, params: Adsr, sample_rate: u32) -> f32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

/// Per-sample curved ADSR. `Default` starts idle at zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Env {
    stage: Stage,
    level: f32,
    start_level: f32,
    /// Position in frames, fractional only after a duration change.
    elapsed: f64,
    duration_frames: u64,
    resume_legato: bool,
}

/// Levels below this are flushed to zero to keep subnormals out of state.
const MIN_LEVEL: f32 = 1e-30;

impl Default for Env {
    fn default() -> Self {
        Self {
            stage: Stage::Idle,
            level: 0.0,
            start_level: 0.0,
            elapsed: 0.0,
            duration_frames: 0,
            resume_legato: false,
        }
    }
}

impl Envelope for Env {
    fn gate_on(&mut self, mode: Retrigger) {
        let current = clamp_unit(self.level);
        self.stage = Stage::Attack;
        self.start_level = match mode {
            // Restart the attack segment from the current level (no click).
            Retrigger::Restart => current,
            // Continue the attack phase from the current level; the curve is
            // only known to `next`, so resolve progress there.
            Retrigger::Legato => 0.0,
            // Snap down and attack from zero.
            Retrigger::ResetToZero => 0.0,
        };
        self.level = match mode {
            Retrigger::ResetToZero => 0.0,
            _ => current,
        };
        self.elapsed = 0.0;
        self.resume_legato = matches!(mode, Retrigger::Legato);
    }

    fn gate_off(&mut self) {
        if matches!(self.stage, Stage::Attack | Stage::Decay | Stage::Sustain) {
            self.stage = Stage::Release;
            self.start_level = clamp_unit(self.level);
            self.elapsed = 0.0;
            self.resume_legato = false;
        }
    }

    #[inline]
    fn next(&mut self, params: Adsr, sample_rate: u32) -> f32 {
        // gate_on always enters Attack. A held sustain still follows edits,
        // but has no curve, frame count, or legato progress to evaluate.
        if matches!(self.stage, Stage::Sustain) {
            self.level = clamp_unit(params.sustain);
            return self.level;
        }
        self.segment(params, sample_rate)
    }
}

impl Env {
    /// At sustain, an unchanged envelope's level is constant until a gate.
    #[must_use]
    pub fn sustaining(&self) -> bool {
        self.stage == Stage::Sustain
    }

    fn segment(&mut self, params: Adsr, sample_rate: u32) -> f32 {
        let rate = f64::from(sample_rate);
        let sustain = clamp_unit(sanitize(params.sustain, 0.0, 1.0));
        let curves = [
            sanitize(params.curves[0], -100.0, 100.0),
            sanitize(params.curves[1], -100.0, 100.0),
            sanitize(params.curves[2], -100.0, 100.0),
        ];
        if self.resume_legato {
            let current = f64::from(clamp_unit(self.level));
            let frames = segment_frames(params.attack_s, 0.0, 10.0, rate);
            self.start_level = 0.0;
            self.duration_frames = frames;
            self.elapsed = (shape_inverse(current, curves[0]) * frames as f64).round();
            self.resume_legato = false;
        }

        let out = match self.stage {
            Stage::Idle => {
                self.level = 0.0;
                0.0
            }
            Stage::Attack => {
                let frames = segment_frames(params.attack_s, 0.0, 10.0, rate);
                if self.advance(frames) {
                    self.level = 1.0;
                    self.start_level = 1.0;
                    self.stage = Stage::Decay;
                    1.0
                } else {
                    let s = f64::from(self.start_level);
                    let shaped = shape(self.progress(frames), curves[0]);
                    self.level = clamp_unit((s + (1.0 - s) * shaped) as f32);
                    self.level
                }
            }
            Stage::Decay => {
                let frames = segment_frames(params.decay_s, 0.001, 20.0, rate);
                if self.advance(frames) {
                    self.level = sustain;
                    self.stage = Stage::Sustain;
                    sustain
                } else {
                    let s = f64::from(self.start_level);
                    let t = f64::from(sustain);
                    let shaped = shape(self.progress(frames), curves[1]);
                    self.level = clamp_unit((s + (t - s) * shaped) as f32);
                    self.level
                }
            }
            Stage::Sustain => {
                self.level = sustain;
                sustain
            }
            Stage::Release => {
                let frames = segment_frames(params.release_s, 0.001, 20.0, rate);
                if self.advance(frames) {
                    self.level = 0.0;
                    self.start_level = 0.0;
                    self.stage = Stage::Idle;
                    0.0
                } else {
                    let s = f64::from(self.start_level);
                    let shaped = shape(self.progress(frames), curves[2]);
                    self.level = clamp_unit((s * (1.0 - shaped)) as f32);
                    self.level
                }
            }
        };
        if out.is_finite() {
            clamp_unit(out)
        } else {
            0.0
        }
    }
}

impl Env {
    /// Advance one frame; true on completion. Zero frame length snaps.
    #[inline]
    fn advance(&mut self, frames: u64) -> bool {
        // Preserve phase before taking the first step at the new speed.
        // At fixed durations all frame counts fit exactly in f64, even at
        // u32::MAX Hz, so completion never depends on a phase epsilon.
        if frames != self.duration_frames {
            if self.duration_frames != 0 {
                self.elapsed = self.progress(self.duration_frames) * frames as f64;
            }
            self.duration_frames = frames;
        }
        self.elapsed += 1.0;
        if self.elapsed >= frames as f64 {
            self.elapsed = 0.0;
            true
        } else {
            false
        }
    }

    #[inline]
    fn progress(&self, frames: u64) -> f64 {
        (self.elapsed / frames as f64).clamp(0.0, 1.0)
    }
}

/// Round a segment time to an integer number of frames.
#[inline]
fn segment_frames(seconds: f32, min: f32, max: f32, rate: f64) -> u64 {
    let seconds = f64::from(sanitize(seconds, min, max));
    (seconds * rate).round().max(0.0) as u64
}

#[inline]
fn sanitize(value: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        min
    }
}

#[inline]
fn clamp_unit(value: f32) -> f32 {
    if value.is_finite() {
        let bounded = value.clamp(0.0, 1.0);
        if bounded < MIN_LEVEL { 0.0 } else { bounded }
    } else {
        0.0
    }
}

/// Curve control: -100 logarithmic (fast start), 0 linear, +100 exponential
/// (slow start). The rational warp is monotonic, cheap and finite.
#[inline]
fn shape(progress: f64, curve: f32) -> f64 {
    let x = progress.clamp(0.0, 1.0);
    let c = f64::from(curve) / 100.0;
    if c == 0.0 {
        return x;
    }
    let s = 1.0 + 3.0 * c.abs();
    if c > 0.0 {
        x / (s + (1.0 - s) * x)
    } else {
        s * x / (1.0 + (s - 1.0) * x)
    }
}

#[inline]
fn shape_inverse(y: f64, curve: f32) -> f64 {
    let y = y.clamp(0.0, 1.0);
    let c = f64::from(curve) / 100.0;
    if c == 0.0 {
        return y;
    }
    let s = 1.0 + 3.0 * c.abs();
    let x = if c > 0.0 {
        s * y / (1.0 + (s - 1.0) * y)
    } else {
        y / (s - (s - 1.0) * y)
    };
    x.clamp(0.0, 1.0)
}

#[test]
fn v3_linear_attack_and_legato() {
    let p = Adsr {
        attack_s: 0.1,
        decay_s: 0.2,
        sustain: 0.7,
        release_s: 0.1,
        curves: [0.; 3],
    };
    let mut env = <Env as Default>::default();
    env.gate_on(Retrigger::Restart);
    let mut level = 0.;
    for _ in 0..2400 {
        level = env.next(p, 48000);
    }
    assert!((level - 0.5).abs() <= 1. / 4800. + 1e-6);
    env.gate_on(Retrigger::Legato);
    assert!(env.next(p, 48000) >= level);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(curves: [f32; 3]) -> Adsr {
        Adsr {
            attack_s: 0.1,
            decay_s: 0.2,
            sustain: 0.4,
            release_s: 0.2,
            curves,
        }
    }

    fn run(env: &mut Env, p: Adsr, n: usize) -> f32 {
        let mut out = 0.0;
        for _ in 0..n {
            out = env.next(p, 48_000);
        }
        out
    }

    #[test]
    fn held_sustain_tracks_live_changes_before_release() {
        let mut p = params([0.; 3]);
        p.attack_s = 0.;
        p.decay_s = 0.001;
        p.release_s = 0.001;
        let mut env = Env::default();
        crate::alloc_guard::assert_no_alloc(|| {
            env.gate_on(Retrigger::Restart);
            run(&mut env, p, 60);
            assert!(matches!(env.stage, Stage::Sustain));
            for (value, expected) in [
                (2., 1_f32),
                (-1., 0.),
                (f32::NAN, 0.),
                (f32::from_bits(1), 0.),
                (0.75, 0.75),
            ] {
                p.sustain = value;
                assert_eq!(env.next(p, 48000).to_bits(), expected.to_bits());
            }
            env.gate_off();
            assert_eq!(run(&mut env, p, 24), 0.375);
            assert_eq!(run(&mut env, p, 24), 0.);
        });
    }

    #[test]
    fn v3_attack_half_time_is_within_one_sample() {
        let p = params([0.0; 3]);
        let mut env = Env::default();
        env.gate_on(Retrigger::Restart);
        for sample in 1..=4800 {
            let level = env.next(p, 48_000);
            let target = sample as f32 / 4800.0;
            assert!((level - target).abs() <= 1.0 / 4800.0 + 1e-6);
            if sample == 2400 {
                assert!((level - 0.5).abs() <= 1.0 / 4800.0 + 1e-6);
            }
            if sample == 4800 {
                assert_eq!(level, 1.0);
            }
        }
    }

    #[test]
    fn v3_legato_never_drops_below_current_level() {
        let p = params([-100.0, 50.0, 50.0]);
        for warmup in [2400, 6800] {
            let mut env = Env::default();
            env.gate_on(Retrigger::Restart);
            let mut level = run(&mut env, p, warmup);
            env.gate_on(Retrigger::Legato);
            for _ in 0..200 {
                let next = env.next(p, 48_000);
                assert!(next >= level, "{next} < {level}");
                level = next;
            }
        }
    }

    #[test]
    fn v3_release_from_non_sustain_reaches_minus_60_db_on_time() {
        let release_s = 0.25;
        for curve in [-100.0, 0.0, 100.0] {
            let p = Adsr {
                attack_s: 0.1,
                decay_s: 1.0,
                sustain: 0.2,
                release_s,
                curves: [0.0, 0.0, curve],
            };
            let mut env = Env::default();
            env.gate_on(Retrigger::Restart);
            // Gate off halfway through the attack: identical non-sustain level 0.5.
            let start = run(&mut env, p, 2400);
            assert!((start - 0.5).abs() < 1e-6, "curve {curve}: {start}");
            env.gate_off();
            let crossing = (1..=24_000)
                .find(|_| env.next(p, 48_000) <= start * 0.001)
                .expect("reaches -60 dB");
            let expected = f64::from(release_s) * 48_000.0;
            assert!(
                (f64::from(crossing as u32) - expected).abs() <= expected * 0.01,
                "curve {curve}: {crossing} vs {expected}"
            );
        }
    }

    #[test]
    fn v3_release_keeps_falling_through_duration_ramp() {
        for curve in [0.0, -100.0, 100.0] {
            let mut p = Adsr {
                release_s: 0.25,
                ..params([0.0, 0.0, curve])
            };
            let mut env = Env::default();
            env.gate_on(Retrigger::Restart);
            assert_eq!(run(&mut env, p, 2400), 0.5);
            env.gate_off();
            let mut last = run(&mut env, p, 11_900);
            // Forge's 5 ms linear ramp, starting just before release ends.
            for step in 1..=240 {
                p.release_s = 0.25 + (20.0 - 0.25) * step as f32 / 240.0;
                let next = env.next(p, 48_000);
                assert!(next > 0.0 && next < last, "step {step}: {last} -> {next}");
                last = next;
            }
            assert_eq!(run(&mut env, p, 8000), 0.0);
        }
    }

    #[test]
    fn v3_attack_and_decay_change_speed_without_jumping() {
        let mut p = params([0.0; 3]);
        p.sustain = 0.0;
        let mut env = Env::default();
        env.gate_on(Retrigger::Restart);
        assert_eq!(run(&mut env, p, 2400), 0.5);
        crate::alloc_guard::assert_no_alloc(|| {
            p.attack_s = 10.0;
            assert_eq!(run(&mut env, p, 120_000), 0.75);
            p.attack_s = 0.004;
            assert_eq!(run(&mut env, p, 48), 1.0);
            assert_eq!(run(&mut env, p, 4800), 0.5);
            p.decay_s = 20.0;
            assert_eq!(run(&mut env, p, 240_000), 0.25);
            p.decay_s = 0.004;
            assert!((run(&mut env, p, 47) - 1.0 / 192.0).abs() < 1e-7);
            assert_eq!(env.next(p, 48_000), 0.0);
        });
    }

    #[test]
    fn v3_decay_boundaries_are_exact_and_flush_denormals() {
        let sustain = f32::from_bits(1);
        let p = Adsr {
            attack_s: 0.1,
            decay_s: 0.001,
            sustain,
            release_s: 0.2,
            curves: [0.0; 3],
        };
        let mut env = Env::default();
        env.gate_on(Retrigger::Restart);
        let peak = run(&mut env, p, 4800);
        assert_eq!(peak, 1.0);
        // First decay frame (sample 4801) moves immediately.
        let first = env.next(p, 48_000);
        assert!((first - (1.0 - 1.0 / 48.0)).abs() < 1e-6, "{first}");
        assert!(!first.is_subnormal());
        // Frames 2..=47 continue; sample 4848 completes the 48-frame decay.
        let before_end = run(&mut env, p, 46);
        assert!((before_end - 1.0 / 48.0).abs() < 1e-6, "{before_end}");
        let arrived = env.next(p, 48_000);
        assert_eq!(arrived, 0.0, "sustain flushes subnormal to zero");
        assert_eq!(env.next(p, 48_000), 0.0);
        for _ in 0..96 {
            let out = env.next(p, 48_000);
            assert_eq!(out, 0.0);
            assert!(!out.is_subnormal());
        }
    }

    #[test]
    fn v3_curves_are_ordered_finite_and_reset_cleanly() {
        let attack = |curve: f32| {
            let mut env = Env::default();
            env.gate_on(Retrigger::Restart);
            run(&mut env, params([curve, 0.0, 0.0]), 1200)
        };
        let (log, linear, exp) = (attack(-100.0), attack(0.0), attack(100.0));
        assert!(log > linear && linear > exp, "{log} {linear} {exp}");
        assert!(log.is_finite() && exp.is_finite());

        // Compare decay curves with identical attack and release controls.
        let decay = |curve: f32| {
            let p = params([0.0, curve, 0.0]);
            let mut env = Env::default();
            env.gate_on(Retrigger::Restart);
            run(&mut env, p, 4800 + 1920)
        };
        let (d_log, d_linear, d_exp) = (decay(-100.0), decay(0.0), decay(100.0));
        assert!(
            d_log < d_linear && d_linear < d_exp,
            "{d_log} {d_linear} {d_exp}"
        );

        // Compare release curves from identical partial attack state.
        let release = |curve: f32| {
            let p = params([0.0, 0.0, curve]);
            let mut env = Env::default();
            env.gate_on(Retrigger::Restart);
            run(&mut env, p, 2400);
            env.gate_off();
            run(&mut env, p, 6000)
        };
        let (r_log, r_linear, r_exp) = (release(-100.0), release(0.0), release(100.0));
        assert!(
            r_log < r_linear && r_linear < r_exp,
            "{r_log} {r_linear} {r_exp}"
        );

        let wild = Adsr {
            attack_s: f32::NAN,
            decay_s: f32::INFINITY,
            sustain: f32::NAN,
            release_s: -1.0,
            curves: [f32::NAN, f32::INFINITY, f32::NEG_INFINITY],
        };
        let mut env = Env::default();
        env.gate_on(Retrigger::ResetToZero);
        for rate in [48_000, 0] {
            for _ in 0..200 {
                let out = env.next(wild, rate);
                assert!(out.is_finite() && (0.0..=1.0).contains(&out));
            }
            env.gate_off();
        }
    }

    #[test]
    fn v3_retrigger_modes_differ_at_same_partial_level() {
        let p = params([0.0; 3]);
        let mut restart = Env::default();
        let mut legato = Env::default();
        let mut reset = Env::default();
        for env in [&mut restart, &mut legato, &mut reset] {
            env.gate_on(Retrigger::Restart);
            let level = run(env, p, 2400);
            assert!((level - 0.5).abs() < 1e-6);
        }
        restart.gate_on(Retrigger::Restart);
        legato.gate_on(Retrigger::Legato);
        reset.gate_on(Retrigger::ResetToZero);
        let a = restart.next(p, 48_000);
        let b = legato.next(p, 48_000);
        let c = reset.next(p, 48_000);
        assert!((a - (0.5 + 0.5 / 4800.0)).abs() < 1e-6, "{a}");
        assert!((b - (0.5 + 1.0 / 4800.0)).abs() < 1e-6, "{b}");
        assert!((c - 1.0 / 4800.0).abs() < 1e-7, "{c}");
        assert!(a < b && c < a, "{a} {b} {c}");
    }

    #[test]
    fn v3_gate_edges_are_sample_accurate() {
        let p = params([0.0; 3]);
        let mut env = Env::default();
        assert_eq!(env.next(p, 48_000), 0.0);
        env.gate_on(Retrigger::Restart);
        let first = env.next(p, 48_000);
        assert!(first > 0.0 && first <= 1.0 / 4800.0 + 1e-6);
        run(&mut env, p, 2400);
        let before = env.next(p, 48_000);
        env.gate_off();
        assert!(env.next(p, 48_000) < before);

        let mut env = Env::default();
        env.gate_on(Retrigger::Restart);
        run(&mut env, p, 2400);
        env.gate_on(Retrigger::ResetToZero);
        assert!(env.next(p, 48_000) <= 1.0 / 4800.0 + 1e-6);
    }

    fn render(block: usize) -> Vec<f32> {
        let p = params([-40.0, 30.0, -20.0]);
        let mut env = Env::default();
        let mut out = Vec::with_capacity(12_000);
        let mut start = 0;
        while start < 12_000 {
            let end = (start + block).min(12_000);
            for index in start..end {
                match index {
                    0 => env.gate_on(Retrigger::Restart),
                    3000 => env.gate_on(Retrigger::Legato),
                    6000 => env.gate_off(),
                    9000 => env.gate_on(Retrigger::ResetToZero),
                    _ => {}
                }
                out.push(env.next(p, 48_000));
            }
            start = end;
        }
        out
    }

    #[test]
    fn v3_block_size_invariant_and_alloc_free() {
        let expected = render(64);
        for block in [256, 480, 512, 4096] {
            assert!(expected == render(block), "block {block} differs");
        }
        let p = Adsr {
            attack_s: 0.005,
            decay_s: 0.005,
            sustain: 0.25,
            release_s: 0.005,
            curves: [25.0, -25.0, 50.0],
        };
        crate::alloc_guard::assert_no_alloc(|| {
            let mut env = Env::default();
            let check = |env: &mut Env, samples: usize| {
                for _ in 0..samples {
                    let out = env.next(p, 48_000);
                    assert!(out.is_finite() && (0.0..=1.0).contains(&out));
                    assert!(!out.is_subnormal());
                }
            };
            check(&mut env, 64); // idle
            env.gate_on(Retrigger::Restart);
            check(&mut env, 240); // attack
            check(&mut env, 240); // decay
            check(&mut env, 240); // sustain
            env.gate_on(Retrigger::Legato);
            check(&mut env, 240);
            env.gate_off();
            check(&mut env, 120); // release
            check(&mut env, 120); // idle after release
            env.gate_on(Retrigger::ResetToZero);
            check(&mut env, 240);
        });
    }
}
