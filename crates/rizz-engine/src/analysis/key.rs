//! Offline chroma and key estimation (listen A4).
//!
//! Key profiles are the published Krumhansl–Kessler probe-tone ratings
//! (Krumhansl & Kessler 1982; Krumhansl, *Cognitive Foundations of Musical
//! Pitch*, Oxford University Press, 1990).

use std::ops::Range;

use rustfft::{FftPlanner, num_complex::Complex};

use super::spectral::{HALF, N, frame_center};

const FLOOR: f64 = 1e-12;
// Oversample the 2048-sample frame's DTFT so a nearby strong partial cannot
// collapse a chord tone's local maximum into the neighbouring semitone.
const PAD: usize = N * 4;
const PAD_BINS: usize = PAD / 2 + 1;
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
    if chroma.iter().any(|&x| !x.is_finite()) {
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
        let mut planner = FftPlanner::<f64>::new();
        let fft = planner.plan_fft_forward(PAD);
        let window: Vec<f64> = (0..N)
            .map(|n| 0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / N as f64).cos())
            .collect();
        let sum_w2: f64 = window.iter().map(|w| w * w).sum();
        let norm = 1. / (N as f64 * sum_w2);
        let mut work = vec![Complex::new(0., 0.); PAD];
        let mut power = vec![0.; PAD_BINS];
        let lo = selection.start as i64;
        let hi = selection.end as i64;
        for i in first..=last {
            let center = frame_center(i, rate) as i64;
            let start = center - HALF as i64;
            for n in 0..PAD {
                let x = if n < N {
                    let at = start + n as i64;
                    if at >= lo && at < hi {
                        mono[at as usize] * window[n]
                    } else {
                        0.
                    }
                } else {
                    0.
                };
                work[n] = Complex::new(x, 0.);
            }
            fft.process(&mut work);
            for (k, slot) in power.iter_mut().enumerate() {
                let z = work[k];
                let scale = if k == 0 || k == HALF * 4 { 1. } else { 2. } * norm;
                *slot = scale * (z.re * z.re + z.im * z.im);
            }
            for k in 1..PAD_BINS - 1 {
                let hz = k as f64 * f64::from(rate) / PAD as f64;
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
                let frequency = (k as f64 + offset) * f64::from(rate) / PAD as f64;
                if !(frequency > 0. && frequency.is_finite()) {
                    continue;
                }
                let midi = (69. + 12. * (frequency / 440.).log2()).round();
                if !midi.is_finite() {
                    continue;
                }
                let pc = (midi as i64).rem_euclid(12) as usize;
                chroma[pc] += power[k].sqrt();
            }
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
}
