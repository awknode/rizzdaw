//! Offline modulation detector for one band's 200 Hz dB envelope (listen A3).

use std::cmp::Ordering;
use std::f64::consts::TAU;

#[derive(Debug, serde::Serialize)]
pub struct Modulation {
    pub division: &'static str,
    pub rate_hz: Option<f64>,
    pub confidence_ratio: f64,
    pub depth_db: f64,
    pub peak_to_trough_db: f64,
}

const DIVISIONS: [(&str, f64); 8] = [
    ("1/2", 0.5),
    ("1/4", 1.0),
    ("1/4T", 1.5),
    ("1/8", 2.0),
    ("1/8T", 3.0),
    ("1/16", 4.0),
    ("1/16T", 6.0),
    ("1/32", 8.0),
];
const FRAME_RATE_HZ: f64 = 200.0;
const MAX_SCAN_HZ: f64 = 100.0;
const SCAN_STEPS: i32 = 32;
const STEP_FRACTION: f64 = 0.0025;
const NONE_CONFIDENCE: f64 = 0.3;
const MIN_DEPTH_DB: f64 = 1.0;
const MIN_FRAMES: usize = 8;
const TIE_EPSILON: f64 = 1e-12;

#[derive(Clone, Copy)]
struct Candidate {
    division: &'static str,
    rate_hz: f64,
    score: f64,
    detune_steps: u32,
    order: usize,
}

/// Detect modulation in one contiguous 200 Hz dB slice chosen by the caller.
/// Call separately for the `wobble` (150–2000 Hz) and `journey` (200–2000 Hz)
/// envelope streams; the detector never mixes or substitutes them.
pub fn detect(db: &[f64], grid_bpm: f64) -> Modulation {
    let (depth_db, peak_to_trough_db) = envelope_depths(db);
    let none = |confidence_ratio| Modulation {
        division: "none",
        rate_hz: None,
        confidence_ratio,
        depth_db,
        peak_to_trough_db,
    };
    let n = db.len();
    if n < MIN_FRAMES || !grid_bpm.is_finite() || grid_bpm <= 0.0 || depth_db < MIN_DEPTH_DB {
        return none(0.0);
    }
    let mid = (n - 1) as f64 * 0.5;
    let times: Vec<f64> = (0..n).map(|i| (i as f64 - mid) / FRAME_RATE_HZ).collect();
    let mean = db.iter().sum::<f64>() / n as f64;
    let tt: f64 = times.iter().map(|t| t * t).sum();
    let ty: f64 = times.iter().zip(db).map(|(t, y)| t * y).sum();
    if !tt.is_finite() || tt <= 0.0 {
        return none(0.0);
    }
    let slope = ty / tt;
    let residuals: Vec<f64> = times
        .iter()
        .zip(db)
        .map(|(t, y)| y - mean - slope * t)
        .collect();
    let total_sse: f64 = residuals.iter().map(|r| r * r).sum();
    let energy: f64 = db.iter().map(|y| y * y).sum::<f64>().max(1.0);
    if !total_sse.is_finite() || total_sse <= 1e-12 * energy {
        return none(0.0);
    }
    let r_sum: f64 = residuals.iter().sum();
    let tr_sum: f64 = times.iter().zip(&residuals).map(|(t, r)| t * r).sum();
    let quarter_hz = grid_bpm / 60.0;
    let mut best: Option<Candidate> = None;
    for (order, &(division, multiplier)) in DIVISIONS.iter().enumerate() {
        let ideal = multiplier * quarter_hz;
        if !ideal.is_finite() || ideal <= 0.0 {
            continue;
        }
        for step in -SCAN_STEPS..=SCAN_STEPS {
            let rate_hz = ideal * (1.0 + f64::from(step) * STEP_FRACTION);
            if !(rate_hz > 0.0 && rate_hz < MAX_SCAN_HZ) {
                continue;
            }
            let Some(score) = fit_score(&times, &residuals, total_sse, tt, r_sum, tr_sum, rate_hz)
            else {
                continue;
            };
            let candidate = Candidate {
                division,
                rate_hz,
                score,
                detune_steps: step.unsigned_abs(),
                order,
            };
            if best.as_ref().is_none_or(|b| wins(&candidate, b)) {
                best = Some(candidate);
            }
        }
    }
    let Some(best) = best else {
        return none(0.0);
    };
    if best.score < NONE_CONFIDENCE {
        return none(best.score);
    }
    Modulation {
        division: best.division,
        rate_hz: Some(best.rate_hz),
        confidence_ratio: best.score,
        depth_db,
        peak_to_trough_db,
    }
}

fn fit_score(
    times: &[f64],
    residuals: &[f64],
    total_sse: f64,
    tt: f64,
    r_sum: f64,
    tr_sum: f64,
    rate_hz: f64,
) -> Option<f64> {
    let n = times.len() as f64;
    let omega = TAU * rate_hz;
    let (mut s_sum, mut c_sum) = (0.0, 0.0);
    let (mut ts, mut tc) = (0.0, 0.0);
    let (mut ss, mut sc, mut cc) = (0.0, 0.0, 0.0);
    let (mut sr, mut cr) = (0.0, 0.0);
    for (&t, &r) in times.iter().zip(residuals) {
        let (s, c) = (omega * t).sin_cos();
        s_sum += s;
        c_sum += c;
        ts += t * s;
        tc += t * c;
        ss += s * s;
        sc += s * c;
        cc += c * c;
        sr += s * r;
        cr += c * r;
    }
    let alpha_s = s_sum / n;
    let alpha_c = c_sum / n;
    let beta_s = ts / tt;
    let beta_c = tc / tt;
    let uu = ss - n * alpha_s * alpha_s - beta_s * beta_s * tt;
    let vv = cc - n * alpha_c * alpha_c - beta_c * beta_c * tt;
    let uv = sc - n * alpha_s * alpha_c - beta_s * beta_c * tt;
    let ur = sr - alpha_s * r_sum - beta_s * tr_sum;
    let vr = cr - alpha_c * r_sum - beta_c * tr_sum;
    let determinant = uu * vv - uv * uv;
    if uu <= 1e-12 * n || vv <= 1e-12 * n || determinant <= 1e-12 * uu * vv {
        return None;
    }
    let sin_coeff = (ur * vv - vr * uv) / determinant;
    let cos_coeff = (vr * uu - ur * uv) / determinant;
    let explained = sin_coeff * ur + cos_coeff * vr;
    if !sin_coeff.is_finite() || !cos_coeff.is_finite() || !explained.is_finite() {
        return None;
    }
    let residual_sse = (total_sse - explained).max(0.0);
    let score = (1.0 - residual_sse / total_sse).clamp(0.0, 1.0);
    score.is_finite().then_some(score)
}

fn wins(candidate: &Candidate, best: &Candidate) -> bool {
    let diff = candidate.score - best.score;
    if diff > TIE_EPSILON {
        return true;
    }
    if diff < -TIE_EPSILON {
        return false;
    }
    (
        candidate.detune_steps,
        candidate.order,
        candidate.rate_hz.total_cmp(&best.rate_hz),
    ) < (best.detune_steps, best.order, Ordering::Equal)
}

fn envelope_depths(db: &[f64]) -> (f64, f64) {
    if db.is_empty() {
        return (0.0, 0.0);
    }
    let mut sorted = db.to_vec();
    sorted.sort_by(f64::total_cmp);
    let depth = (quantile(&sorted, 0.9) - quantile(&sorted, 0.1)).max(0.0);
    (depth, (sorted[sorted.len() - 1] - sorted[0]).max(0.0))
}

fn quantile(sorted: &[f64], p: f64) -> f64 {
    let pos = (sorted.len() - 1) as f64 * p;
    let i = pos.floor() as usize;
    let next = sorted[(i + 1).min(sorted.len() - 1)];
    sorted[i] + (next - sorted[i]) * (pos - i as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_RATE: f64 = 44_100.0;
    const TEST_BPM: f64 = 140.0;

    fn assert_near(actual: f64, expected: f64, tolerance: f64, what: &str) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "{what}: {actual} vs {expected} ± {tolerance}"
        );
    }

    fn sine_envelope(freq: f64, n: usize, amplitude: f64, offset: f64, slope: f64) -> Vec<f64> {
        (0..n)
            .map(|i| {
                let t = i as f64 / FRAME_RATE_HZ;
                offset + slope * t + amplitude * (TAU * freq * t + 0.4).sin()
            })
            .collect()
    }

    fn candidate(score: f64, detune_steps: u32, order: usize, rate_hz: f64) -> Candidate {
        Candidate {
            division: "1/2",
            rate_hz,
            score,
            detune_steps,
            order,
        }
    }

    fn assert_quiet(m: &Modulation, confidence: f64) {
        assert_eq!(
            (m.division, m.rate_hz, m.confidence_ratio),
            ("none", None, confidence)
        );
    }

    #[test]
    fn detects_every_division_at_its_measured_rate() {
        for bpm in [TEST_BPM, 150.0] {
            for &(division, multiplier) in &DIVISIONS {
                let ideal = multiplier * bpm / 60.0;
                let db = sine_envelope(ideal, 400, 10.0, -35.0, 0.5);
                let m = detect(&db, bpm);
                assert_eq!(m.division, division);
                assert!(m.confidence_ratio > 0.99, "{bpm} {division}: {m:?}");
                let rate = m.rate_hz.expect("rate");
                assert_near(rate, ideal, ideal * 0.001, division);
                assert!(m.depth_db > 16.0, "{bpm} {division}: {m:?}");
            }
        }
    }

    #[test]
    fn tie_breaks_by_detuning_then_table_order_then_frequency() {
        let best = candidate(0.5, 2, 2, 12.0);
        assert!(wins(&candidate(0.6, 9, 7, 99.0), &best));
        assert!(!wins(&candidate(0.4, 0, 0, 1.0), &best));
        assert!(wins(&candidate(0.5, 1, 7, 99.0), &best));
        assert!(!wins(&candidate(0.5, 3, 0, 1.0), &best));
        assert!(wins(&candidate(0.5, 2, 1, 99.0), &best));
        assert!(!wins(&candidate(0.5, 2, 3, 1.0), &best));
        assert!(wins(&candidate(0.5, 2, 2, 11.0), &best));
        assert!(!wins(&candidate(0.5, 2, 2, 13.0), &best));
    }

    #[test]
    fn analytic_depth_and_peak_to_trough_are_separate() {
        let db = sine_envelope(7.0, 1000, 10.0, -30.0, 0.0);
        let m = detect(&db, TEST_BPM);
        assert_eq!(m.division, "1/8T");
        let expected_depth = 20.0 * (std::f64::consts::PI / 10.0).cos();
        assert_near(m.depth_db, expected_depth, 1.5, "P90-P10");
        assert_near(m.peak_to_trough_db, 20.0, 1.5, "extrema");
        assert!(m.peak_to_trough_db > m.depth_db + 0.4);

        let mut outlier = vec![0.0; 100];
        outlier[10] = -20.0;
        outlier[50] = 3.0;
        let extrema = detect(&outlier, TEST_BPM);
        assert_eq!((extrema.depth_db, extrema.peak_to_trough_db), (0.0, 23.0));
        assert_quiet(&extrema, 0.0);
    }

    #[test]
    fn empty_constant_shallow_short_and_ramp_are_quiet() {
        let empty = detect(&[], TEST_BPM);
        assert_quiet(&empty, 0.0);
        assert_eq!((empty.depth_db, empty.peak_to_trough_db), (0.0, 0.0));

        let constant = detect(&vec![-72.0; 200], TEST_BPM);
        assert_quiet(&constant, 0.0);
        assert_eq!((constant.depth_db, constant.peak_to_trough_db), (0.0, 0.0));

        let shallow = detect(&sine_envelope(7.0, 400, 0.3, -30.0, 0.0), TEST_BPM);
        assert_quiet(&shallow, 0.0);
        assert!(shallow.depth_db > 0.0 && shallow.depth_db < 1.0);

        let short_db: Vec<f64> = (0..7)
            .map(|i| if i % 2 == 0 { -20.0 } else { 20.0 })
            .collect();
        assert_quiet(&detect(&short_db, TEST_BPM), 0.0);

        let ramp: Vec<f64> = (0..200).map(|i| i as f64 * 0.1).collect();
        let trend = detect(&ramp, TEST_BPM);
        assert_quiet(&trend, 0.0);
        assert!(trend.depth_db > 1.0);
        assert_near(trend.peak_to_trough_db, 19.9, 1e-9, "ramp extrema");
    }

    fn filtered_saw(pattern: &[f64], beats: usize) -> Vec<f64> {
        const BEAT: usize = 18_900;
        let mut y = 0.0;
        let mut audio = Vec::with_capacity(beats * BEAT);
        for i in 0..beats * BEAT {
            let t = i as f64 / TEST_RATE;
            let cycles = pattern[(i / BEAT) % pattern.len()];
            let frac = (i % BEAT) as f64 / BEAT as f64;
            let cutoff = 450.0 * 2.0_f64.powf(2.0 * (TAU * cycles * frac).sin());
            let alpha = 1.0 - (-TAU * cutoff / TEST_RATE).exp();
            y += alpha * ((55.0 * t) % 1.0 - 0.5 - y);
            audio.push(y);
        }
        audio
    }

    fn centre_samples(beats: std::ops::Range<usize>) -> Vec<usize> {
        (0_usize..)
            .map(|i| (i as f64 * TEST_RATE / FRAME_RATE_HZ).round() as usize)
            .take_while(|&c| c < beats.end * 18_900)
            .filter(|&c| c >= beats.start * 18_900)
            .collect()
    }

    /// Test-only direct bin projection (Goertzel) following listen-design A2.
    /// The sampled band stays below Nyquist and above DC, so every bin uses c=2.
    fn band_db(audio: &[f64], centres: &[usize], band: (f64, f64)) -> Vec<f64> {
        const N: usize = 2048;
        let window: Vec<f64> = (0..N)
            .map(|n| 0.5 - 0.5 * (TAU * n as f64 / N as f64).cos())
            .collect();
        let window_sq: f64 = window.iter().map(|w| w * w).sum();
        let bin_width = TEST_RATE / N as f64;
        let lo = (band.0 / bin_width).ceil() as usize;
        let hi = (band.1 / bin_width).ceil() as usize;
        let coeffs: Vec<f64> = (lo..hi)
            .map(|k| 2.0 * (TAU * k as f64 / N as f64).cos())
            .collect();
        let normalizer = N as f64 * window_sq;
        centres
            .iter()
            .map(|&centre| {
                let mut windowed = [0.0_f64; N];
                for (n, slot) in windowed.iter_mut().enumerate() {
                    let idx = centre as isize + n as isize - 1024;
                    if let Ok(idx) = usize::try_from(idx)
                        && let Some(&sample) = audio.get(idx)
                    {
                        *slot = sample * window[n];
                    }
                }
                let sum_power: f64 = coeffs
                    .iter()
                    .map(|&coeff| {
                        let (mut s1, mut s2) = (0.0, 0.0);
                        for &sample in &windowed {
                            let s0 = sample + coeff * s1 - s2;
                            (s1, s2) = (s0, s1);
                        }
                        2.0 * (s1 * s1 + s2 * s2 - coeff * s1 * s2) / normalizer
                    })
                    .sum();
                10.0 * sum_power.max(1e-12).log10()
            })
            .collect()
    }

    #[test]
    fn filtered_saw_triplet_and_rate_pattern() {
        let audio = filtered_saw(&[3.0], 9);
        let db = band_db(&audio, &centre_samples(4..8), (150.0, 2000.0));
        let m = detect(&db, TEST_BPM);
        assert_eq!(m.division, "1/8T");
        assert!(m.confidence_ratio >= 0.8, "{m:?}");
        assert_near(m.rate_hz.expect("rate"), 7.0, 7.0 * 0.02, "1/8T rate");

        let audio = filtered_saw(&[1.0, 2.0, 3.0, 4.0], 9);
        let expected = ["1/4", "1/8", "1/8T", "1/16"];
        for (offset, division) in expected.into_iter().enumerate() {
            let beat = 4 + offset;
            let beat_db = band_db(&audio, &centre_samples(beat..beat + 1), (150.0, 2000.0));
            let found = detect(&beat_db, TEST_BPM);
            assert_eq!(found.division, division, "beat {beat}: {found:?}");
            assert!(found.confidence_ratio >= 0.3, "beat {beat}: {found:?}");
        }
    }

    #[test]
    fn steady_saw_has_no_modulation() {
        let audio = filtered_saw(&[0.0], 9);
        let db = band_db(&audio, &centre_samples(4..8), (150.0, 2000.0));
        let m = detect(&db, TEST_BPM);
        assert_eq!((m.division, m.rate_hz), ("none", None));
        assert!(m.confidence_ratio < 0.3, "{m:?}");
    }
}
