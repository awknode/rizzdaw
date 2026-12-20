//! Geometry only. The lane and hit testing always use the original points.
use super::{Point, Shape};
use std::ops::Range;

pub(crate) fn visible(points: &[Point], start: i64, end: i64) -> Range<usize> {
    points.partition_point(|p| p.tick < start)..points.partition_point(|p| p.tick <= end)
}

// Drop only redundant interiors of constant runs. Keep both ends so a
// following ramp begins at its own knot rather than at the previous jump.
fn redundant(points: &[Point], i: usize) -> bool {
    i > 0
        && i + 1 < points.len()
        && points[i - 1].value == points[i].value
        && points[i].value == points[i + 1].value
}

/// Keep the first, lowest, highest and last point of each equal *time*
/// interval. A dense gesture in one corner cannot consume the whole strip.
pub(crate) fn strip_ticks(points: &[Point], ticks: &mut Vec<i64>, limit: usize) {
    if points.len() <= limit {
        ticks.extend(points.iter().map(|p| p.tick));
        return;
    }
    // A long recording of a held value can hide a single-tick excursion.
    // Keep both its rise and its return even if the surrounding runs span
    // thousands of redundant points in the same time bin.
    let offset = ticks.len();
    for (i, p) in points.iter().enumerate() {
        if !redundant(points, i) {
            if ticks.len() - offset == limit {
                break;
            }
            ticks.push(p.tick);
        }
        if i + 1 == points.len() {
            return;
        }
    }
    ticks.truncate(offset);
    let first = points[0].tick;
    let last = points[points.len() - 1].tick;
    let bins = (limit / 4).max(1) as i128;
    let width = i128::from(last) - i128::from(first) + 1;
    // Divide once per bin, not once per point. The exclusive upper edge can
    // be one tick above i64::MAX, even though every stored tick fits in i64.
    let mut rest = points;
    for b in 1..=bins {
        let stop = i128::from(first) + (width * b + bins - 1) / bins;
        let n = rest.partition_point(|p| i128::from(p.tick) < stop);
        if n == 0 {
            continue;
        }
        let (group, tail) = rest.split_at(n);
        rest = tail;
        let mut lo = &group[0];
        let mut hi = lo;
        for p in group {
            if p.value < lo.value {
                lo = p;
            }
            if p.value > hi.value {
                hi = p;
            }
        }
        ticks.extend([group[0].tick, lo.tick, hi.tick, group[group.len() - 1].tick]);
    }
}

/// Merge at most 512 regular samples with exact knots. A step has *two*
/// vertices at the destination tick, even when it is just one tick long.
/// Scrolled-in segments keep the off-screen predecessor for interpolation.
pub(crate) fn path(
    points: &[Point],
    start: i64,
    span: i64,
    at: impl Fn(i64) -> f64,
    xy: impl Fn(i64, f64) -> [f32; 2],
) -> Vec<[f32; 2]> {
    let end = start + span;
    let range = visible(points, start, end);
    let mut out = Vec::with_capacity(2 + range.len() * 2);
    out.push(xy(start, at(start)));
    let mut previous = start;
    for i in range.chain(std::iter::once(points.len())) {
        let knot = points.get(i);
        let tick = knot.map_or(end, |p| p.tick);
        if tick <= previous || (knot.is_some() && redundant(points, i)) {
            continue;
        }
        let prior = if knot.is_some() {
            i
        } else {
            points.partition_point(|p| p.tick < end)
        };
        let left = prior.checked_sub(1).and_then(|j| points.get(j));
        let step = left.is_some_and(|p| p.shape == Shape::Step);
        let interpolate = !step
            && left
                .zip(points.get(prior))
                .is_some_and(|(a, b)| a.value != b.value);
        if interpolate {
            // Editor spans are bounded to four bars. Skip the sampling grid
            // entirely for constant segments and steps.
            let mut sample = (previous - start) * 512 / span + 1;
            while sample < 512 {
                let t = start + span * sample / 512;
                if t >= tick {
                    break;
                }
                if t > previous {
                    out.push(xy(t, at(t)));
                }
                sample += 1;
            }
        }
        let value = knot.map_or_else(|| at(end), |p| p.value);
        if let Some(p) = left
            && step
            && p.value != value
        {
            out.push(xy(tick, p.value));
        }
        out.push(xy(tick, value));
        previous = tick;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(tick: i64, value: f64) -> Point {
        Point {
            tick,
            value,
            shape: Shape::Step,
        }
    }

    #[test]
    fn projection_resolves_a_one_tick_pulse_between_samples_and_at_the_viewport_edge() {
        let points = [
            step(0, 0.25),
            step(137, 1.),
            step(138, 0.),
            step(15_460, 0.75),
        ];
        let vertices = path(
            &points,
            100,
            15_360,
            |t| rizz_engine::automation::evaluate(&points, t).unwrap(),
            |t, v| [(t - 100) as f32, v as f32],
        );
        assert_eq!(
            vertices,
            [
                [0., 0.25],
                [37., 0.25],
                [37., 1.],
                [38., 1.],
                [38., 0.],
                [15_360., 0.],
                [15_360., 0.75]
            ]
        );
        assert_eq!(visible(&points, 138, 15_460), 2..4);
    }

    #[test]
    fn projection_bounds_dense_strips_and_retains_a_late_sparse_gesture() {
        let mut points: Vec<_> = (0..4092).map(|t| step(t, (t % 2) as f64)).collect();
        points.extend([
            step(40_000, 0.),
            step(40_001, 0.875),
            step(40_002, 0.),
            step(80_000, 0.5),
        ]);
        let mut ticks = Vec::new();
        strip_ticks(&points, &mut ticks, 96);
        assert!(ticks.len() <= 96);
        for tick in [0, 40_000, 40_001, 40_002, 80_000] {
            assert!(ticks.contains(&tick));
        }
        for p in &mut points[..4092] {
            p.value = 0.;
        }
        ticks.clear();
        strip_ticks(&points, &mut ticks, 96);
        assert_eq!(ticks, [0, 40_000, 40_001, 40_002, 80_000]);
    }

    #[test]
    fn projection_samples_curves_from_the_hidden_predecessor_without_resampling_flat_lanes() {
        let points = [
            Point {
                shape: Shape::Curved,
                ..step(0, 0.)
            },
            step(1920, 1.),
        ];
        let curve = path(
            &points,
            240,
            960,
            |t| rizz_engine::automation::evaluate(&points, t).unwrap(),
            |t, v| [t as f32, v as f32],
        );
        assert!(curve.contains(&[480., 0.15625]));
        assert!(curve.contains(&[960., 0.5]));
        let flat = path(&[], 0, 15_360, |_| 0.5, |t, v| [t as f32, v as f32]);
        assert_eq!(flat, [[0., 0.5], [15_360., 0.5]]);
    }
}
