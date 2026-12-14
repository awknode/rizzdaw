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
    let swing_units = if swing.is_finite() {
        // Recover the f32's decimal setting (0.3 widens as 0.3000000119)
        // before clamping the 60% cap in f64.
        (f64::from(swing) * 1e7).round().clamp(0.0, 6e6) as u64
    } else {
        0
    };
    let pair = 2.0 * division;
    let cycle_float = (pos.tick / pair).floor();
    let cycle = sat_i64(cycle_float);
    // Split the decimal delay before adding it to the signed straight
    // tick. Only the sub-tick part needs rounding, even on long seeks.
    const SCALE: u64 = 10_000_000;
    let scaled = u64::from(pos.division) * swing_units;
    let whole = (scaled / SCALE) as f64;
    let fraction = (scaled % SCALE) as f64 / SCALE as f64;
    let delay = whole + fraction;
    let odd_start = division + delay;
    let cycle_start = cycle_float * pair;
    let odd_boundary = (cycle_start + division + whole) + fraction;
    let (index, local) = if pos.tick >= odd_boundary {
        let length = division - delay;
        let local = if length > 0.0 {
            ((pos.tick - odd_boundary) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (cycle.wrapping_mul(2).wrapping_add(1), local)
    } else {
        let local = if odd_start > 0.0 {
            ((pos.tick - cycle_start) / odd_start).clamp(0.0, 1.0)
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
    fn steps_max_swing_boundaries_positive_and_negative() {
        let sample = |tick| steps(&pair(0.0), 0.6, at(tick));
        assert_eq!(sample(768.0_f64.next_down()), -1.0);
        assert_eq!(sample(768.0), 1.0);
        assert_eq!(sample((-192.0_f64).next_down()), -1.0);
        assert_eq!(sample(-192.0), 1.0);
        assert_eq!(sample(959.999), 1.0);
        assert_eq!(sample(960.0), -1.0);

        let glided = |tick| steps(&pair(1.0), 0.6, at(tick));
        assert_eq!(glided(384.0), 0.0);
        assert_eq!(glided(768.0), 1.0);
        assert_eq!(glided(864.0), 0.0);
        assert_eq!(glided(960.0), -1.0);
    }

    #[test]
    fn steps_decimal_swing_fractional_boundaries() {
        // Use independent signed positions. Subtracting 960 from rounded
        // 758.4 gives the predecessor of -201.6, one tick ULP too early.
        for (swing, division, odd_start, prior_start) in [
            (0.1_f32, 480_u32, 528.0_f64, -432.0_f64),
            (0.2, 480, 576.0, -384.0),
            (0.3, 480, 624.0, -336.0),
            (0.4, 480, 672.0, -288.0),
            (0.55, 480, 744.0, -216.0),
            (0.58, 480, 758.4, -201.6),
            (0.6, 480, 768.0, -192.0),
            (0.3, 960, 1248.0, -672.0),
            (0.55, 960, 1488.0, -432.0),
        ] {
            let sample = |tick| {
                steps(
                    &pair(0.0),
                    swing,
                    Position {
                        tick,
                        division,
                        seed: 0,
                    },
                )
            };
            assert_eq!(sample(odd_start.next_down()), -1.0, "{swing} {division}");
            assert_eq!(sample(odd_start), 1.0, "{swing} {division}");
            assert_eq!(
                sample(prior_start.next_down()),
                -1.0,
                "negative {swing} {division}"
            );
            assert_eq!(sample(prior_start), 1.0, "negative {swing} {division}");
        }
    }

    #[test]
    fn signed_swing_boundaries_at_every_percent() {
        // At 48 kHz and 120 BPM there are 25 samples/tick, so each
        // percent of a 480-tick division delays the start by 120 samples.
        for cycle in [-1_i64, 0, -2, 1, -1_000_000_000, 1_000_000_000] {
            for percent in 0..=60 {
                let sample = cycle * 24_000 + 12_000 + percent * 120;
                let boundary = sample as f64 / 25.0;
                let value = |tick| steps(&pair(0.0), percent as f32 / 100.0, at(tick));
                assert_eq!(value(boundary), 1.0, "{percent}% at {boundary}");
                assert_eq!(
                    value(boundary.next_down()),
                    -1.0,
                    "{percent}% before {boundary}"
                );
            }
        }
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
