//! Lab overlay for the anchored LFO experiment only. Retain host position and
//! note seeds independently of the grid used for discrete modulation edges.
use super::GridAnchor;

pub(super) fn resolve(sample: i64, quarters: f64, bpm: f64, rate: u32) -> GridAnchor {
    let scale = 60. * f64::from(rate);
    let offset = (quarters * scale / bpm).round();
    // Recover an integral tick-zero sample only when a forward conversion
    // reproduces the host PPQ exactly. Do not quantize nearby fractional grids.
    if offset.abs() < (1_u64 << 50) as f64
        && (offset * bpm / scale == quarters
            || offset * (bpm / scale) == quarters
            || offset / (scale / bpm) == quarters
            || offset / f64::from(rate) * (bpm / 60.) == quarters)
        && let Some(zero) = sample.checked_sub(offset as i64)
    {
        return GridAnchor {
            sample: zero,
            tick: 0.,
        };
    }
    GridAnchor {
        sample,
        tick: quarters * 960.,
    }
}

#[cfg(test)]
mod tests {
    use super::resolve;

    #[test]
    fn equivalent_host_conversions_at_tie_origins() {
        for rate in [44_100, 88_200] {
            let scale = 60. * f64::from(rate);
            for sample in -367_i64..=367 {
                let s = sample as f64;
                for q in [
                    s * 120. / scale,
                    s * (120. / scale),
                    s / (scale / 120.),
                    s / f64::from(rate) * 2.,
                ] {
                    let grid = resolve(sample, q, 120., rate);
                    assert_eq!((grid.sample, grid.tick), (0, 0.));
                }
            }
        }
    }

    #[test]
    fn signed_shifted_and_fractional_grids() {
        for hz in [44_100, 48_000, 88_200, 96_000] {
            for bpm in [60., 120., 131.375] {
                for frame in [-1_000_001_i64, -95, 0, 95, 1_000_001] {
                    for shift in [-1823, 0, 707] {
                        let quarters = frame as f64 * bpm / (60. * f64::from(hz));
                        let g = resolve(frame + shift, quarters, bpm, hz);
                        assert_eq!((g.sample, g.tick), (shift, 0.));
                    }
                }
            }
        }
        for sample in [215, -185] {
            for tick in [10.5 - 1e-10, 10.5, 10.5 + 1e-10] {
                let grid = resolve(sample, tick / 960., 120., 48_000);
                assert_eq!(grid.sample, sample);
                assert_eq!(grid.tick, tick / 960. * 960.);
            }
        }
        assert_eq!(resolve(i64::MIN, 1., 120., 48_000).tick, 960.);
    }
}
