//! Non-RT slice printing. The Rack consumes sixteen equal native-rate slots.
//! Print ordinary audio, not a drum recipe that would depend on a missing bank.
use super::DocumentController;
use anyhow::{Context, Result, ensure};
use rizz_core::{ClipId, ConstantTempoMap, MediaId, TimeMap};
use rizz_engine::rack::Rack;
use rizz_media::DecodedBuffer;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::ops::Range;
use std::sync::Arc;

impl DocumentController {
    /// Read the same trimmed, pre-gain region for the waveform and the renderer.
    pub fn sampler_region(&self, id: ClipId) -> Result<(Arc<DecodedBuffer>, Range<usize>)> {
        let clip = self.gain_target(id)?;
        let audio = self
            .native_audio(clip.media())
            .context("Sampler source offline")?;
        let map = ConstantTempoMap::new(self.project().tempo(), audio.sample_rate())?;
        let start = usize::try_from(clip.source_offset().get())?;
        let length = usize::try_from(map.ticks_to_samples(clip.length()).get())?;
        let end = start.saturating_add(length).min(audio.frames());
        ensure!(
            (16..=3_000_000).contains(&end.saturating_sub(start)),
            "Trim the source to 16–3,000,000 native frames"
        );
        ensure!(
            (8000..=192000).contains(&audio.sample_rate()),
            "Choose 8–192 kHz audio"
        );
        Ok((audio, start..end))
    }

    /// A hit uses its natural length. A sequence runs for one project bar.
    /// Use the standard import transaction for placement guards (including
    /// legacy locks), budget, verified decode, plan swap and one undo entry.
    pub fn print_sampler(
        &mut self,
        id: ClipId,
        rack: &Rack,
        hit: Option<usize>,
        reverse: bool,
    ) -> Result<ClipId> {
        let (audio, region) = self.sampler_region(id)?;
        let track = self
            .project()
            .tracks()
            .iter()
            .find(|t| t.clip(id).is_some())
            .context("Source track missing")?;
        let target = track.id();
        let at = track
            .clips()
            .iter()
            .map(|c| c.end().get())
            .max()
            .context("Source clip missing")?;
        rack.validate().map_err(anyhow::Error::msg)?;
        ensure!(
            rack.steps() == 16 && rack.pads.iter().all(|p| p.sound.starts_with("slice:")),
            "Expected a one-bar slice rack"
        );
        ensure!(
            hit.is_some() || rack.pads.iter().any(|p| p.steps.iter().any(|&v| v > 0)),
            "Place a slice on the grid first"
        );
        self.audio.ensure_ready()?;
        let rate = audio.sample_rate();
        let left = audio.channel(0);
        let right = audio.channel(usize::from(audio.num_channels() > 1));
        let mut bank: Vec<_> = region.map(|i| [left[i], right[i]]).collect();
        if reverse {
            let n = bank.len();
            for i in 0..16 {
                bank[n * i / 16..n * (i + 1) / 16].reverse();
            }
        }
        let pcm = match hit {
            Some(i) => rack.hit(i, rate, Some(&bank)),
            None => rack.render(self.project().tempo().get(), rate, Some(&bank)),
        }
        .map_err(anyhow::Error::msg)?;
        drop(bank);
        let path = self
            .source
            .with_file_name(format!("Rune Slice {}.wav", MediaId::new()));
        let file = File::create_new(&path).context("Creating sampler print beside the project")?;
        let result = write_pcm(file, rate, &pcm).and_then(|()| {
            drop(pcm);
            self.import_audio(&path, target, at)
        });
        if result.is_err() {
            let _ = std::fs::remove_file(path);
        }
        result
    }
}

fn write_pcm(file: File, rate: u32, frames: &[[f32; 2]]) -> Result<()> {
    let mut out = BufWriter::new(file);
    let bytes = u32::try_from(frames.len() * 8)?;
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + bytes).to_le_bytes())?;
    out.write_all(b"WAVEfmt \x10\0\0\0\x03\0\x02\0")?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * 8).to_le_bytes())?;
    out.write_all(b"\x08\0\x20\0data")?;
    out.write_all(&bytes.to_le_bytes())?;
    for sample in frames.iter().flatten() {
        out.write_all(&sample.to_le_bytes())?;
    }
    out.flush()?;
    out.get_ref().sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::{fs, path::PathBuf};

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn source(edit: impl FnOnce(&mut Value)) -> Result<(Folder, DocumentController, ClipId, Rack)> {
        let dir = Folder(std::env::temp_dir().join(format!("slice-{}", MediaId::new())));
        fs::create_dir(&dir.0)?;
        let mut data: Value = serde_json::from_str(include_str!(
            "../../../../examples/afterglow/Afterglow.rizz.json"
        ))?;
        let project = &mut data["project"];
        project["tracks"] = json!([project["tracks"][0]]);
        project["media"] = json!([project["media"][0]]);
        let track = &mut project["tracks"][0];
        track["clips"] = json!([track["clips"][0]]);
        track["clips"][0]["source_offset_frames"] = json!(12000);
        track["clips"][0]["length_ticks"] = json!(1920);
        track["clips"][0]["future"] = json!([4, 7]);
        edit(track);
        let path = dir.0.join("song.rizz.json");
        fs::write(&path, serde_json::to_vec(&data)?)?;
        fs::write(
            dir.0.join("break.wav"),
            include_bytes!("../../../../examples/afterglow/break.wav"),
        )?;
        let ctl = DocumentController::open(path, true)?;
        let id = ctl.project().tracks()[0].clips()[0].id();
        let mut rack = Rack::preset("empty").unwrap();
        for pad in &mut rack.pads {
            pad.sound = "slice:1".into();
            pad.gain_db = 0.;
        }
        rack.pads[0].steps[4] = 127;
        Ok((dir, ctl, id, rack))
    }

    #[test]
    fn trimmed_hit_and_bar_are_real_undoable_audio() -> Result<()> {
        let (_dir, mut ctl, id, rack) = source(|_| {})?;
        let before = ctl.project().clone();
        let old = &before.tracks()[0].clips()[0];
        let (audio, region) = ctl.sampler_region(id)?;
        assert_eq!(region, 12000..60000);
        let hit = ctl.print_sampler(id, &rack, Some(0), true)?;
        let track = &ctl.project().tracks()[0];
        let clip = track.clip(hit).unwrap();
        assert_eq!(clip.start(), old.end());
        let printed = ctl.native_audio(clip.media()).unwrap();
        assert_eq!(printed.frames(), 3000);
        assert_eq!(printed.channel(0), printed.channel(1));
        assert_eq!(printed.channel(0)[1000], audio.channel(0)[13999]);
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&before, ctl.project()));
        assert!(ctl.redo()?);
        let bar = ctl.print_sampler(id, &rack, None, false)?;
        let reopened = DocumentController::open(ctl.save_copy()?, true)?;
        let track = &reopened.project().tracks()[0];
        assert_eq!(track.clip(id).unwrap().passthrough(), old.passthrough());
        let pcm = reopened
            .native_audio(track.clip(bar).unwrap().media())
            .unwrap();
        assert_eq!(pcm.frames(), 96000);
        assert!(pcm.channel(0)[..24000].iter().all(|&s| s == 0.));
        assert!(pcm.channel(0)[24000..27000].iter().any(|&s| s != 0.));
        Ok(())
    }

    #[test]
    fn protected_or_invalid_print_leaves_no_file_or_history() -> Result<()> {
        for case in 0..4 {
            let (dir, mut ctl, id, rack) = source(|track| match case {
                0 => track["locked"] = json!(true),
                1 => track["clips"][0]["org.rizzdaw.locked"] = json!(true),
                2 => track["clips"][0]["org.rizzdaw.freeze"] = json!({}),
                _ => (),
            })?;
            assert!(
                ctl.print_sampler(id, &rack, (case == 3).then_some(16), false)
                    .is_err()
            );
            assert_eq!(fs::read_dir(&dir.0)?.count(), 2);
            assert!(!ctl.undo_stack().can_undo());
        }
        Ok(())
    }
}
