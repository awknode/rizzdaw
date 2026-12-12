//! Waveform peak pyramids as the UI consumes them (R-MEDIA-03 shape, UI side).
//!
//! A [`PeakAtlas`] holds the peak pyramids of every media item in one flat
//! buffer so the GPU waveform renderer (`widgets::waveform`) can upload it as a
//! single storage buffer. Level 0 has one bin per [`PeakAtlas::BASE_SPP`]
//! samples. Each next level halves the bin count, down to a single bin.
//! Wave 2 builds the atlas from `rizz-media` peak caches. This module also
//! provides synthetic peaks for demos and tests.

use std::sync::atomic::{AtomicU64, Ordering};

/// One peak bin: `[min, max, rms, 0]`, amplitudes in `[-1, 1]`.
pub type PeakBin = [f32; 4];

/// Maximum number of pyramid levels per media item.
pub const MAX_LEVELS: usize = 16;

/// Location of one pyramid level inside [`PeakAtlas::bins`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LevelSpan {
    /// Index of the first bin.
    pub offset: u32,
    /// Number of bins.
    pub count: u32,
}

/// Peak pyramid metadata of one media item.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaPeaks {
    /// Display name.
    pub name: String,
    /// Length in frames at the native rate.
    pub length_frames: u64,
    /// Native sample rate.
    pub native_rate: u32,
    /// Levels `0..MAX_LEVELS`. Levels past the last real one repeat it.
    pub levels: [LevelSpan; MAX_LEVELS],
}

/// All peak pyramids of a project, in one flat buffer.
#[derive(Debug, Clone, PartialEq)]
pub struct PeakAtlas {
    /// Changes whenever the content changes (the GPU re-uploads on change).
    pub generation: u64,
    /// All bins of all levels of all media.
    pub bins: Vec<PeakBin>,
    /// Per-media metadata, indexed by the media index used in clips.
    pub media: Vec<MediaPeaks>,
}

static GENERATION: AtomicU64 = AtomicU64::new(1);

impl Default for PeakAtlas {
    fn default() -> Self {
        Self::new()
    }
}

impl PeakAtlas {
    /// Samples per bin at level 0.
    pub const BASE_SPP: u32 = 16;

    /// An empty atlas.
    #[must_use]
    pub fn new() -> Self {
        Self {
            generation: GENERATION.fetch_add(1, Ordering::Relaxed),
            bins: Vec::new(),
            media: Vec::new(),
        }
    }

    /// Adds a media item from its level-0 bins and builds the pyramid.
    /// Returns the media index.
    pub fn push_media(
        &mut self,
        name: impl Into<String>,
        native_rate: u32,
        length_frames: u64,
        level0: &[PeakBin],
    ) -> usize {
        let mut levels = [LevelSpan::default(); MAX_LEVELS];
        let mut prev_off = self.bins.len();
        self.bins.extend_from_slice(level0);
        let mut prev_count = level0.len();
        levels[0] = LevelSpan {
            offset: prev_off as u32,
            count: prev_count as u32,
        };
        let mut last = 0;
        for (l, slot) in levels.iter_mut().enumerate().skip(1) {
            if prev_count <= 1 {
                break;
            }
            let count = prev_count.div_ceil(2);
            let off = self.bins.len();
            for i in 0..count {
                let a = self.bins[prev_off + 2 * i];
                let b = if 2 * i + 1 < prev_count {
                    self.bins[prev_off + 2 * i + 1]
                } else {
                    a
                };
                let rms = ((a[2] * a[2] + b[2] * b[2]) * 0.5).sqrt();
                self.bins.push([a[0].min(b[0]), a[1].max(b[1]), rms, 0.0]);
            }
            *slot = LevelSpan {
                offset: off as u32,
                count: count as u32,
            };
            prev_off = off;
            prev_count = count;
            last = l;
        }
        for l in last + 1..MAX_LEVELS {
            levels[l] = levels[last];
        }
        self.media.push(MediaPeaks {
            name: name.into(),
            length_frames,
            native_rate,
            levels,
        });
        self.generation = GENERATION.fetch_add(1, Ordering::Relaxed);
        self.media.len() - 1
    }

    /// CPU reference lookup: `(min, max, rms)` over `[s0, s1)` samples of a
    /// media item. It uses the same level choice as the shader and is used by
    /// tests.
    #[must_use]
    pub fn query(&self, media: usize, s0: f64, s1: f64) -> Option<(f32, f32, f32)> {
        let m = self.media.get(media)?;
        let spp = (s1 - s0).max(1e-6);
        let lvl = ((spp / f64::from(Self::BASE_SPP)).max(1.0).log2().floor() as usize)
            .min(MAX_LEVELS - 1);
        let span = m.levels[lvl];
        let bin = f64::from(Self::BASE_SPP) * (1u64 << lvl) as f64;
        let i0 = (s0 / bin).floor().max(0.0) as i64;
        let i1 = ((s1 - 1e-3) / bin).floor() as i64;
        let last = i64::from(span.count) - 1;
        if i1 < 0 || i0 > last {
            return None;
        }
        let (mut mn, mut mx, mut rms) = (f32::MAX, f32::MIN, 0.0f32);
        for i in i0..=i1.min(last) {
            let b = self.bins[span.offset as usize + i as usize];
            mn = mn.min(b[0]);
            mx = mx.max(b[1]);
            rms = rms.max(b[2]);
        }
        Some((mn, mx, rms))
    }
}

/// Kinds of synthetic material for [`synth_level0`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SynthKind {
    /// Kick/snare-like decaying hits on every beat.
    Drums,
    /// Sustained bass notes with a gentle pulse.
    Bass,
    /// Slow swelling pad.
    Pad,
    /// Plucked notes on eighths.
    Pluck,
    /// Vocal-like phrases with gaps.
    Vox,
}

/// Small deterministic PRNG (xorshift) for synthetic data.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    /// Seeds the generator.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    /// Next value in `[0, 1)`.
    pub fn next_f32(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Generates level-0 bins of synthetic material directly (no sample data),
/// `seconds` long at `rate`, with `bpm` used to place musical events.
#[must_use]
pub fn synth_level0(kind: SynthKind, seed: u64, seconds: f32, rate: u32, bpm: f32) -> Vec<PeakBin> {
    let spp = PeakAtlas::BASE_SPP as f32;
    let n = (seconds * rate as f32 / spp).ceil() as usize;
    let beat = 60.0 / bpm;
    let mut rng = Rng::new(seed);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 * spp / rate as f32;
        let env = match kind {
            SynthKind::Drums => {
                let ph = (t % beat) / beat;
                let off = ((t / beat) as i64 % 2 == 1) as i32 as f32;
                let hit = (-ph * (14.0 - off * 6.0)).exp();
                let hat = 0.18 * (-((t % (beat * 0.5)) / beat) * 30.0).exp();
                (0.95 * hit + hat).min(1.0)
            }
            SynthKind::Bass => {
                let ph = (t % (beat * 0.5)) / (beat * 0.5);
                0.55 + 0.3 * (-ph * 4.0).exp()
            }
            SynthKind::Pad => {
                let s = (t / (beat * 8.0) * std::f32::consts::TAU).sin();
                0.35 + 0.25 * s * s + 0.05 * (t * 1.3).sin()
            }
            SynthKind::Pluck => {
                let ph = (t % (beat * 0.5)) / (beat * 0.5);
                let accent = if ((t / (beat * 0.5)) as i64) % 4 == 0 {
                    1.0
                } else {
                    0.6
                };
                accent * (-ph * 7.0).exp() * 0.9
            }
            SynthKind::Vox => {
                let phrase = (t / (beat * 4.0)) % 1.0;
                if phrase > 0.82 {
                    0.02
                } else {
                    let syll = ((t / (beat * 0.5)) * std::f32::consts::PI).sin().abs();
                    0.25 + 0.5 * syll * (0.7 + 0.3 * (t * 0.9).sin())
                }
            }
        };
        let jitter = 0.82 + 0.18 * rng.next_f32();
        let asym = 0.9 + 0.1 * rng.next_f32();
        let mx = (env * jitter).clamp(0.0, 1.0);
        let mn = -(env * jitter * asym).clamp(0.0, 1.0);
        let rms = env * 0.55 * (0.9 + 0.1 * rng.next_f32());
        out.push([mn, mx, rms.min(mx.max(-mn)), 0.0]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pyramid_halves_and_keeps_extrema() {
        let l0: Vec<PeakBin> = (0..10)
            .map(|i| [-(i as f32) / 10.0, i as f32 / 10.0, 0.1, 0.0])
            .collect();
        let mut a = PeakAtlas::new();
        let m = a.push_media("x", 48_000, 160, &l0);
        let lv = a.media[m].levels;
        assert_eq!(lv[0].count, 10);
        assert_eq!(lv[1].count, 5);
        assert_eq!(lv[2].count, 3);
        assert_eq!(lv[3].count, 2);
        assert_eq!(lv[4].count, 1);
        assert_eq!(lv[15], lv[4]);
        let top = a.bins[lv[4].offset as usize];
        assert!((top[0] + 0.9).abs() < 1e-6 && (top[1] - 0.9).abs() < 1e-6);
    }

    #[test]
    fn query_matches_bins() {
        let l0: Vec<PeakBin> = (0..64)
            .map(|i| [-0.1, i as f32 / 64.0, 0.05, 0.0])
            .collect();
        let mut a = PeakAtlas::new();
        let m = a.push_media("x", 48_000, 64 * 16, &l0);
        // 16 samples per pixel: exactly one level-0 bin.
        let (_, mx, _) = a.query(m, 160.0, 176.0).expect("in range");
        assert!((mx - 10.0 / 64.0).abs() < 1e-6);
        // 64 samples per pixel: level 2, bins of 64 samples.
        let (_, mx, _) = a.query(m, 0.0, 64.0).expect("in range");
        assert!((mx - 3.0 / 64.0).abs() < 1e-6);
        assert!(a.query(m, 5000.0, 6000.0).is_none());
    }

    #[test]
    fn synth_is_bounded_and_deterministic() {
        for kind in [
            SynthKind::Drums,
            SynthKind::Bass,
            SynthKind::Pad,
            SynthKind::Pluck,
            SynthKind::Vox,
        ] {
            let a = synth_level0(kind, 7, 1.0, 48_000, 120.0);
            let b = synth_level0(kind, 7, 1.0, 48_000, 120.0);
            assert_eq!(a, b);
            assert_eq!(a.len(), 3000);
            assert!(
                a.iter()
                    .all(|p| p[0] <= 0.0 && p[1] >= 0.0 && p[1] <= 1.0 && p[0] >= -1.0)
            );
        }
    }
}
