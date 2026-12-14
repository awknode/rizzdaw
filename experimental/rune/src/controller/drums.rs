//! A drum recipe is editable metadata, but its sound comes from ordinary media.
//! Publish a fresh native-rate print and the recipe as one history snapshot.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use rizz_core::{Clip, ClipId, ConstantTempoMap, MediaId, MediaRef, Passthrough, TimeMap};
use rizz_engine::rack::Rack;
use rizz_media::{ImportOptions, import::VerifiedSnapshot};
use serde_json::Value;

use super::{DocumentController, project};

const KEY: &str = "org.rizzdaw.rack";

fn unlocked(data: &Passthrough) -> Result<Value> {
    let fields: Value = serde_json::from_str(data.as_json().unwrap_or("{}"))?;
    ensure!(fields.is_object(), "Invalid drum metadata");
    ensure!(
        fields["locked"] != true && fields["org.rizzdaw.locked"] != true,
        "Track or clip is locked"
    );
    Ok(fields)
}

impl DocumentController {
    fn drum_source(&self, id: ClipId) -> Result<(usize, usize, Value, Rack)> {
        let (lane, index) = self
            .project()
            .tracks()
            .iter()
            .enumerate()
            .find_map(|(lane, t)| {
                t.clips()
                    .iter()
                    .position(|c| c.id() == id)
                    .map(|i| (lane, i))
            })
            .context("Drum clip not found")?;
        let track = &self.project().tracks()[lane];
        rizz_engine::freeze::ensure_editable(track).map_err(anyhow::Error::msg)?;
        unlocked(track.passthrough())?;
        let fields = unlocked(track.clips()[index].passthrough())?;
        ensure!(
            fields.get("org.rizzdaw.link").is_none(),
            "Unlink this drum clip before editing"
        );
        ensure!(
            fields.get("org.rizzdaw.pattern").is_none(),
            "Conflicting instrument recipes"
        );
        let rack: Rack =
            serde_json::from_value(fields[KEY].clone()).context("Unsupported drum recipe")?;
        rack.validate().map_err(anyhow::Error::msg)?;
        ensure!(
            !rack.pads.iter().any(|p| p.sound.starts_with("slice:")),
            "This rack needs its original slice sample"
        );
        Ok((lane, index, fields, rack))
    }

    pub fn drum_rack(&self, clip: ClipId) -> Result<Rack> {
        Ok(self.drum_source(clip)?.3)
    }

    /// Zero-based pad and sixteenth; zero velocity clears the step. A short
    /// cycle's repeated cells edit their source, retaining step expression.
    pub fn set_drum_step(
        &mut self,
        id: ClipId,
        pad: usize,
        step: usize,
        velocity: u8,
    ) -> Result<()> {
        let (lane, index, mut fields, mut rack) = self.drum_source(id)?;
        ensure!(
            step < rack.steps() && velocity <= 127,
            "Invalid step or velocity"
        );
        let voice = rack.pads.get_mut(pad).context("Invalid drum pad")?;
        let source = if voice.cycle == 0 {
            step
        } else {
            step % usize::from(voice.cycle)
        };
        let (page, col) = (source / 16, source % 16);
        if voice.page(page)[col] == velocity {
            return self.audio.ensure_ready();
        }
        voice.page_mut(page)[col] = velocity;
        // Keep all unrelated data, including explicit defaults and precision
        // of numeric fields that would change on a typed round trip.
        let raw = &mut fields[KEY]["pads"][pad];
        if page == 0 {
            raw["steps"][col] = velocity.into();
        } else {
            raw["extra"] = serde_json::to_value(voice.extra)?;
        }
        fields.sort_all_objects();

        let doc = self.project().clone();
        let track = &doc.tracks()[lane];
        let old = &track.clips()[index];
        let rate = doc
            .media()
            .get(&old.media())
            .context("Missing drum media")?
            .native_rate();
        let native = ConstantTempoMap::new(doc.tempo(), rate)?;
        let frames =
            (rack.steps() as f64 * 15. * f64::from(rate) / doc.tempo().get()).round() as u64;
        let offset = u64::try_from(old.source_offset().get())?;
        let length = u64::try_from(native.ticks_to_samples(old.length()).get())?;
        ensure!(
            offset < frames && offset.saturating_add(length) <= frames + 1,
            "Clip trim exceeds drum pattern"
        );
        let engine_rate = self.audio.map.sample_rate();
        let extra = if engine_rate == rate {
            0
        } else {
            (frames * u64::from(engine_rate)).div_ceil(u64::from(rate))
        };
        let cost = (frames + extra) * 8;
        let remaining = self
            .import_remaining
            .checked_sub(cost)
            .context("Resident drum budget exhausted")?;
        ensure!(remaining >= cost + 44, "Insufficient drum render workspace");
        self.audio.ensure_ready()?;

        let media_id = MediaId::new();
        let clip = Clip::new(id, media_id, old.start(), old.length())?
            .with_source_offset(old.source_offset())?
            .with_gain_db(old.gain_db())?
            .with_fades(old.fade_in(), old.fade_out(), old.fade_shape())?
            .with_color(old.color())
            .with_name(old.name())
            .with_passthrough(Passthrough::from_json(fields.to_string()));
        let mut clips = track.clips().to_vec();
        clips[index] = Arc::new(clip);
        let mut tracks = doc.tracks().to_vec();
        tracks[lane] = Arc::new((**track).clone().with_clips(clips));

        let pcm = rack
            .render(doc.tempo().get(), rate, None)
            .map_err(anyhow::Error::msg)?;
        let name = format!("Rune Drums {media_id}.wav");
        let path = self.source.with_file_name(&name);
        let file = File::create_new(&path).context("Creating drum audio beside project")?;
        let result = (|| -> Result<()> {
            write_wave(file, &pcm, rate)?;
            let count = pcm.len() as u64;
            drop(pcm);
            let media = MediaRef::new(
                media_id,
                path.to_string_lossy().into_owned(),
                rizz_media::to_hex(&rizz_media::hash_file(&path)?),
                2,
                rate,
                count,
            )?
            .with_path_relative(Some(name));
            let next = Arc::new(
                (*doc)
                    .clone()
                    .with_tracks(tracks)
                    .with_media(Arc::new(media.clone())),
            );
            let limit = project::admission(&next, engine_rate, self.source())?;
            VerifiedSnapshot::capture(&path, &media, limit.min(remaining))?.import(
                ImportOptions {
                    engine_rate: Some(engine_rate),
                    cache: Some(self.audio.cache.clone()),
                    ..Default::default()
                },
            )?;
            self.audio.rebuild(&next)?;
            self.import_remaining = remaining;
            self.history.push("Edit drum step", next);
            Ok(())
        })();
        if result.is_err() {
            self.audio.cache.evict(media_id);
            let _ = std::fs::remove_file(path);
        }
        result
    }
}

fn write_wave(file: File, pcm: &[[f32; 2]], rate: u32) -> Result<()> {
    let mut out = BufWriter::new(file);
    let bytes = u32::try_from(pcm.len() * 8)?;
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + bytes).to_le_bytes())?;
    out.write_all(b"WAVEfmt \x10\0\0\0\x03\0\x02\0")?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * 8).to_le_bytes())?;
    out.write_all(b"\x08\0\x20\0data")?;
    out.write_all(&bytes.to_le_bytes())?;
    for sample in pcm.iter().flatten() {
        out.write_all(&sample.to_le_bytes())?;
    }
    out.flush()?;
    out.get_ref().sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{fs, path::PathBuf};

    struct Song(PathBuf);

    impl Drop for Song {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture(change: impl FnOnce(&mut Value)) -> Result<(Song, DocumentController)> {
        let dir = std::env::temp_dir().join(format!("rune-drums-{}", MediaId::new()));
        fs::create_dir(&dir)?;
        let song = Song(dir.clone());
        let path = dir.join("drums.rizz.json");
        let mut file: Value = serde_json::from_str(include_str!(
            "../../../../examples/afterglow/Afterglow.rizz.json"
        ))?;
        let project = &mut file["project"];
        project["media"] = json!([project["media"][0]]);
        project["tracks"] = json!([project["tracks"][0]]);
        let track = &mut project["tracks"][0];
        let clip = &mut track["clips"][0];
        clip["length_ticks"] = json!(3840);
        clip["future"] = json!({"preserve":[3,4]});
        clip[KEY] = json!(Rack::preset("empty").unwrap());
        change(track);
        fs::write(
            dir.join("break.wav"),
            include_bytes!("../../../../examples/afterglow/break.wav"),
        )?;
        fs::write(&path, serde_json::to_vec(&file)?)?;
        Ok((song, DocumentController::open(path, true)?))
    }

    #[test]
    fn step_print_is_audible_isolated_undoable_and_persistent() -> Result<()> {
        let (_song, mut ctl) = fixture(|_| {})?;
        let before = ctl.project().clone();
        let original = before.tracks()[0].clips()[0].clone();
        let id = original.id();
        ctl.set_drum_step(id, 0, 0, 117)?;
        let edited = ctl.project().clone();
        let clips = edited.tracks()[0].clips();
        assert_ne!(clips[0].media(), original.media());
        assert!(Arc::ptr_eq(&clips[1], &before.tracks()[0].clips()[1]));
        let audio = ctl.native_audio(clips[0].media()).unwrap();
        assert_eq!(audio.frames(), 96000);
        assert!(audio.channel(0).iter().any(|v| v.abs() > 0.1));
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&before, ctl.project()));
        ctl.set_drum_step(id, 0, 0, 0)?;
        assert!(ctl.redo()?);
        let reopened = DocumentController::open(ctl.save_copy()?, true)?;
        assert_eq!(reopened.drum_rack(id)?.pads[0].steps[0], 117);
        let data: Value = serde_json::from_str(
            reopened.project().tracks()[0].clips()[0]
                .passthrough()
                .as_json()
                .unwrap(),
        )?;
        assert_eq!(data["future"], json!({"preserve":[3,4]}));
        ctl.set_drum_step(id, 0, 0, 0)?;
        let silent = ctl
            .native_audio(ctl.project().tracks()[0].clips()[0].media())
            .unwrap();
        assert!(silent.channel(0).iter().all(|v| *v == 0.));
        Ok(())
    }

    #[test]
    fn rejects_locked_frozen_and_unsupported_recipes_before_printing() -> Result<()> {
        for case in 0..4 {
            let (song, mut ctl) = fixture(|track| match case {
                0 => track["locked"] = json!(true),
                1 => track["clips"][0]["org.rizzdaw.locked"] = json!(true),
                2 => track["clips"][1]["org.rizzdaw.freeze"] = json!({}),
                _ => track["clips"][0][KEY]["future"] = json!(true),
            })?;
            let id = ctl.project().tracks()[0].clips()[0].id();
            assert!(ctl.set_drum_step(id, 0, 0, 127).is_err());
            assert!(!ctl.undo_stack().can_undo());
            assert_eq!(fs::read_dir(&song.0)?.count(), 2);
        }
        Ok(())
    }

    #[test]
    fn extended_pages_and_repeating_lanes_keep_expression() -> Result<()> {
        let (_song, mut ctl) = fixture(|track| {
            let mut rack = Rack::preset("empty").unwrap();
            rack.resize(8, 32).unwrap();
            rack.pads[6].cycle = 20;
            rack.pads[6].expression[1].ratchets[2] = 3;
            track["clips"][0][KEY] = json!(rack);
            track["clips"][0]["length_ticks"] = json!(7680);
        })?;
        let id = ctl.project().tracks()[0].clips()[0].id();
        assert!(ctl.set_drum_step(id, 6, 32, 127).is_err());
        assert!(ctl.set_drum_step(id, 6, 18, 128).is_err());
        ctl.set_drum_step(id, 6, 18, 72)?;
        ctl.set_drum_step(id, 6, 21, 35)?;
        let rack = ctl.drum_rack(id)?;
        assert_eq!(rack.pads[6].extra[0][2], 72);
        assert_eq!(rack.pads[6].steps[1], 35);
        assert_eq!(rack.pads[6].expression[1].ratchets[2], 3);
        Ok(())
    }
}
