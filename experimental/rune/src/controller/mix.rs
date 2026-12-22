use super::DocumentController;
use anyhow::{Context, Result, ensure};
use rizz_core::edit::{EditCommand, TrackMix};
use rizz_core::{Db, DeviceKind, Document, Track, TrackId};
use std::{collections::HashSet, sync::Arc};

impl DocumentController {
    /// Offset every selected fader (dB) and pan (linear) from the same snapshot.
    /// Capture `project().clone()` and `document_revision()` together; even
    /// undoing back to the same snapshot invalidates a previous selection.
    /// Pass zero for an unchanged axis. Reject the whole move rather than
    /// clamping individual strips outside the mixer range (-150..=6 dB,
    /// -1..=1 pan). A fader at -inf stays silent.
    pub fn adjust_group_mix(
        &mut self,
        snapshot: &Arc<Document>,
        revision: u64,
        tracks: &[TrackId],
        gain_delta_db: f32,
        pan_delta: f32,
    ) -> Result<()> {
        ensure!(
            Arc::ptr_eq(snapshot, self.project()) && revision == self.document_revision(),
            "Project changed · select the tracks again"
        );
        ensure!(
            self.extensions.newer_schema.is_none(),
            "Newer project is read-only"
        );
        ensure!(
            !self.history.in_gesture() && !self.plugin_changes_pending(),
            "Finish the current edit first"
        );
        ensure!(
            gain_delta_db.is_finite() && pan_delta.is_finite(),
            "Invalid mix offset"
        );
        ensure!(!tracks.is_empty(), "Select tracks first");
        let mut remaining: HashSet<_> = tracks.iter().copied().collect();
        ensure!(
            remaining.len() == tracks.len(),
            "Duplicate track in mix group"
        );

        let mut staged = snapshot.tracks().to_vec();
        let mut changed = false;
        for track in &mut staged {
            if !remaining.remove(&track.id()) {
                continue;
            }
            ensure!(!self.track_locked(track.id())?, "Unlock the track first");
            let mut volume = track.volume_db();
            if gain_delta_db != 0. && volume != Db::NEG_INF {
                let db = volume.get() + gain_delta_db;
                ensure!(
                    db >= rizz_engine::VOLUME_FLOOR_DB,
                    "Track volume below mixer floor"
                );
                volume = Db::new(db).context("Invalid track volume")?;
            }
            let pan = track.pan() + pan_delta;
            if volume != track.volume_db() || pan != track.pan() {
                *track = Arc::new((**track).clone().with_volume_db(volume)?.with_pan(pan)?);
                changed = true;
            }
        }
        ensure!(remaining.is_empty(), "Track no longer exists");
        if !changed {
            return self.audio.ensure_ready();
        }

        // Per-strip fast writes would expose a partial group to the callback.
        // Submit one immutable graph before advancing history or consuming redo.
        let next = Arc::new(snapshot.as_ref().clone().with_tracks(staged));
        self.audio.rebuild(&next)?;
        self.history.push("Adjust group mix", next);
        Ok(())
    }

    /// Query the submitted plan rather than reconstructing its solo graph in the UI.
    pub fn track_gate_open(&self, track: TrackId) -> Option<bool> {
        self.audio.plan.track_gate_open(track)
    }

    // As with pan and volume, these are downstream of the frozen source.
    // docs/freeze.md keeps track mix live; only source edits require thawing.
    pub fn set_mute(&mut self, track: TrackId, mute: bool) -> Result<()> {
        let current = self.project().track(track).context("track not found")?;
        if current.mute() == mute {
            return self.audio.ensure_ready();
        }
        self.edit(EditCommand::SetTrackMix {
            track,
            mix: TrackMix::Mute(mute),
        })
    }

    pub fn set_solo(&mut self, track: TrackId, solo: bool) -> Result<()> {
        let current = self.project().track(track).context("track not found")?;
        if current.solo() == solo {
            return self.audio.ensure_ready();
        }
        self.edit(EditCommand::SetTrackMix {
            track,
            mix: TrackMix::Solo(solo),
        })
    }

    pub fn set_master_volume(&mut self, db: f32) -> Result<()> {
        let volume_db = Db::new(db).context("invalid master volume")?;
        if self.project().master().volume_db() == volume_db {
            return self.audio.ensure_ready();
        }
        // apply() checks the master ceiling before we submit the replacement plan.
        self.edit(EditCommand::SetMasterVolume { volume_db })
    }

    /// Write a transient mix preview through the pinned plan's atomic fast-parameter
    /// blocks. This does not touch document history; callers pair it with one
    /// validated edit when the gesture commits or with a restore preview on cancel.
    pub fn preview_mix(&mut self, command: &EditCommand) -> Result<bool> {
        self.audio.fast_mix(command)
    }

    /// Whether any device slot is an activated external instrument. Embedded
    /// pattern instruments are data-driven and are detected by the presentation layer.
    pub fn has_external_instrument(&self, track: &Track) -> bool {
        track.devices().iter().any(|slot| match slot.kind() {
            DeviceKind::Clap { instance, .. } => self.audio.plugins.host.is_instrument(*instance),
            DeviceKind::Builtin(_) => false,
        })
    }
}

#[cfg(test)]
mod group_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn song() -> Result<DocumentController> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        DocumentController::open(path, true)
    }

    #[test]
    fn frozen_source_stays_locked_while_mix_changes() -> Result<()> {
        let mut c = song()?;
        let track = c.project().tracks()[0].as_ref().clone();
        let clip =
            track.clips()[0]
                .as_ref()
                .clone()
                .with_passthrough(rizz_core::Passthrough::from_json(
                    r#"{"org.rizzdaw.freeze":{}}"#,
                ));
        let (id, source) = (track.id(), clip.id());
        let frozen = track.with_clips(vec![clip.into()]);
        let doc = c
            .project()
            .as_ref()
            .clone()
            .with_tracks(vec![frozen.into()]);
        c.audio.rebuild(&doc)?;
        c.history = crate::controller::History::new(doc.into());
        c.set_solo(id, true)?;
        c.set_mute(id, true)?;
        assert!(c.set_clip_gain(source, -6.0).is_err());
        assert!(c.undo()?);
        let track = c.project().track(id).unwrap();
        assert!(track.solo() && !track.mute());
        assert!(rizz_engine::freeze::is_frozen(track));
        Ok(())
    }

    #[test]
    fn mix_validation_and_equal_requests_preserve_redo() -> Result<()> {
        let mut c = song()?;
        let track = c.project().tracks()[0].id();
        c.set_mute(track, true)?;
        c.set_solo(track, true)?;
        c.set_master_volume(6.0)?;
        c.set_master_volume(f32::NEG_INFINITY)?;
        assert_eq!(c.project().master().volume_db(), Db::NEG_INF);
        assert!(c.undo()?);
        for db in [6.01, f32::INFINITY, f32::NAN] {
            assert!(c.set_master_volume(db).is_err());
        }
        let missing = TrackId::new();
        assert!(c.set_mute(missing, false).is_err());
        assert!(c.set_solo(missing, false).is_err());
        c.set_master_volume(6.0)?;
        c.set_mute(track, true)?;
        c.set_solo(track, true)?;
        assert!(c.redo()?);
        let channel = c.project().track(track).unwrap();
        assert!(channel.mute() && channel.solo());
        assert_eq!(c.project().master().volume_db(), Db::NEG_INF);
        Ok(())
    }
}
