//! Control-thread pattern preview. Commit the exact displayed notes through
//! the ordinary MIDI take path. No generator runs when a project is opened.
use crate::controller::{DocumentController, MidiNote};
use anyhow::{Result, ensure};
use manifold_pack_compose::euclidean_seq::compute_euclidean;
use rizz_core::{ClipId, Document, TrackId, time::TICKS_PER_BAR};
use std::sync::Arc;

/// One cycle per bar. Swing is the percentage of a pair occupied by the first
/// step; an unpaired last step always ends exactly on the next bar line.
#[derive(Clone, Copy, Debug)]
pub struct Rhythm {
    pub steps: u8,
    pub pulses: u8,
    pub rotation: u8,
    pub bars: u8,
    pub swing_percent: u8,
    pub gate_percent: u8,
    pub key: u8,
    pub velocity: u8,
    pub accent: u8,
}

pub struct Take {
    original: Arc<Document>,
    revision: u64,
    target: TrackId,
    start: i64,
    notes: Vec<MidiNote>,
}

impl Take {
    #[cfg(feature = "workspace-experimental")]
    pub fn start(&self) -> i64 {
        self.start
    }

    /// Positions relative to the requested start, at 960 PPQ.
    pub fn notes(&self) -> &[MidiNote] {
        &self.notes
    }

    pub fn commit(self, ctl: &mut DocumentController) -> Result<ClipId> {
        ensure!(
            self.revision == ctl.document_revision() && Arc::ptr_eq(&self.original, ctl.project()),
            "Project changed · preview the rhythm again"
        );
        ctl.record_midi(self.target, self.start, self.notes)
    }
}

impl Rhythm {
    fn validate(self) -> Result<()> {
        ensure!(
            (1..=32).contains(&self.steps)
                && (1..=self.steps).contains(&self.pulses)
                && self.rotation < self.steps
                && (1..=16).contains(&self.bars),
            "Invalid rhythm length or rotation"
        );
        ensure!(
            (50..=75).contains(&self.swing_percent)
                && (5..=95).contains(&self.gate_percent)
                && self.key <= 127
                && (1..=127).contains(&self.velocity)
                && self.accent <= 127,
            "Invalid rhythm feel or note"
        );
        Ok(())
    }

    fn ring(self) -> Result<[bool; 32]> {
        self.validate()?;
        let mut hits = [false; 32];
        compute_euclidean(
            self.steps.into(),
            self.pulses.into(),
            self.rotation.into(),
            &mut hits,
        );
        Ok(hits)
    }

    #[cfg(feature = "workspace-experimental")]
    pub fn hit_mask(self) -> Result<Vec<bool>> {
        Ok(self.ring()?[..usize::from(self.steps)].to_vec())
    }

    fn generate(self) -> Result<Vec<MidiNote>> {
        self.notes_for(&self.ring()?[..usize::from(self.steps)], &[])
    }

    // Rhythm has already been validated. An edited ring supplies the final
    // rotated mask; regenerating from pulse count would destroy manual hits.
    fn notes_for(self, hits: &[bool], arp: &[Option<i8>]) -> Result<Vec<MidiNote>> {
        ensure!(
            hits.len() == usize::from(self.steps) && arp.len() <= hits.len(),
            "Invalid step lane"
        );
        ensure!(hits.iter().any(|&hit| hit), "Enable a step to preview");
        ensure!(
            arp.iter()
                .flatten()
                .all(|&offset| (-24..=24).contains(&offset)
                    && (0..=127).contains(&(i16::from(self.key) + i16::from(offset)))),
            "Invalid MIDI offset"
        );
        let steps = i64::from(self.steps);
        // Each boundary is measured from the bar origin to prevent drift for
        // divisions that do not divide PPQ (e.g. seven and eleven).
        let edge = |step: i64| {
            let straight = |i: i64| i * TICKS_PER_BAR / steps;
            if step % 2 == 0 || step == steps {
                return straight(step);
            }
            let a = straight(step - 1);
            a + (straight(step + 1) - a) * i64::from(self.swing_percent) / 100
        };
        let mut notes =
            Vec::with_capacity(hits.iter().filter(|&&hit| hit).count() * usize::from(self.bars));
        for bar in 0..i64::from(self.bars) {
            for step in 0..steps {
                if !hits[step as usize] {
                    continue;
                }
                let t = edge(step);
                let offset = arp.get(step as usize).copied().flatten().unwrap_or(0);
                notes.push(MidiNote {
                    start: bar * TICKS_PER_BAR + t,
                    duration: ((edge(step + 1) - t) * i64::from(self.gate_percent) / 100).max(1),
                    key: (i16::from(self.key) + i16::from(offset)) as u8,
                    velocity: if step == 0 {
                        self.velocity.saturating_add(self.accent).min(127)
                    } else {
                        self.velocity
                    },
                });
            }
        }
        Ok(notes)
    }

    pub fn preview(self, ctl: &DocumentController, target: TrackId, start: i64) -> Result<Take> {
        self.take(ctl, target, start, self.generate()?)
    }

    /// A lone empty live starter can accept this take through `record_midi`.
    /// Otherwise reserve a fresh bar after *all* material, including audio and
    /// any empty clips on a populated track. Never guess from the selection.
    #[cfg(feature = "workspace-experimental")]
    pub fn preview_append(
        self,
        ctl: &DocumentController,
        target: TrackId,
        hits: &[bool],
        arp: &[Option<i8>],
    ) -> Result<Take> {
        use anyhow::Context;
        self.validate()?;
        ctl.ensure_midi_batch_ready()?;
        let track = ctl.project().track(target).context("Select a track")?;
        ensure!(!ctl.track_locked(target)?, "Unlock the track first");
        rizz_engine::freeze::ensure_editable(track).map_err(anyhow::Error::msg)?;
        let clips = track.clips();
        let starter = matches!(clips, [clip] if clip.start().get() == 0
            && clip.source_offset().get() == 0
            && clip.end().get() >= i64::from(self.bars) * TICKS_PER_BAR
            && crate::controller::forge::live_midi(track)
            && DocumentController::editable_midi_grid(track, clip)
                .is_ok_and(|grid| grid.notes.is_empty() && grid.bars >= i64::from(self.bars)));
        let start = if starter {
            0
        } else {
            let end = clips
                .iter()
                .map(|c| c.end().get())
                .max()
                .unwrap_or(0)
                .max(0);
            end.checked_add(TICKS_PER_BAR - 1)
                .context("Track too long")?
                / TICKS_PER_BAR
                * TICKS_PER_BAR
        };
        self.take(ctl, target, start, self.notes_for(hits, arp)?)
    }

    fn take(
        self,
        ctl: &DocumentController,
        target: TrackId,
        start: i64,
        notes: Vec<MidiNote>,
    ) -> Result<Take> {
        let Some(track) = ctl.project().track(target) else {
            anyhow::bail!("Invalid rhythm destination")
        };
        ensure!(
            start >= 0
                && start
                    .checked_add(i64::from(self.bars) * TICKS_PER_BAR)
                    .is_some(),
            "Invalid rhythm destination"
        );
        super::ensure_phrase_target(track)?;
        Ok(Take {
            original: ctl.project().clone(),
            revision: ctl.document_revision(),
            target,
            start,
            notes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BEAT: Rhythm = Rhythm {
        steps: 8,
        pulses: 3,
        rotation: 1,
        bars: 1,
        swing_percent: 60,
        gate_percent: 50,
        key: 48,
        velocity: 96,
        accent: 20,
    };

    #[test]
    fn downbeat_rotation_swing_and_odd_cycle_are_bounded() -> Result<()> {
        let notes = BEAT.generate()?;
        // E(3,8), rotated one step, hits steps 0, 3 and 6. A swung pair is 576+384 ticks.
        assert_eq!(
            notes
                .iter()
                .map(|n| (n.start, n.duration, n.velocity))
                .collect::<Vec<_>>(),
            [(0, 288, 116), (1536, 192, 96), (2880, 288, 96)]
        );
        let odd = Rhythm {
            steps: 7,
            pulses: 7,
            bars: 16,
            ..BEAT
        }
        .generate()?;
        assert_eq!(odd.len(), 112);
        assert_eq!(odd[105].start, 15 * 3840);
        assert!(
            odd.windows(2)
                .all(|p| p[0].start + p[0].duration <= p[1].start)
        );
        assert!(odd[111].start + odd[111].duration <= 16 * 3840);
        assert!(Rhythm { pulses: 9, ..BEAT }.generate().is_err());
        Ok(())
    }

    #[test]
    fn strings_cannot_preview_an_uncommittable_generic_take() -> Result<()> {
        let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let path = DocumentController::create(&folder.path().join("Strings.rizz"))?;
        let mut ctl = DocumentController::open(path, true)?;
        let blank = ctl.project().clone();
        let id = ctl.add_manifold_track(&blank)?;
        let before = ctl.project().clone();
        assert!(BEAT.preview(&ctl, id, 0).is_err());
        #[cfg(feature = "workspace-experimental")]
        assert!(
            BEAT.preview_append(&ctl, id, &BEAT.hit_mask()?, &[])
                .is_err()
        );
        assert!(Arc::ptr_eq(&before, ctl.project()));
        Ok(())
    }

    #[test]
    fn take_is_editable_undoable_and_never_replaces_an_edit() -> Result<()> {
        let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let path = DocumentController::create(&folder.path().join("Rhythm.rizz"))?;
        let mut ctl = DocumentController::open(path, true)?;
        let id = ctl.add_forge_track("Gold Finch")?;
        let stale = BEAT.preview(&ctl, id, 0)?;
        let clip_id = BEAT.preview(&ctl, id, 0)?.commit(&mut ctl)?;
        let clip = ctl.project().track(id).unwrap().clips()[0].clone();
        assert_eq!(clip.id(), clip_id);
        assert_eq!(
            DocumentController::midi_grid(&clip)?.notes,
            BEAT.generate()?
        );
        assert!(stale.commit(&mut ctl).is_err());
        assert!(BEAT.preview(&ctl, id, 0)?.commit(&mut ctl).is_err());
        assert!(ctl.undo()?);
        assert!(
            DocumentController::midi_grid(&ctl.project().track(id).unwrap().clips()[0])?
                .notes
                .is_empty()
        );
        assert!(ctl.redo()?);
        let clip = ctl.project().track(id).unwrap().clips()[0].clone();
        ctl.set_note_velocity(&clip, 1, 77)?;
        let saved = folder.path().join("Edited.rizz");
        ctl.save_as(&saved)?;
        drop(ctl);
        let reopened = DocumentController::open(saved, true)?;
        let clip = &reopened.project().track(id).unwrap().clips()[0];
        assert_eq!(DocumentController::midi_grid(clip)?.notes[1].velocity, 77);
        Ok(())
    }

    #[cfg(feature = "workspace-experimental")]
    #[test]
    fn edited_mask_reuses_only_empty_starter_then_appends_exact_take() -> Result<()> {
        let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let path = DocumentController::create(&folder.path().join("Mask.rizz"))?;
        let mut ctl = DocumentController::open(path, true)?;
        let id = ctl.add_forge_track("Gold Finch")?;
        let mut mask = BEAT.hit_mask()?;
        assert_eq!(mask, [true, false, false, true, false, false, true, false]);
        assert!(BEAT.preview_append(&ctl, id, &mask[..7], &[]).is_err());
        assert!(BEAT.preview_append(&ctl, id, &[false; 8], &[]).is_err());
        assert!(BEAT.preview_append(&ctl, id, &mask, &[Some(25)]).is_err());
        let first = BEAT.preview_append(&ctl, id, &mask, &[])?;
        assert_eq!(first.start(), 0);
        let starter = ctl.project().track(id).unwrap().clips()[0].clone();
        assert_eq!(first.commit(&mut ctl)?, starter.id());
        let original = ctl.project().clone();
        let depth = ctl.undo_stack().undo_len();
        mask[1] = true;
        mask[3] = false;
        let next = BEAT.preview_append(&ctl, id, &mask, &[None, Some(7)])?;
        assert_eq!(next.start(), starter.end().get());
        assert_eq!(
            next.notes()
                .iter()
                .map(|n| (n.start, n.duration, n.key, n.velocity))
                .collect::<Vec<_>>(),
            [(0, 288, 48, 116), (576, 192, 55, 96), (2880, 288, 48, 96)]
        );
        let expected = next.notes().to_vec();
        let placed = next.commit(&mut ctl)?;
        let clips = ctl.project().track(id).unwrap().clips();
        assert_eq!(clips.len(), 2);
        assert_eq!(
            DocumentController::midi_grid(&clips[0])?.notes,
            BEAT.generate()?
        );
        assert_eq!(clips[1].id(), placed);
        assert_eq!(clips[1].start(), starter.end());
        assert_eq!(DocumentController::midi_grid(&clips[1])?.notes, expected);
        assert_eq!(ctl.undo_stack().undo_len(), depth + 1);
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&original, ctl.project()));
        Ok(())
    }

    #[cfg(feature = "workspace-experimental")]
    #[test]
    fn preview_refuses_foreign_controller_and_edit_undo_with_same_snapshot() -> Result<()> {
        let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let path = DocumentController::create(&folder.path().join("Source.rizz"))?;
        let mut ctl = DocumentController::open(path, true)?;
        let id = ctl.add_forge_track("Gold Finch")?;
        let saved = folder.path().join("Ready.rizz");
        ctl.save_as(&saved)?;
        drop(ctl);
        let mut a = DocumentController::open(&saved, true)?;
        let mut b = DocumentController::open(&saved, true)?;
        let mask = BEAT.hit_mask()?;
        assert_eq!(a.document_revision(), b.document_revision());
        let foreign = BEAT.preview_append(&a, id, &mask, &[])?;
        let before = b.project().clone();
        assert!(foreign.commit(&mut b).is_err());
        assert!(Arc::ptr_eq(&before, b.project()));
        let stale = BEAT.preview_append(&a, id, &mask, &[])?;
        let before = a.project().clone();
        a.set_pan(id, 0.25)?;
        assert!(a.undo()?);
        assert!(Arc::ptr_eq(&before, a.project()));
        assert!(stale.commit(&mut a).is_err());
        assert!(Arc::ptr_eq(&before, a.project()));
        Ok(())
    }
}
