//! Decoding audio files to planar `f32` with symphonia (R-MEDIA-01, D-6).
//!
//! Supported: WAV (16/24/32-bit integer, 32/64-bit float), FLAC, MP3, and
//! OGG Vorbis. Channel policy: mono and stereo are kept as is; files with
//! more than two channels keep the first two and record a
//! [`MediaWarning::ChannelsDropped`] warning.

use std::fs::File;
use std::io::{BufReader, Cursor, ErrorKind, Read, Seek};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

use crate::buffer::DecodedBuffer;
use crate::error::MediaError;

/// Maximum channels kept by the channel policy.
pub const MAX_CHANNELS: usize = 2;

/// Non-fatal conditions found while decoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaWarning {
    /// The file had more than two channels; only the first two were kept.
    ChannelsDropped {
        /// Channel count in the file.
        source_channels: u16,
    },
    /// Some packets were malformed and skipped (replaced by nothing).
    PacketsSkipped {
        /// Number of skipped packets.
        count: u64,
    },
}

impl std::fmt::Display for MediaWarning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MediaWarning::ChannelsDropped { source_channels } => write!(
                f,
                "the file has {source_channels} channels; only the first two are used"
            ),
            MediaWarning::PacketsSkipped { count } => {
                write!(f, "{count} damaged audio packet(s) were skipped")
            }
        }
    }
}

/// Hard decode bounds for browser-style previews.
///
/// The decoder stops after `max_frames` source frames per channel or
/// `max_packets` decoded audio packets, whichever comes first. Unlike a
/// cancelled full decode, [`decode_file_bounded`] returns the complete prefix
/// decoded so far and marks it as truncated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeLimit {
    /// Maximum source frames kept per channel.
    pub max_frames: u64,
    /// Maximum audio packets decoded.
    pub max_packets: u64,
}

/// A bounded prefix decode.
#[derive(Debug, Clone)]
pub struct BoundedDecode {
    /// Decoded audio prefix at the native sample rate.
    pub audio: DecodedAudio,
    /// Whether input remained after a decode bound was reached. This is
    /// conservative when the input ends exactly on a boundary.
    pub truncated: bool,
    /// Container-reported total source frames when known.
    pub expected_frames: Option<u64>,
}

/// Result of decoding a file at its native sample rate.
#[derive(Debug, Clone)]
pub struct DecodedAudio {
    /// Planar audio at the native rate, with at most two channels.
    pub buffer: DecodedBuffer,
    /// Channel count in the source file (before the channel policy).
    pub source_channels: u16,
    /// Warnings collected while decoding.
    pub warnings: Vec<MediaWarning>,
}

impl DecodedAudio {
    /// Native sample rate in Hz.
    #[must_use]
    pub fn native_rate(&self) -> u32 {
        self.buffer.sample_rate()
    }
}

fn map_err(e: SymError) -> MediaError {
    match e {
        SymError::IoError(io) => {
            if io.kind() == ErrorKind::UnexpectedEof {
                MediaError::Corrupt("unexpected end of file".to_owned())
            } else {
                MediaError::Io(io)
            }
        }
        SymError::Unsupported(what) => MediaError::Unsupported(what.to_owned()),
        SymError::DecodeError(what) => MediaError::Corrupt(what.to_owned()),
        SymError::LimitError(what) => MediaError::Corrupt(format!("limit reached: {what}")),
        other => MediaError::Corrupt(other.to_string()),
    }
}

/// Decodes the file at `path`.
///
/// # Errors
/// See [`decode_file_with_progress`].
pub fn decode_file(path: &Path) -> Result<DecodedAudio, MediaError> {
    decode_file_with_progress(path, &mut |_| true)
}

/// Decodes the file at `path`, calling `progress(fraction)` with values in
/// `0..=1` as frames are decoded. If `progress` returns `false` decoding stops
/// with [`MediaError::Cancelled`].
///
/// # Errors
/// [`MediaError::Io`] if the file cannot be read; [`MediaError::Unsupported`]
/// for unknown formats or codecs; [`MediaError::Corrupt`] for malformed data;
/// [`MediaError::NoAudioTrack`] / [`MediaError::Empty`] when no audio is found.
pub fn decode_file_with_progress(
    path: &Path,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<DecodedAudio, MediaError> {
    let file = File::open(path)?;
    let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
    decode_stream(path, mss, None, None, progress)
}

/// Browser-only native PCM policy. Never use a partial preview for import.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preview {
    /// Stop at the first six seconds, including a partial final packet.
    OneShot,
    /// Reject a loop exceeding 24 seconds instead of cutting it short.
    Loop,
}

/// Decode an audition on a worker. Bound retained planes by actual decoded
/// frames, independently of header duration or compression ratio. Codec and
/// container allocations precede packet inspection and are not bounded here.
///
/// # Errors
/// As for [`decode_file_with_progress`], plus cancellation, rate or channel
/// count changes, rates outside 8–192 kHz, packet or duration limits and
/// incomplete loops with exact PCM WAVE or native FLAC frame declarations.
pub fn decode_preview(
    path: &Path,
    mode: Preview,
    cancel: &AtomicBool,
) -> Result<DecodedAudio, MediaError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(MediaError::Cancelled);
    }
    let mut file = File::open(path)?;
    let declared = if mode == Preview::Loop {
        let count = loop_frames(&mut file, cancel)?;
        file.rewind()?;
        count
    } else {
        None
    };
    let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
    let audio = decode_stream(path, mss, None, Some((mode, cancel)), &mut |_| true)?;
    if declared.is_some_and(|n| n != audio.buffer.frames() as u64) {
        return Err(MediaError::Corrupt(
            "loop length disagrees with declared frames".into(),
        ));
    }
    Ok(audio)
}

// EOF itself is not an error. Inspect only exact declarations on the same
// handle: a demuxer may clamp the WAV payload to the bytes actually present,
// and track.num_frames can be an estimate or include lossy codec padding.
fn loop_frames(file: &mut File, cancel: &AtomicBool) -> Result<Option<u64>, MediaError> {
    let len = file.metadata()?.len();
    if len < 26 {
        return Ok(None);
    }
    let mut input = BufReader::new(file);
    let mut header = [0; 12];
    input.read_exact(&mut header)?;
    if &header[..4] == b"fLaC" && header[4] & 0x7f == 0 && header[5..8] == [0, 0, 34] {
        // STREAMINFO bytes 10..18 pack rate, channels, bit depth and a
        // 36-bit sample count. Zero explicitly means unknown.
        input.seek_relative(6)?;
        let mut packed = [0; 8];
        input.read_exact(&mut packed)?;
        let count = u64::from_be_bytes(packed) & ((1 << 36) - 1);
        return Ok((count != 0).then_some(count));
    }
    if &header[..4] != b"RIFF" || &header[8..] != b"WAVE" {
        return Ok(None);
    }
    let mut remaining = len - 12;
    let mut align: Option<u32> = None;
    while remaining >= 8 {
        if cancel.load(Ordering::Relaxed) {
            return Err(MediaError::Cancelled);
        }
        let mut chunk = [0; 8];
        input.read_exact(&mut chunk)?;
        remaining -= 8;
        let size = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        if &chunk[..4] == b"data" {
            let Some(width) = align else { return Ok(None) };
            // Streaming writers may not have finalized the chunk size.
            if size == 0 || size == u32::MAX {
                return Ok(None);
            }
            if u64::from(size) > remaining {
                return Err(MediaError::Corrupt("truncated PCM loop data".into()));
            }
            if !size.is_multiple_of(width) {
                return Err(MediaError::Corrupt("partial PCM loop frame".into()));
            }
            return Ok(Some(u64::from(size / width)));
        }
        let padded = u64::from(size) + u64::from(size % 2);
        if padded > remaining {
            return Ok(None);
        }
        let mut consumed = 0;
        if &chunk[..4] == b"fmt " && size >= 16 {
            let mut fmt = [0; 40];
            consumed = size.min(40);
            input.read_exact(&mut fmt[..consumed as usize])?;
            let tag = u16::from_le_bytes([fmt[0], fmt[1]]);
            // PCM or IEEE float, including their WAVE_FORMAT_EXTENSIBLE GUIDs.
            let pcm = matches!(tag, 1 | 3)
                || (tag == 0xfffe
                    && consumed == 40
                    && matches!(fmt[24], 1 | 3)
                    && fmt[25..]
                        == [
                            0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71,
                        ]);
            let width = u16::from_le_bytes([fmt[12], fmt[13]]);
            if !pcm || width == 0 {
                return Ok(None);
            }
            align = Some(u32::from(width));
        }
        input.seek_relative(padded as i64 - i64::from(consumed))?;
        remaining -= padded;
    }
    Ok(None)
}

impl Preview {
    fn limit(self, rate: u32) -> Result<usize, MediaError> {
        if !(8_000..=192_000).contains(&rate) {
            return Err(MediaError::Unsupported(
                "unsupported preview sample rate".into(),
            ));
        }
        Ok(rate as usize
            * match self {
                Self::OneShot => 6,
                Self::Loop => 24,
            })
    }

    fn packet(
        self,
        limit: usize,
        retained: usize,
        planes: usize,
        frames: usize,
    ) -> Result<usize, MediaError> {
        // Conversion copies every source plane, including channels we drop.
        if planes == 0 || planes > 32 || frames > 262_144 / planes {
            return Err(MediaError::Unsupported("preview packet too large".into()));
        }
        let remaining = limit.saturating_sub(retained);
        if self == Self::Loop && frames > remaining {
            return Err(MediaError::Unsupported(
                "use loops up to 24 seconds for preview".into(),
            ));
        }
        Ok(frames.min(remaining))
    }
}

/// Decodes a bounded prefix of the file at `path` on the calling thread.
///
/// This is intended for browser audition/waveform workers. It is not a
/// resident import: callers must treat `truncated` audio as a preview prefix,
/// never as a complete document source.
///
/// # Errors
/// Same as [`decode_file_with_progress`], plus [`MediaError::Unsupported`]
/// when either limit is zero.
pub fn decode_file_bounded(
    path: &Path,
    limit: DecodeLimit,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<BoundedDecode, MediaError> {
    if limit.max_frames == 0 || limit.max_packets == 0 {
        return Err(MediaError::Unsupported(
            "decode limits must be non-zero".to_owned(),
        ));
    }
    let file = File::open(path)?;
    let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
    decode_stream_limited(path, mss, None, None, Some(limit), progress)
}

pub(crate) fn decode_snapshot(
    path: &Path,
    bytes: Vec<u8>,
    expected: &rizz_core::MediaRef,
) -> Result<DecodedAudio, MediaError> {
    let mss = MediaSourceStream::new(
        Box::new(Cursor::new(bytes)),
        MediaSourceStreamOptions::default(),
    );
    decode_stream(path, mss, Some(expected), None, &mut |_| true)
}

fn decode_stream(
    path: &Path,
    mss: MediaSourceStream,
    expected: Option<&rizz_core::MediaRef>,
    preview: Option<(Preview, &AtomicBool)>,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<DecodedAudio, MediaError> {
    Ok(decode_stream_limited(path, mss, expected, preview, None, progress)?.audio)
}

fn decode_stream_limited(
    path: &Path,
    mss: MediaSourceStream,
    expected: Option<&rizz_core::MediaRef>,
    preview: Option<(Preview, &AtomicBool)>,
    limit: Option<DecodeLimit>,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<BoundedDecode, MediaError> {
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| match e {
            // The probe reports "no format matched" as Unsupported; garbage
            // input lands here too.
            SymError::Unsupported(_) => {
                MediaError::Unsupported("not a recognised audio file".to_owned())
            }
            other => map_err(other),
        })?;

    let track = format
        .default_track(TrackType::Audio)
        .ok_or(MediaError::NoAudioTrack)?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or(MediaError::NoAudioTrack)?
        .clone();
    let track_id = track.id;
    let expected_frames = track.num_frames;

    if let Some((mode, _)) = preview
        && let Some(rate) = params.sample_rate.filter(|&r| r != 0)
    {
        mode.limit(rate)?;
    }

    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(map_err)?;

    let mut source_channels = params.channels.as_ref().map_or(0, |c| c.count()) as u16;
    let mut sample_rate = params.sample_rate.unwrap_or(0);
    let mut out: Vec<Vec<f32>> = Vec::new();
    let mut scratch: Vec<Vec<f32>> = Vec::new();
    let mut skipped = 0u64;
    let mut decoded_packets = 0u64;
    let mut frames = 0u64;
    let mut truncated = false;
    let mut preview_packets = 0;

    loop {
        if preview.is_some_and(|(_, cancel)| cancel.load(Ordering::Relaxed)) {
            return Err(MediaError::Cancelled);
        }
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            // A truncated final packet ends the stream.
            Err(SymError::IoError(e)) if e.kind() == ErrorKind::UnexpectedEof => break,
            Err(SymError::ResetRequired) if preview.is_none() => break,
            Err(e) => return Err(map_err(e)),
        };
        if preview.is_some() {
            preview_packets += 1;
            if preview_packets > 1024 {
                return Err(MediaError::Unsupported(
                    "too many packets for preview".into(),
                ));
            }
        }
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buf) => {
                decoded_packets += 1;
                let spec = buf.spec();
                if sample_rate == 0 {
                    sample_rate = spec.rate();
                }
                let planes = buf.num_planes();
                if source_channels == 0 {
                    source_channels = planes as u16;
                }
                let keep = planes.min(MAX_CHANNELS);
                if let Some((mode, cancel)) = preview {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(MediaError::Cancelled);
                    }
                    let limit = mode.limit(sample_rate)?;
                    if spec.rate() != sample_rate || planes != usize::from(source_channels) {
                        return Err(MediaError::Unsupported("changing preview format".into()));
                    }
                    let take = mode.packet(limit, frames as usize, planes, buf.frames())?;
                    if take == 0 {
                        continue;
                    }
                    buf.copy_to_vecs_planar::<f32>(&mut scratch);
                    if out.is_empty() {
                        out.resize_with(keep, Vec::new);
                    }
                    for (i, dst) in out.iter_mut().enumerate() {
                        let src = scratch
                            .get(i)
                            .and_then(|p| p.get(..take))
                            .ok_or_else(|| MediaError::Corrupt("short preview plane".into()))?;
                        if dst.len() + take > dst.capacity() {
                            let capacity = (dst.len() * 2).max(dst.len() + take).min(limit);
                            dst.try_reserve_exact(capacity - dst.len())
                                .map_err(|_| MediaError::Corrupt("preview PCM too large".into()))?;
                        }
                        dst.extend_from_slice(src);
                    }
                    frames += take as u64;
                    if mode == Preview::OneShot && frames as usize == limit {
                        break;
                    }
                    continue;
                }
                if let Some(saved) = expected
                    && (spec.rate() != saved.native_rate()
                        || keep != usize::from(saved.channels())
                        || frames.saturating_add(buf.frames() as u64) > saved.length_frames())
                {
                    return Err(MediaError::Corrupt(
                        "verified audio disagrees with saved audio format".into(),
                    ));
                }
                buf.copy_to_vecs_planar::<f32>(&mut scratch);
                if out.is_empty() {
                    out = vec![Vec::new(); keep];
                    if let Some(saved) = expected {
                        // Avoid geometric growth beyond the admitted native PCM.
                        let limit = usize::try_from(saved.length_frames()).map_err(|_| {
                            MediaError::Corrupt("native frame count too large".into())
                        })?;
                        for plane in &mut out {
                            plane
                                .try_reserve_exact(limit)
                                .map_err(|_| MediaError::Corrupt("native PCM too large".into()))?;
                        }
                    }
                }
                let packet_frames = buf.frames() as u64;
                let keep_frames = limit.map_or(packet_frames, |bound| {
                    packet_frames.min(bound.max_frames.saturating_sub(frames))
                });
                let keep_frames = usize::try_from(keep_frames).unwrap_or(usize::MAX);
                for (dst, src) in out.iter_mut().zip(scratch.iter()) {
                    dst.extend_from_slice(&src[..keep_frames.min(src.len())]);
                }
                frames += keep_frames as u64;
                truncated |= u64::try_from(keep_frames).unwrap_or(u64::MAX) < packet_frames;
                let fraction = match expected_frames {
                    Some(n) if n > 0 => (frames as f64 / n as f64).min(1.0) as f32,
                    _ => limit.map_or(0.0, |bound| {
                        (frames as f64 / bound.max_frames as f64).min(1.0) as f32
                    }),
                };
                if !progress(fraction) {
                    return Err(MediaError::Cancelled);
                }
                if let Some(bound) = limit
                    && (truncated
                        || decoded_packets >= bound.max_packets
                        || frames >= bound.max_frames)
                {
                    truncated = true;
                    break;
                }
            }
            Err(SymError::DecodeError(_)) | Err(SymError::IoError(_)) if preview.is_none() => {
                skipped += 1
            }
            Err(e) => return Err(map_err(e)),
        }
    }

    if decoded_packets == 0 && skipped > 0 {
        return Err(MediaError::Corrupt(
            "no audio packet could be decoded".to_owned(),
        ));
    }
    if out.is_empty() || out[0].is_empty() {
        return Err(MediaError::Empty);
    }
    if sample_rate == 0 {
        return Err(MediaError::Corrupt("missing sample rate".to_owned()));
    }
    // Defensive: equalize plane lengths (decoders always emit equal planes).
    let min_len = out.iter().map(Vec::len).min().unwrap_or(0);
    for ch in &mut out {
        ch.truncate(min_len);
    }

    let mut warnings = Vec::new();
    if usize::from(source_channels) > MAX_CHANNELS {
        tracing::warn!(
            path = %path.display(),
            source_channels,
            "more than two channels; using the first two"
        );
        warnings.push(MediaWarning::ChannelsDropped { source_channels });
    }
    if skipped > 0 {
        warnings.push(MediaWarning::PacketsSkipped { count: skipped });
    }
    progress(1.0);
    let buffer = DecodedBuffer::new(out, sample_rate)
        .ok_or_else(|| MediaError::Corrupt("inconsistent channel data".to_owned()))?;
    Ok(BoundedDecode {
        audio: DecodedAudio {
            buffer,
            source_channels,
            warnings,
        },
        truncated,
        expected_frames,
    })
}

#[cfg(test)]
mod tests {
    use super::Preview;
    use symphonia::core::codecs::audio::well_known::{
        CODEC_ID_FLAC, CODEC_ID_MP3, CODEC_ID_PCM_F32LE, CODEC_ID_PCM_F64LE, CODEC_ID_PCM_S16LE,
        CODEC_ID_PCM_S24LE, CODEC_ID_PCM_S32LE, CODEC_ID_VORBIS,
    };

    #[test]
    fn preview_checks_all_source_planes_before_converting_a_packet() {
        let mode = Preview::Loop;
        assert!(mode.limit(7999).is_err());
        assert!(mode.limit(192001).is_err());
        assert_eq!(mode.limit(192000).unwrap(), 4_608_000);
        assert_eq!(Preview::OneShot.limit(192000).unwrap(), 1_152_000);
        assert_eq!(mode.packet(192000, 0, 4, 65536).unwrap(), 65536);
        assert!(mode.packet(192000, 0, 4, 65537).is_err());
        assert!(mode.packet(192000, 0, 0, 0).is_err());
        assert!(mode.packet(192000, 0, 33, 1).is_err());
        assert!(mode.packet(192000, 192000, 2, 1).is_err());
    }

    /// MP3 and OGG Vorbis cannot be produced by test code (no encoder with an
    /// allowed license), so at least verify the decoders are compiled in
    /// (R-MEDIA-01 format list).
    #[test]
    fn required_decoders_are_registered() {
        let codecs = symphonia::default::get_codecs();
        for (name, id) in [
            ("mp3", CODEC_ID_MP3),
            ("vorbis", CODEC_ID_VORBIS),
            ("flac", CODEC_ID_FLAC),
            ("pcm s16", CODEC_ID_PCM_S16LE),
            ("pcm s24", CODEC_ID_PCM_S24LE),
            ("pcm s32", CODEC_ID_PCM_S32LE),
            ("pcm f32", CODEC_ID_PCM_F32LE),
            ("pcm f64", CODEC_ID_PCM_F64LE),
        ] {
            assert!(
                codecs.get_audio_decoder(id).is_some(),
                "{name} decoder missing"
            );
        }
    }
}
