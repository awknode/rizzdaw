//! Offline chroma and key estimation (listen A4).
//!
//! Key profiles are the published Krumhansl–Kessler probe-tone ratings
//! (Krumhansl & Kessler 1982; Krumhansl, *Cognitive Foundations of Musical
//! Pitch*, Oxford University Press, 1990).

use std::ops::Range;

use super::spectral::{Analyzer, BINS, N, frame_center};

const FLOOR: f64 = 1e-12;
const TIE_EPSILON: f64 = 1e-12;
const ROOTS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// Krumhansl–Kessler major key profile rotated to C.
pub const MAJOR_PROFILE: [f64; 12] = [
    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
];
/// Krumhansl–Kessler minor key profile rotated to C.
pub const MINOR_PROFILE: [f64; 12] = [
    6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
];

#[derive(Debug, serde::Serialize)]
pub struct Report {
    pub key: Option<String>,
    pub chroma: [f64; 12],
}

fn frame_bounds(rate: u32, range: &Range<usize>) -> Option<(u64, u64)> {
    if range.start >= range.end || range.end == 0 {
        return None;
    }
    let f = u128::from(rate);
    let s = range.start as u128;
    let e = range.end as u128;
    let first = if 200 * s <= 100 {
        0
    } else {
        (200 * s - 100).div_ceil(f)
    };
    let last = (200 * e - 101) / f;
    (first <= last).then_some((first as u64, last as u64))
}

/// Correlate a 12-bin chroma histogram with rotated major/minor profiles.
/// Null for empty/flat chroma. Ties prefer lower root from C, then major.
pub fn estimate(chroma: &[f64; 12]) -> Option<String> {
    // A constant such as 0.1 need not equal its rounded arithmetic mean.
    if chroma.iter().any(|&x| !x.is_finite()) || chroma.iter().all(|&x| x == chroma[0]) {
        return None;
    }
    let c_mean = chroma.iter().sum::<f64>() / 12.;
    let c_var = chroma.iter().map(|x| (x - c_mean).powi(2)).sum::<f64>();
    if c_mean <= 0. || !c_var.is_finite() || c_var <= 0. {
        return None;
    }
    let profiles = [("major", MAJOR_PROFILE), ("minor", MINOR_PROFILE)];
    let mut centered = [[0.; 12]; 2];
    let mut variances = [0.; 2];
    for (m, (_, profile)) in profiles.iter().enumerate() {
        let mean = profile.iter().sum::<f64>() / 12.;
        for (pc, &v) in profile.iter().enumerate() {
            centered[m][pc] = v - mean;
        }
        variances[m] = centered[m].iter().map(|v| v * v).sum();
    }
    let mut best: Option<(f64, usize, usize)> = None;
    for root in 0..12 {
        for (m, _) in profiles.iter().enumerate() {
            let dot: f64 = (0..12)
                .map(|pc| {
                    let rel = (pc + 12 - root) % 12;
                    (chroma[pc] - c_mean) * centered[m][rel]
                })
                .sum();
            let score = dot / (c_var * variances[m]).sqrt();
            if !score.is_finite() {
                continue;
            }
            if best.is_none_or(|(b, _, _)| score > b + TIE_EPSILON) {
                best = Some((score, root, m));
            }
        }
    }
    best.map(|(_, root, m)| format!("{} {}", ROOTS[root], profiles[m].0))
}

fn accumulate_peaks(power: &[f64], rate: u32, chroma: &mut [f64; 12]) -> usize {
    let mut peaks = 0;
    for k in 1..BINS - 1 {
        let hz = k as f64 * f64::from(rate) / N as f64;
        if !(65. ..=2000.).contains(&hz) {
            continue;
        }
        if !(power[k] > power[k - 1] && power[k] >= power[k + 1]) {
            continue;
        }
        let y0 = power[k - 1].max(FLOOR).log10();
        let y1 = power[k].max(FLOOR).log10();
        let y2 = power[k + 1].max(FLOOR).log10();
        let denom = y0 - 2. * y1 + y2;
        let offset = if denom == 0. || !denom.is_finite() {
            0.
        } else {
            (0.5 * (y0 - y2) / denom).clamp(-0.5, 0.5)
        };
        let refined = (k as f64 + offset) * f64::from(rate) / N as f64;
        if !(refined > 0. && refined.is_finite()) {
            continue;
        }
        let bin_midi = 69. + 12. * (hz / 440.).log2();
        let refined_midi = 69. + 12. * (refined / 440.).log2();
        // Measured 2048-grid counterexample: on the 44.1 kHz A-minor triad
        // fixture, a literal 3-bin parabola moves C4's bin-12 maximum
        // (258.4 Hz) to 247.8 Hz/B3 because the stronger A3 partial sits two
        // bins away; chroma becomes A/E/B and estimates A major. When another
        // bin within ±2 holds more power, keep the maximum's own semitone;
        // isolated peaks still use their refined frequency.
        let lo = k.saturating_sub(2).max(1);
        let hi = (k + 2).min(BINS - 2);
        let blended = (lo..=hi).any(|j| j != k && power[j] > power[k]);
        let midi = if blended { bin_midi } else { refined_midi }.round();
        if !midi.is_finite() {
            continue;
        }
        let pc = (midi as i64).rem_euclid(12) as usize;
        chroma[pc] += power[k].sqrt();
        peaks += 1;
    }
    peaks
}

/// Chroma and key for one selection of mono source audio.
/// `mono` is the full source from absolute frame zero.
pub fn analyze(mono: &[f64], rate: u32, selection: Range<usize>) -> Result<Report, String> {
    if !(8000..=384000).contains(&rate) {
        return Err("Choose a sample rate between 8000 and 384000 Hz.".into());
    }
    if selection.start >= selection.end || selection.end > mono.len() {
        return Err("Selection must be a non-empty range inside the source.".into());
    }
    if mono.iter().any(|x| !x.is_finite()) {
        return Err("Audio contains a non-finite sample.".into());
    }
    let mut chroma = [0.; 12];
    if let Some((first, last)) = frame_bounds(rate, &selection) {
        let mut analyzer = Analyzer::new();
        let mut power = vec![0.; BINS];
        for i in first..=last {
            let center = frame_center(i, rate);
            analyzer.power(mono, center, &selection, &mut power);
            accumulate_peaks(&power, rate, &mut chroma);
        }
    }
    let key = estimate(&chroma);
    Ok(Report { key, chroma })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    #[test]
    fn profiles_rotate_and_flat_chroma_is_null() {
        for root in 0..12 {
            for (mode, profile) in [("major", MAJOR_PROFILE), ("minor", MINOR_PROFILE)] {
                let mut chroma = [0.; 12];
                for (pc, slot) in chroma.iter_mut().enumerate() {
                    *slot = profile[(pc + 12 - root) % 12];
                }
                assert_eq!(estimate(&chroma), Some(format!("{} {mode}", ROOTS[root])));
            }
        }
        assert_eq!(estimate(&[0.; 12]), None);
        assert_eq!(estimate(&[5.; 12]), None);
        assert_eq!(estimate(&[0.1; 12]), None);
    }

    fn render(rate: u32, len: usize, notes: &[(i32, f64)]) -> Vec<f64> {
        (0..len)
            .map(|i| {
                let t = i as f64 / f64::from(rate);
                notes
                    .iter()
                    .map(|&(midi, amp)| {
                        let hz = 440. * 2_f64.powf((f64::from(midi) - 69.) / 12.);
                        amp * (TAU * hz * t).sin()
                    })
                    .sum()
            })
            .collect()
    }

    #[test]
    fn chord_loops_estimate_key() {
        let rate = 44100_u32;
        let len = rate as usize * 2;
        let c_major = render(rate, len, &[(60, 0.35), (64, 0.2), (67, 0.2)]);
        let report = analyze(&c_major, rate, 0..len).unwrap();
        assert_eq!(report.key.as_deref(), Some("C major"));

        let a_minor = render(rate, len, &[(57, 0.35), (60, 0.2), (64, 0.2)]);
        let report = analyze(&a_minor, rate, 0..len).unwrap();
        assert_eq!(report.key.as_deref(), Some("A minor"));

        let silence = vec![0.; len];
        let report = analyze(&silence, rate, 0..len).unwrap();
        assert_eq!(report.key, None);
        assert!(analyze(&silence, rate, 0..0).is_err());
    }

    #[test]
    fn standard_2048_grid_440_sine_chroma_and_peak_count() {
        let rate = 44100_u32;
        let len = 4096;
        let mono: Vec<f64> = (0..len)
            .map(|i| (TAU * 440. * i as f64 / f64::from(rate)).sin())
            .collect();
        let mut analyzer = Analyzer::new();
        let mut power = vec![0.; BINS];
        analyzer.power(&mono, 2048, &(0..len), &mut power);
        let mut chroma = [0.; 12];
        assert_eq!(accumulate_peaks(&power, rate, &mut chroma), 1);
        assert!((chroma[9] - 0.5106677).abs() < 1e-4);
        for (pc, value) in chroma.iter().enumerate() {
            if pc != 9 {
                assert_eq!(*value, 0.);
            }
        }
    }

    #[test]
    fn literal_2048_parabola_counterexample_is_measured() {
        let rate = 44100_u32;
        let len = rate as usize * 2;
        let a_minor = render(rate, len, &[(57, 0.35), (60, 0.2), (64, 0.2)]);
        let mut analyzer = Analyzer::new();
        let mut power = vec![0.; BINS];
        let mut literal = [0.; 12];
        let mut refined_ok = [0.; 12];
        for i in 0..frame_bounds(rate, &(0..len)).unwrap().1 + 1 {
            let center = frame_center(i, rate);
            analyzer.power(&a_minor, center, &(0..len), &mut power);
            let _ = accumulate_peaks(&power, rate, &mut refined_ok);
            for k in 1..BINS - 1 {
                let hz = k as f64 * f64::from(rate) / N as f64;
                if !(65. ..=2000.).contains(&hz)
                    || !(power[k] > power[k - 1] && power[k] >= power[k + 1])
                {
                    continue;
                }
                let y0 = power[k - 1].max(FLOOR).log10();
                let y1 = power[k].max(FLOOR).log10();
                let y2 = power[k + 1].max(FLOOR).log10();
                let denom = y0 - 2. * y1 + y2;
                let offset = if denom == 0. || !denom.is_finite() {
                    0.
                } else {
                    (0.5 * (y0 - y2) / denom).clamp(-0.5, 0.5)
                };
                let f = (k as f64 + offset) * f64::from(rate) / N as f64;
                let midi = (69. + 12. * (f / 440.).log2()).round();
                literal[(midi as i64).rem_euclid(12) as usize] += power[k].sqrt();
            }
        }
        assert_eq!(estimate(&literal).as_deref(), Some("A major"));
        assert_eq!(estimate(&refined_ok).as_deref(), Some("A minor"));
    }
}
