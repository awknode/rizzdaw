//! M1: tempo-synced step sequencer modulation source.

/// One step: signed value, glide fraction and hit probability.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub value: f32,
    pub glide: f32,
    pub probability: f32,
}

/// Absolute position and seed for stateless modulation sources.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    pub tick: f64,
    pub division: u32,
    pub seed: u64,
}

const SPLITMIX_ADD: u64 = 0x9e37_79b9_7f4a_7c15;
const DENOMINATOR: f32 = 16_777_216.0;

fn splitmix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Counter-based uniform draw in [0, 1) from a source seed and step index.
pub(crate) fn unit(seed: u64, index: i64) -> f32 {
    let z = seed.wrapping_add(SPLITMIX_ADD.wrapping_mul((index as u64).wrapping_add(1)));
    let h = splitmix64(z);
    (h >> 40) as f32 / DENOMINATOR
}

/// Counter-based signed draw in [-1, 1] from a source seed and step index.
pub(crate) fn signed(seed: u64, index: i64) -> f32 {
    unit(seed, index) * 2.0 - 1.0
}

fn clamp_finite(value: f32, fallback: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

fn sat_i64(value: f64) -> i64 {
    if !value.is_finite() {
        return 0;
    }
    value.clamp(i64::MIN as f64, i64::MAX as f64) as i64
}

fn effective(table: &[Step], index: i64, seed: u64) -> f32 {
    let step = table[(index as i128).rem_euclid(table.len() as i128) as usize];
    let value = clamp_finite(step.value, 0.0, -1.0, 1.0);
    let probability = clamp_finite(step.probability, 1.0, 0.0, 1.0);
    if unit(seed, index) < probability {
        value
    } else {
        0.0
    }
}

pub fn steps(table: &[Step], swing: f32, pos: Position) -> f32 {
    if table.is_empty() || pos.division == 0 || !pos.tick.is_finite() {
        return 0.0;
    }
    let division = f64::from(pos.division);
    let swing = f64::from(clamp_finite(swing, 0.0, 0.0, 0.6));
    let pair = 2.0 * division;
    let cycle_float = (pos.tick / pair).floor();
    let cycle = sat_i64(cycle_float);
    let remainder = (pos.tick - cycle_float * pair).clamp(0.0, pair);
    let odd_start = division * (1.0 + swing);
    let (index, local) = if remainder >= odd_start {
        let length = division * (1.0 - swing);
        let local = if length > 0.0 {
            ((remainder - odd_start) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (cycle.wrapping_mul(2).wrapping_add(1), local)
    } else {
        let local = if odd_start > 0.0 {
            (remainder / odd_start).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (cycle.wrapping_mul(2), local)
    };
    let next_index = index.wrapping_add(1);
    let current = effective(table, index, pos.seed);
    let glide_index = (index as i128).rem_euclid(table.len() as i128) as usize;
    let glide = f64::from(clamp_finite(table[glide_index].glide, 0.0, 0.0, 1.0));
    let value = if glide > 0.0 && local > 1.0 - glide {
        let t = ((local - (1.0 - glide)) / glide).clamp(0.0, 1.0);
        let next = f64::from(effective(table, next_index, pos.seed));
        let current = f64::from(current);
        current + (next - current) * t
    } else {
        f64::from(current)
    };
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

    fn pair(glide: f32) -> [Step; 2] {
        [-1.0, 1.0].map(|value| Step {
            value,
            glide,
            probability: 1.0,
        })
    }

    #[test]
    fn boundaries() {
        let sample = |t| steps(&pair(0.0), 0.0, at(t));
        assert_eq!(
            [sample(479.99), sample(480.0), sample(960.0)],
            [-1.0, 1.0, -1.0]
        );
        assert_eq!(steps(&pair(0.0), 0.5, at(719.0)), -1.0);
        assert_eq!(steps(&pair(0.0), 0.5, at(720.0)), 1.0);
    }

    #[test]
    fn glide() {
        assert_eq!(steps(&pair(1.0), 0.0, at(360.0)), 0.5);
        assert_eq!(steps(&pair(1.0), 0.0, at(480.0)), 1.0);
    }

    #[test]
    fn steps_negative_ticks_and_swing() {
        let plain = |t| steps(&pair(0.0), 0.0, at(t));
        assert_eq!(plain(-480.01), -1.0);
        assert_eq!(plain(-480.0), 1.0);
        assert_eq!(plain(-0.01), 1.0);
        assert_eq!(plain(0.0), -1.0);
        let swung = |t| steps(&pair(0.0), 0.5, at(t));
        assert_eq!(swung(-240.01), -1.0);
        assert_eq!(swung(-240.0), 1.0);
        assert_eq!(swung(-1.0), 1.0);
        assert_eq!(swung(0.0), -1.0);
        assert_eq!(swung(719.999), -1.0);
        assert_eq!(swung(720.0), 1.0);
        assert_eq!(swung(960.0), -1.0);
        let swung_glide = |t| steps(&pair(1.0), 0.5, at(t));
        assert_eq!(swung_glide(360.0), 0.0);
        assert!((swung_glide(719.999) - 1.0).abs() < 1e-4);
        assert_eq!(swung_glide(720.0), 1.0);
        assert_eq!(swung_glide(840.0), 0.0);
        assert_eq!(swung_glide(960.0), -1.0);
    }

    #[test]
    fn steps_probability_and_finite_guards() {
        let missed = [
            Step {
                value: 1.0,
                glide: 0.0,
                probability: 0.0,
            },
            Step {
                value: 1.0,
                glide: 0.0,
                probability: 0.0,
            },
        ];
        for tick in [0.0, 240.0, 480.0, -1.0] {
            assert_eq!(steps(&missed, 0.0, at(tick)), 0.0);
        }
        let next_miss = [
            Step {
                value: -1.0,
                glide: 1.0,
                probability: 1.0,
            },
            Step {
                value: 1.0,
                glide: 0.0,
                probability: 0.0,
            },
        ];
        assert_eq!(steps(&next_miss, 0.0, at(240.0)), -0.5);
        assert_eq!(steps(&next_miss, 0.0, at(360.0)), -0.25);
        assert_eq!(steps(&next_miss, 0.0, at(480.0)), 0.0);
        assert_eq!(steps(&[], 0.0, at(0.0)), 0.0);
        let extreme = [
            Step {
                value: f32::NAN,
                glide: f32::INFINITY,
                probability: f32::NAN,
            },
            Step {
                value: f32::INFINITY,
                glide: -f32::INFINITY,
                probability: -1.0,
            },
        ];
        for tick in [f64::NAN, f64::INFINITY, -1e30, 1e30, -0.0, 0.0] {
            for div in [0, 1, 480, u32::MAX] {
                let v = steps(
                    &extreme,
                    f32::NAN,
                    Position {
                        tick,
                        division: div,
                        seed: u64::MAX,
                    },
                );
                assert!(v.is_finite() && v.abs() <= 1.0);
            }
        }
        let hit = [Step {
            value: 0.75,
            glide: 0.0,
            probability: 1.0,
        }];
        crate::alloc_guard::assert_no_alloc(|| {
            for i in 0..4096 {
                let p = Position {
                    tick: f64::from(i) * 7.25 - 2048.0,
                    division: 480,
                    seed: 0x1234_5678_9abc_def0,
                };
                let a = steps(&hit, 0.6, p);
                assert_eq!(a, steps(&hit, 0.6, p));
                assert!(a.is_finite() && a.abs() <= 1.0);
            }
        });
    }
}
