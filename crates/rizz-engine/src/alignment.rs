//! Offline reference timing for a pair of short, same-origin audio signals.
//! Not a clock estimate. File access, allocation and analysis belong on a worker.

use std::fmt;
use std::io::{BufReader, Read};
use std::path::Path;

const MIN_FRAMES: usize = 256;
const MAX_RATE: u32 = 192_000;
const SECONDS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Alignment {
    /// Time of the recorded event minus time of the reference event.
    pub lag_frames: i32,
    pub sample_rate: u32,
    /// Absolute normalized correlation at the winning lag, not a probability.
    pub confidence: f64,
    pub inverted: bool,
}

impl Alignment {
    pub fn lag_ms(self) -> f64 {
        f64::from(self.lag_frames) * 1000.0 / f64::from(self.sample_rate)
    }

    /// Absolute placement offset for a take measured with zero prior offset.
    pub fn correction_ms(self) -> f64 {
        -self.lag_ms()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    Unreadable,
    InvalidWav,
    RateMismatch,
    UnsupportedRate,
    TooShort,
    InvalidSample,
    Silence,
    WeakMatch,
    Ambiguous,
    OutOfRange,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unreadable => "Could not open both files. Choose two readable WAV files.",
            Self::InvalidWav => "Use complete mono or stereo WAV files (PCM or 32-bit float).",
            Self::RateMismatch => "The sample rates differ. Export both WAVs at the same rate.",
            Self::UnsupportedRate => "Use a sample rate from 8 to 192 kHz.",
            Self::TooShort => "Use at least 256 frames in each file.",
            Self::InvalidSample => "Invalid audio sample. Try a fresh WAV export.",
            Self::Silence => {
                "Too quiet. Check the levels and put the cue in the first two seconds."
            }
            Self::WeakMatch => "No clear match. Use the same distinct sound in both files.",
            Self::Ambiguous => {
                "Several timings match. Try one sharp hit instead of a loop or tone."
            }
            Self::OutOfRange => {
                "More than 1 second apart. Check that both files start at the same point."
            }
        })
    }
}

/// Compare the first two seconds of each WAV, averaging stereo to mono.
/// Positive lag means the recording arrived late. Never writes either file.
pub fn align_wavs(reference: &Path, recorded: &Path) -> Result<Alignment, Error> {
    let (rate, a) = read_wav(reference)?;
    let (other, b) = read_wav(recorded)?;
    if rate != other {
        return Err(Error::RateMismatch);
    }
    measure(rate, a, b)
}

/// Worker-only equivalent for a live probe. Keep captured audio in memory.
/// As with WAV input, analyze at most the first two seconds of each signal.
pub fn align_mono(rate: u32, reference: &[f32], recorded: &[f32]) -> Result<Alignment, Error> {
    if !(8000..=MAX_RATE).contains(&rate) {
        return Err(Error::UnsupportedRate);
    }
    let samples = |input: &[f32]| {
        input
            .iter()
            .take(SECONDS * rate as usize)
            .map(|&v| {
                if v.is_finite() && v.abs() <= 16. {
                    Ok(f64::from(v))
                } else {
                    Err(Error::InvalidSample)
                }
            })
            .collect::<Result<Vec<_>, _>>()
    };
    measure(rate, samples(reference)?, samples(recorded)?)
}

// A deliberately narrow RIFF reader: cap all header chunks at 64 KiB total,
// avoid full-file decoding and never drop damaged packets (changes the lag).
fn read_wav(path: &Path) -> Result<(u32, Vec<f64>), Error> {
    use Error::InvalidWav;
    let metadata = path.metadata().map_err(|_| Error::Unreadable)?;
    if !metadata.is_file() {
        return Err(Error::Unreadable);
    }
    let mut input = BufReader::new(std::fs::File::open(path).map_err(|_| Error::Unreadable)?);
    let mut riff = [0; 12];
    input.read_exact(&mut riff).map_err(|_| InvalidWav)?;
    let u32_at = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let size = u64::from(u32_at(&riff, 4)) + 8;
    if &riff[..4] != b"RIFF" || &riff[8..] != b"WAVE" || size > metadata.len() {
        return Err(InvalidWav);
    }
    let mut pos = 12u64;
    let mut format = None;
    let bytes = loop {
        let mut chunk = [0; 8];
        input.read_exact(&mut chunk).map_err(|_| InvalidWav)?;
        pos += 8;
        let len = u64::from(u32_at(&chunk, 4));
        if pos + len > size || pos > 65536 {
            return Err(InvalidWav);
        }
        if &chunk[..4] == b"data" {
            break len as usize;
        }
        let padded = len + len % 2;
        if pos + padded > 65536 {
            return Err(InvalidWav);
        }
        let mut data = vec![0; padded as usize];
        input.read_exact(&mut data).map_err(|_| InvalidWav)?;
        pos += padded;
        if &chunk[..4] == b"fmt " {
            if format.is_some() || !matches!(len, 16 | 18 | 40) {
                return Err(InvalidWav);
            }
            format = Some(data);
        }
    };
    let fmt = format.ok_or(InvalidWav)?;
    let field = |i: usize| u16::from_le_bytes([fmt[i], fmt[i + 1]]);
    let (channels, rate, stride, bits) = (field(2), u32_at(&fmt, 4), field(12), field(14));
    if !(8000..=MAX_RATE).contains(&rate) {
        return Err(Error::UnsupportedRate);
    }
    let kind = if field(0) == 0xfffe {
        // WAVE_FORMAT_EXTENSIBLE with PCM or IEEE float subformat GUID.
        if fmt.len() != 40
            || field(16) != 22
            || field(18) != bits
            || fmt[26..] != [0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]
        {
            return Err(InvalidWav);
        }
        field(24)
    } else {
        field(0)
    };
    if !matches!((kind, bits), (1, 8 | 16 | 24 | 32) | (3, 32))
        || !(1..=2).contains(&channels)
        || stride != channels * (bits / 8)
        || !bytes.is_multiple_of(stride as usize)
        || u32_at(&fmt, 8) != rate * u32::from(stride)
    {
        return Err(InvalidWav);
    }
    let frames = (bytes / stride as usize).min(SECONDS * rate as usize);
    let mut data = vec![0; frames * stride as usize];
    input.read_exact(&mut data).map_err(|_| InvalidWav)?;
    let mut mono = Vec::with_capacity(frames);
    for frame in data.chunks_exact(stride as usize) {
        let mut sum = 0.;
        for sample in frame.chunks_exact((bits / 8) as usize) {
            let value = match (kind, sample) {
                (1, &[a]) => (f64::from(a) - 128.) / 128.,
                (1, &[a, b]) => f64::from(i16::from_le_bytes([a, b])) / 32768.,
                (1, &[a, b, c]) => f64::from(i32::from_le_bytes([0, a, b, c])) / 2147483648.,
                (1, &[a, b, c, d]) => f64::from(i32::from_le_bytes([a, b, c, d])) / 2147483648.,
                (3, &[a, b, c, d]) => f64::from(f32::from_le_bytes([a, b, c, d])),
                _ => return Err(InvalidWav),
            };
            if !value.is_finite() || value.abs() > 16. {
                return Err(Error::InvalidSample);
            }
            sum += value;
        }
        mono.push(sum / f64::from(channels));
    }
    Ok((rate, mono))
}

/// A prefix table enables constant-time overlap means and centered energies.
struct Signal {
    samples: Vec<f64>,
    sums: Vec<(f64, f64)>,
}

impl Signal {
    fn new(mut samples: Vec<f64>) -> Result<Self, Error> {
        let len = samples.len();
        if len < MIN_FRAMES {
            return Err(Error::TooShort);
        }
        // Center before the FFT too, so a large DC bias can't swamp the dot products.
        let mean = samples.iter().sum::<f64>() / len as f64;
        let mut sums = Vec::with_capacity(len + 1);
        let (mut sum, mut power) = (0., 0.);
        sums.push((sum, power));
        for x in &mut samples {
            *x -= mean;
            sum += *x;
            power += *x * *x;
            sums.push((sum, power));
        }
        if power < 1e-9 * len as f64 {
            return Err(Error::Silence);
        }
        Ok(Self { samples, sums })
    }

    fn stats(&self, start: usize, len: usize) -> Option<(f64, f64)> {
        let (s, p) = self.sums[start];
        let (end, power) = self.sums[start + len];
        let sum = end - s;
        let energy = power - p - sum * sum / len as f64;
        // Don't let a nearly silent tail produce a perfect normalized match.
        (energy >= self.sums[self.samples.len()].1 * 0.20).then_some((sum, energy))
    }
}

/// In-place radix-2 transform; the inverse is scaled by the caller.
fn transform(buf: &mut [(f64, f64)], direction: f64) {
    let shift = usize::BITS - buf.len().ilog2();
    for i in 0..buf.len() {
        let j = i.reverse_bits() >> shift;
        if i < j {
            buf.swap(i, j);
        }
    }
    let mut width = 2;
    while width <= buf.len() {
        let (sin, cos) = (direction * std::f64::consts::TAU / width as f64).sin_cos();
        for block in buf.chunks_exact_mut(width) {
            let (left, right) = block.split_at_mut(width / 2);
            let (mut re, mut im) = (1., 0.);
            for (a, b) in left.iter_mut().zip(right) {
                let x = b.0 * re - b.1 * im;
                let y = b.0 * im + b.1 * re;
                *b = (a.0 - x, a.1 - y);
                *a = (a.0 + x, a.1 + y);
                (re, im) = (re * cos - im * sin, re * sin + im * cos);
            }
        }
        width *= 2;
    }
}

fn correlations(a: &Signal, b: &Signal) -> Vec<(i32, f64)> {
    let (na, nb) = (a.samples.len(), b.samples.len());
    // Pack reversed reference + i*recording. The imaginary part of their
    // complex self-convolution is twice the linear cross-correlation.
    let size = (na + nb - 1).next_power_of_two();
    let mut buf = vec![(0., 0.); size];
    for (z, &x) in buf.iter_mut().zip(a.samples.iter().rev()) {
        z.0 = x;
    }
    for (z, &x) in buf.iter_mut().zip(&b.samples) {
        z.1 = x;
    }
    transform(&mut buf, -1.);
    for z in &mut buf {
        let (x, y) = *z;
        *z = (x * x - y * y, 2. * x * y);
    }
    transform(&mut buf, 1.);

    let min_overlap = (na.min(nb) / 3).max(128);
    (min_overlap - 1..=na + nb - 1 - min_overlap)
        .filter_map(|i| {
            let lag = i as i32 - (na as i32 - 1);
            let x = (-lag).max(0) as usize;
            let y = lag.max(0) as usize;
            let len = (na - x).min(nb - y);
            let (sa, ea) = a.stats(x, len)?;
            let (sb, eb) = b.stats(y, len)?;
            let dot = buf[i].1 / (2 * size) as f64;
            let score = (dot - sa * sb / len as f64) / (ea * eb).sqrt();
            Some((lag, score.clamp(-1., 1.)))
        })
        .collect()
}

fn measure(rate: u32, reference: Vec<f64>, recorded: Vec<f64>) -> Result<Alignment, Error> {
    let scores = correlations(&Signal::new(reference)?, &Signal::new(recorded)?);
    let &(lag_frames, score) = scores
        .iter()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .ok_or(Error::WeakMatch)?;
    let confidence = score.abs();
    if confidence < 0.55 {
        return Err(Error::WeakMatch);
    }
    // Nearby samples often describe one peak. A competing peak beyond
    // half a millisecond, of either polarity, makes the advice unreliable.
    // Cap the threshold too: a second copy can fall outside the winning
    // overlap, leaving a perfect peak vs ~0.707 for the other timing.
    let competing = (confidence - 0.12).min(0.60);
    if scores
        .iter()
        .any(|&(lag, other)| lag.abs_diff(lag_frames) > rate / 2000 && other.abs() > competing)
    {
        return Err(Error::Ambiguous);
    }
    if lag_frames.unsigned_abs() > rate {
        return Err(Error::OutOfRange);
    }
    Ok(Alignment {
        lag_frames,
        sample_rate: rate,
        confidence,
        inverted: score < 0.,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(mut seed: u32, frames: usize) -> Vec<f64> {
        (0..frames)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                f64::from(seed) / f64::from(u32::MAX) - 0.5
            })
            .collect()
    }

    #[test]
    fn fft_matches_direct_pearson_at_every_eligible_lag() {
        let a = Signal::new(noise(12, 701)).unwrap();
        let b = Signal::new(noise(789, 390)).unwrap();
        let scores = correlations(&a, &b);
        assert!(scores.len() > 750);
        for (lag, score) in scores {
            let pairs: Vec<_> = a
                .samples
                .iter()
                .enumerate()
                .filter_map(|(i, x)| b.samples.get((i as i32 + lag) as usize).map(|y| (*x, *y)))
                .collect();
            let mx = pairs.iter().map(|p| p.0).sum::<f64>() / pairs.len() as f64;
            let my = pairs.iter().map(|p| p.1).sum::<f64>() / pairs.len() as f64;
            let mut dot = 0.;
            let mut xx = 0.;
            let mut yy = 0.;
            for (x, y) in pairs {
                dot += (x - mx) * (y - my);
                xx += (x - mx).powi(2);
                yy += (y - my).powi(2);
            }
            assert!((score - dot / (xx * yy).sqrt()).abs() < 1e-10);
        }
    }

    #[test]
    fn max_window_preserves_single_frame_resolution() {
        let a = noise(375, 384000);
        let mut b = vec![0.; 384000];
        b[1921..].copy_from_slice(&a[..382079]);
        let result = measure(192000, a, b).unwrap();
        assert_eq!(result.lag_frames, 1921);
        assert!((0.999999..=1.).contains(&result.confidence));
    }

    #[test]
    fn noisy_inverted_return_with_gain_dc_echo_and_non_block_delay() {
        let cue = noise(42, 6000);
        let mut a = vec![0.; 48000];
        a[8192..14192].copy_from_slice(&cue);
        let mut b: Vec<_> = noise(94, 51000)
            .into_iter()
            .map(|x| x * 0.01 + 0.14)
            .collect();
        for (i, x) in cue.iter().enumerate() {
            b[8192 + 1111 + i] -= x * 0.22;
            b[8192 + 1111 + 317 + i] += x * 0.06;
        }
        let result = measure(48000, a.clone(), b.clone()).unwrap();
        assert_eq!(result.lag_frames, 1111);
        assert!((result.correction_ms() + 23.145833333).abs() < 1e-8);
        assert!(result.inverted && (0.94..0.98).contains(&result.confidence));
        let reverse = measure(48000, b, a).unwrap();
        assert_eq!(reverse.lag_frames, -1111);
        assert!((reverse.confidence - result.confidence).abs() < 1e-9);
    }

    #[test]
    fn isolated_hit_at_zero_and_both_manual_limits() {
        let hit = |frame| {
            let mut x = vec![0.; 16000];
            x[frame] = 1.;
            x
        };
        for (a, b, ms) in [(0, 0, 0.), (0, 8000, -1000.), (15999, 7999, 1000.)] {
            let result = measure(8000, hit(a), hit(b)).unwrap();
            assert_eq!(result.correction_ms(), ms);
            assert!(!result.inverted && result.confidence > 0.99999);
        }
        assert_eq!(measure(8000, hit(0), hit(8001)), Err(Error::OutOfRange));
    }

    #[test]
    fn refuses_quiet_unrelated_repeating_and_competing_delays() {
        let a = noise(1, 4096);
        for flat in [0., 0.45] {
            assert_eq!(
                measure(44100, a.clone(), vec![flat; 4096]),
                Err(Error::Silence)
            );
        }
        assert_eq!(measure(44100, a, noise(17, 4096)), Err(Error::WeakMatch));
        let sine: Vec<_> = (0..4096).map(|i| (f64::from(i) * 0.12).sin()).collect();
        assert_eq!(measure(44100, sine.clone(), sine), Err(Error::Ambiguous));
        let mut a = vec![0.; 4096];
        a[512] = 0.7;
        let mut b = a.clone();
        b[1536] = -0.7;
        assert_eq!(measure(44100, a, b), Err(Error::Ambiguous));
    }
}
