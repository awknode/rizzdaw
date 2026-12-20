//! A common, signed time correction at the last cut. No channel may choose
//! its own lag, borrow outside this segment or move either endpoint.
use super::*;

const LIMIT: usize = HOP / 4;

fn lag(input: &Pair, wet: &Pair) -> isize {
    let frames = input[0].len();
    let target = wet[0].len();
    // Search the middle of the closing overlap, not the very last samples
    // where the zero-padded analysis window may have little energy left.
    let score = |shift: isize| {
        let (mut a, mut b, mut cross) = (0f64, 0f64, 0f64);
        for (source, rendered) in input.iter().zip(wet) {
            for end in LIMIT..HOP {
                let x = f64::from(source[frames - 1 - end]);
                let y = f64::from(rendered[(target - 1 - end).checked_add_signed(shift).unwrap()]);
                a += x * x;
                b += y * y;
                cross += x * y;
            }
        }
        if a.min(b) < 1e-12 {
            return 0.;
        }
        cross / (a * b).sqrt()
    };
    let base = score(0);
    if base >= 0.98 {
        return 0;
    }
    let mut best = (base, 0);
    for distance in 1..=LIMIT as isize {
        for shift in [-distance, distance] {
            let correlation = score(shift) - 0.002 * distance as f64 / LIMIT as f64;
            // Prefer the nearest equivalent cycle; don't chase the last
            // few thousandths of correlation at the cost of a larger bend.
            if correlation > best.0 {
                best = (correlation, shift);
            }
        }
    }
    if best.0 >= 0.90 && best.0 > base + 0.05 {
        best.1
    } else {
        0
    }
}

fn rise(x: f64) -> f64 {
    0.5 - 0.5 * (std::f64::consts::PI * x).cos()
}

pub(super) fn finish(input: &Pair, wet: &mut Pair, align: bool) -> isize {
    let shift = if align { lag(input, wet) } else { 0 };
    let target = wet[0].len();
    // Ease in the correction over at most 1/6 second. At extreme ratios
    // and on short clips the local pitch cost is a separate metric.
    let span = (2 * N).min(target - HOP);
    for (src, dst) in input.iter().zip(wet) {
        let tail = &mut dst[target - span..];
        if shift != 0 {
            // Limit the fade to positions that can accommodate either lag.
            // The closing LIMIT samples are copied directly from the trim.
            let original = tail.to_vec();
            for (i, sample) in tail[..span - LIMIT].iter_mut().enumerate() {
                let t = (i as f64 / (span - HOP) as f64).min(1.);
                let pos = i as f64 + shift as f64 * rise(t);
                let a = pos.floor() as usize;
                let u = (pos - a as f64) as f32;
                let b = (a + 1).min(span - 1);
                *sample = original[a] + u * (original[b] - original[a]);
            }
        }
        let dry = if shift == 0 { 0 } else { LIMIT };
        for (edge, (sample, &x)) in tail
            .iter_mut()
            .rev()
            .zip(src.iter().rev())
            .take(HOP)
            .enumerate()
        {
            let t = rise(edge.saturating_sub(dry) as f64 / (HOP - dry) as f64);
            *sample = (f64::from(x) * (1. - t) + f64::from(*sample) * t) as f32;
        }
    }
    shift
}

fn radius(pair: &Pair, i: usize) -> f64 {
    f64::from(pair[0][i]).hypot(f64::from(pair[1][i]))
}

fn floor(pair: &Pair) -> f64 {
    let n = pair[0].len();
    (n - HOP..n)
        .map(|i| radius(pair, i))
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn closing_half_cycle_cannot_null_the_stereo_pair() {
    // 375 Hz is exactly 128 samples per cycle. A polarity reversal makes
    // the old 50:50 fade null both channels independently at its midpoint.
    let input = [tone(375., 0.), tone(375., TAU / 4.)];
    let mut aligned: Pair = input.each_ref().map(|ch| ch.iter().map(|x| -*x).collect());
    let mut raw = aligned.clone();
    finish(&input, &mut raw, false);
    assert!(floor(&raw) < 1e-6);
    assert_eq!(finish(&input, &mut aligned, true).unsigned_abs(), 64);
    assert!(floor(&aligned) > 0.399);
    for (src, dst) in input.iter().zip(&aligned) {
        assert_eq!(src.last(), dst.last());
    }
}

#[test]
fn moving_tonal_landmarks_follow_both_duration_ratios() {
    // Quadrature gives an independent instantaneous envelope, no analysis
    // window or carrier phase estimate from the stretch implementation.
    let mut input = [tone(443.7, 0.), tone(443.7, TAU / 4.)];
    for ch in &mut input {
        for (i, x) in ch.iter_mut().enumerate() {
            let pulse = |center: f64| (-0.5 * ((i as f64 - center) / 1800.).powi(2)).exp();
            *x *= (0.15 + 0.85 * pulse(9600.) + 0.55 * pulse(33600.)) as f32;
        }
    }
    for target in [35_729, 65_717] {
        let result = stretch_pair(&input, target);
        for (part, fraction, amplitude) in
            [(0..target / 2, 0.2, 0.4), (target / 2..target, 0.7, 0.28)]
        {
            let expected = (target as f64 * fraction).round() as usize;
            let actual = part
                .max_by(|&a, &b| radius(&result, a).total_cmp(&radius(&result, b)))
                .unwrap();
            eprintln!(
                "target={target} peak={actual} expected={expected} radius={}",
                radius(&result, actual)
            );
            assert!(actual.abs_diff(expected) <= 480);
            assert!((radius(&result, actual) - amplitude).abs() < 0.04);
        }
    }
}

#[test]
fn closing_measures_cancellation_and_local_pitch_cost() {
    let input = [tone(443.7, 0.), tone(443.7, TAU / 4.)];
    for target in [35_729, 65_717] {
        let mut aligned = synthesize(&input, target);
        let mut raw = aligned.clone();
        finish(&input, &mut raw, false);
        let shift = finish(&input, &mut aligned, true);
        let excursion = |pair: &Pair| {
            let z = |i: usize| C::new(f64::from(pair[1][i]), f64::from(pair[0][i]));
            (target - 2 * N..target - 48)
                .map(|i| {
                    let hz = (z(i + 48) * z(i).conj()).arg() * 1000. / TAU;
                    (hz - 443.7).abs()
                })
                .fold(0f64, f64::max)
        };
        eprintln!(
            "target={target} shift={shift} minimum radius {} -> {} max 1ms detune Hz {} -> {}",
            floor(&raw),
            floor(&aligned),
            excursion(&raw),
            excursion(&aligned)
        );
        assert!(floor(&aligned) >= 0.95 * floor(&raw));
        for (x, y) in aligned.iter().zip(&input) {
            assert_eq!(x.last(), y.last());
        }
    }
}
