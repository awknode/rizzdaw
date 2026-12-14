//! Host gates shared by Arrange, keyboard commands and Studio.
use super::*;
use rizz_core::{ClipId, TrackId};
use rizz_engine::freeze::ensure_editable;

impl Session {
    pub(crate) fn set_frozen(&mut self, id: TrackId, frozen: bool) -> Result<(), String> {
        if self.read_only {
            return Err(rizz_persist::project::READ_ONLY_BANNER.into());
        }
        if self.is_saving()
            || self.media.importing()
            || self.waiting.is_some()
            || self.plugins.pending()
            || self.editor.undo_stack().in_gesture()
        {
            return Err("Finish editing, saving or importing before changing freeze.".into());
        }
        if frozen {
            let track = self.document().track(id).ok_or("Missing track")?;
            if rizz_engine::mix::MusicRack::read(track)?.is_some_and(|rack| !rack.bypass) {
                return Err("Bypass Rizz Rack before freezing the source instrument.".into());
            }
            if track.devices().iter().any(|d| matches!(d.kind(),DeviceKind::Clap {instance, ..} if self.host().is_instrument(*instance) || self.host().is_missing(*instance))) {
                return Err("Freeze supports native tones. Print the CLAP instrument to audio first.".into());
            }
            self.media.freeze_track(
                self.document().clone(),
                id,
                self.paths.local.join("Prints"),
                &self.audio,
            )
        } else {
            Media::unfreeze_track(&mut self.editor, id)?;
            self.audio.rebuild = true;
            Ok(())
        }
    }

    pub(super) fn check_frozen(&self, action: &ModelAction) -> Result<(), String> {
        use CommandId as K;
        use EditCommand as E;
        use ModelAction as A;
        let doc = self.document();
        let target = |id| doc.track(id).map_or(Ok(()), |t| ensure_editable(t));
        let sources = |ids: &[ClipId]| {
            for t in doc.tracks() {
                if ids.iter().any(|id| t.clip(*id).is_some()) {
                    ensure_editable(t)?;
                }
            }
            Ok(())
        };
        match action {
            A::Comp(edit) => sources(&[edit.take]),
            A::Crossfade { clips, .. } => sources(clips),
            A::UnlinkClip(clip) | A::RepeatLinked { clip, .. } => sources(&[*clip]),
            A::Edit(
                E::AddClip { track, .. } | E::PasteClips { track, .. } | E::RemoveTrack { track },
            ) => target(*track),
            A::Edit(E::MoveClip { clip, to_track, .. }) => {
                if let Some(id) = to_track {
                    target(*id)?;
                }
                sources(&[*clip])
            }
            A::Edit(
                E::TrimClip { clip, .. }
                | E::SplitClip { clip, .. }
                | E::SetFade { clip, .. }
                | E::SetClipGain { clip, .. },
            ) => sources(&[*clip]),
            A::Edit(E::DeleteClips { clips } | E::DuplicateClips { clips, .. }) => sources(clips),
            A::CopySelection
            | A::CutSelection
            | A::Command(K::Copy | K::Cut | K::Duplicate | K::Delete | K::Split) => {
                sources(&self.selection().clips)
            }
            A::Paste { .. } | A::Command(K::Paste) => self
                .selection()
                .track
                .or_else(|| doc.tracks().first().map(|t| t.id()))
                .map_or(Ok(()), target),
            A::SetTempo(_) | A::Edit(E::SetTempo { .. }) => {
                for t in doc.tracks() {
                    ensure_editable(t)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}
