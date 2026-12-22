use super::DocumentController;
use anyhow::{Context, Result, ensure};
use rizz_core::document::MAX_VOLUME_DB;
use rizz_core::edit::{EditCommand, TrackMix};
use rizz_core::{Db, DeviceKind, Document, Track, TrackId};
use rizz_engine::VOLUME_FLOOR_DB;
use rizz_engine::mix::{v2, validate_graph};
use std::{collections::HashSet, sync::Arc};

#[derive(Clone, Copy)]
enum Output {
    Keep,
    Set(Option<TrackId>),
}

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
        self.edit_group_mix(snapshot, revision, tracks, gain_delta_db, pan_delta, &[])
    }

    /// Apply relative offsets and/or absolute strip properties in one plan swap.
    /// An axis can be offset OR set, never both. Absolute zero is a real set;
    /// omitted properties keep each member's value, including mixed mute/solo.
    /// These are base controls: Mix Map automation stays in the routing patch.
    pub fn edit_group_mix(
        &mut self,
        snapshot: &Arc<Document>,
        revision: u64,
        tracks: &[TrackId],
        gain_delta_db: f32,
        pan_delta: f32,
        absolute: &[TrackMix],
    ) -> Result<()> {
        self.apply_group_mix(
            snapshot,
            revision,
            tracks,
            [gain_delta_db, pan_delta],
            absolute,
            Output::Keep,
        )
    }

    /// Set all marked main outputs to a group bus, or Master (`None`). Any
    /// simultaneous `[dB, linear pan]` offsets and strip settings share the swap.
    pub fn route_group_mix(
        &mut self,
        snapshot: &Arc<Document>,
        revision: u64,
        tracks: &[TrackId],
        output: Option<TrackId>,
        offsets: [f32; 2],
        absolute: &[TrackMix],
    ) -> Result<()> {
        self.apply_group_mix(
            snapshot,
            revision,
            tracks,
            offsets,
            absolute,
            Output::Set(output),
        )
    }

    fn apply_group_mix(
        &mut self,
        snapshot: &Arc<Document>,
        revision: u64,
        tracks: &[TrackId],
        [gain_delta_db, pan_delta]: [f32; 2],
        absolute: &[TrackMix],
        output: Output,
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
        if let Output::Set(Some(id)) = output {
            // The graph compiler tolerates dangling imported edges. A new
            // assignment must resolve to an actual, writable group bus.
            let bus = snapshot.track(id).context("Output bus no longer exists")?;
            ensure!(!remaining.contains(&id), "A strip cannot feed itself");
            ensure!(
                v2::Patch::read(bus).map_err(anyhow::Error::msg)?.role == v2::Role::Group,
                "Choose a group bus or Master"
            );
            ensure!(!self.track_locked(id)?, "Unlock {} first", bus.name());
        }

        let (mut gain, mut balance, mut mute, mut solo) = (None, None, None, None);
        for &property in absolute {
            match property {
                TrackMix::Volume(db) if gain.is_none() && gain_delta_db == 0. => {
                    ensure!(
                        db == Db::NEG_INF || (VOLUME_FLOOR_DB..=MAX_VOLUME_DB).contains(&db.get()),
                        "Gain must be −∞ or {VOLUME_FLOOR_DB}…+{MAX_VOLUME_DB} dB"
                    );
                    gain = Some(db);
                }
                TrackMix::Pan(pan) if balance.is_none() && pan_delta == 0. => {
                    ensure!((-1.0..=1.0).contains(&pan), "Pan must be −100…+100%");
                    balance = Some(pan);
                }
                TrackMix::Mute(on) if mute.is_none() => mute = Some(on),
                TrackMix::Solo(on) if solo.is_none() => solo = Some(on),
                _ => anyhow::bail!("Choose only one change per mix control"),
            }
        }

        let mut staged = snapshot.tracks().to_vec();
        let mut changed = false;
        let mut routed = false;
        for track in &mut staged {
            if !remaining.remove(&track.id()) {
                continue;
            }
            ensure!(
                !self.track_locked(track.id())?,
                "Unlock {} first",
                track.name()
            );
            let mut volume = gain.unwrap_or(track.volume_db());
            if gain_delta_db != 0. && volume != Db::NEG_INF {
                let db = volume.get() + gain_delta_db;
                ensure!(
                    (VOLUME_FLOOR_DB..=MAX_VOLUME_DB).contains(&db),
                    "Gain outside {VOLUME_FLOOR_DB}…+{MAX_VOLUME_DB} dB on {}",
                    track.name()
                );
                volume = Db::new(db).context("Invalid track volume")?;
            }
            let pan = balance.unwrap_or(track.pan() + pan_delta);
            ensure!(
                (-1.0..=1.0).contains(&pan),
                "Pan outside −100…+100% on {}",
                track.name()
            );
            let mute = mute.unwrap_or(track.mute());
            let solo = solo.unwrap_or(track.solo());
            if (volume, pan, mute, solo)
                != (track.volume_db(), track.pan(), track.mute(), track.solo())
            {
                *track = Arc::new(
                    (**track)
                        .clone()
                        .with_volume_db(volume)?
                        .with_pan(pan)?
                        .with_mute(mute)
                        .with_solo(solo),
                );
                changed = true;
            }
            if let Output::Set(target) = output {
                let mut patch = v2::Patch::read(track).map_err(anyhow::Error::msg)?;
                if patch.output != target {
                    patch.output = target;
                    *track = Arc::new(patch.apply(track).map_err(anyhow::Error::msg)?);
                    routed = true;
                }
            }
        }
        ensure!(remaining.is_empty(), "Track no longer exists");
        if !changed && !routed {
            return self.audio.ensure_ready();
        }

        // Per-strip fast writes would expose a partial group to the callback.
        // Submit one immutable graph before advancing history or consuming redo.
        let next = Arc::new(snapshot.as_ref().clone().with_tracks(staged));
        // As in commit_routing, check the complete graph (including sends,
        // duck and device keys) before submitting anything to the engine.
        if routed {
            validate_graph(&next).map_err(anyhow::Error::msg)?;
        }
        self.audio.rebuild(&next)?;
        self.history.push(
            if routed {
                "Route group mix"
            } else {
                "Adjust group mix"
            },
            next,
        );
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
