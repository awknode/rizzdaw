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
    progress: f64,
    resume_legato: bool,
}

impl Default for Env {
    fn default() -> Self {
        Self {
            stage: Stage::Idle,
            level: 0.0,
            start_level: 0.0,
            progress: 0.0,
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
        self.progress = 0.0;
        self.resume_legato = matches!(mode, Retrigger::Legato);
    }

    fn gate_off(&mut self) {
        if matches!(self.stage, Stage::Attack | Stage::Decay | Stage::Sustain) {
            self.stage = Stage::Release;
            self.start_level = clamp_unit(self.level);
            self.progress = 0.0;
            self.resume_legato = false;
        }
    }

    fn next(&mut self, params: Adsr, sample_rate: u32) -> f32 {
        let rate = f64::from(sample_rate);
        let sustain = sanitize(params.sustain, 0.0, 1.0);
        let curves = [
            sanitize(params.curves[0], -100.0, 100.0),
            sanitize(params.curves[1], -100.0, 100.0),
            sanitize(params.curves[2], -100.0, 100.0),
        ];
        if self.resume_legato {
            let current = f64::from(clamp_unit(self.level));
            self.start_level = 0.0;
            self.progress = shape_inverse(current, curves[0]);
            self.resume_legato = false;
        }

        let out = match self.stage {
            Stage::Idle => {
                self.level = 0.0;
                0.0
            }
            Stage::Attack => {
                let duration = f64::from(sanitize(params.attack_s, 0.0, 10.0)) * rate;
                if self.advance(duration) {
                    self.level = 1.0;
                    self.start_level = 1.0;
                    self.stage = Stage::Decay;
                    1.0
                } else {
                    let s = f64::from(self.start_level);
                    let shaped = shape(self.progress, curves[0]);
                    self.level = clamp_unit((s + (1.0 - s) * shaped) as f32);
                    self.level
                }
            }
            Stage::Decay => {
                let duration = f64::from(sanitize(params.decay_s, 0.001, 20.0)) * rate;
                if self.advance(duration) {
                    self.level = sustain;
                    self.stage = Stage::Sustain;
                    sustain
                } else {
                    let s = f64::from(self.start_level);
                    let t = f64::from(sustain);
                    let shaped = shape(self.progress, curves[1]);
                    self.level = clamp_unit((s + (t - s) * shaped) as f32);
                    self.level
                }
            }
            Stage::Sustain => {
                self.level = sustain;
                sustain
            }
            Stage::Release => {
                let duration = f64::from(sanitize(params.release_s, 0.001, 20.0)) * rate;
                if self.advance(duration) {
                    self.level = 0.0;
                    self.start_level = 0.0;
                    self.stage = Stage::Idle;
                    0.0
                } else {
                    let s = f64::from(self.start_level);
                    let shaped = shape(self.progress, curves[2]);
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
    /// Advance normalized progress; true on completion. Zero duration snaps.
    #[inline]
    fn advance(&mut self, duration: f64) -> bool {
        if duration <= 0.0 {
            self.progress = 0.0;
            return true;
        }
        self.progress += 1.0 / duration;
        if self.progress >= 1.0 {
            self.progress = 0.0;
            true
        } else {
            false
        }
    }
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
        value.clamp(0.0, 1.0)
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
    let s = 1.0 + 15.0 * c.abs();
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
    let s = 1.0 + 15.0 * c.abs();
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
        let p = Adsr {
            attack_s: 0.05,
            decay_s: 1.0,
            sustain: 0.2,
            release_s: 0.25,
            curves: [0.0; 3],
        };
        let mut env = Env::default();
        env.gate_on(Retrigger::Restart);
        let start = run(&mut env, p, 2400);
        assert!((start - 1.0).abs() < 1e-6);
        env.gate_off();
        let crossing = (1..=12_000)
            .find(|_| env.next(p, 48_000) <= start * 0.001)
            .expect("reaches -60 dB");
        let expected = 0.25 * 48_000.0;
        assert!((f64::from(crossing) - expected).abs() <= expected * 0.01);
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

        let mut env_a = Env::default();
        let mut env_b = Env::default();
        let pa = params([0.0, -100.0, -100.0]);
        let pb = params([0.0, 100.0, 100.0]);
        env_a.gate_on(Retrigger::Restart);
        env_b.gate_on(Retrigger::Restart);
        run(&mut env_a, pa, 6720);
        run(&mut env_b, pb, 6720);
        let (a, b) = (env_a.next(pa, 48_000), env_b.next(pb, 48_000));
        assert!(a < b, "log decay falls faster: {a} {b}");
        env_a.gate_off();
        env_b.gate_off();
        run(&mut env_a, pa, 1920);
        run(&mut env_b, pb, 1920);
        let (a, b) = (env_a.next(pa, 48_000), env_b.next(pb, 48_000));
        assert!(a < b, "release curves stay separate: {a} {b}");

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
        let p = params([25.0, -25.0, 50.0]);
        crate::alloc_guard::assert_no_alloc(|| {
            let mut env = Env::default();
            env.gate_on(Retrigger::Restart);
            for phase in 0..2 {
                for _ in 0..2000 {
                    let out = env.next(p, 48_000);
                    assert!(out.is_finite() && (0.0..=1.0).contains(&out));
                }
                if phase == 0 {
                    env.gate_off();
                }
            }
        });
    }
}
