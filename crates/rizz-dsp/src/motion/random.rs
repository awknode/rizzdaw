//! M1: deterministic sample-and-hold or smooth random modulation.

use super::steps::{Position, signed};

fn sat_i64(value: f64) -> i64 {
    if !value.is_finite() {
        return 0;
    }
    value.clamp(i64::MIN as f64, i64::MAX as f64) as i64
}

pub fn random(pos: Position, smooth: bool) -> f32 {
    if pos.division == 0 || !pos.tick.is_finite() {
        return 0.0;
    }
    let phase = pos.tick / f64::from(pos.division);
    let floor = phase.floor();
    let index = sat_i64(floor);
    let current = signed(pos.seed, index);
    if !smooth {
        return current;
    }
    let next = signed(pos.seed, index.wrapping_add(1));
    let frac = (phase - floor).clamp(0.0, 1.0);
    let t = frac * frac * (3.0 - 2.0 * frac);
    let value = f64::from(current) + (f64::from(next) - f64::from(current)) * t;
    let out = value as f32;
    if out.is_finite() {
        out.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(tick: f64) -> Position {
        Position {
            tick,
            division: 480,
            seed: 0,
        }
    }

    #[test]
    fn repeat() {
        let x = random(at(0.0), false);
        assert_ne!(x, random(at(480.0), false));
        assert_eq!(x, random(at(0.0), false));
        assert_eq!(x, 2.0 * 0xe220a8 as f32 / 16777216.0 - 1.0);
    }

    #[test]
    fn smooth_negative_and_seed_determinism() {
        let a = random(at(0.0), false);
        let b = random(at(480.0), false);
        let mid = random(at(240.0), true);
        assert!((mid - (a + b) * 0.5).abs() < 1e-6, "{mid}");
        assert_eq!(mid, random(at(240.0), true));
        assert!((random(at(479.999), true) - b).abs() < 1e-4);
        assert_eq!(random(at(480.0), true), b);
        assert_ne!(
            random(
                Position {
                    tick: 0.0,
                    division: 480,
                    seed: 1
                },
                false
            ),
            a
        );
        let before = random(at(-0.01), false);
        let neg_boundary = random(at(-480.0), false);
        assert_eq!(before, random(at(-0.01), false));
        assert_eq!(neg_boundary, random(at(-480.0), false));
        assert_ne!(neg_boundary, a);
        assert_eq!(random(at(-480.0), true), neg_boundary);
    }

    #[test]
    fn random_counter_reference_and_quarter_weight() {
        let seed = 0x1234_5678_9abc_def0;
        for (index, top24) in [(-2, 0x380a35), (-1, 0x9629f5), (0, 0x161922)] {
            let pos = Position {
                tick: index as f64 * 480.0,
                division: 480,
                seed,
            };
            assert_eq!(random(pos, false), 2.0 * top24 as f32 / 16_777_216.0 - 1.0);
        }
        let at = |tick| Position {
            tick,
            division: 480,
            seed,
        };
        let a = random(at(0.0), false);
        let b = random(at(480.0), false);
        let quarter = a + (b - a) * (5.0 / 32.0);
        assert!((random(at(120.0), true) - quarter).abs() < 1e-6);
    }

    #[test]
    fn random_finite_and_allocation_guards() {
        for tick in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::MAX,
            -1e30,
            -0.0,
        ] {
            for division in [0, 1, 480, u32::MAX] {
                for smooth in [false, true] {
                    let v = random(
                        Position {
                            tick,
                            division,
                            seed: u64::MAX,
                        },
                        smooth,
                    );
                    assert!(v.is_finite() && v.abs() <= 1.0);
                }
            }
        }
        crate::alloc_guard::assert_no_alloc(|| {
            for i in 0..4096 {
                let p = Position {
                    tick: f64::from(i) * 3.5 - 2048.0,
                    division: 480,
                    seed: 0x0123_4567_89ab_cdef,
                };
                for smooth in [false, true] {
                    let a = random(p, smooth);
                    assert_eq!(a, random(p, smooth));
                    assert!(a.is_finite() && a.abs() <= 1.0);
                }
            }
        });
    }
}
