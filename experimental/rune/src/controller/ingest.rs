//! Place a verified resident audio file and publish one undoable command.
use super::*;
use rizz_core::{Clip, ConstantTempoMap, MediaRef, Passthrough};
use rizz_media::{ImportOptions, import::VerifiedSnapshot};
use rizz_persist::paths::canonical_path;
use serde_json::{Map, Value};
use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};

mod compressed;

#[derive(PartialEq, Eq)]
enum Format {
    Wav,
    Flac,
    Mp3,
}

// Adding a third clip can invalidate a pair owned by either neighbor. Check
// both the undoable metadata and any legacy side-map entries before doing I/O.
pub(super) fn check_placement(
    data: &Passthrough,
    legacy: Option<&Map<String, Value>>,
) -> Result<()> {
    let fields: Map<String, Value> = serde_json::from_str(data.as_json().unwrap_or("{}"))?;
    for map in std::iter::once(&fields).chain(legacy) {
        ensure!(
            !["locked", "org.rizzdaw.locked"]
                .iter()
                .any(|key| map.get(*key) == Some(&Value::Bool(true))),
            "track or clip is locked"
        );
        ensure!(
            !map.contains_key("org.rizzdaw.comp.v1")
                && !map.contains_key("org.rizzdaw.crossfade.v1"),
            "resolve track comps and crossfades before importing"
        );
    }
    Ok(())
}

#[derive(PartialEq, Eq)]
struct Wave {
    format: Format,
    channels: u16,
    rate: u32,
    frames: u64,
}

// VerifiedSnapshot enforces this geometry before appending each decoded
// packet and checks exact equality before resampling or publishing to cache.
fn preflight(mut input: impl Read + Seek, size: u64) -> Result<Wave> {
    let mut riff = [0; 12];
    input
        .read_exact(&mut riff)
        .context("Expected WAV, FLAC or MP3")?;
    if &riff[..4] == b"fLaC" {
        input.rewind()?;
        return compressed::flac(input, size);
    }
    if &riff[..3] == b"ID3" || riff[0] == 0xff {
        input.rewind()?;
        return compressed::mp3(input, size);
    }
    ensure!(
        &riff[..4] == b"RIFF" && &riff[8..] == b"WAVE",
        "Expected PCM or float WAV, native FLAC or MPEG-1 Layer III MP3"
    );
    ensure!(
        u64::from(u32::from_le_bytes(riff[4..8].try_into()?)) + 8 == size,
        "Invalid WAV size"
    );
    let mut pos = 12;
    let mut format = None;
    let mut wave = None;
    for _ in 0..4096 {
        if pos == size {
            return wave.context("Missing WAV data");
        }
        let mut chunk = [0; 8];
        input.read_exact(&mut chunk)?;
        let len = u64::from(u32::from_le_bytes(chunk[4..].try_into()?));
        pos += 8 + len + len % 2;
        ensure!(pos <= size, "Truncated WAV chunk");
        match &chunk[..4] {
            b"fmt " => {
                ensure!(
                    format.is_none() && matches!(len, 16 | 18 | 40),
                    "Invalid WAV format chunk"
                );
                let mut fmt = [0; 40];
                input.read_exact(&mut fmt[..len as usize])?;
                let word = |i: usize| u16::from_le_bytes([fmt[i], fmt[i + 1]]);
                let rate = u32::from_le_bytes(fmt[4..8].try_into()?);
                let byte_rate = u32::from_le_bytes(fmt[8..12].try_into()?);
                let (channels, align, bits) = (word(2), word(12), word(14));
                let tag = if word(0) == 0xfffe {
                    ensure!(
                        len == 40
                            && word(16) == 22
                            && word(18) == bits
                            && fmt[26..] == [0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113],
                        "Unsupported extensible WAV"
                    );
                    word(24)
                } else {
                    ensure!(word(16) == 0, "Unexpected WAV format extension");
                    word(0)
                };
                ensure!(
                    matches!((tag, bits), (1, 16 | 24 | 32) | (3, 32 | 64)),
                    "Expected PCM or float WAV"
                );
                ensure!(
                    (1..=32).contains(&channels)
                        && (1..=768_000).contains(&rate)
                        && align == channels * (bits / 8)
                        && byte_rate == rate * u32::from(align),
                    "Invalid WAV geometry"
                );
                format = Some((channels, rate, u64::from(align)));
            }
            b"data" => {
                let (channels, rate, align) = format.context("WAV data before format")?;
                ensure!(
                    wave.is_none() && len > 0 && len.is_multiple_of(align),
                    "Invalid WAV data chunk"
                );
                wave = Some(Wave {
                    format: Format::Wav,
                    channels,
                    rate,
                    frames: len / align,
                });
            }
            _ => {}
        }
        input.seek(SeekFrom::Start(pos))?;
    }
    anyhow::bail!("Too many WAV chunks")
}

pub(super) struct ImportProbe {
    pub channels: u16,
    pub rate: u32,
    pub frames: u64,
    pub size: u64,
    wave: Wave,
}

pub(super) fn probe_import_reader(input: impl Read + Seek, size: u64) -> Result<ImportProbe> {
    let wave = preflight(input, size)?;
    Ok(ImportProbe {
        channels: wave.channels,
        rate: wave.rate,
        frames: wave.frames,
        size,
        wave,
    })
}

pub(super) fn probe_import_path(path: &Path) -> Result<ImportProbe> {
    let metadata = path.metadata()?;
    ensure!(metadata.is_file(), "Import source is not a regular file");
    probe_import_reader(std::io::BufReader::new(File::open(path)?), metadata.len())
}

pub(super) fn probe_matches(probe: &ImportProbe, input: impl Read + Seek, size: u64) -> bool {
    preflight(input, size).is_ok_and(|wave| wave == probe.wave)
}

impl DocumentController {
    pub fn import_audio(&mut self, path: &Path, track: TrackId, tick: i64) -> Result<ClipId> {
        let target = self
            .project()
            .track(track)
            .context("Select a track first")?;
        rizz_engine::freeze::ensure_editable(target).map_err(anyhow::Error::msg)?;
        check_placement(target.passthrough(), self.extensions.tracks.get(&track))?;
        for clip in target.clips() {
            check_placement(clip.passthrough(), self.extensions.clips.get(&clip.id()))?;
        }
        ensure!(tick >= 0, "Negative import position");
        ensure!(path.to_str().is_some(), "Import path must be UTF-8");
        self.audio.ensure_ready()?;
        let path = canonical_path(path)?;
        let absolute = path.to_str().context("Import path must be UTF-8")?;
        let metadata = path.metadata()?;
        let size = metadata.len();
        ensure!(
            metadata.is_file() && size <= self.import_remaining.min(64 << 20),
            "Import exceeds resident budget or 64 MiB per file"
        );
        let rate = self.audio.map.sample_rate();
        let wave = preflight(std::io::BufReader::new(File::open(&path)?), size)?;
        let mut media = MediaRef::new(
            MediaId::new(),
            absolute,
            rizz_media::to_hex(&rizz_media::hash_file(&path)?),
            wave.channels.min(rizz_media::decode::MAX_CHANNELS as u16),
            wave.rate,
            wave.frames,
        )?;
        if let Some(dir) = self.source.parent().and_then(|p| canonical_path(p).ok())
            && let Ok(relative) = path.strip_prefix(dir)
            && let Some(name) = relative.to_str()
        {
            media = media.with_path_relative(Some(name.replace(std::path::MAIN_SEPARATOR, "/")));
        }
        let native = ConstantTempoMap::new(self.project().tempo(), media.native_rate())?;
        let duration = native.samples_to_ticks(Samples(i64::try_from(media.length_frames())?));
        let end = tick
            .checked_add(duration.get())
            .context("Clip end out of range")?;
        ensure!(
            self.audio.map.ticks_to_samples(Ticks(end)) < Samples(i64::MAX / 2),
            "Clip end out of range"
        );
        let id = media.id();
        let clip = Clip::new(ClipId::new(), id, Ticks(tick), duration)?.with_name(
            path.file_stem()
                .and_then(|s| s.to_str())
                .context("Invalid file name")?,
        );
        let clip_id = clip.id();
        let staged = apply(
            self.project(),
            &EditCommand::AddMedia {
                media: media.clone(),
            },
        )?;
        let next = apply(&staged, &EditCommand::AddClip { track, clip })?;
        let limit = project::admission(&next, rate, self.source())?;
        let frames = media.length_frames();
        let engine_frames = if rate == media.native_rate() {
            0
        } else {
            frames
                .checked_mul(rate.into())
                .context("Conversion too large")?
                .div_ceil(media.native_rate().into())
        };
        let cost = frames
            .checked_add(engine_frames)
            .and_then(|n| n.checked_mul(4 * u64::from(media.channels())))
            .context("Import too large")?;
        let remaining = self
            .import_remaining
            .checked_sub(cost)
            .context("Resident import budget exhausted")?;
        ensure!(
            remaining >= size && (engine_frames == 0 || remaining >= cost),
            "Insufficient conversion workspace"
        );
        if wave.format == Format::Flac {
            // A corrupt FLAC packet can make the demuxer scan up to 16 MiB
            // for sync. Allow for geometric growth and a temporary copy.
            let scratch = 4 * size.min(16 << 20);
            ensure!(
                remaining.min(limit) >= size + scratch,
                "Insufficient FLAC workspace"
            );
        }
        let snapshot = VerifiedSnapshot::capture(&path, &media, size.min(limit).min(remaining))?;
        // The path could have changed between probing and hashing. Validate
        // the geometry of the immutable bytes that actually enter the decoder.
        ensure!(
            snapshot.bytes().len() as u64 == size
                && preflight(Cursor::new(snapshot.bytes()), size)? == wave,
            "Audio changed during import"
        );
        let options = ImportOptions {
            engine_rate: Some(rate),
            cache: Some(self.audio.cache.clone()),
            ..Default::default()
        };
        let decoded = snapshot.import(options)?;
        if let Err(e) = self.audio.rebuild(&next) {
            self.audio.cache.evict(id);
            return Err(e);
        }
        self.warnings
            .extend(decoded.warnings.iter().map(ToString::to_string));
        self.import_remaining = remaining;
        self.history.end_gesture();
        self.history.push("Import audio", next);
        Ok(clip_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    // 100 ms of quad PCM16; only the first two channels should become resident.
    fn quad() -> Vec<u8> {
        let mut wav = b"RIFF".to_vec();
        wav.extend(38_460u32.to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(40u32.to_le_bytes());
        wav.extend([0xfe, 0xff, 4, 0]);
        wav.extend(48_000u32.to_le_bytes());
        wav.extend(384_000u32.to_le_bytes());
        wav.extend([8, 0, 16, 0, 22, 0, 16, 0, 0x33, 0, 0, 0]);
        wav.extend([1, 0, 0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]);
        wav.extend(b"data");
        wav.extend(38_400u32.to_le_bytes());
        wav.resize(38_468, 0);
        wav
    }

    #[test]
    fn malformed_or_compressed_input_fails_header_admission() {
        for (index, byte) in [(0, b'f'), (20, 2), (22, 0), (32, 0), (44, 6), (65, 255)] {
            let mut wav = quad();
            wav[index] = byte;
            assert!(preflight(Cursor::new(&wav), wav.len() as u64).is_err());
        }
    }

    // Mono 48 kHz, two constant-zero FLAC frames of 4608 and 192 samples.
    fn silence_flac() -> Vec<u8> {
        let mut bytes = b"fLaC\x80\0\0\x22\x12\0\x12\0\0\0\x0b\0\0\x0b".to_vec();
        bytes.extend(0x0bb8_00f0_0000_12c0u64.to_be_bytes());
        bytes.extend([0; 16]); // no optional MD5
        bytes.extend([0xff, 0xf8, 0x5a, 8, 0, 0x81, 0, 0, 0, 0x2b, 0x88]);
        bytes.extend([0xff, 0xf8, 0x1a, 8, 1, 0, 0, 0, 0, 0x7b, 0xcc]);
        bytes
    }

    fn silence_mp3() -> Vec<u8> {
        // MPEG-1 Layer III, 128 kb/s at 48 kHz, zero spectral coefficients.
        let mut frame = [0; 384];
        frame[..4].copy_from_slice(&[0xff, 0xfb, 0x94, 0xc0]);
        frame.repeat(5)
    }

    #[test]
    fn compressed_inputs_enforce_exact_decoded_budget_and_undo() -> Result<()> {
        let folder = Folder(std::env::temp_dir().join(format!("ingest-{}", ClipId::new())));
        fs::create_dir(&folder.0)?;
        let project = Controller::create(&folder.0.join("session.rizz"))?;
        let mut ctl = Controller::open(project, true)?;
        let track = ctl.project().tracks()[0].id();
        let before = ctl.project().clone();
        let budget = ctl.import_remaining;
        let path = folder.0.join("silence.flac");
        for claimed in [0, 4799, 4801, 0xf_ffff_ffffu64] {
            let mut data = silence_flac();
            data[18..26].copy_from_slice(&(0x0bb8_00f0_0000_0000 | claimed).to_be_bytes());
            fs::write(&path, data)?;
            assert!(ctl.import_audio(&path, track, 0).is_err());
            assert_eq!(ctl.import_remaining, budget);
            assert!(Arc::ptr_eq(&before, ctl.project()));
        }
        for (name, data, frames) in [
            ("silence.flac", silence_flac(), 4800),
            ("silence.mp3", silence_mp3(), 5760),
        ] {
            let path = folder.0.join(name);
            fs::write(&path, data)?;
            let start = ctl.import_remaining;
            let clip = ctl.import_audio(&path, track, 0)?;
            let media = ctl.project().tracks()[0].clip(clip).unwrap().media();
            let pcm = ctl.native_audio(media).unwrap();
            assert_eq!((pcm.num_channels(), pcm.frames()), (1, frames));
            assert_eq!(ctl.import_remaining, start - 4 * frames as u64);
            assert!(ctl.undo()?);
            assert!(Arc::ptr_eq(&before, ctl.project()));
            fs::remove_file(path)?;
            assert!(ctl.redo()?);
            assert!(Arc::ptr_eq(&pcm, &ctl.native_audio(media).unwrap()));
            assert!(ctl.undo()?);
        }
        Ok(())
    }

    #[test]
    fn mp3_index_must_match_physical_frames() -> Result<()> {
        let mut data = silence_mp3();
        data[21..25].copy_from_slice(b"Info");
        data[28] = 1;
        data[32] = 4;
        data[33..37].copy_from_slice(b"LAME");
        data[54..57].copy_from_slice(&[0x24, 0x03, 0]); // 576 delay + 768 padding
        let probe = |bytes: &[u8]| preflight(Cursor::new(bytes), bytes.len() as u64);
        assert_eq!(probe(&data)?.frames, 3264);
        data[32] = 5;
        assert!(probe(&data).is_err());
        data.pop();
        assert!(probe(&data).is_err());
        Ok(())
    }

    #[test]
    fn placement_guards_include_legacy_pairs_and_locks() {
        for json in [
            r#"{"locked":true}"#,
            r#"{"org.rizzdaw.locked":true}"#,
            r#"{"org.rizzdaw.comp.v1":{}}"#,
            r#"{"org.rizzdaw.crossfade.v1":null}"#,
        ] {
            assert!(check_placement(&Passthrough::from_json(json), None).is_err());
            let legacy = serde_json::from_str(json).unwrap();
            assert!(check_placement(&Passthrough::default(), Some(&legacy)).is_err());
        }
    }

    #[test]
    fn import_is_one_edit_and_rejection_preserves_resident_redo() -> Result<()> {
        let folder = Folder(std::env::temp_dir().join(format!("ingest-{}", ClipId::new())));
        fs::create_dir(&folder.0)?;
        let project = Controller::create(&folder.0.join("session.rizz"))?;
        let mut ctl = Controller::open(project, true)?;
        let track = ctl.project().tracks()[0].id();
        let path = folder.0.join("quad.wav");
        fs::write(&path, quad())?;
        let before = ctl.project().clone();
        let budget = ctl.import_remaining;
        let warnings = ctl.warnings().len();
        let id = ctl.import_audio(&path, track, 960)?;
        let clip = ctl.project().tracks()[0].clip(id).unwrap();
        assert_eq!((clip.start(), clip.length()), (Ticks(960), Ticks(192)));
        let media = clip.media();
        let pcm = ctl.native_audio(media).unwrap();
        assert_eq!((pcm.num_channels(), pcm.frames()), (2, 4800));
        assert_eq!(
            ctl.project().media()[&media].path_relative(),
            Some("quad.wav")
        );
        assert_eq!(ctl.warnings().len(), warnings + 1);
        assert!(ctl.warnings()[warnings].contains("4 channels"));
        assert_eq!(ctl.import_remaining, budget - 38_400);
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&before, ctl.project()));
        assert!(ctl.import_audio(&path, track, i64::MAX).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let invalid = folder.0.join(std::ffi::OsStr::from_bytes(b"bad\xff.wav"));
            fs::write(&invalid, quad())?;
            assert!(ctl.import_audio(&invalid, track, 0).is_err());
        }
        // File fits by itself, but the snapshot and native planes do not.
        ctl.import_remaining = 76_867;
        assert!(ctl.import_audio(&path, track, 0).is_err());
        assert_eq!(ctl.import_remaining, 76_867);
        assert_eq!(ctl.warnings().len(), warnings + 1);
        assert!(Arc::ptr_eq(&before, ctl.project()));
        fs::remove_file(path)?;
        assert!(ctl.redo()?);
        assert!(Arc::ptr_eq(&pcm, &ctl.native_audio(media).unwrap()));
        assert!(ctl.project().tracks()[0].clip(id).is_some());
        Ok(())
    }
}
