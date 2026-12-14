//! M1: stereo envelope follower with optional V2 band-pass focus.
use crate::zdf::{Filter, FilterParams, Mode, Zdf};

const DEFAULT_ATTACK_MS: f32 = 10.0;
const DEFAULT_RELEASE_MS: f32 = 100.0;
const MIN_STATE: f32 = 1e-20;
const INPUT_LIMIT: f32 = 16.0;
/// V2 resonance that damps its SVF to Q = 1: sqrt2 * (1 - 0.95 r) = 1.
const Q1_RESONANCE: f32 = (1.0 - 1.0 / std::f32::consts::SQRT_2) / 0.95;

fn clamp_finite(value: f32, fallback: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

fn sanitize(value: f32) -> f32 {
    if !value.is_finite() || value.abs() < MIN_STATE {
        0.0
    } else {
        value.clamp(-INPUT_LIMIT, INPUT_LIMIT)
    }
}

fn flush_state(value: f32) -> f32 {
    if !value.is_finite() || value.abs() < MIN_STATE {
        0.0
    } else {
        value
    }
}

fn one_pole_coeff(rate: u32, ms: f32, rise: bool) -> f32 {
    let frames = (f64::from(rate) * f64::from(ms) / 1000.0).max(1.0);
    let level = 10_f64.powf(-3.0 / 20.0);
    let residual = if rise { 1.0 - level } else { level };
    (1.0 - (residual.ln() / frames).exp()) as f32
}

/// Stereo-linked envelope follower with attack/release, dB gain and focus.
///
/// Off-RT: construction and retirement/drop allocate and free V2 filter
/// buffers when focus is enabled. Keep both off the audio callback.
pub struct Follower {
    envelope: f32,
    attack: f32,
    release: f32,
    gain: f32,
    focus: Option<([Zdf; 2], FilterParams)>,
}

impl Follower {
    /// Off-RT: allocates two V2 filter state buffers when `focus_hz` is set.
    pub fn new(
        rate: u32,
        attack_ms: f32,
        release_ms: f32,
        gain_db: f32,
        focus_hz: Option<f32>,
    ) -> Self {
        let rate = rate.clamp(44100, 192000);
        let attack_ms = clamp_finite(attack_ms, DEFAULT_ATTACK_MS, 0.1, 500.0);
        let release_ms = clamp_finite(release_ms, DEFAULT_RELEASE_MS, 1.0, 2000.0);
        let gain_db = clamp_finite(gain_db, 0.0, -24.0, 24.0);
        let focus = focus_hz
            .and_then(|hz| hz.is_finite().then_some(hz))
            .map(|hz| {
                let center = hz.clamp(20.0, 0.45 * rate as f32);
                let filters = [Zdf::prepare(rate), Zdf::prepare(rate)];
                let params = FilterParams {
                    mode: Mode::Band,
                    cascade: false,
                    cutoff_hz: center,
                    resonance: Q1_RESONANCE,
                    drive_db: 0.0,
                    vowel: 0.0,
                    negative_feedback: false,
                };
                (filters, params)
            });
        Self {
            envelope: 0.0,
            attack: one_pole_coeff(rate, attack_ms, true),
            release: one_pole_coeff(rate, release_ms, false),
            gain: 10_f32.powf(gain_db / 20.0),
            focus,
        }
    }

    /// Real-time safe: updates persistent stereo filter and envelope state.
    pub fn push(&mut self, input: [f32; 2]) -> f32 {
        let mut channels = [sanitize(input[0]), sanitize(input[1])];
        if let Some((filters, params)) = &mut self.focus {
            channels[0] = filters[0].process(channels[0], *params);
            channels[1] = filters[1].process(channels[1], *params);
        }
        let magnitude = channels[0].abs().max(channels[1].abs());
        let target = sanitize(magnitude) * self.gain;
        let coeff = if target > self.envelope {
            self.attack
        } else {
            self.release
        };
        let next = self.envelope + coeff * (target - self.envelope);
        self.envelope = flush_state(next).max(0.0);
        self.envelope
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attack() {
        let mut f = Follower::new(48000, 10.0, 100.0, 0.0, None);
        let crossing = (1..=505).find(|_| f.push([1.0; 2]) >= 0.70794576);
        assert!(matches!(crossing, Some(456..=504)));
    }

    #[test]
    fn stereo_focus() {
        let mut a = Follower::new(48000, 1.0, 100.0, 0.0, Some(1000.0));
        let mut b = Follower::new(48000, 1.0, 100.0, 0.0, Some(1000.0));
        let mut peak = 0.0f32;
        for i in 0..2400 {
            let x = (std::f32::consts::TAU * i as f32 / 48.0).sin();
            let y = a.push([x, -x]);
            assert!((y - b.push([0.0, x])).abs() < 1e-5);
            peak = peak.max(y);
        }
        assert!(peak > 0.5);
    }

    #[test]
    fn release_and_gain() {
        let mut f = Follower::new(48000, 0.1, 100.0, 0.0, None);
        for _ in 0..4800 {
            f.push([1.0; 2]);
        }
        let peak = f.push([1.0; 2]);
        assert!(peak > 0.999);
        let crossing = (1..=6000).find(|_| f.push([0.0; 2]) <= peak * 0.70794576);
        assert!(matches!(crossing, Some(4560..=5040)), "{crossing:?}");

        let mut boosted = Follower::new(48000, 1.0, 100.0, 6.0206, None);
        let mut plain = Follower::new(48000, 1.0, 100.0, 0.0, None);
        for _ in 0..4800 {
            boosted.push([0.25; 2]);
            plain.push([0.25; 2]);
        }
        let ratio = boosted.push([0.25; 2]) / plain.push([0.25; 2]);
        assert!((ratio - 2.0).abs() < 0.01, "{ratio}");
    }

    #[test]
    fn stereo_state_survives_partitions() {
        let render = |block: usize| {
            let mut f = Follower::new(48000, 1.0, 100.0, 0.0, Some(1000.0));
            let mut out = Vec::new();
            let mut i = 0;
            while i < 2048 {
                let end = (i + block).min(2048);
                for n in i..end {
                    let x = (std::f32::consts::TAU * n as f32 / 48.0).sin();
                    let y = f.push([if n < 1024 { x } else { 0.0 }, -x * 0.5]);
                    out.push(y.to_bits());
                }
                // A partition boundary must not clear either channel's SVF.
                assert!(out.last().copied().is_some());
                i = end;
            }
            out
        };
        let reference = render(64);
        for block in [1, 17, 256, 480, 512, 4096] {
            assert_eq!(reference, render(block), "block {block}");
        }
        // Filter and envelope memory produce a tail after excitation stops.
        let mut tail = Follower::new(48000, 1.0, 100.0, 0.0, Some(1000.0));
        let mut started: f32 = 0.0;
        for i in 0..2400 {
            let x = (std::f32::consts::TAU * i as f32 / 48.0).sin();
            started = started.max(tail.push([x, -x]));
        }
        let after = tail.push([0.0; 2]);
        assert!(after > 0.0 && after < started);
    }

    #[test]
    fn finite_nonfinite_and_allocation_guards() {
        let mut focused = Follower::new(
            u32::MAX,
            f32::NAN,
            f32::INFINITY,
            f32::NAN,
            Some(f32::INFINITY),
        );
        let mut plain = Follower::new(44100, 0.1, 2000.0, 24.0, Some(1e30));
        let mut fast = Follower::new(44100, 0.1, 1.0, 0.0, None);
        crate::alloc_guard::assert_no_alloc(|| {
            for _ in 0..4096 {
                for x in [
                    [f32::NAN, f32::INFINITY],
                    [-f32::INFINITY, f32::MAX],
                    [f32::MIN, f32::from_bits(1)],
                    [1.0, -1.0],
                ] {
                    let a = focused.push(x);
                    let b = plain.push(x);
                    assert!(a.is_finite() && a >= 0.0 && b.is_finite() && b >= 0.0);
                }
            }
            fast.push([f32::MAX; 2]);
            for _ in 0..20_000 {
                let y = fast.push([0.0; 2]);
                assert!(y.is_finite() && y >= 0.0);
            }
            assert_eq!(fast.push([0.0; 2]), 0.0);
        });
    }
}
