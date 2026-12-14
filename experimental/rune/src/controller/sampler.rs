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
        let (_, region) = self.sampler_region(id)?;
        let cuts = std::array::from_fn(|i| region.len() * i / 16);
        self.print_sampler_cuts(id, rack, hit, cuts, [reverse; 16])
    }

    /// Native-frame boundaries relative to the selected clip, end exclusive.
    /// Direction belongs to the source slot, even if multiple pads map to it.
    pub fn print_sampler_cuts(
        &mut self,
        id: ClipId,
        rack: &Rack,
        hit: Option<usize>,
        cuts: [usize; 17],
        reverse: [bool; 16],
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
            hit.is_some() || (0..rack.pads.len()).any(|i| rack.active(i)),
            "Place a slice on the grid first"
        );
        ensure!(
            cuts[16] <= region.len() && cuts.windows(2).all(|w| w[0] < w[1]),
            "Slice boundaries must increase within the selected clip"
        );
        let solo = hit
            .map(|i| -> Result<usize> {
                let pad = rack.pads.get(i).context("Pad outside this rack")?;
                // Rack validation enforces canonical slice:1 through slice:16.
                Ok(pad.sound[6..].parse::<usize>()? - 1)
            })
            .transpose()?;
        self.audio.ensure_ready()?;
        let rate = audio.sample_rate();
        let left = audio.channel(0);
        let right = audio.channel(usize::from(audio.num_channels() > 1));
        // A solo uses exactly its own width so pitch and decay give a natural
        // duration. Bars pad short slots with silence, never adjacent audio.
        let width = match solo {
            Some(i) => cuts[i + 1] - cuts[i],
            None => cuts.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(0),
        };
        ensure!(
            width <= 3_000_000 / 16,
            "Trim slices to at most 187,500 frames each"
        );
        // Keep the Rack's exact rounding (including its last remainder) for
        // unedited banks, rather than applying a padding fade to short slots.
        let even: [usize; 17] = std::array::from_fn(|i| region.len() * i / 16);
        let frames = if cuts == even {
            region.len()
        } else {
            width * 16
        };
        let mut bank = vec![[0.; 2]; frames];
        for i in 0..16 {
            if solo.is_some_and(|index| i != index) {
                continue;
            }
            let slot = &mut bank[frames * i / 16..frames * (i + 1) / 16];
            let n = cuts[i + 1] - cuts[i];
            let start = region.start + cuts[i];
            // Rack ramps the ends of each slot. De-click an earlier transition
            // to padding ourselves, after reversal, in playback order.
            let fade = if n < slot.len() {
                (n / 3).min(rate as usize / 500)
            } else {
                0
            };
            for (j, frame) in slot[..n].iter_mut().enumerate() {
                let k = start + if reverse[i] { n - 1 - j } else { j };
                let gain = if j >= n - fade {
                    (n - 1 - j) as f32 / fade as f32
                } else {
                    1.
                };
                ensure!(
                    left[k].abs() <= 32. && right[k].abs() <= 32.,
                    "Invalid or excessive sample level"
                );
                *frame = [left[k] * gain, right[k] * gain];
            }
        }
        let pcm = match hit {
            Some(i) => rack.hit(i, rate, Some(&bank)),
            None => rack.render(self.project().tempo().get(), rate, Some(&bank)),
        }
        .map_err(anyhow::Error::msg)?;
        drop(bank);
        ensure!(
            44 + pcm.len() as u64 * 8 <= self.import_remaining,
            "Resident import budget exhausted"
        );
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
    fn custom_cuts_keep_natural_solo_length_and_silence_between_repeats() -> Result<()> {
        let (_dir, mut ctl, id, mut rack) = source(|_| {})?;
        let (audio, _) = ctl.sampler_region(id)?;
        let mut cuts = std::array::from_fn(|i| i * 3000);
        cuts[0] = 200;
        cuts[1] = 2200;
        let mut reverse = [false; 16];
        reverse[0] = true;
        rack.resize(4, 16).map_err(anyhow::Error::msg)?;
        rack.pads[0].expression[0].ratchets[4] = 2;
        let solo = ctl.print_sampler_cuts(id, &rack, Some(0), cuts, reverse)?;
        let clip = ctl.project().tracks()[0].clip(solo).unwrap();
        let hit = ctl.native_audio(clip.media()).unwrap();
        assert_eq!(hit.frames(), 2000);
        assert_eq!(hit.channel(0)[200], audio.channel(0)[13999]);
        let bar = ctl.print_sampler_cuts(id, &rack, None, cuts, reverse)?;
        let clip = ctl.project().tracks()[0].clip(bar).unwrap();
        let pcm = ctl.native_audio(clip.media()).unwrap();
        for onset in [24000, 27000] {
            assert_eq!(
                &pcm.channel(0)[onset + 100..onset + 1900],
                &hit.channel(0)[100..1900]
            );
            assert!(
                pcm.channel(0)[onset + 2000..onset + 3000]
                    .iter()
                    .all(|&x| x == 0.)
            );
        }
        Ok(())
    }

    #[test]
    fn crossed_or_stale_cuts_and_exhausted_budget_cannot_publish() -> Result<()> {
        let (dir, mut ctl, id, rack) = source(|_| {})?;
        let even = std::array::from_fn(|i| i * 3000);
        for (edge, value) in [(1, 0), (3, 1), (16, usize::MAX)] {
            let mut cuts = even;
            cuts[edge] = value;
            assert!(
                ctl.print_sampler_cuts(id, &rack, None, cuts, [false; 16])
                    .is_err()
            );
        }
        ctl.import_remaining = 0;
        assert!(
            ctl.print_sampler_cuts(id, &rack, None, even, [false; 16])
                .is_err()
        );
        assert_eq!(fs::read_dir(&dir.0)?.count(), 2);
        assert!(!ctl.undo_stack().can_undo());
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
