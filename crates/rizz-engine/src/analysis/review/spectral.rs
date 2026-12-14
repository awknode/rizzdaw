//! Experimental evidence to audition. Linear powers are sums across channels,
//! referenced to a constant unit sample in one channel. No waveform downmix.

use super::{Signal, check};
use rizz_core::TrackId;
use serde::Serialize;
use std::{f64::consts::TAU, ops::Range};

const N: usize = 2048;
const HOP: usize = 512;
const FLOOR: f64 = 1e-6;
const SHARE: f64 = 0.01;
const MAX_BANDS: usize = 3;

#[derive(Debug, Serialize)]
pub struct Spectrum {
    pub window: &'static str,
    pub window_frames: usize,
    pub hop_frames: usize,
    pub bin_hz: f64,
    pub activity_power: f64,
    pub min_bin_fraction: f64,
    pub windows: usize,
    pub covered_frames: usize,
    pub unavailable: Option<&'static str>,
    pub pairs: Vec<Pair>,
}

#[derive(Debug, Serialize)]
pub struct Pair {
    pub track_a: TrackId,
    pub track_b: TrackId,
    pub active_windows_a: usize,
    pub active_windows_b: usize,
    pub coincident_windows: usize,
    pub shared_windows: usize,
    pub first_shared_frame: Option<i64>,
    pub last_shared_end_frame: Option<i64>,
    pub strongest: Vec<Band>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Band {
    pub hz: f64,
    pub start_frame: i64,
    pub power_a: f64,
    pub power_b: f64,
}

impl Band {
    fn shared(self) -> f64 {
        self.power_a.min(self.power_b)
    }
}

// Fixed-size forward FFT. Share the permutation, Hann and roots across every
// window and channel; the report never retains a spectrogram or the input PCM.
struct Transform {
    window: Vec<f64>,
    order: Vec<f32>,
    roots: Vec<(f64, f64)>,
    reversed: Vec<usize>,
    work: Vec<(f64, f64)>,
}

impl Transform {
    fn new() -> Self {
        let angle = |i| TAU * i as f64 / N as f64;
        Self {
            window: (0..N).map(|i| 0.5 - 0.5 * angle(i).cos()).collect(),
            order: vec![0.; N],
            roots: (0..N / 2).map(|i| (-angle(i)).sin_cos()).collect(),
            reversed: (0..N)
                .map(|i| i.reverse_bits() >> (usize::BITS - N.ilog2()))
                .collect(),
            work: vec![(0., 0.); N],
        }
    }

    fn add_channel(&mut self, samples: &[f32], frame: &mut Frame) {
        let dc = samples.iter().map(|&x| f64::from(x)).sum::<f64>() / N as f64;
        // For simultaneity, center on the median: a constant baseline between
        // bursts stays silent even when a partial cycle biases the FFT mean.
        self.order.copy_from_slice(samples);
        let (lower, upper, _) = self.order.select_nth_unstable_by(N / 2, f32::total_cmp);
        let low = lower.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let baseline = (f64::from(low) + f64::from(*upper)) * 0.5;
        // sum(w²) = 3N/8 for this periodic Hann. Parseval for an unscaled
        // forward transform: divide by N * sum(w²), fold negative bins once.
        let w2 = 0.375 * N as f64;
        for (i, &sample) in samples.iter().enumerate() {
            let x = f64::from(sample);
            let w = self.window[i];
            let ac = (x - baseline) * w;
            frame.instant[i] += ac * ac / w2;
            self.work[self.reversed[i]] = ((x - dc) * w, 0.);
        }
        let mut half = 1;
        while half < N {
            let stride = N / (2 * half);
            for block in self.work.chunks_exact_mut(half * 2) {
                let (even, odd) = block.split_at_mut(half);
                for (i, (a, b)) in even.iter_mut().zip(odd).enumerate() {
                    let (s, c) = self.roots[i * stride];
                    let re = c * b.0 - s * b.1;
                    let im = s * b.0 + c * b.1;
                    *b = (a.0 - re, a.1 - im);
                    *a = (a.0 + re, a.1 + im);
                }
            }
            half *= 2;
        }
        for (i, (power, &(re, im))) in frame.bins.iter_mut().zip(&self.work).enumerate() {
            let fold = if i == 0 || i == N / 2 { 1. } else { 2. };
            *power += fold * (re * re + im * im) / (N as f64 * w2);
        }
    }
}

#[derive(Clone)]
struct Frame {
    instant: Vec<f64>,
    bins: Vec<f64>,
    total: f64,
}

impl Frame {
    fn measure(&mut self, fft: &mut Transform, s: Signal<'_>, start: usize) {
        self.instant.fill(0.);
        self.bins.fill(0.);
        for channel in std::iter::once(s.left).chain(s.right) {
            fft.add_channel(&channel[start..start + N], self);
        }
        self.total = self.bins.iter().sum();
    }
}

struct Accumulator {
    pair: Pair,
    best: Vec<Option<Band>>,
}

impl Accumulator {
    fn observe(&mut self, a: &Frame, b: &Frame, start_frame: i64, bin_hz: f64) {
        let pair = &mut self.pair;
        pair.active_windows_a += usize::from(a.total >= FLOOR);
        pair.active_windows_b += usize::from(b.total >= FLOOR);
        if a.total.min(b.total) < FLOOR {
            return;
        }
        // Two signals can both have high window power and never actually
        // coincide (e.g. a hard edit halfway through this window).
        let together: f64 = a
            .instant
            .iter()
            .zip(&b.instant)
            .map(|(&x, &y)| x.min(y))
            .sum();
        if together < FLOOR {
            return;
        }
        pair.coincident_windows += 1;
        let mut shared = false;
        for (k, best) in self.best.iter_mut().enumerate().skip(1) {
            let hz = k as f64 * bin_hz;
            if !(20.0..=20000.).contains(&hz)
                || a.bins[k] < SHARE * a.total
                || b.bins[k] < SHARE * b.total
            {
                continue;
            }
            let candidate = Band {
                hz,
                start_frame,
                power_a: a.bins[k],
                power_b: b.bins[k],
            };
            if best.is_none_or(|old| old.shared() < candidate.shared()) {
                *best = Some(candidate);
            }
            shared = true;
        }
        if shared {
            pair.shared_windows += 1;
            pair.first_shared_frame.get_or_insert(start_frame);
            pair.last_shared_end_frame = Some(start_frame + N as i64);
        }
    }

    fn finish(mut self, bin_hz: f64) -> Pair {
        let mut ranked = self.best.into_iter().flatten().collect::<Vec<_>>();
        ranked.sort_by(|a, b| b.shared().total_cmp(&a.shared()));
        for band in ranked {
            // Don't fill the list with the shoulders of one Hann lobe.
            if self
                .pair
                .strongest
                .iter()
                .all(|b| (b.hz - band.hz).abs() > 2. * bin_hz)
            {
                self.pair.strongest.push(band);
                if self.pair.strongest.len() == MAX_BANDS {
                    break;
                }
            }
        }
        self.pair
    }
}

pub(super) fn compare(
    tracks: &[(TrackId, Signal<'_>)],
    rate: u32,
    range: &Range<i64>,
    cancelled: &mut impl FnMut() -> bool,
) -> Result<Spectrum, String> {
    let bin_hz = f64::from(rate) / N as f64;
    let len = (range.end - range.start) as usize;
    let mut out = Spectrum {
        window: "periodic_hann",
        window_frames: N,
        hop_frames: HOP,
        bin_hz,
        activity_power: FLOOR,
        min_bin_fraction: SHARE,
        windows: 0,
        covered_frames: 0,
        unavailable: None,
        pairs: Vec::new(),
    };
    if tracks.len() < 2 || len < N {
        out.unavailable = Some(if tracks.len() < 2 {
            "need_two_tracks"
        } else {
            "under_one_window"
        });
        return Ok(out);
    }
    let mut pairs = Vec::new();
    for (i, &(track_a, _)) in tracks.iter().enumerate() {
        for (j, &(track_b, _)) in tracks.iter().enumerate().skip(i + 1) {
            pairs.push((
                i,
                j,
                Accumulator {
                    pair: Pair {
                        track_a,
                        track_b,
                        active_windows_a: 0,
                        active_windows_b: 0,
                        coincident_windows: 0,
                        shared_windows: 0,
                        first_shared_frame: None,
                        last_shared_end_frame: None,
                        strongest: Vec::new(),
                    },
                    best: vec![None; N / 2 + 1],
                },
            ));
        }
    }
    let mut fft = Transform::new();
    let mut current = vec![
        Frame {
            instant: vec![0.; N],
            bins: vec![0.; N / 2 + 1],
            total: 0.
        };
        tracks.len()
    ];
    for start in (0..=len - N).step_by(HOP) {
        check(cancelled)?;
        for (frame, &(_, signal)) in current.iter_mut().zip(tracks) {
            frame.measure(&mut fft, signal, start);
        }
        for (i, j, pair) in &mut pairs {
            pair.observe(
                &current[*i],
                &current[*j],
                range.start + start as i64,
                bin_hz,
            );
        }
        out.windows += 1;
        out.covered_frames = start + N;
    }
    out.pairs = pairs
        .into_iter()
        .map(|(_, _, pair)| pair.finish(bin_hz))
        .collect();
    Ok(out)
}
