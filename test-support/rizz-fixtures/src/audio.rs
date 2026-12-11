//! Synthetic signal generators and WAV writers (R-MEDIA-01 verification).
//!
//! Signals are mono `Vec<f32>` in the nominal range `[-1.0, 1.0]`. Writers
//! take planar channel data (`&[Vec<f32>]`, one `Vec` per channel, equal
//! lengths).

use std::f64::consts::TAU;
use std::io::{self, Cursor, Write};
use std::path::Path;

/// A sine wave of `freq_hz` at `amplitude`, starting at phase zero.
#[must_use]
pub fn sine(freq_hz: f64, amplitude: f32, sample_rate: u32, frames: usize) -> Vec<f32> {
    let rate = f64::from(sample_rate);
    (0..frames)
        .map(|n| (f64::from(amplitude) * (TAU * freq_hz * n as f64 / rate).sin()) as f32)
        .collect()
}

/// Silence with a single sample of `amplitude` at index `at` (ignored if out of range).
#[must_use]
pub fn impulse(frames: usize, at: usize, amplitude: f32) -> Vec<f32> {
    let mut v = vec![0.0; frames];
    if let Some(s) = v.get_mut(at) {
        *s = amplitude;
    }
    v
}

/// A constant (DC) signal.
#[must_use]
pub fn dc(level: f32, frames: usize) -> Vec<f32> {
    vec![level; frames]
}

/// Deterministic uniform white noise in `[-amplitude, amplitude]` (xorshift64*).
/// The same `seed` always yields the same signal.
#[must_use]
pub fn noise(seed: u64, amplitude: f32, frames: usize) -> Vec<f32> {
    let mut state = seed ^ 0x9E37_79B9_7F4A_7C15;
    if state == 0 {
        state = 1;
    }
    (0..frames)
        .map(|_| {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            let r = state.wrapping_mul(0x2545_F491_4F6C_DD1D);
            // Top 24 bits -> [0, 1) -> [-1, 1).
            let u = (r >> 40) as f32 / (1u64 << 24) as f32;
            (u * 2.0 - 1.0) * amplitude
        })
        .collect()
}

/// WAV sample encodings required by R-MEDIA-01.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WavFormat {
    /// 16-bit signed integer PCM.
    Int16,
    /// 24-bit signed integer PCM.
    Int24,
    /// 32-bit signed integer PCM.
    Int32,
    /// 32-bit IEEE float.
    Float32,
    /// 64-bit IEEE float.
    Float64,
}

impl WavFormat {
    /// All variants, for exhaustive tests.
    pub const ALL: [WavFormat; 5] = [
        WavFormat::Int16,
        WavFormat::Int24,
        WavFormat::Int32,
        WavFormat::Float32,
        WavFormat::Float64,
    ];

    /// Bits per sample.
    #[must_use]
    pub fn bits(self) -> u16 {
        match self {
            WavFormat::Int16 => 16,
            WavFormat::Int24 => 24,
            WavFormat::Int32 | WavFormat::Float32 => 32,
            WavFormat::Float64 => 64,
        }
    }

    /// Full-scale value for integer formats (`2^(bits-1) - 1`), `None` for float.
    #[must_use]
    pub fn int_full_scale(self) -> Option<f64> {
        match self {
            WavFormat::Int16 | WavFormat::Int24 | WavFormat::Int32 => {
                Some(f64::from((1u32 << (self.bits() - 1)) - 1))
            }
            _ => None,
        }
    }
}

/// Quantizes `x` to a signed integer of `bits` bits (clamped, rounded).
#[must_use]
pub fn quantize(x: f32, bits: u16) -> i32 {
    let full = f64::from((1u32 << (bits - 1)) - 1);
    let v = (f64::from(x).clamp(-1.0, 1.0) * full).round();
    v as i32
}

fn check_planar(channels: &[Vec<f32>]) -> io::Result<usize> {
    let Some(first) = channels.first() else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "no channels"));
    };
    if channels.iter().any(|c| c.len() != first.len()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "channels have different lengths",
        ));
    }
    Ok(first.len())
}

/// Encodes planar audio as a complete WAV file in memory.
///
/// # Errors
/// Invalid input (no channels or unequal lengths) or an encoder error.
pub fn wav_bytes(
    channels: &[Vec<f32>],
    sample_rate: u32,
    format: WavFormat,
) -> io::Result<Vec<u8>> {
    let frames = check_planar(channels)?;
    if format == WavFormat::Float64 {
        return Ok(wav_f64_bytes(channels, frames, sample_rate));
    }
    let spec = hound::WavSpec {
        channels: channels.len() as u16,
        sample_rate,
        bits_per_sample: format.bits(),
        sample_format: if format == WavFormat::Float32 {
            hound::SampleFormat::Float
        } else {
            hound::SampleFormat::Int
        },
    };
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut w = hound::WavWriter::new(&mut cursor, spec).map_err(io::Error::other)?;
        for n in 0..frames {
            for ch in channels {
                let s = ch[n];
                match format {
                    WavFormat::Float32 => w.write_sample(s),
                    WavFormat::Int16 => w.write_sample(quantize(s, 16) as i16),
                    _ => w.write_sample(quantize(s, format.bits())),
                }
                .map_err(io::Error::other)?;
            }
        }
        w.finalize().map_err(io::Error::other)?;
    }
    Ok(cursor.into_inner())
}

/// Hand-written 64-bit float WAV (hound only writes 32-bit float).
/// Uses `WAVE_FORMAT_IEEE_FLOAT` (3) with a `fact` chunk.
fn wav_f64_bytes(channels: &[Vec<f32>], frames: usize, sample_rate: u32) -> Vec<u8> {
    let nch = channels.len() as u16;
    let block_align = nch * 8;
    let data_len = (frames * usize::from(block_align)) as u32;
    let mut out = Vec::with_capacity(data_len as usize + 64);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(4 + (8 + 18) + (8 + 4) + 8 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&18u32.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes());
    out.extend_from_slice(&nch.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * u32::from(block_align)).to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&64u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // cbSize
    out.extend_from_slice(b"fact");
    out.extend_from_slice(&4u32.to_le_bytes());
    out.extend_from_slice(&(frames as u32).to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for n in 0..frames {
        for ch in channels {
            out.extend_from_slice(&f64::from(ch[n]).to_le_bytes());
        }
    }
    out
}

/// Writes planar audio to a WAV file at `path`.
///
/// # Errors
/// See [`wav_bytes`]; plus file I/O errors.
pub fn write_wav(
    path: &Path,
    channels: &[Vec<f32>],
    sample_rate: u32,
    format: WavFormat,
) -> io::Result<()> {
    let bytes = wav_bytes(channels, sample_rate, format)?;
    let mut f = std::fs::File::create(path)?;
    f.write_all(&bytes)?;
    f.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_values() {
        let s = sine(1000.0, 0.5, 4000, 4);
        assert!((s[0]).abs() < 1e-7);
        assert!((s[1] - 0.5).abs() < 1e-6);
        assert!((s[2]).abs() < 1e-6);
        assert!((s[3] + 0.5).abs() < 1e-6);
    }

    #[test]
    fn impulse_dc_noise() {
        assert_eq!(impulse(4, 2, 0.9), vec![0.0, 0.0, 0.9, 0.0]);
        assert_eq!(impulse(2, 5, 1.0), vec![0.0, 0.0]);
        assert_eq!(dc(0.25, 3), vec![0.25; 3]);
        let a = noise(7, 0.5, 1000);
        assert_eq!(a, noise(7, 0.5, 1000));
        assert_ne!(a, noise(8, 0.5, 1000));
        assert!(a.iter().all(|x| x.abs() <= 0.5));
        let mean: f32 = a.iter().sum::<f32>() / 1000.0;
        assert!(mean.abs() < 0.05);
    }

    #[test]
    fn quantize_full_scale() {
        assert_eq!(quantize(1.0, 16), 32767);
        assert_eq!(quantize(-1.0, 16), -32767);
        assert_eq!(quantize(2.0, 24), 8_388_607);
        assert_eq!(quantize(0.5, 16), 16384);
    }

    #[test]
    fn wav_headers() {
        let ch = vec![dc(0.5, 10), dc(-0.5, 10)];
        for f in WavFormat::ALL {
            let b = wav_bytes(&ch, 48_000, f).unwrap();
            assert_eq!(&b[0..4], b"RIFF");
            assert_eq!(&b[8..12], b"WAVE");
            let riff_len = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
            assert_eq!(riff_len + 8, b.len(), "{f:?}");
            assert!(b.len() >= 10 * 2 * usize::from(f.bits() / 8));
        }
        assert!(wav_bytes(&[], 48_000, WavFormat::Int16).is_err());
        assert!(wav_bytes(&[vec![0.0], vec![]], 48_000, WavFormat::Int16).is_err());
    }
}
