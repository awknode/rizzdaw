//! Strict resident subset for the experimental export worker. A scan that
//! selects fallback did not verify the file. As in review/media, decode only
//! the captured bytes and require a complete canonical fmt + data WAV.
use std::fs::File;
use std::io::Read;
use std::path::Path;

use rizz_core::MediaRef;
use rizz_media::{DecodedBuffer, resample_planar};

type Result<T> = std::result::Result<T, &'static str>;
const LIMIT: &str = "resident fallback exceeds 256 MiB buffer budget";
const WAV: &str =
    "unsupported or incomplete WAV (expected mono/stereo PCM16/24/32 or float32, fmt + data)";
const IO: &str = "could not capture complete WAV";
const NONFINITE: &str = "non-finite WAV or resampled sample";

pub(super) struct Budget {
    remaining: u64,
}

impl Budget {
    pub(super) fn new() -> Self {
        // Imports are serial. Reserve scratch once for the scan, hash, and
        // rizz-media's 256x256 sinc table, filter construction, delay and two
        // output chunks (1024 input frames, at most 48x, two f32 channels).
        Self {
            remaining: (256 - 8) << 20,
        }
    }

    fn charge(&mut self, bytes: u64) -> Result<()> {
        self.remaining = self.remaining.checked_sub(bytes).ok_or(LIMIT)?;
        Ok(())
    }

    pub(super) fn decode(
        &mut self,
        path: &Path,
        media: &MediaRef,
        hash: blake3::Hash,
        rate: u32,
    ) -> Result<DecodedBuffer> {
        let mut file = File::open(path).map_err(|_| IO)?;
        let meta = file.metadata().map_err(|_| IO)?;
        if !meta.is_file() {
            return Err(IO);
        }
        self.charge(meta.len())?;
        let mut bytes = vec![0; meta.len() as usize];
        file.read_exact(&mut bytes).map_err(|_| IO)?;
        if file.read(&mut [0]).map_err(|_| IO)? != 0 || blake3::hash(&bytes) != hash {
            return Err("source changed or hash mismatch");
        }
        self.decode_snapshot(&bytes, media, rate)
    }

    fn decode_snapshot(
        &mut self,
        bytes: &[u8],
        media: &MediaRef,
        rate: u32,
    ) -> Result<DecodedBuffer> {
        let mut reader = checked_reader(bytes)?;
        let spec = reader.spec();
        let frames = u64::from(reader.duration());
        if spec.channels != media.channels()
            || spec.sample_rate != media.native_rate()
            || frames != media.length_frames()
        {
            return Err("WAV metadata differs from project channels, rate or frame count");
        }
        if !(8000..=384000).contains(&rate) {
            return Err("unsupported fallback output rate");
        }
        // Bounds derive from the checked WAV (u32 duration, at most stereo).
        // Charge cumulatively even for released inputs. Allow a second copy
        // of converted planes while shrinking them into DecodedBuffer boxes.
        let converted = (frames * u64::from(rate)).div_ceil(u64::from(spec.sample_rate));
        let stride = 4 * u64::from(spec.channels);
        self.charge(frames * stride)?;
        if rate != spec.sample_rate {
            self.charge(2 * converted * stride)?;
        }
        let mut planar: Vec<_> = (0..spec.channels)
            .map(|_| Vec::with_capacity(frames as usize))
            .collect();
        let scale = (1u32 << (spec.bits_per_sample - 1)) as f32;
        for _ in 0..frames {
            for channel in &mut planar {
                let sample = match spec.sample_format {
                    hound::SampleFormat::Float => reader
                        .samples::<f32>()
                        .next()
                        .ok_or(WAV)?
                        .map_err(|_| WAV)?,
                    hound::SampleFormat::Int => {
                        reader
                            .samples::<i32>()
                            .next()
                            .ok_or(WAV)?
                            .map_err(|_| WAV)? as f32
                            / scale
                    }
                };
                if !sample.is_finite() {
                    return Err(NONFINITE);
                }
                channel.push(sample);
            }
        }
        if rate != spec.sample_rate {
            planar = resample_planar(&planar, spec.sample_rate, rate)
                .map_err(|_| "resampling failed")?;
            if planar.iter().flatten().any(|v| !v.is_finite()) {
                return Err(NONFINITE);
            }
        }
        let audio = DecodedBuffer::new(planar, rate).ok_or(WAV)?;
        if audio.frames() as u64 != converted || audio.num_channels() != usize::from(spec.channels)
        {
            return Err("incomplete resident fallback");
        }
        Ok(audio)
    }
}

// Check geometry before invoking hound. In particular the data size must
// account for every byte other than an optional odd-length RIFF pad.
fn checked_reader(bytes: &[u8]) -> Result<hound::WavReader<&[u8]>> {
    let word = |i| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let long = |i| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    if bytes.len() < 44
        || &bytes[..4] != b"RIFF"
        || long(4) as usize != bytes.len() - 8
        || &bytes[8..16] != b"WAVEfmt "
    {
        return Err(WAV);
    }
    let (channels, rate, align, bits) = (word(22), long(24), word(32), word(34));
    let tag = match (word(20), long(16)) {
        (tag @ (1 | 3), 16) => tag,
        (tag @ (1 | 3), 18) if word(36) == 0 => tag,
        (65534, 40)
            if bytes.len() >= 68
                && word(36) == 22
                && word(38) == bits
                && matches!((channels, long(40)), (_, 0) | (1, 1 | 4) | (2, 3))
                && bytes[46..60] == [0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113] =>
        {
            word(44)
        }
        _ => return Err(WAV),
    };
    let data = 20 + long(16) as usize;
    if !matches!((tag, bits), (1, 16 | 24 | 32) | (3, 32))
        || !(1..=2).contains(&channels)
        || !(8000..=384000).contains(&rate)
        || align != channels * (bits / 8)
        || long(28) != rate * u32::from(align)
        || bytes.len() < data + 8
        || &bytes[data..data + 4] != b"data"
    {
        return Err(WAV);
    }
    let size = u64::from(long(data + 4));
    let stored = (bytes.len() - data - 8) as u64;
    if size == 0
        || !size.is_multiple_of(u64::from(align))
        || (stored != size && stored != size + (size & 1))
    {
        return Err(WAV);
    }
    let reader = hound::WavReader::new(bytes).map_err(|_| WAV)?;
    if reader.spec().bits_per_sample != bits
        || u64::from(reader.duration()) * u64::from(align) != size
    {
        return Err(WAV);
    }
    Ok(reader)
}

#[test]
fn cumulative_limit_includes_scratch_and_resampling_before_decode() {
    // Exercise the real budget boundary without allocating a large buffer.
    let mut budget = Budget::new();
    budget.charge(247 << 20).unwrap();
    let bytes = rizz_fixtures::wav_bytes(&[vec![0.5; 8192]], 8000, rizz_fixtures::WavFormat::Int16)
        .unwrap();
    let media = MediaRef::new(
        rizz_core::MediaId::new(),
        "input.wav",
        rizz_media::to_hex(&blake3::hash(&bytes)),
        1,
        8000,
        8192,
    )
    .unwrap();
    // Only 1 MiB remains after serial scratch; native PCM fits but the
    // 393,216-frame output alone requires 1.5 MiB.
    budget.charge(bytes.len() as u64).unwrap();
    assert_eq!(budget.decode_snapshot(&bytes, &media, 384000), Err(LIMIT));
    assert_eq!(budget.charge(u64::MAX), Err(LIMIT));
}
