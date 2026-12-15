//! Capture before decode: the bytes checked against the project are the only
//! bytes the decoder sees. A second pass checks for persistent replacement.
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use rizz_core::{Document, MediaRef};
use rizz_engine::MediaCacheProvider;
use rizz_media::{DecodedBuffer, MediaCache, resample_planar_with_progress};
use rizz_persist::paths::project_dir;

use super::render::Selection;
use super::{CANCEL, Cancel, Error, INVALID, Result, check, limit};

const SOURCE_BYTES: u64 = 96 << 20;
const MAX_FRAMES: u64 = 16_000_000;
const MEMORY: u64 = 256 << 20;
const IO: Error = Error("io", "Expected a readable regular file");
const MISSING: Error = Error("missing_media", "Missing project-relative WAV");
const CHANGED: Error = Error(
    "media_changed",
    "Media no longer matches the saved snapshot",
);
const WAV: Error = Error(
    "unsupported_wav",
    "Expected intact mono/stereo PCM16/24/32 or Float32 WAV matching saved metadata",
);

#[test]
fn odd_pcm24_data_excludes_the_riff_alignment_byte() {
    let mut wav = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\x80\x32\x02\0\x03\0\x18\0data\x03\0\0\0\0\0\x40\0".to_vec();
    let media = MediaRef::new(
        rizz_core::MediaId::new(),
        "one.wav",
        rizz_media::to_hex(&blake3::hash(&wav)),
        1,
        48000,
        1,
    )
    .unwrap();
    let spec = header(&wav, &media).unwrap();
    let decoded = decode(&wav, spec, 48000, &mut || false).unwrap();
    assert_eq!(decoded.channel(0), &[0.5]);
    wav[40] = 4;
    assert!(header(&wav, &media).is_err());
    wav[40] = 3;
    wav.extend([0, 0]);
    wav[4] += 2;
    assert!(header(&wav, &media).is_err());
}

// Restrict the first slice to canonical fmt + data. Check geometry before
// passing even the header to hound (e.g. zero block align or overflowing rate).
pub(super) fn header(bytes: &[u8], media: &MediaRef) -> Result<hound::WavSpec> {
    let word = |i| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let long = |i| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    if bytes.len() < 44
        || &bytes[..4] != b"RIFF"
        || long(4) as usize != bytes.len() - 8
        || &bytes[8..16] != b"WAVEfmt "
        || !matches!((word(20), long(16)), (1 | 3, 16 | 18) | (65534, 40))
    {
        return Err(WAV);
    }
    let data = 20 + long(16) as usize;
    let (channels, rate, align, bits) = (word(22), long(24), word(32), word(34));
    if bytes.len() < data + 8 || &bytes[data..data + 4] != b"data" {
        return Err(WAV);
    }
    // RIFF word padding belongs to the container, not the declared data.
    // Also accept existing writers that end immediately after the final sample.
    let declared = u64::from(long(data + 4));
    let stored = (bytes.len() - data - 8) as u64;
    if (stored != declared && stored != declared + (declared & 1))
        || !(1..=2).contains(&channels)
        || !(8000..=192000).contains(&rate)
        || !matches!(bits, 16 | 24 | 32)
        || align != channels * (bits / 8)
        || long(28) != rate * u32::from(align)
        || media.channels() != channels
        || media.native_rate() != rate
        || media.length_frames() == 0
        || media.length_frames().checked_mul(u64::from(align)) != Some(declared)
    {
        return Err(WAV);
    }
    let reader = hound::WavReader::new(bytes).map_err(|_| WAV)?;
    let spec = reader.spec();
    if spec.bits_per_sample != bits || u64::from(reader.duration()) != media.length_frames() {
        return Err(WAV);
    }
    Ok(spec)
}

fn decode(
    bytes: &[u8],
    spec: hound::WavSpec,
    rate: u32,
    cancel: &mut Cancel<'_>,
) -> Result<DecodedBuffer> {
    check(cancel)?;
    let mut reader = hound::WavReader::new(bytes).map_err(|_| WAV)?;
    let mut planar: Vec<_> = (0..spec.channels)
        .map(|_| Vec::with_capacity(reader.duration() as usize))
        .collect();
    let scale = (1u32 << (spec.bits_per_sample - 1)) as f32;
    for i in 0..reader.duration() {
        if i % 8192 == 0 {
            check(cancel)?;
        }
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
                return Err(WAV);
            }
            channel.push(sample);
        }
    }
    if rate != spec.sample_rate {
        planar = resample_planar_with_progress(&planar, spec.sample_rate, rate, &mut |_| !cancel())
            .map_err(|e| {
                if matches!(e, rizz_media::MediaError::Cancelled) {
                    CANCEL
                } else {
                    WAV
                }
            })?;
    }
    DecodedBuffer::new(planar, rate).ok_or(WAV)
}

pub(super) fn read(path: &Path, remaining: u64, cancel: &mut Cancel<'_>) -> Result<Vec<u8>> {
    check(cancel)?;
    if !path.symlink_metadata().map_err(|_| IO)?.is_file() {
        return Err(IO);
    }
    let mut file = File::open(path).map_err(|_| IO)?;
    let meta = file.metadata().map_err(|_| IO)?;
    if !meta.is_file() {
        return Err(IO);
    }
    if meta.len() > remaining {
        return Err(limit("Source byte budget exceeded"));
    }
    let mut bytes = vec![0; meta.len() as usize];
    for chunk in bytes.chunks_mut(64 * 1024) {
        check(cancel)?;
        file.read_exact(chunk).map_err(|_| IO)?;
    }
    if file.read(&mut [0]).map_err(|_| IO)? != 0 {
        return Err(IO);
    }
    Ok(bytes)
}

fn relative(project: &Path, media: &MediaRef) -> Result<PathBuf> {
    let mut path = project_dir(project);
    let rel = media.path_relative().ok_or(MISSING)?;
    if rel.contains([':', '\\']) || rel.is_empty() {
        return Err(MISSING);
    }
    for part in Path::new(rel).components() {
        let Component::Normal(part) = part else {
            return Err(MISSING);
        };
        path.push(part);
        if fs::symlink_metadata(&path)
            .map_err(|_| MISSING)?
            .is_symlink()
        {
            return Err(MISSING);
        }
    }
    Ok(path)
}

pub(super) struct Snapshot {
    pub id: String,
    pub provider: MediaCacheProvider,
    sources: Vec<(PathBuf, blake3::Hash, u64)>,
}

impl Snapshot {
    pub fn capture(
        project: &Path,
        revision: blake3::Hash,
        doc: &Document,
        selection: &Selection<'_>,
        cancel: &mut Cancel<'_>,
    ) -> Result<Self> {
        let mut identity = blake3::Hasher::new_derive_key("org.rizzdaw.review.snapshot.v1");
        identity.update(revision.as_bytes());
        let mut sources = Vec::new();
        let mut inputs = Vec::new();
        let mut remaining = SOURCE_BYTES;
        let mut memory = selection.reserved_bytes;
        if memory > MEMORY {
            return Err(limit("Exceeded 256 MiB buffer budget"));
        }
        let (mut native, mut converted) = (0, 0);
        for id in rizzdaw_cli::export_media_ids(doc) {
            let media = doc.media().get(&id).ok_or(INVALID)?;
            let path = relative(project, media)?;
            let bytes = read(&path, remaining, cancel)?;
            let hash = blake3::hash(&bytes);
            if hash.to_hex().as_str() != media.content_hash().as_str() {
                return Err(CHANGED);
            }
            identity
                .update(id.as_uuid().as_bytes())
                .update(hash.as_bytes());
            let size = bytes.len() as u64;
            remaining -= size;
            let wav = header(&bytes, media)?;
            let frames = media.length_frames();
            let output =
                (frames * u64::from(selection.rate)).div_ceil(u64::from(media.native_rate()));
            native += frames;
            converted += output;
            memory += size + 4 * u64::from(media.channels()) * (frames + output);
            if native > MAX_FRAMES || converted > MAX_FRAMES || memory > MEMORY {
                return Err(limit(
                    "Exceeded 16M native/converted frames or 256 MiB buffer budget",
                ));
            }
            sources.push((path, hash, size));
            inputs.push((media, bytes, wav));
        }
        let cache = MediaCache::new();
        for (media, bytes, wav) in inputs {
            let audio = decode(&bytes, wav, selection.rate, cancel)?;
            cache.insert(media.id(), Arc::new(audio));
        }
        Ok(Self {
            id: identity.finalize().to_string(),
            provider: cache.into(),
            sources,
        })
    }

    pub fn verify(&self, cancel: &mut Cancel<'_>) -> Result<()> {
        for (path, hash, size) in &self.sources {
            let bytes =
                read(path, *size, cancel).map_err(|e| if e.0 == CANCEL.0 { e } else { CHANGED })?;
            if blake3::hash(&bytes) != *hash {
                return Err(CHANGED);
            }
        }
        Ok(())
    }
}
