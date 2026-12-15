//! Offline selection-local spectra on the absolute 200 Hz analysis grid.

use rustfft::{Fft, FftPlanner, num_complex::Complex};
use std::{ops::Range, sync::Arc};

use super::rhythm::{self, Onset};

pub(super) const N: usize = 2048;
pub(super) const HALF: usize = N / 2;
pub(super) const BINS: usize = HALF + 1;
const FLOOR: f64 = 1e-12;

#[derive(Debug, serde::Serialize)]
pub struct Frame {
    pub at_sample: u64,
    pub centroid_hz: Option<f64>,
    pub flux_ratio: f64,
    pub rolloff85_hz: Option<f64>,
    pub sub_dbfs: Option<f64>,
    pub low_mid_dbfs: f64,
    pub mid_dbfs: f64,
    pub presence_dbfs: f64,
    pub air_dbfs: f64,
    pub wobble_dbfs: f64,
    pub journey_dbfs: f64,
}

#[derive(Debug, serde::Serialize)]
pub struct Report {
    pub frames: Vec<Frame>,
    pub onsets: Vec<Onset>,
    /// Raw kick frame samples, or `None` when no kick bin exists.
    pub kicks: Option<Vec<u64>>,
    /// Alias of [`Report::kicks`] for callers asking for kick samples.
    pub kick_samples: Option<Vec<u64>>,
    pub centroid_hz: Option<f64>,
    pub rolloff85_hz: Option<f64>,
    pub flux_ratio: f64,
    pub tilt_db_per_octave: Option<f64>,
    pub tempo_bpm: Option<f64>,
    pub grid_alignment_ratio: Option<f64>,
    pub half_time_ratio: Option<f64>,
    /// Complete bars inside the selection, in ascending musical order.
    pub snare_on_three: Vec<bool>,
}

pub(super) fn bin_hz(k: usize, rate: u32) -> f64 {
    k as f64 * f64::from(rate) / N as f64
}

/// Bins whose centre frequency lies in `[lo, hi)`; empty ranges are valid slices.
pub(super) fn bin_range(rate: u32, lo: f64, hi: f64) -> Range<usize> {
    let hz = |k: usize| bin_hz(k, rate);
    let start = (1..=HALF).find(|&k| hz(k) >= lo).unwrap_or(BINS);
    let end = (start..=HALF).find(|&k| hz(k) >= hi).unwrap_or(BINS);
    if start >= BINS {
        BINS..BINS
    } else {
        start..end.max(start)
    }
}

pub(super) fn frame_center(i: u64, rate: u32) -> u64 {
    ((u128::from(i) * u128::from(rate) + 100) / 200) as u64
}

fn db(power: f64) -> f64 {
    10. * power.max(FLOOR).log10()
}

pub(super) struct Analyzer {
    fft: Arc<dyn Fft<f64>>,
    window: Vec<f64>,
    work: Vec<Complex<f64>>,
    norm: f64,
}

impl Analyzer {
    pub(super) fn new() -> Self {
        let mut planner = FftPlanner::<f64>::new();
        let fft = planner.plan_fft_forward(N);
        let window: Vec<f64> = (0..N)
            .map(|n| 0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / N as f64).cos())
            .collect();
        let sum_w2: f64 = window.iter().map(|w| w * w).sum();
        Self {
            fft,
            window,
            work: vec![Complex::new(0., 0.); N],
            norm: 1. / (N as f64 * sum_w2),
        }
    }

    /// Fill `out[0..=N/2]` with the one-sided linear powers for one frame.
    /// Samples outside `valid` and outside the source are zero.
    pub(super) fn power(
        &mut self,
        mono: &[f64],
        center: u64,
        valid: &Range<usize>,
        out: &mut [f64],
    ) {
        let start = center as i64 - HALF as i64;
        let lo = valid.start as i64;
        let hi = valid.end.min(mono.len()) as i64;
        for n in 0..N {
            let at = start + n as i64;
            let x = if at >= lo && at < hi {
                mono[at as usize] * self.window[n]
            } else {
                0.
            };
            self.work[n] = Complex::new(x, 0.);
        }
        self.fft.process(&mut self.work);
        for (k, slot) in out.iter_mut().take(BINS).enumerate() {
            let z = self.work[k];
            let c = if k == 0 || k == HALF { 1. } else { 2. };
            *slot = c * (z.re * z.re + z.im * z.im) * self.norm;
        }
    }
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

fn tilt(avg: &[f64], rate: u32, count: usize) -> Option<f64> {
    if count == 0 {
        return None;
    }
    let mut pts = Vec::new();
    for (k, &power) in avg.iter().enumerate().skip(1) {
        let f = bin_hz(k, rate);
        if !(100. ..=10000.).contains(&f) {
            continue;
        }
        let p = power / count as f64;
        if p > 0. {
            pts.push(((f / 100.).log2(), 10. * p.log10()));
        }
    }
    if pts.len() < 2 {
        return None;
    }
    let n = pts.len() as f64;
    let mx = pts.iter().map(|p| p.0).sum::<f64>() / n;
    let my = pts.iter().map(|p| p.1).sum::<f64>() / n;
    let (mut sxx, mut sxy) = (0., 0.);
    for &(x, y) in &pts {
        sxx += (x - mx) * (x - mx);
        sxy += (x - mx) * (y - my);
    }
    (sxx > 0. && sxx.is_finite()).then_some(sxy / sxx)
}

/// Spectral and rhythm descriptors for one selection of mono source audio.
/// `mono` is the full source from absolute frame zero.
pub fn analyze(
    mono: &[f64],
    rate: u32,
    selection: Range<usize>,
    grid_bpm: Option<f64>,
) -> Result<Report, String> {
    if !(8000..=384000).contains(&rate) {
        return Err("Choose a sample rate between 8000 and 384000 Hz.".into());
    }
    if selection.start >= selection.end || selection.end > mono.len() {
        return Err("Selection must be a non-empty range inside the source.".into());
    }
    if mono.iter().any(|x| !x.is_finite()) {
        return Err("Audio contains a non-finite sample.".into());
    }
    let grid = grid_bpm
        .map(|bpm| {
            let tempo = rizz_core::time::TempoBpm::new(bpm)?;
            rizz_core::time::ConstantTempoMap::new(tempo, rate)
        })
        .transpose()
        .map_err(|e| e.to_string())?;

    let mut analyzer = Analyzer::new();
    let (sub_r, low_r, mid_r, pres_r, air_r) = (
        bin_range(rate, 20., 120.),
        bin_range(rate, 120., 500.),
        bin_range(rate, 500., 2000.),
        bin_range(rate, 2000., 6000.),
        bin_range(rate, 6000., 20000.),
    );
    let (wob_r, jour_r) = (bin_range(rate, 150., 2000.), bin_range(rate, 200., 2000.));

    let mut frames = Vec::new();
    let (mut centroid_sum, mut rolloff_sum, mut centroid_n) = (0., 0., 0_usize);
    let mut flux_sum = 0.;
    let mut avg = vec![0.; BINS];
    let bounds = frame_bounds(rate, &selection);

    if let Some((first, last)) = bounds {
        frames.reserve((last - first + 1) as usize);
        let mut prev = vec![0.0_f64; BINS];
        let mut cur = vec![0.0_f64; BINS];
        for i in first..=last {
            let center = frame_center(i, rate);
            analyzer.power(mono, center, &selection, &mut cur);
            for k in 0..BINS {
                avg[k] += cur[k];
            }
            let sum = |r: &Range<usize>| cur[r.clone()].iter().sum::<f64>();
            let total_pos: f64 = cur[1..BINS].iter().sum();
            let (centroid_hz, rolloff85_hz) = if total_pos <= FLOOR {
                (None, None)
            } else {
                let weighted: f64 = (1..BINS).map(|k| bin_hz(k, rate) * cur[k]).sum();
                let target = 0.85 * total_pos;
                let mut cum = 0.;
                let mut roll = None;
                for (k, &power) in cur.iter().enumerate().skip(1) {
                    cum += power;
                    if cum >= target {
                        roll = Some(bin_hz(k, rate));
                        break;
                    }
                }
                (
                    Some(weighted / total_pos),
                    roll.or_else(|| Some(bin_hz(HALF, rate))),
                )
            };
            if let Some(c) = centroid_hz {
                centroid_sum += c;
                rolloff_sum += rolloff85_hz.unwrap_or(c);
                centroid_n += 1;
            }
            let (mut num, mut den) = (0., 0.);
            for k in 1..BINS {
                let now = cur[k].sqrt();
                let old = prev[k].sqrt();
                den += now;
                if now > old {
                    num += now - old;
                }
            }
            let flux_ratio = if den > 0. {
                (num / den).clamp(0., 1.)
            } else {
                0.
            };
            flux_sum += flux_ratio;
            let sub_dbfs = (!sub_r.is_empty()).then(|| db(sum(&sub_r)));
            let at_sample = center;
            frames.push(Frame {
                at_sample,
                centroid_hz,
                flux_ratio,
                rolloff85_hz,
                sub_dbfs,
                low_mid_dbfs: db(sum(&low_r)),
                mid_dbfs: db(sum(&mid_r)),
                presence_dbfs: db(sum(&pres_r)),
                air_dbfs: db(sum(&air_r)),
                wobble_dbfs: db(sum(&wob_r)),
                journey_dbfs: db(sum(&jour_r)),
            });
            std::mem::swap(&mut prev, &mut cur);
        }
    }

    let count = frames.len();
    let events = match bounds {
        Some((first, last)) => {
            rhythm::analyze_events(mono, rate, &selection, grid, first, last, &mut analyzer)
        }
        None => rhythm::EventAnalysis::empty(rate),
    };
    Ok(Report {
        frames,
        onsets: events.onsets,
        kicks: events.kicks.clone(),
        kick_samples: events.kicks,
        centroid_hz: (centroid_n > 0).then(|| centroid_sum / centroid_n as f64),
        rolloff85_hz: (centroid_n > 0).then(|| rolloff_sum / centroid_n as f64),
        flux_ratio: if count > 0 {
            flux_sum / count as f64
        } else {
            0.
        },
        tilt_db_per_octave: tilt(&avg, rate, count),
        tempo_bpm: events.tempo_bpm,
        grid_alignment_ratio: events.grid_alignment_ratio,
        half_time_ratio: events.half_time_ratio,
        snare_on_three: events.snare_on_three,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn near(actual: Option<f64>, expected: f64, toggle: f64) {
        assert!(
            actual.is_some_and(|x| (x - expected).abs() <= toggle),
            "{actual:?} vs {expected} ± {toggle}"
        );
    }

    #[test]
    fn sine_centroid() {
        let rate = 48000_u32;
        let mono: Vec<f64> = (0..24000)
            .map(|i| 0.4 * (TAU * 1000. * i as f64 / f64::from(rate)).sin())
            .collect();
        let report = analyze(&mono, rate, 0..mono.len(), None).unwrap();
        assert!(!report.frames.is_empty());
        near(report.centroid_hz, 1000., 20.);
        for frame in &report.frames {
            near(frame.centroid_hz, 1000., 20.);
        }
    }

    #[test]
    fn pink_tilt() {
        let rate = 48000_u32;
        let len = rate as usize * 8;
        let mut layers = [0.; 14];
        let mut state = 0x1234_5678_9abc_def0_u64;
        let mut mono = Vec::with_capacity(len);
        for i in 0..len {
            for (j, layer) in layers.iter_mut().enumerate() {
                if i % (1 << j) == 0 {
                    state = state
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    let u = ((state >> 11) as f64 / (1_u64 << 53) as f64) * 2. - 1.;
                    *layer = u * 0.06;
                }
            }
            mono.push(layers.iter().sum());
        }
        let report = analyze(&mono, rate, 0..mono.len(), None).unwrap();
        near(report.tilt_db_per_octave, -3., 0.5);
    }

    fn click_track(rate: u32, bpm: f64, beats: usize) -> Vec<f64> {
        let beat = f64::from(rate) * 60. / bpm;
        let len = (beat * beats as f64) as usize;
        let click = (beat * 0.003) as usize;
        let mut mono = vec![0.; len];
        for b in 0..beats {
            let start = (b as f64 * beat).round() as usize;
            for n in 0..click.max(1) {
                if start + n < len {
                    mono[start + n] = 0.6;
                }
            }
        }
        mono
    }

    #[test]
    fn click_tempo() {
        let rate = 44100_u32;
        let mono = click_track(rate, 140., 16);
        let report = analyze(&mono, rate, 0..mono.len(), None).unwrap();
        near(report.tempo_bpm, 140., 0.5);
        assert_eq!(report.grid_alignment_ratio, None);
        assert_eq!(report.half_time_ratio, None);
    }

    #[test]
    fn fractional_beat_three_uses_inclusive_rounded_sample_distance() {
        let mut mono = vec![0.; 100_000];
        mono[49_360] = 1.; // First detected at frame 220, sample 48,510.
        // Tick 1920 rounds to 47,187 and 47,186 respectively (1323 vs 1324 away).
        for (bpm, aligned) in [(112.15, true), (112.152, false)] {
            let report = analyze(&mono, 44_100, 0..mono.len(), Some(bpm)).unwrap();
            assert_eq!(report.onsets.len(), 1);
            assert_eq!(report.onsets[0].at_sample, 48_510);
            assert!(report.onsets[0].snare);
            assert_eq!(report.snare_on_three, [aligned]);
            let expected = Some(if aligned { 1. } else { 0. });
            assert_eq!(
                (report.grid_alignment_ratio, report.half_time_ratio),
                (expected, expected)
            );
        }
    }

    #[test]
    fn grid_tempo_is_bounded_before_frame_processing() {
        let mono = [0.; 2];
        // Check a selection without frame centres first: even a grid whose
        // saturated ticks map to zero must be rejected before bar iteration.
        for selection in [1..2, 0..2] {
            for bpm in [1e30, 19.999, 999.001, f64::NAN, f64::INFINITY] {
                assert!(analyze(&mono, 44_100, selection.clone(), Some(bpm)).is_err());
            }
            for bpm in [20., 999.] {
                analyze(&mono, 44_100, selection.clone(), Some(bpm)).unwrap();
            }
        }
    }

    #[test]
    fn half_time_scores() {
        let rate = 44100_u32;
        let beat = f64::from(rate) * 60. / 140.;
        let len = (beat * 16.) as usize;
        for (hits, expected) in [(vec![2], 1.), (vec![1, 3], 0.)] {
            let mono: Vec<f64> = (0..len)
                .map(|i| {
                    let b = i as f64 / beat;
                    let beat_in_bar = (b as usize) % 4;
                    if hits.contains(&beat_in_bar) && b.fract() < 0.08 {
                        0.5 * (TAU * 3200. * i as f64 / f64::from(rate)).sin()
                    } else {
                        0.
                    }
                })
                .collect();
            let report = analyze(&mono, rate, 0..mono.len(), Some(140.)).unwrap();
            near(report.half_time_ratio, expected, 0.1);
            assert_eq!(
                report.snare_on_three,
                vec![expected > 0.5; report.snare_on_three.len()]
            );
            assert_eq!(report.snare_on_three.len(), 4);
        }
    }

    #[test]
    fn range_shoulders() {
        let rate = 48000_u32;
        let mono: Vec<f64> = (0..48000)
            .map(|i| 0.4 * (TAU * 1000. * i as f64 / f64::from(rate)).sin())
            .collect();
        let full = analyze(&mono, rate, 0..mono.len(), Some(120.)).unwrap();
        let cut = analyze(&mono, rate, 24000..47000, Some(120.)).unwrap();
        let expected: Vec<_> = full
            .onsets
            .iter()
            .filter(|o| (24000..47000).contains(&o.at_sample))
            .map(|o| (o.at_sample, o.snare))
            .collect();
        let actual: Vec<_> = cut.onsets.iter().map(|o| (o.at_sample, o.snare)).collect();
        assert_eq!(actual, expected);
        assert!(cut.onsets.is_empty());

        let clicks = click_track(rate, 140., 12);
        let full = analyze(&clicks, rate, 0..clicks.len(), Some(140.)).unwrap();
        let start = rate as usize * 2;
        let end = rate as usize * 4;
        let part = analyze(&clicks, rate, start..end, Some(140.)).unwrap();
        let full_part: Vec<_> = full
            .onsets
            .iter()
            .filter(|o| (start as u64..end as u64).contains(&o.at_sample))
            .map(|o| (o.at_sample, o.snare))
            .collect();
        let cut_part: Vec<_> = part.onsets.iter().map(|o| (o.at_sample, o.snare)).collect();
        assert_eq!(cut_part, full_part);
        assert_eq!(
            part.kicks,
            full.kicks.map(|k| {
                k.into_iter()
                    .filter(|s| (start as u64..end as u64).contains(s))
                    .collect()
            })
        );
    }

    #[test]
    fn high_rate_missing_sub_and_kicks() {
        let rate = 384000_u32;
        let mono: Vec<f64> = (0..96000)
            .map(|i| 0.4 * (TAU * 1000. * i as f64 / f64::from(rate)).sin())
            .collect();
        let report = analyze(&mono, rate, 0..mono.len(), None).unwrap();
        assert!(!report.frames.is_empty());
        assert!(report.frames.iter().all(|f| f.sub_dbfs.is_none()));
        assert_eq!(report.kicks, None);
        assert_eq!(report.kick_samples, None);

        let silent = vec![0.; 9600];
        let low = analyze(&silent, 48000, 0..silent.len(), None).unwrap();
        assert_eq!(low.kicks, Some(Vec::new()));
        assert!(low.frames.iter().all(|f| f.sub_dbfs.is_some()));
    }

    #[test]
    fn kick_times_match_attack() {
        let rate = 44100_u32;
        let beat = f64::from(rate) * 60. / 140.;
        let len = (beat * 8.) as usize;
        let mono: Vec<f64> = (0..len)
            .map(|i| {
                let t = i as f64 / f64::from(rate);
                let b = i as f64 / beat;
                let age = ((b - 0.5).rem_euclid(1.)) * 60. / 140.;
                let kick = if b >= 0.5 && age < 0.05 {
                    0.45 * (TAU * 62. * age).sin()
                        * (std::f64::consts::PI * age / 0.05).sin().powi(2)
                } else {
                    0.
                };
                let fade = (std::f64::consts::PI * 0.5 * (t / 0.1).min(1.))
                    .sin()
                    .powi(2);
                kick + fade * 0.35 * (TAU * 320. * t).sin()
            })
            .collect();
        let report = analyze(&mono, rate, 0..mono.len(), Some(140.)).unwrap();
        let kicks = report.kicks.unwrap();
        assert_eq!(kicks.len(), 8);
        for (i, &at) in kicks.iter().enumerate() {
            let expected = (i as f64 + 0.5) * beat;
            assert!(
                (at as f64 - expected).abs() <= f64::from(rate) * 0.005,
                "kick {i}: {at} vs {expected}"
            );
        }
    }
    #[test]
    fn grid_alignment_uses_absolute_quarter_note_beats() {
        let rate = 44100_u32;
        let to = |at_sample| Onset {
            at_sample,
            snare: false,
        };
        use rizz_core::time::{ConstantTempoMap, TempoBpm};
        let grid = ConstantTempoMap::new(TempoBpm::new(140.).unwrap(), rate).unwrap();
        let align = |onsets: &[Onset]| rhythm::grid_ratios(onsets, grid).0;
        assert_eq!(align(&[to(18900)]), Some(1.0));
        assert_eq!(align(&[to(4725)]), Some(0.0));
        assert_eq!(align(&[to(18900 - 1323), to(18900 + 1323)]), Some(1.0));
        assert_eq!(align(&[to(18900 - 1324), to(18900 + 1324)]), Some(0.0));
        assert_eq!(
            align(&[to(18900), to(4725), to(18900 + 1323), to(18900 + 1324)]),
            Some(0.5)
        );

        let beat = 18900_u64;
        let len = 3 * beat as usize;
        for (offset, expected) in [(0_u64, 1.0), (4725, 0.0)] {
            let mut mono = vec![0.; len];
            let at = 2 * beat as usize + offset as usize;
            for n in 0..57 {
                mono[at + n] = 0.6;
            }
            let report = analyze(&mono, rate, 25000..50000, Some(140.)).unwrap();
            near(report.grid_alignment_ratio, expected, 0.0);
        }
    }
}
