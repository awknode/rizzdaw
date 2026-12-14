//! Offline events use real source audio outside the measured interval.

use super::spectral::{Analyzer, BINS, bin_range, frame_center};
use std::ops::Range;

#[derive(Debug, serde::Serialize)]
pub struct Onset {
    pub at_sample: u64,
    pub snare: bool,
}

pub(super) struct EventAnalysis {
    pub onsets: Vec<Onset>,
    pub kicks: Option<Vec<u64>>,
    pub tempo_bpm: Option<f64>,
    pub grid_alignment_ratio: Option<f64>,
    pub half_time_ratio: Option<f64>,
    pub snare_on_three: Vec<bool>,
}

impl EventAnalysis {
    pub(super) fn empty(rate: u32) -> Self {
        let kick_bins = bin_range(rate, 35., 120.);
        Self {
            onsets: Vec::new(),
            kicks: (!kick_bins.is_empty()).then(Vec::new),
            tempo_bpm: None,
            grid_alignment_ratio: None,
            half_time_ratio: None,
            snare_on_three: Vec::new(),
        }
    }
}

fn sum_band(p: &[f64], r: &Range<usize>) -> f64 {
    p[r.clone()].iter().sum()
}

fn flux(p: &[f64], prev: &[f64], r: Range<usize>) -> f64 {
    let (mut num, mut den) = (0., 0.);
    for k in r {
        let now = p[k].sqrt();
        let old = prev[k].sqrt();
        den += now;
        if now > old {
            num += now - old;
        }
    }
    if den > 0. {
        (num / den).clamp(0., 1.)
    } else {
        0.
    }
}

fn flux_at(a: &[f64], start: u64, idx: u64) -> f64 {
    idx.checked_sub(start)
        .and_then(|o| a.get(o as usize))
        .copied()
        .unwrap_or(0.)
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n == 0 {
        0.
    } else if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) * 0.5
    }
}

fn threshold(a: &[f64], start: u64, idx: u64, last_source: u64) -> f64 {
    let lo = idx.saturating_sub(20);
    let hi = idx.saturating_add(20).min(last_source);
    let mut vals: Vec<f64> = (lo..=hi).map(|j| flux_at(a, start, j)).collect();
    let med = median(&mut vals);
    let mut dev: Vec<f64> = vals.iter().map(|v| (v - med).abs()).collect();
    med + 3. * median(&mut dev) + 0.05
}

fn candidates(
    a: &[f64],
    start: u64,
    cand_start: u64,
    cand_end: u64,
    last_source: u64,
) -> Vec<(u64, f64)> {
    let mut out = Vec::new();
    for idx in cand_start..=cand_end {
        let v = flux_at(a, start, idx);
        let prev = if idx == 0 {
            0.
        } else {
            flux_at(a, start, idx - 1)
        };
        let next = if idx >= last_source {
            0.
        } else {
            flux_at(a, start, idx + 1)
        };
        if v <= prev || v < next {
            continue;
        }
        if v > threshold(a, start, idx, last_source) {
            out.push((idx, v));
        }
    }
    out
}

fn retain(cands: &[(u64, f64)]) -> Vec<u64> {
    cands
        .iter()
        .filter(|&&(i, v)| {
            !cands
                .iter()
                .any(|&(j, w)| j != i && i.abs_diff(j) <= 10 && (w > v || (w == v && j < i)))
        })
        .map(|&(i, _)| i)
        .collect()
}

fn sample_at(s: &[f64], i: isize) -> f64 {
    if i >= 0 && (i as usize) < s.len() {
        s[i as usize]
    } else {
        0.
    }
}

fn tempo(emitted: &[(u64, bool)], first: u64, last: u64, grid_bpm: Option<f64>) -> Option<f64> {
    if emitted.len() < 3 {
        return None;
    }
    let len = (last - first) as usize + 5;
    let mut signal = vec![0.; len];
    let kernel = [1. / 9., 2. / 9., 3. / 9., 2. / 9., 1. / 9.];
    for &(i, _) in emitted {
        let center = (i - first) as usize + 2;
        for (d, w) in (-2..=2).zip(kernel) {
            let at = center as isize + d;
            if at >= 0 && (at as usize) < len {
                signal[at as usize] += w;
            }
        }
    }
    let nz: Vec<(usize, f64)> = signal
        .iter()
        .enumerate()
        .filter(|&(_, &v)| v != 0.)
        .map(|(i, &v)| (i, v))
        .collect();
    let energy: f64 = nz.iter().map(|&(_, v)| v * v).sum();
    if energy <= 0. {
        return None;
    }
    let (mut best, mut best_bpm) = (0., None);
    for step in 6000..=20000 {
        let bpm = step as f64 / 100.;
        let lag = 12000. / bpm;
        let dot: f64 = nz
            .iter()
            .map(|&(n, v)| {
                let pos = n as f64 - lag;
                let base = pos.floor();
                let frac = pos - base;
                let i = base as isize;
                v * ((1. - frac) * sample_at(&signal, i) + frac * sample_at(&signal, i + 1))
            })
            .sum();
        let mut score = dot / energy;
        if let Some(grid) = grid_bpm {
            let d = (bpm - grid) / 2.;
            score *= 1. + 0.05 * (-0.5 * d * d).exp();
        }
        if score > best {
            best = score;
            best_bpm = Some(bpm);
        }
    }
    (best > 0.).then_some(best_bpm).flatten()
}

pub(super) fn grid_alignment(onsets: &[Onset], rate: u32, bpm: f64) -> Option<f64> {
    if onsets.is_empty() {
        return None;
    }
    let beat = 60. * f64::from(rate) / bpm;
    let tol = 0.03 * f64::from(rate);
    let count = onsets
        .iter()
        .filter(|o| {
            let t = o.at_sample as f64;
            let k = (t / beat).round();
            (t - k * beat).abs() <= tol
        })
        .count();
    Some(count as f64 / onsets.len() as f64)
}

fn on_beat3(t: f64, beat: f64, tol: f64) -> bool {
    let m = (t / beat).round() as i64;
    m.rem_euclid(4) == 2 && (t - m as f64 * beat).abs() <= tol
}

fn ticks_to_sample(ticks: u64, rate: u32, bpm: f64) -> u64 {
    (ticks as f64 * 60. * f64::from(rate) / (bpm * 960.)).round() as u64
}

fn bar_flags(
    onsets: &[Onset],
    rate: u32,
    selection: &Range<usize>,
    grid_bpm: Option<f64>,
    tol: f64,
) -> Vec<bool> {
    let Some(bpm) = grid_bpm else {
        return Vec::new();
    };
    let bar_ticks = 3840_u64;
    let approx = (selection.start as f64 * bpm / (240. * f64::from(rate))).floor() as u64;
    let mut b = approx.saturating_sub(2);
    while ticks_to_sample(bar_ticks.saturating_mul(b + 1), rate, bpm) <= selection.start as u64 {
        b += 1;
    }
    let mut flags = Vec::new();
    loop {
        let start = ticks_to_sample(bar_ticks.saturating_mul(b), rate, bpm);
        if start >= selection.end as u64 {
            break;
        }
        let end = ticks_to_sample(bar_ticks.saturating_mul(b + 1), rate, bpm);
        if start >= selection.start as u64 && end <= selection.end as u64 {
            let beat3 =
                ticks_to_sample(bar_ticks.saturating_mul(b).saturating_add(1920), rate, bpm);
            flags.push(
                onsets
                    .iter()
                    .any(|o| o.snare && (o.at_sample as f64 - beat3 as f64).abs() <= tol),
            );
        }
        b += 1;
    }
    flags
}

pub(super) fn analyze_events(
    mono: &[f64],
    rate: u32,
    selection: &Range<usize>,
    grid_bpm: Option<f64>,
    first: u64,
    last: u64,
    analyzer: &mut Analyzer,
) -> EventAnalysis {
    let last_source = ((200 * mono.len() as u128 - 101) / u128::from(rate)) as u64;
    let ev_start = first.saturating_sub(35);
    let ev_end = last.saturating_add(35).min(last_source);
    let cand_start = first.saturating_sub(14);
    let cand_end = last.saturating_add(14).min(last_source);
    let keep_start = first.saturating_sub(4);
    let keep_end = last.saturating_add(4).min(last_source);

    let snare_bins = bin_range(rate, 1500., 6000.);
    let kick_bins = bin_range(rate, 35., 120.);
    let kick_available = !kick_bins.is_empty();
    let span = (ev_end - ev_start + 1) as usize;
    let (mut bb, mut sn, mut kk) = (
        Vec::with_capacity(span),
        Vec::with_capacity(span),
        Vec::with_capacity(span),
    );
    let mut prev = vec![0.0_f64; BINS];
    let mut cur = vec![0.0_f64; BINS];
    let mut have_prev = ev_start == 0;
    let source = 0..mono.len();
    for idx in ev_start..=ev_end {
        let center = frame_center(idx, rate);
        analyzer.power(mono, center, &source, &mut cur);
        if idx > 0 && !have_prev {
            bb.push(0.);
            sn.push(0.);
            kk.push(0.);
            std::mem::swap(&mut prev, &mut cur);
            have_prev = true;
            continue;
        }
        let pos: f64 = cur[1..BINS].iter().sum();
        let snare_power = sum_band(&cur, &snare_bins);
        let kick_power = sum_band(&cur, &kick_bins);
        let broadband = flux(&cur, &prev, 1..BINS);
        let mut snare = flux(&cur, &prev, snare_bins.clone());
        if snare_power < 1e-6 || snare_power < 0.01 * pos {
            snare = 0.;
        }
        let mut kick = flux(&cur, &prev, kick_bins.clone());
        if kick_power < 1e-6 || kick_power < 0.01 * pos {
            kick = 0.;
        }
        bb.push(broadband);
        sn.push(snare);
        kk.push(kick);
        std::mem::swap(&mut prev, &mut cur);
    }

    let bb_c = candidates(&bb, ev_start, cand_start, cand_end, last_source);
    let sn_c = candidates(&sn, ev_start, cand_start, cand_end, last_source);
    let kk_c = candidates(&kk, ev_start, cand_start, cand_end, last_source);
    let in_keep = |v: Vec<u64>| -> Vec<u64> {
        v.into_iter()
            .filter(|&i| keep_start <= i && i <= keep_end)
            .collect()
    };
    let broadband = in_keep(retain(&bb_c));
    let snares = in_keep(retain(&sn_c));
    let kicks = in_keep(retain(&kk_c));

    let mut merged: Vec<(u64, bool)> = broadband
        .iter()
        .map(|&i| (i, snares.iter().any(|&j| i.abs_diff(j) <= 4)))
        .collect();
    for &j in &snares {
        if !broadband.iter().any(|&i| i.abs_diff(j) <= 4) {
            merged.push((j, true));
        }
    }
    merged.sort_unstable_by_key(|&(i, _)| i);
    let emitted: Vec<(u64, bool)> = merged
        .into_iter()
        .filter(|&(i, _)| first <= i && i <= last)
        .collect();
    let onsets: Vec<Onset> = emitted
        .iter()
        .map(|&(i, snare)| Onset {
            at_sample: frame_center(i, rate),
            snare,
        })
        .collect();
    let kick_samples = kick_available.then(|| {
        kicks
            .iter()
            .filter(|&&i| first <= i && i <= last)
            .map(|&i| frame_center(i, rate))
            .collect()
    });

    let tempo_bpm = tempo(&emitted, first, last, grid_bpm);
    let tol = 0.03 * f64::from(rate);
    let (grid_alignment_ratio, half_time_ratio) = match grid_bpm {
        Some(bpm) => {
            let beat = 60. * f64::from(rate) / bpm;
            let align = grid_alignment(&onsets, rate, bpm);
            let snare_hits: Vec<&Onset> = onsets.iter().filter(|o| o.snare).collect();
            let half = (!snare_hits.is_empty()).then(|| {
                let count = snare_hits
                    .iter()
                    .filter(|o| on_beat3(o.at_sample as f64, beat, tol))
                    .count();
                count as f64 / snare_hits.len() as f64
            });
            (align, half)
        }
        None => (None, None),
    };
    let snare_on_three = bar_flags(&onsets, rate, selection, grid_bpm, tol);
    EventAnalysis {
        onsets,
        kicks: kick_samples,
        tempo_bpm,
        grid_alignment_ratio,
        half_time_ratio,
        snare_on_three,
    }
}
