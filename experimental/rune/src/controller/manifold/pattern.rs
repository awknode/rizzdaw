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
    fn generate(self) -> Result<Vec<MidiNote>> {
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
        let mut hits = [false; 32];
        compute_euclidean(
            self.steps.into(),
            self.pulses.into(),
            self.rotation.into(),
            &mut hits,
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
        let mut notes = Vec::with_capacity(usize::from(self.pulses) * usize::from(self.bars));
        for bar in 0..i64::from(self.bars) {
            for step in 0..steps {
                if !hits[step as usize] {
                    continue;
                }
                let t = edge(step);
                notes.push(MidiNote {
                    start: bar * TICKS_PER_BAR + t,
                    duration: ((edge(step + 1) - t) * i64::from(self.gate_percent) / 100).max(1),
                    key: self.key,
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
        ensure!(
            ctl.project().track(target).is_some()
                && start >= 0
                && start
                    .checked_add(i64::from(self.bars) * TICKS_PER_BAR)
                    .is_some(),
            "Invalid rhythm destination"
        );
        Ok(Take {
            original: ctl.project().clone(),
            revision: ctl.document_revision(),
            target,
            start,
            notes: self.generate()?,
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
}
