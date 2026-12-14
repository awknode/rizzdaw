//! Offline native-rate print. Keep the old media resident for undo and other clips.
use super::{DocumentController, project};
use anyhow::{Context, Result, ensure};
use rizz_core::{
    Clip, ClipId, ConstantTempoMap, MediaId, MediaRef, Passthrough, Samples, Ticks, TimeMap,
};
use rizz_media::{
    DecodedBuffer, ImportOptions, MediaCache,
    import::VerifiedSnapshot,
    stretch::{Transform, process},
};
use rizz_persist::paths::{MediaLocation, resolve_verified_media};
use serde_json::{Map, Value};
use std::{fs, io::Write, path::PathBuf, sync::Arc};

// A neighbour may own a pair or freeze marker. Check both CR-002 locations.
fn guard(data: &Passthrough, legacy: Option<&Map<String, Value>>, selected: bool) -> Result<()> {
    let fields: Map<String, Value> = serde_json::from_str(data.as_json().unwrap_or("{}"))?;
    for map in std::iter::once(&fields).chain(legacy) {
        ensure!(
            !["locked", "org.rizzdaw.locked"]
                .iter()
                .any(|key| map.get(*key) == Some(&Value::Bool(true))),
            "Track or clip is locked"
        );
        ensure!(
            ![
                "org.rizzdaw.freeze",
                "org.rizzdaw.flow-freeze",
                "org.rizzdaw.comp.v1",
                "org.rizzdaw.crossfade.v1",
                "org.rizzdaw.link"
            ]
            .iter()
            .any(|key| map.contains_key(*key)),
            "Thaw the track or resolve links, comps and crossfades first"
        );
        ensure!(
            !selected
                || !(map.contains_key("org.rizzdaw.pattern")
                    || map.contains_key("org.rizzdaw.rack")),
            "Choose audio rather than an editable pattern"
        );
    }
    Ok(())
}

// Until plan admission, failure owns both the private stage and any published link.
struct Pending {
    stage: PathBuf,
    published: Option<PathBuf>,
    cache: Arc<MediaCache>,
    id: MediaId,
    committed: bool,
}

impl Drop for Pending {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.stage);
        if !self.committed {
            self.cache.evict(self.id);
            if let Some(path) = &self.published {
                let _ = fs::remove_file(path);
            }
        }
    }
}

fn wave(rate: u32, pcm: &[Vec<f32>]) -> Vec<u8> {
    // Bounded by process(): at most 16M frames of stereo float.
    let channels = pcm.len() as u16;
    let frames = pcm[0].len() as u32;
    let bytes = frames * u32::from(channels) * 4;
    let mut out = Vec::with_capacity(58 + bytes as usize);
    out.extend(b"RIFF");
    out.extend((50 + bytes).to_le_bytes());
    out.extend(b"WAVEfmt \x12\0\0\0\x03\0");
    out.extend(channels.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * u32::from(channels) * 4).to_le_bytes());
    out.extend((channels * 4).to_le_bytes());
    out.extend(b"\x20\0\0\0fact\x04\0\0\0");
    out.extend(frames.to_le_bytes());
    out.extend(b"data");
    out.extend(bytes.to_le_bytes());
    for i in 0..frames as usize {
        for ch in pcm {
            out.extend(ch[i].to_le_bytes());
        }
    }
    out
}

fn frames(map: &ConstantTempoMap, start: Ticks, length: Ticks) -> Result<usize> {
    let end = Ticks(
        start
            .get()
            .checked_add(length.get())
            .context("Clip too long")?,
    );
    let n = map.ticks_to_samples(end).get() - map.ticks_to_samples(start).get();
    ensure!(
        (16..=16_000_000).contains(&n),
        "Use 16 to 16 million native frames"
    );
    Ok(n as usize)
}

impl DocumentController {
    /// Native trim for the editor, including any silence past the end of the file.
    pub fn stretch_source(&self, id: ClipId) -> Result<(Arc<DecodedBuffer>, usize, usize)> {
        let clip = self.gain_target(id)?;
        let doc = self.project();
        let lane = doc
            .tracks()
            .iter()
            .find(|t| t.clip(id).is_some())
            .context("Select a clip")?;
        guard(
            lane.passthrough(),
            self.extensions.tracks.get(&lane.id()),
            false,
        )?;
        for c in lane.clips() {
            guard(
                c.passthrough(),
                self.extensions.clips.get(&c.id()),
                c.id() == id,
            )?;
        }
        let media = doc.media().get(&clip.media()).context("Missing media")?;
        let audio = self.native_audio(media.id()).context("Audio is offline")?;
        ensure!(
            audio.frames() as u64 == media.length_frames()
                && audio.sample_rate() == media.native_rate()
                && audio.num_channels() == usize::from(media.channels())
                && (1..=2).contains(&audio.num_channels())
                && (8000..=384000).contains(&audio.sample_rate()),
            "Choose verified mono or stereo audio at 8–384 kHz"
        );
        let map = ConstantTempoMap::new(doc.tempo(), audio.sample_rate())?;
        let offset = usize::try_from(clip.source_offset().get())?;
        ensure!(
            offset < audio.frames(),
            "Trim starts past the end of the source"
        );
        Ok((audio, offset, frames(&map, clip.start(), clip.length())?))
    }

    /// Blocking controller command. No editing or tempo changes during the worker job.
    pub fn print_stretch(&mut self, id: ClipId, ratio: f64, settings: Transform) -> Result<()> {
        self.audio.ensure_ready()?;
        settings.validate().map_err(anyhow::Error::msg)?;
        ensure!((0.5..=2.).contains(&ratio), "Choose 50–200% duration");
        let (audio, offset, input) = self.stretch_source(id)?;
        let doc = self.project();
        let mut tracks = doc.tracks().to_vec();
        let lane = tracks
            .iter_mut()
            .find(|t| t.clip(id).is_some())
            .context("Select a clip")?;
        let mut clips = lane.clips().to_vec();
        let old = clips
            .iter_mut()
            .find(|c| c.id() == id)
            .context("Select a clip")?;
        let original = doc
            .media()
            .get(&old.media())
            .context("Missing audio")?
            .clone();
        let length = Ticks((old.length().get() as f64 * ratio).round() as i64);
        ensure!(
            length != old.length()
                || settings.reverse
                || settings.pitch_cents() != 0
                || settings.markers.iter().any(|m| m.source != m.destination),
            "Change duration, pitch, direction or a warp position first"
        );
        let native = audio.sample_rate();
        let map = ConstantTempoMap::new(doc.tempo(), native)?;
        let output = frames(&map, old.start(), length)?;
        ensure!(
            self.audio.map.ticks_to_samples(old.start() + length) < Samples(i64::MAX / 2),
            "Clip end out of range"
        );
        let rate = self.audio.map.sample_rate();
        let stride = 4 * audio.num_channels() as u64;
        let extra = if rate == native {
            0
        } else {
            (output as u64 * u64::from(rate)).div_ceil(u64::from(native))
        };
        let cost = (output as u64 + extra) * stride;
        let remaining = self
            .import_remaining
            .checked_sub(cost)
            .context("Resident audio budget exhausted")?;
        // Padded input can reserve twice its length; pitch down to -1299 cents
        // needs < 2.12x. Output, WAV verification and decode are separate phases.
        let planes = if settings.pitch_cents() == 0 { 2 } else { 5 };
        let workspace = (planes * input as u64 + output as u64) * stride;
        ensure!(
            workspace <= self.import_remaining
                && remaining >= 58 + output as u64 * stride
                && (extra == 0 || remaining >= cost),
            "Trim the clip to fit the stretch workspace"
        );

        let mid = MediaId::new();
        let scale = |t: Ticks| {
            let n = i128::from(old.length().get());
            Ticks(((i128::from(t.get()) * i128::from(length.get()) + n / 2) / n) as i64)
        };
        let fade_in = scale(old.fade_in());
        let fade_out = scale(old.fade_out()).min(length - fade_in);
        *old = Arc::new(
            Clip::new(id, mid, old.start(), length)?
                .with_gain_db(old.gain_db())?
                .with_fades(fade_in, fade_out, old.fade_shape())?
                .with_color(old.color())
                .with_name(old.name())
                .with_passthrough(old.passthrough().clone()),
        );
        *lane = Arc::new((**lane).clone().with_clips(clips));
        let next = (**doc).clone().with_tracks(tracks);
        let source = self.source.clone();
        let cache = self.audio.cache.clone();
        let worker = std::thread::Builder::new()
            .name("rune-stretch".into())
            .spawn(move || -> Result<_> {
                ensure!(
                    !matches!(
                        resolve_verified_media(&original, Some(&source))?,
                        MediaLocation::Missing
                    ),
                    "Missing original audio"
                );
                let pcm = process(&audio, offset, input, output, &settings)
                    .map_err(anyhow::Error::msg)?;
                let bytes = wave(native, &pcm);
                drop(pcm);
                let name = format!("Rune Stretch {mid}.wav");
                let path = source.with_file_name(&name);
                let stage = source.with_file_name(format!(".stretch-{mid}.wav"));
                let mut file = fs::File::create_new(&stage)?;
                let mut pending = Pending {
                    stage,
                    published: None,
                    cache,
                    id: mid,
                    committed: false,
                };
                file.write_all(&bytes)?;
                file.sync_all()?;
                drop(file);
                let hash = rizz_media::to_hex(&rizz_media::hash_file(&pending.stage)?);
                let media = MediaRef::new(
                    mid,
                    path.to_str().context("Use a UTF-8 project path")?,
                    hash,
                    audio.num_channels() as u16,
                    native,
                    output as u64,
                )?
                .with_path_relative(Some(name));
                let snapshot =
                    VerifiedSnapshot::capture(&pending.stage, &media, bytes.len() as u64)?;
                ensure!(
                    snapshot.bytes() == bytes.as_slice(),
                    "Stretch WAV verification failed"
                );
                drop(bytes);
                let next = Arc::new(next.with_media(Arc::new(media)));
                fs::hard_link(&pending.stage, &path)?;
                pending.published = Some(path);
                let limit = project::admission(&next, rate, &source)?;
                ensure!(
                    snapshot.bytes().len() as u64 <= limit,
                    "Print exceeds snapshot budget"
                );
                snapshot.import(ImportOptions {
                    engine_rate: Some(rate),
                    cache: Some(pending.cache.clone()),
                    ..Default::default()
                })?;
                Ok((next, pending))
            })?;
        let (next, mut pending) = worker
            .join()
            .map_err(|_| anyhow::anyhow!("Stretch worker failed"))??;
        self.audio.rebuild(&next)?;
        pending.committed = true;
        self.import_remaining = remaining;
        self.history.end_gesture();
        self.history.push("Stretch & pitch", next);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_media::stretch::Marker;
    use serde_json::json;

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture(edit: impl FnOnce(&mut Value)) -> Result<(Folder, DocumentController, ClipId)> {
        let dir = Folder(std::env::temp_dir().join(format!("stretch-{}", MediaId::new())));
        fs::create_dir(&dir.0)?;
        let mut data: Value = serde_json::from_str(include_str!(
            "../../../../examples/afterglow/Afterglow.rizz.json"
        ))?;
        let doc = &mut data["project"];
        doc["tracks"] = json!([doc["tracks"][0]]);
        doc["media"] = json!([doc["media"][0]]);
        let track = &mut doc["tracks"][0];
        let c = &mut track["clips"][0];
        c["source_offset_frames"] = json!(12000);
        c["length_ticks"] = json!(1920);
        c["fade_in_ticks"] = json!(120);
        c["gain_db"] = json!(-6.0);
        c["future"] = json!({"opaque":[7,9]});
        edit(track);
        let path = dir.0.join("song.rizz.json");
        fs::write(&path, serde_json::to_vec(&data)?)?;
        fs::write(
            dir.0.join("break.wav"),
            include_bytes!("../../../../examples/afterglow/break.wav"),
        )?;
        let ctl = DocumentController::open(path, true)?;
        let id = ctl.project().tracks()[0].clips()[0].id();
        Ok((dir, ctl, id))
    }

    #[test]
    fn warp_pins_trim_and_retains_original_through_undo_and_reopen() -> Result<()> {
        let (_dir, mut ctl, id) = fixture(|_| {})?;
        let before = ctl.project().clone();
        let old = &before.tracks()[0].clips()[0];
        let audio = ctl.native_audio(old.media()).unwrap();
        ctl.print_stretch(
            id,
            1.5,
            Transform {
                markers: vec![Marker {
                    source: 500,
                    destination: 750,
                }],
                ..Default::default()
            },
        )?;
        let after = ctl.project().clone();
        let c = &after.tracks()[0].clips()[0];
        assert_eq!(c.id(), id);
        assert_eq!(c.length(), Ticks(2880));
        assert_eq!(c.fade_in(), Ticks(180));
        assert_eq!(c.gain_db(), old.gain_db());
        assert_eq!(c.source_offset(), Samples(0));
        assert_ne!(c.media(), old.media());
        assert_eq!(after.tracks()[0].clips()[1].media(), old.media());
        assert_eq!(after.media().len(), 2);
        let printed = ctl.native_audio(c.media()).unwrap();
        assert_eq!(printed.frames(), 72000);
        assert_eq!(
            &printed.channel(0)[54000..54100],
            &audio.channel(0)[36000..36100]
        );
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&before, ctl.project()));
        assert!(ctl.redo()?);
        let reopened = DocumentController::open(ctl.save_copy()?, true)?;
        assert_eq!(
            reopened.project().tracks()[0].clips()[0].passthrough(),
            old.passthrough()
        );
        assert_eq!(reopened.native_audio(c.media()).unwrap(), printed);
        assert_eq!(reopened.native_audio(old.media()).unwrap(), audio);
        Ok(())
    }

    #[test]
    fn pitch_changes_pcm_without_changing_duration() -> Result<()> {
        let (_dir, mut ctl, id) = fixture(|_| {})?;
        let (source, _, _) = ctl.stretch_source(id)?;
        ctl.print_stretch(
            id,
            1.,
            Transform {
                semitones: 7,
                cents: 25,
                ..Default::default()
            },
        )?;
        let (shifted, _, _) = ctl.stretch_source(id)?;
        assert_eq!(shifted.frames(), 48000);
        assert_ne!(shifted.channel(0), &source.channel(0)[12000..60000]);
        Ok(())
    }

    #[test]
    fn guarded_print_does_not_publish_or_mutate() -> Result<()> {
        for case in 0..6 {
            let (dir, mut ctl, id) = fixture(|track| match case {
                0 => track["locked"] = json!(true),
                1 => track["clips"][0]["org.rizzdaw.freeze"] = json!({}),
                2 => track["clips"][1]["org.rizzdaw.crossfade.v1"] = json!({}),
                3 => track["clips"][0]["org.rizzdaw.link"] = json!({}),
                _ => (),
            })?;
            if case == 4 {
                ctl.import_remaining = 64;
            }
            if case == 5 {
                fs::write(dir.0.join("break.wav"), b"changed")?;
            }
            assert!(ctl.print_stretch(id, 1.5, Transform::default()).is_err());
            assert!(!ctl.undo_stack().can_undo());
            assert_eq!(fs::read_dir(&dir.0)?.count(), 2);
        }
        Ok(())
    }
}
