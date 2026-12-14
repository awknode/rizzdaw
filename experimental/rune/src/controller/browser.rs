//! Place a whole resident source, independently of any edits to its existing clips.
use super::*;
use rizz_core::{Clip, ConstantTempoMap};

impl DocumentController {
    pub fn place_media(&mut self, media: MediaId, track: TrackId, tick: i64) -> Result<ClipId> {
        let doc = self.project();
        let target = doc.track(track).context("Select a track first")?;
        rizz_engine::freeze::ensure_editable(target).map_err(anyhow::Error::msg)?;
        let flags: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(target.passthrough().as_json().unwrap_or("{}"))?;
        ensure!(
            !["locked", "org.rizzdaw.locked"]
                .iter()
                .any(|key| flags.get(*key).and_then(|v| v.as_bool()) == Some(true)),
            "Track is locked"
        );
        for clip in target.clips() {
            if let Some(data) = clip.passthrough().as_json() {
                ensure!(
                    !data.contains("org.rizzdaw.comp.v1")
                        && !data.contains("org.rizzdaw.crossfade.v1"),
                    "Resolve comps and crossfades first"
                );
            }
        }

        // The cache can outlive an undone import. Require membership in this snapshot too.
        let source = doc
            .media()
            .get(&media)
            .context("Source no longer in project")?;
        ensure!(self.native_audio(media).is_some(), "Audio is not resident");
        let map = ConstantTempoMap::new(doc.tempo(), source.native_rate())?;
        let length = map.samples_to_ticks(Samples(i64::try_from(source.length_frames())?));
        let end = tick
            .checked_add(length.get())
            .context("Clip end out of range")?;
        ensure!(
            tick >= 0 && self.audio.map.ticks_to_samples(Ticks(end)) < Samples(i64::MAX / 2),
            "Placement out of range"
        );
        let name = source
            .path_relative()
            .unwrap_or(source.path_absolute())
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("Audio");
        let id = ClipId::new();
        let clip = Clip::new(id, media, Ticks(tick), length)?.with_name(name);
        self.edit(EditCommand::AddClip { track, clip })?;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_reuses_resident_audio_in_one_undo_step() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let mut ctl = Controller::open(path, true)?;
        let before = ctl.project().clone();
        let track = before.tracks()[0].id();
        let media = before.tracks()[0].clips()[0].media();
        let pcm = ctl.native_audio(media).unwrap();
        assert!(ctl.place_media(media, track, i64::MAX).is_err());
        assert!(ctl.place_media(MediaId::new(), track, 0).is_err());
        assert!(!ctl.undo_stack().can_undo());
        let id = ctl.place_media(media, track, 960)?;
        let clip = ctl.project().track(track).unwrap().clip(id).unwrap();
        assert_eq!(
            (clip.media(), clip.start(), clip.length()),
            (media, Ticks(960), Ticks(7680))
        );
        assert_eq!(before.media().len(), ctl.project().media().len());
        assert!(Arc::ptr_eq(&pcm, &ctl.native_audio(media).unwrap()));
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&before, ctl.project()));
        Ok(())
    }
}
