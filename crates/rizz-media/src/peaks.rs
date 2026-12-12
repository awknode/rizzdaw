//! Waveform min/max peak pyramids and the `.rizzpeaks` disk cache
//! (R-MEDIA-03, SPEC §5.4).
//!
//! # Pyramid
//! Level 0 holds one min/max pair per [`BASE_SAMPLES_PER_PAIR`] (64) samples
//! of each channel. Each higher level halves the resolution (pair `j` of level
//! `k+1` merges pairs `2j` and `2j+1` of level `k`). Levels are added until a
//! level holds at most [`MAX_TOP_LEVEL_PAIRS`] (1024) pairs; that level is the
//! last one. Values are stored as `i16`, scaled from float by
//! `round(clamp(x, -1, 1) * 32767)`.
//!
//! # `.rizzpeaks` layout (version 1, all integers little-endian)
//! ```text
//! offset size  field
//! 0      8     magic "RIZZPEAK"
//! 8      4     version (u32) = 1
//! 12     32    source BLAKE3 hash (raw bytes)
//! 44     2     channel count (u16)
//! 46     4     base samples per pair (u32) = 64
//! 50     4     level count (u32)
//! 54     ...   levels, in order 0..level_count:
//!                pair count (u64), then pair_count × channels × 2 i16 values,
//!                interleaved as [pair][channel][min, max]
//! ```
//! A file whose any header field mismatches the expected values, whose level
//! structure does not follow the pyramid rule, or which has trailing or
//! missing bytes is rejected and regenerated (§5.4).

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::buffer::DecodedBuffer;
use crate::error::MediaError;

/// File magic (§5.4).
pub const PEAKS_MAGIC: &[u8; 8] = b"RIZZPEAK";
/// Current `.rizzpeaks` version.
pub const PEAKS_VERSION: u32 = 1;
/// Samples per min/max pair at level 0 (R-MEDIA-03).
pub const BASE_SAMPLES_PER_PAIR: u32 = 64;
/// The top level holds at most this many pairs (R-MEDIA-03).
pub const MAX_TOP_LEVEL_PAIRS: usize = 1024;
/// File extension (without dot).
pub const PEAKS_EXTENSION: &str = "rizzpeaks";

const HEADER_LEN: usize = 54;

/// Converts a float sample to the stored `i16` representation.
#[must_use]
pub fn quantize_peak(x: f32) -> i16 {
    let x = if x.is_nan() { 0.0 } else { x };
    (x.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

/// Converts a stored `i16` back to float.
#[must_use]
pub fn dequantize_peak(v: i16) -> f32 {
    f32::from(v) / 32767.0
}

/// Pair counts for every level of a pyramid over `frames` samples.
#[must_use]
pub fn level_pair_counts(frames: u64) -> Vec<u64> {
    let mut counts = vec![frames.div_ceil(u64::from(BASE_SAMPLES_PER_PAIR))];
    while let Some(&last) = counts.last() {
        if last <= MAX_TOP_LEVEL_PAIRS as u64 {
            break;
        }
        counts.push(last.div_ceil(2));
    }
    counts
}

/// One level of a pyramid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeakLevel {
    samples_per_pair: u64,
    pairs: usize,
    channels: usize,
    /// `[pair][channel][min, max]`.
    data: Vec<i16>,
}

impl PeakLevel {
    /// Source samples covered by one pair (64 · 2^level).
    #[must_use]
    pub fn samples_per_pair(&self) -> u64 {
        self.samples_per_pair
    }
    /// Number of pairs per channel.
    #[must_use]
    pub fn pairs(&self) -> usize {
        self.pairs
    }
    /// Raw `(min, max)` of `pair` in `channel`.
    #[must_use]
    pub fn raw(&self, channel: usize, pair: usize) -> Option<(i16, i16)> {
        if channel >= self.channels || pair >= self.pairs {
            return None;
        }
        let i = (pair * self.channels + channel) * 2;
        Some((self.data[i], self.data[i + 1]))
    }
    /// `(min, max)` of `pair` in `channel` as floats.
    #[must_use]
    pub fn min_max(&self, channel: usize, pair: usize) -> Option<(f32, f32)> {
        self.raw(channel, pair)
            .map(|(lo, hi)| (dequantize_peak(lo), dequantize_peak(hi)))
    }
    /// The raw interleaved data, `[pair][channel][min, max]`.
    #[must_use]
    pub fn data(&self) -> &[i16] {
        &self.data
    }
}

/// A min/max peak pyramid (R-MEDIA-03).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeakPyramid {
    channels: u16,
    frames: u64,
    levels: Vec<PeakLevel>,
}

impl PeakPyramid {
    /// Builds a pyramid from planar channels of equal length.
    ///
    /// Returns `None` if there are no channels, more than `u16::MAX`, or the
    /// lengths differ.
    #[must_use]
    pub fn build(channels: &[&[f32]]) -> Option<Self> {
        let frames = channels.first()?.len();
        if channels.len() > usize::from(u16::MAX) || channels.iter().any(|c| c.len() != frames) {
            return None;
        }
        let nch = channels.len();
        let base = BASE_SAMPLES_PER_PAIR as usize;
        let counts = level_pair_counts(frames as u64);
        let pairs0 = counts[0] as usize;
        let mut data = Vec::with_capacity(pairs0 * nch * 2);
        for p in 0..pairs0 {
            let start = p * base;
            let end = (start + base).min(frames);
            for ch in channels {
                let mut lo = f32::INFINITY;
                let mut hi = f32::NEG_INFINITY;
                for &s in &ch[start..end] {
                    lo = lo.min(s);
                    hi = hi.max(s);
                }
                data.push(quantize_peak(lo));
                data.push(quantize_peak(hi));
            }
        }
        let mut levels = vec![PeakLevel {
            samples_per_pair: u64::from(BASE_SAMPLES_PER_PAIR),
            pairs: pairs0,
            channels: nch,
            data,
        }];
        for &count in &counts[1..] {
            let prev = levels.last().unwrap_or_else(|| unreachable!());
            let pairs = count as usize;
            let mut data = Vec::with_capacity(pairs * nch * 2);
            for p in 0..pairs {
                for c in 0..nch {
                    let (lo_a, hi_a) = prev.raw(c, 2 * p).unwrap_or((i16::MAX, i16::MIN));
                    let (lo_b, hi_b) = prev.raw(c, 2 * p + 1).unwrap_or((lo_a, hi_a));
                    data.push(lo_a.min(lo_b));
                    data.push(hi_a.max(hi_b));
                }
            }
            levels.push(PeakLevel {
                samples_per_pair: prev.samples_per_pair * 2,
                pairs,
                channels: nch,
                data,
            });
        }
        Some(Self {
            channels: nch as u16,
            frames: frames as u64,
            levels,
        })
    }

    /// Builds a pyramid from a decoded buffer.
    #[must_use]
    pub fn from_buffer(buffer: &DecodedBuffer) -> Self {
        let chans: Vec<&[f32]> = buffer.channels().iter().map(|c| &c[..]).collect();
        // A DecodedBuffer always has ≥ 1 channel of equal length.
        Self::build(&chans).unwrap_or_else(|| unreachable!("DecodedBuffer invariants"))
    }

    /// Channel count.
    #[must_use]
    pub fn channels(&self) -> u16 {
        self.channels
    }
    /// Approximate source length in frames (`pairs(level 0) × 64` when loaded
    /// from disk; exact when built).
    #[must_use]
    pub fn frames(&self) -> u64 {
        self.frames
    }
    /// Number of levels (≥ 1).
    #[must_use]
    pub fn num_levels(&self) -> usize {
        self.levels.len()
    }
    /// Level `index`, if present.
    #[must_use]
    pub fn level(&self, index: usize) -> Option<&PeakLevel> {
        self.levels.get(index)
    }
    /// All levels, finest first.
    #[must_use]
    pub fn levels(&self) -> &[PeakLevel] {
        &self.levels
    }

    /// The level to draw at `samples_per_pixel`: the coarsest level whose
    /// resolution is not coarser than one pair per pixel (R-MEDIA-03). Zoomed
    /// in beyond level 0 returns level 0.
    #[must_use]
    pub fn level_for_samples_per_pixel(&self, samples_per_pixel: f64) -> usize {
        let mut best = 0;
        for (i, l) in self.levels.iter().enumerate() {
            if l.samples_per_pair as f64 <= samples_per_pixel {
                best = i;
            }
        }
        best
    }

    /// Serializes to the `.rizzpeaks` format (§5.4) for source `hash`.
    #[must_use]
    pub fn to_bytes(&self, hash: &blake3::Hash) -> Vec<u8> {
        let body: usize = self.levels.iter().map(|l| 8 + l.data.len() * 2).sum();
        let mut out = Vec::with_capacity(HEADER_LEN + body);
        out.extend_from_slice(PEAKS_MAGIC);
        out.extend_from_slice(&PEAKS_VERSION.to_le_bytes());
        out.extend_from_slice(hash.as_bytes());
        out.extend_from_slice(&self.channels.to_le_bytes());
        out.extend_from_slice(&BASE_SAMPLES_PER_PAIR.to_le_bytes());
        out.extend_from_slice(&(self.levels.len() as u32).to_le_bytes());
        for l in &self.levels {
            out.extend_from_slice(&(l.pairs as u64).to_le_bytes());
            for v in &l.data {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        out
    }

    /// Parses `.rizzpeaks` bytes, validating every field against `expected`.
    ///
    /// # Errors
    /// [`MediaError::PeaksInvalid`] with the first mismatching field.
    pub fn from_bytes(bytes: &[u8], expected: &PeaksKey) -> Result<Self, MediaError> {
        let bad = |m: &str| MediaError::PeaksInvalid(m.to_owned());
        if bytes.len() < HEADER_LEN {
            return Err(bad("file too short"));
        }
        if &bytes[0..8] != PEAKS_MAGIC {
            return Err(bad("bad magic"));
        }
        let u32_at =
            |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
        if u32_at(8) != PEAKS_VERSION {
            return Err(bad("version mismatch"));
        }
        if &bytes[12..44] != expected.hash.as_bytes() {
            return Err(bad("source hash mismatch"));
        }
        let channels = u16::from_le_bytes([bytes[44], bytes[45]]);
        if channels != expected.channels || channels == 0 {
            return Err(bad("channel count mismatch"));
        }
        if u32_at(46) != BASE_SAMPLES_PER_PAIR {
            return Err(bad("base samples per pair mismatch"));
        }
        let level_count = u32_at(50) as usize;
        let mut pos = HEADER_LEN;
        let nch = usize::from(channels);
        let mut levels: Vec<PeakLevel> = Vec::with_capacity(level_count.min(64));
        for i in 0..level_count {
            let Some(head) = bytes.get(pos..pos + 8) else {
                return Err(bad("truncated level header"));
            };
            let pairs = u64::from_le_bytes(head.try_into().unwrap_or([0; 8]));
            pos += 8;
            if let Some(prev) = levels.last()
                && pairs != (prev.pairs as u64).div_ceil(2)
            {
                return Err(bad("level structure mismatch"));
            }
            let n = usize::try_from(pairs)
                .ok()
                .and_then(|p| p.checked_mul(nch * 4))
                .ok_or_else(|| bad("level too large"))?;
            let Some(raw) = bytes.get(pos..pos + n) else {
                return Err(bad("truncated level data"));
            };
            pos += n;
            let data = raw
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b))
                .collect();
            levels.push(PeakLevel {
                samples_per_pair: u64::from(BASE_SAMPLES_PER_PAIR) << i.min(63),
                pairs: pairs as usize,
                channels: nch,
                data,
            });
        }
        if pos != bytes.len() {
            return Err(bad("trailing bytes"));
        }
        let Some(first) = levels.first() else {
            return Err(bad("no levels"));
        };
        let frames_hint = first.pairs as u64 * u64::from(BASE_SAMPLES_PER_PAIR);
        let expected_counts = match expected.frames {
            Some(f) => level_pair_counts(f),
            None => level_pair_counts(frames_hint),
        };
        let actual_counts: Vec<u64> = levels.iter().map(|l| l.pairs as u64).collect();
        if actual_counts != expected_counts {
            return Err(bad("level count mismatch"));
        }
        Ok(Self {
            channels,
            frames: expected.frames.unwrap_or(frames_hint),
            levels,
        })
    }
}

/// What a `.rizzpeaks` file must match to be reused (§5.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeaksKey {
    /// BLAKE3 hash of the source file.
    pub hash: blake3::Hash,
    /// Channel count of the decoded source (after the channel policy).
    pub channels: u16,
    /// Source length in frames, if known; checked against the level sizes.
    pub frames: Option<u64>,
}

/// Path of the peak file for `hash` inside `cache_dir`:
/// `<cache_dir>/<blake3 hex>.rizzpeaks` (R-MEDIA-03).
#[must_use]
pub fn peaks_path(cache_dir: &Path, hash: &blake3::Hash) -> PathBuf {
    cache_dir.join(format!("{}.{PEAKS_EXTENSION}", hash.to_hex()))
}

/// Writes a pyramid atomically (temporary file then rename) to
/// [`peaks_path`], creating `cache_dir` if needed. Returns the final path.
///
/// # Errors
/// I/O errors.
pub fn write_peaks(
    cache_dir: &Path,
    hash: &blake3::Hash,
    pyramid: &PeakPyramid,
) -> io::Result<PathBuf> {
    fs::create_dir_all(cache_dir)?;
    let path = peaks_path(cache_dir, hash);
    let tmp = path.with_extension(format!(
        "{PEAKS_EXTENSION}.tmp-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&pyramid.to_bytes(hash))?;
        f.sync_all()?;
    }
    if let Err(e) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(path)
}

/// Reads and validates the peak file for `expected.hash` in `cache_dir`.
///
/// # Errors
/// [`MediaError::Io`] if missing/unreadable; [`MediaError::PeaksInvalid`] if
/// any field mismatches.
pub fn read_peaks(cache_dir: &Path, expected: &PeaksKey) -> Result<PeakPyramid, MediaError> {
    let bytes = fs::read(peaks_path(cache_dir, &expected.hash))?;
    PeakPyramid::from_bytes(&bytes, expected)
}

/// Where a pyramid came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeaksOrigin {
    /// Loaded from a valid `.rizzpeaks` file.
    Disk,
    /// Computed (and written to disk, if possible).
    Built,
}

/// Disk-backed peak cache rooted at a caller-supplied directory
/// (normally `%LOCALAPPDATA%\RizzDAW\cache\peaks`), with instrumentation
/// counters (R-MEDIA-03).
#[derive(Debug)]
pub struct PeakCache {
    dir: PathBuf,
    builds: AtomicU64,
    disk_hits: AtomicU64,
}

impl PeakCache {
    /// Creates a cache rooted at `dir` (created lazily on first write).
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            builds: AtomicU64::new(0),
            disk_hits: AtomicU64::new(0),
        }
    }

    /// The cache directory.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Number of pyramids computed by this cache.
    #[must_use]
    pub fn build_count(&self) -> u64 {
        self.builds.load(Ordering::Relaxed)
    }

    /// Number of pyramids served from disk.
    #[must_use]
    pub fn disk_hit_count(&self) -> u64 {
        self.disk_hits.load(Ordering::Relaxed)
    }

    /// Returns the pyramid for `buffer` (source hash `hash`): reuses a valid
    /// `.rizzpeaks` file, otherwise builds it and writes the file. A failed
    /// write is logged and does not fail the call.
    pub fn get_or_build(
        &self,
        hash: &blake3::Hash,
        buffer: &DecodedBuffer,
    ) -> (Arc<PeakPyramid>, PeaksOrigin) {
        let key = PeaksKey {
            hash: *hash,
            channels: buffer.num_channels() as u16,
            frames: Some(buffer.frames() as u64),
        };
        match read_peaks(&self.dir, &key) {
            Ok(p) => {
                self.disk_hits.fetch_add(1, Ordering::Relaxed);
                return (Arc::new(p), PeaksOrigin::Disk);
            }
            Err(MediaError::Io(e)) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => tracing::info!(error = %e, "regenerating peak cache file"),
        }
        let p = PeakPyramid::from_buffer(buffer);
        self.builds.fetch_add(1, Ordering::Relaxed);
        if let Err(e) = write_peaks(&self.dir, hash, &p) {
            tracing::warn!(error = %e, dir = %self.dir.display(), "could not write peak cache file");
        }
        (Arc::new(p), PeaksOrigin::Built)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_counts_follow_rule() {
        assert_eq!(level_pair_counts(0), vec![0]);
        assert_eq!(level_pair_counts(1), vec![1]);
        assert_eq!(level_pair_counts(64 * 1024), vec![1024]);
        assert_eq!(level_pair_counts(64 * 1024 + 1), vec![1025, 513]);
        assert_eq!(level_pair_counts(64 * 4096), vec![4096, 2048, 1024]);
    }

    #[test]
    fn quantization() {
        assert_eq!(quantize_peak(1.0), 32767);
        assert_eq!(quantize_peak(-1.0), -32767);
        assert_eq!(quantize_peak(2.0), 32767);
        assert_eq!(quantize_peak(0.0), 0);
        assert_eq!(quantize_peak(f32::NAN), 0);
    }
}
