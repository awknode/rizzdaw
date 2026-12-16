//! Offline low-end polarity, sidechain dip and crest measurements (listen A4).

use rustfft::{Fft, FftPlanner, num_complex::Complex};
use std::{ops::Range, sync::Arc};

use super::spectral::{Analyzer, BINS, HALF, N, bin_range, frame_center};

const FLOOR: f64 = 1e-12;

#[derive(Debug, PartialEq, serde::Serialize)]
pub struct Kick {
    pub at_sample: u64,
    pub dip_db: Option<f64>,
}

#[derive(Debug, serde::Serialize)]
pub struct Report {
    pub sub_correlation_ratio: Option<f64>,
    pub sub_side_mid_ratio: Option<f64>,
    pub kicks: Option<Vec<Kick>>,
    pub sidechain_dip_db: Option<f64>,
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

fn median(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let n = values.len();
    Some(if n % 2 == 1 {
        values[n / 2]
    } else {
        (values[n / 2 - 1] + values[n / 2]) * 0.5
    })
}

/// Crest factor in dB = sample peak dBFS minus RMS dBFS; null for silence.
pub fn crest_db(sample_peak_dbfs: Option<f64>, rms_dbfs: Option<f64>) -> Option<f64> {
    match (sample_peak_dbfs, rms_dbfs) {
        (Some(peak), Some(rms)) if peak.is_finite() && rms.is_finite() => Some(peak - rms),
        _ => None,
    }
}

struct StereoPower {
    fft: Arc<dyn Fft<f64>>,
    window: Vec<f64>,
    norm: f64,
    rate: u32,
    sub: Range<usize>,
}

impl StereoPower {
    fn new(rate: u32, sub: Range<usize>) -> Self {
        let mut planner = FftPlanner::<f64>::new();
        let fft: Arc<dyn Fft<f64>> = planner.plan_fft_forward(N);
        let window: Vec<f64> = (0..N)
            .map(|n| 0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / N as f64).cos())
            .collect();
        let sum_w2: f64 = window.iter().map(|w| w * w).sum();
        Self {
            fft,
            window,
            norm: 1. / (N as f64 * sum_w2),
            rate,
            sub,
        }
    }

    fn sums(
        &self,
        left: &[f64],
        right: Option<&[f64]>,
        selection: &Range<usize>,
        work_l: &mut [Complex<f64>],
        work_r: &mut [Complex<f64>],
    ) -> (f64, f64, f64) {
        let (mut ll, mut rr, mut cross) = (0., 0., 0.);
        let Some((first, last)) = frame_bounds(self.rate, selection) else {
            return (ll, rr, cross);
        };
        let lo = selection.start as i64;
        let hi = selection.end as i64;
        for i in first..=last {
            let center = frame_center(i, self.rate) as i64;
            let start = center - HALF as i64;
            for n in 0..N {
                let at = start + n as i64;
                let x = if at >= lo && at < hi {
                    left[at as usize] * self.window[n]
                } else {
                    0.
                };
                work_l[n] = Complex::new(x, 0.);
            }
            self.fft.process(work_l);
            if let Some(sig) = right {
                for n in 0..N {
                    let at = start + n as i64;
                    let x = if at >= lo && at < hi {
                        sig[at as usize] * self.window[n]
                    } else {
                        0.
                    };
                    work_r[n] = Complex::new(x, 0.);
                }
                self.fft.process(work_r);
                for k in self.sub.clone() {
                    let (a, b) = (work_l[k], work_r[k]);
                    let w = if k == 0 || k == HALF { 1. } else { 2. } * self.norm;
                    ll += w * (a.re * a.re + a.im * a.im);
                    rr += w * (b.re * b.re + b.im * b.im);
                    cross += w * (a.re * b.re + a.im * b.im);
                }
            } else {
                for k in self.sub.clone() {
                    let a = work_l[k];
                    let w = if k == 0 || k == HALF { 1. } else { 2. } * self.norm;
                    let p = w * (a.re * a.re + a.im * a.im);
                    ll += p;
                    rr += p;
                    cross += p;
                }
            }
        }
        (ll, rr, cross)
    }
}

fn dip_for_kick(
    mono: &[f64],
    rate: u32,
    at_sample: u64,
    analyzer: &mut Analyzer,
    low_band: &Range<usize>,
    bins: &mut [f64],
) -> Option<f64> {
    let idx = u128::from(at_sample) * 200 + u128::from(rate) / 2;
    let idx = i64::try_from(idx / u128::from(rate)).ok()?;
    let len = mono.len() as u64;
    let source = 0..mono.len();
    let (mut pre_sum, mut post_min) = (0., f64::INFINITY);
    for offset in -10_i64..=12 {
        let frame = idx.checked_add(offset)?;
        if frame < 0 {
            return None;
        }
        let center = frame_center(frame as u64, rate);
        if center < HALF as u64 || center.checked_add(HALF as u64)? > len {
            return None;
        }
        analyzer.power(mono, center, &source, bins);
        let power: f64 = bins[low_band.clone()].iter().sum();
        if offset >= 0 {
            post_min = post_min.min(power);
        } else {
            pre_sum += power;
        }
    }
    let pre = pre_sum / 10.;
    if !pre.is_finite() || pre <= FLOOR || !post_min.is_finite() {
        return None;
    }
    Some(10. * pre.max(FLOOR).log10() - 10. * post_min.max(FLOOR).log10())
}

/// Measure low-end L/R polarity, sidechain dips and return the A4 low-end report.
/// `left` and optional `right` are full sources from absolute frame zero.
/// `kick_samples` are absolute A2 kick times (master kicks even for a stem tap).
pub fn analyze(
    left: &[f64],
    right: Option<&[f64]>,
    rate: u32,
    selection: Range<usize>,
    kick_samples: Option<&[u64]>,
) -> Result<Report, String> {
    if !(8000..=384000).contains(&rate) {
        return Err("Choose a sample rate between 8000 and 384000 Hz.".into());
    }
    if selection.start >= selection.end || selection.end > left.len() {
        return Err("Selection must be a non-empty range inside the source.".into());
    }
    if let Some(r) = right
        && r.len() != left.len()
    {
        return Err("Left and right sources must have the same length.".into());
    }
    if left.iter().any(|x| !x.is_finite())
        || right.is_some_and(|r| r.iter().any(|x| !x.is_finite()))
    {
        return Err("Audio contains a non-finite sample.".into());
    }
    let sub = bin_range(rate, 0., 120.);
    if sub.is_empty() {
        return Ok(Report {
            sub_correlation_ratio: None,
            sub_side_mid_ratio: None,
            kicks: None,
            sidechain_dip_db: None,
        });
    }

    let stereo = StereoPower::new(rate, sub);
    let mut work_l = vec![Complex::new(0., 0.); N];
    let mut work_r = vec![Complex::new(0., 0.); N];
    let (ll, rr, cross) = stereo.sums(left, right, &selection, &mut work_l, &mut work_r);
    let correlation = {
        let denom = (ll * rr).sqrt();
        (denom > 0. && denom.is_finite()).then(|| (cross / denom).clamp(-1., 1.))
    };
    let side_mid = {
        let side = (ll + rr - 2. * cross).max(0.);
        let mid = (ll + rr + 2. * cross).max(0.);
        (mid > 0. && side.is_finite() && mid.is_finite()).then(|| (side / mid).sqrt())
    };

    let kicks = match kick_samples {
        None => None,
        Some([]) => Some(Vec::new()),
        Some(samples) => {
            let mono_storage = right.map(|r| {
                left.iter()
                    .zip(r)
                    .map(|(l, r)| (l + r) * 0.5)
                    .collect::<Vec<_>>()
            });
            let mono = mono_storage.as_deref().unwrap_or(left);
            let low_band = bin_range(rate, 120., 500.);
            let mut analyzer = Analyzer::new();
            let mut bins = vec![0.; BINS];
            let mut out = Vec::with_capacity(samples.len());
            for &at_sample in samples {
                out.push(Kick {
                    at_sample,
                    dip_db: dip_for_kick(
                        mono,
                        rate,
                        at_sample,
                        &mut analyzer,
                        &low_band,
                        &mut bins,
                    ),
                });
            }
            out.sort_by_key(|k| k.at_sample);
            Some(out)
        }
    };
    let sidechain_dip_db = kicks.as_ref().and_then(|kicks| {
        let mut dips: Vec<f64> = kicks.iter().filter_map(|k| k.dip_db).collect();
        median(&mut dips)
    });
    Ok(Report {
        sub_correlation_ratio: correlation,
        sub_side_mid_ratio: side_mid,
        kicks,
        sidechain_dip_db,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn near(actual: Option<f64>, expected: f64, tolerance: f64) {
        assert!(
            actual.is_some_and(|x| (x - expected).abs() <= tolerance),
            "{actual:?} vs {expected} ± {tolerance}"
        );
    }

    #[test]
    fn sub_polarity_mono_and_anti_phase() {
        let rate = 48000_u32;
        let len = rate as usize;
        let left: Vec<f64> = (0..len)
            .map(|i| 0.5 * (TAU * 70. * i as f64 / f64::from(rate)).sin())
            .collect();
        let mono = analyze(&left, None, rate, 0..len, Some(&[])).unwrap();
        near(mono.sub_correlation_ratio, 1., 1e-6);
        near(mono.sub_side_mid_ratio, 0., 1e-6);

        let inverted: Vec<f64> = left.iter().map(|x| -x).collect();
        let anti = analyze(&left, Some(&inverted), rate, 0..len, Some(&[])).unwrap();
        near(anti.sub_correlation_ratio, -1., 1e-6);
        assert_eq!(anti.sub_side_mid_ratio, None);

        let upper: Vec<f64> = (0..len)
            .map(|i| 0.25 * (TAU * 1000. * i as f64 / f64::from(rate)).sin())
            .collect();
        let l: Vec<f64> = left.iter().zip(&upper).map(|(a, b)| a + b).collect();
        let r: Vec<f64> = left.iter().zip(&upper).map(|(a, b)| a - b).collect();
        let sub_only = analyze(&l, Some(&r), rate, 0..len, Some(&[])).unwrap();
        near(sub_only.sub_correlation_ratio, 1., 0.01);
        near(sub_only.sub_side_mid_ratio, 0., 0.01);
    }

    #[test]
    fn low_rate_polarity_includes_positive_bins_below_20hz() {
        let rate = 8000_u32;
        let len = rate as usize;
        let l: Vec<f64> = (0..len)
            .map(|i| {
                let t = i as f64 / f64::from(rate);
                0.5 * (TAU * 10. * t).sin() + 0.5 * (TAU * 70. * t).sin()
            })
            .collect();
        let r: Vec<f64> = (0..len)
            .map(|i| {
                let t = i as f64 / f64::from(rate);
                -0.5 * (TAU * 10. * t).sin() + 0.5 * (TAU * 70. * t).sin()
            })
            .collect();
        let report = analyze(&l, Some(&r), rate, 0..len, Some(&[])).unwrap();
        let corr = report.sub_correlation_ratio.unwrap();
        assert!(corr.abs() < 0.05, "sub correlation {corr}");
        near(report.sub_side_mid_ratio, 1., 0.05);
    }

    fn pump(rate: u32, offset: f64, stop: f64, beats: usize) -> Vec<f64> {
        let beat = f64::from(rate) * 60. / 140.;
        let len = (beats as f64 * beat) as usize;
        (0..len)
            .map(|i| {
                let t = i as f64 / f64::from(rate);
                let b = i as f64 / beat;
                let age = if b >= offset && b < stop {
                    ((b - offset) % 1.) * 60. / 140.
                } else {
                    1.
                };
                let kick = if age < 0.05 {
                    0.45 * (TAU * 62. * age).sin()
                        * (std::f64::consts::PI * age / 0.05).sin().powi(2)
                } else {
                    0.
                };
                let fade = (std::f64::consts::PI * 0.5 * (t / 0.1).min(1.))
                    .sin()
                    .powi(2);
                let duck = if age < 0.1 {
                    10_f64.powf(-6. / 20.)
                } else {
                    1.
                };
                let x = kick + fade * 0.35 * (TAU * 320. * t).sin() * duck;
                (x * 32767.).round() / 32767.
            })
            .collect()
    }

    #[test]
    fn duck_depth_and_median() {
        let rate = 44100_u32;
        let mono = pump(rate, 0.5, 8.0, 8);
        let spectrum =
            super::super::spectral::analyze(&mono, rate, 0..mono.len(), Some(140.)).unwrap();
        let kicks = spectrum.kick_samples.unwrap();
        assert_eq!(kicks.len(), 8);
        let report = analyze(&mono, None, rate, 0..mono.len(), Some(&kicks)).unwrap();
        let measured = report.kicks.unwrap();
        assert_eq!(measured.len(), 8);
        for (i, kick) in measured.iter().enumerate() {
            let expected = (i as f64 + 0.5) * 18900.;
            assert!((kick.at_sample as f64 - expected).abs() <= 441.0);
            near(kick.dip_db, 6., 0.5);
        }
        near(report.sidechain_dip_db, 6., 0.5);
    }

    #[test]
    fn event_shoulders_and_source_edges() {
        let rate = 44100_u32;
        let mono = pump(rate, 0.5, 12.0, 12);
        let full_spec =
            super::super::spectral::analyze(&mono, rate, 0..mono.len(), Some(140.)).unwrap();
        let full_kicks = full_spec.kick_samples.as_deref().unwrap();
        let full = analyze(&mono, None, rate, 0..mono.len(), Some(full_kicks)).unwrap();
        let full_kicks = full.kicks.unwrap();
        assert_eq!(full_kicks.len(), 12);
        let start = 4 * 18900;
        let end = 8 * 18900;
        let cut_spec =
            super::super::spectral::analyze(&mono, rate, start..end, Some(140.)).unwrap();
        let cut_kicks = cut_spec.kick_samples.as_deref().unwrap();
        assert_eq!(cut_kicks.len(), 4);
        let cut = analyze(&mono, None, rate, start..end, Some(cut_kicks)).unwrap();
        let cut = cut.kicks.unwrap();
        let expected: Vec<_> = full_kicks
            .iter()
            .filter(|k| (start as u64..end as u64).contains(&k.at_sample))
            .map(|k| (k.at_sample, k.dip_db))
            .collect();
        let actual: Vec<_> = cut.iter().map(|k| (k.at_sample, k.dip_db)).collect();
        assert_eq!(actual, expected);
        for &(_, dip) in &actual {
            near(dip, 6., 0.5);
        }

        let edge = pump(rate, 0.0, 8.0, 8);
        let edge_spec =
            super::super::spectral::analyze(&edge, rate, 0..edge.len(), Some(140.)).unwrap();
        let edge_kicks = edge_spec.kick_samples.unwrap();
        assert_eq!(edge_kicks.len(), 8);
        let edge_report = analyze(&edge, None, rate, 0..edge.len(), Some(&edge_kicks)).unwrap();
        let edge_kicks = edge_report.kicks.unwrap();
        assert_eq!(edge_kicks[0].dip_db, None);
        for kick in &edge_kicks[1..] {
            near(kick.dip_db, 6., 0.5);
        }
    }

    #[test]
    fn crest_and_missing_sub_evidence() {
        let rate = 48000_u32;
        let sine: Vec<f64> = (0..rate as usize)
            .map(|i| 0.5 * (TAU * 997. * i as f64 / f64::from(rate)).sin())
            .collect();
        let analysis =
            super::super::analyze(rate, 1, None, sine.into_iter().map(Ok::<_, &str>)).unwrap();
        near(
            crest_db(analysis.sample_peak_dbfs, analysis.rms_dbfs),
            3.01,
            0.05,
        );
        let silence: Vec<f64> = vec![0.; 4800];
        let quiet =
            super::super::analyze(rate, 1, None, silence.into_iter().map(Ok::<_, &str>)).unwrap();
        assert_eq!(crest_db(quiet.sample_peak_dbfs, quiet.rms_dbfs), None);

        let high = vec![0.; 1920];
        let missing = analyze(&high, None, 384000, 0..high.len(), Some(&[0])).unwrap();
        assert_eq!(missing.sub_correlation_ratio, None);
        assert_eq!(missing.sub_side_mid_ratio, None);
        assert_eq!(missing.kicks, None);
        assert_eq!(missing.sidechain_dip_db, None);

        let low = vec![0.; 4800];
        let silent = analyze(&low, None, 48000, 0..low.len(), Some(&[])).unwrap();
        assert_eq!(silent.sub_correlation_ratio, None);
        assert_eq!(silent.sub_side_mid_ratio, None);
        assert!(silent.kicks.unwrap().is_empty());
        assert_eq!(silent.sidechain_dip_db, None);
    }
}
