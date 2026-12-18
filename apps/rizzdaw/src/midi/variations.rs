//! Derive candidates from the untouched draft, never from the last audition.
use super::{MidiStudio, Pattern};

fn vary(source: &Pattern, index: usize, seed: u32) -> Result<Pattern, String> {
    let mut p = source.clone();
    let end = p.bars * super::BAR;
    let count = p.notes.len();
    if count == 0 {
        return Err("Draw a note before comparing variations".into());
    }
    match index {
        0 => {
            let delta = p.step / 2;
            for n in &mut p.notes {
                let last = end - n.duration;
                n.start = if seed & 1 == 0 && n.start + delta <= last || n.start < delta {
                    (n.start + delta).min(last)
                } else {
                    n.start - delta
                };
            }
        }
        1 => {
            for n in &mut p.notes {
                n.key = if n.key < 12 || seed & 1 == 0 && n.key <= 115 {
                    n.key + 12
                } else {
                    n.key - 12
                };
            }
        }
        2 if count > 1 => {
            // Thin alternating onsets, retaining whole chords when possible.
            let mut starts: Vec<_> = p.notes.iter().map(|n| n.start).collect();
            starts.sort_unstable();
            starts.dedup();
            let mut order = 0;
            p.notes.retain(|n| {
                let i = if starts.len() == 1 {
                    order
                } else {
                    starts.partition_point(|&t| t < n.start)
                };
                order += 1;
                i % 2 == (seed as usize & 1)
            });
        }
        2 => {
            let mut echo = p.notes[0];
            if echo.duration >= 2 {
                let first = echo.duration.div_ceil(2);
                p.notes[0].duration = first;
                echo.start += first;
                echo.duration -= first;
            } else if echo.start + p.step < end {
                echo.start += p.step;
            } else {
                echo.start -= p.step;
            }
            echo.velocity = (echo.velocity / 2).max(1);
            p.notes.push(echo);
        }
        _ => return Err("Unknown variation".into()),
    }
    if !p.valid() || p == *source {
        return Err("No room for that change in this pattern".into());
    }
    Ok(p)
}

impl MidiStudio {
    pub(crate) fn variations_ready(&self) -> bool {
        !self.editor_inactive
            && !self.recording()
            && self.keys_ready()
            && !self.pattern.notes.is_empty()
    }

    pub(crate) fn variation_preview(
        &self,
        revision: u64,
        index: usize,
        seed: u32,
    ) -> Result<Self, String> {
        if self.revision() != revision || !self.variations_ready() {
            return Err("Draft changed · reopen Variations".into());
        }
        let pattern = vary(&self.pattern, index, seed)?;
        if seed & 1 != 0 && vary(&self.pattern, index, 0).is_ok_and(|first| first == pattern) {
            return Err("No distinct alternate for this pattern".into());
        }
        Ok(Self {
            pattern,
            ..Self::default()
        })
    }

    pub(crate) fn apply_variation(
        &mut self,
        revision: u64,
        index: usize,
        seed: u32,
    ) -> Result<(), String> {
        let next = self.variation_preview(revision, index, seed)?;
        let before = std::mem::replace(&mut self.pattern, next.pattern);
        self.checkpoint(before);
        self.focus_notes();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::Note;
    use super::*;

    #[test]
    fn compare_is_pure_and_apply_undo_redo_are_exact() {
        let mut s = MidiStudio::default();
        for (start, key) in [(0, 60), (0, 64), (240, 120), (480, 12)] {
            s.pattern.notes.push(Note {
                start,
                key,
                velocity: 96,
                duration: 240,
            });
        }
        let source = s.save();
        let rev = s.revision();
        let rhythm = s.variation_preview(rev, 0, 0).unwrap();
        assert_eq!(
            rhythm.notes(),
            [
                (120, 240, 60, 96),
                (120, 240, 64, 96),
                (360, 240, 120, 96),
                (600, 240, 12, 96)
            ]
        );
        let octave = s.variation_preview(rev, 1, 0).unwrap();
        assert_eq!(
            octave.notes(),
            [
                (0, 240, 72, 96),
                (0, 240, 76, 96),
                (240, 240, 108, 96),
                (480, 240, 24, 96)
            ]
        );
        let thin = s.variation_preview(rev, 2, 0).unwrap();
        assert_eq!(
            thin.notes(),
            [(0, 240, 60, 96), (0, 240, 64, 96), (480, 240, 12, 96)]
        );
        assert_eq!(
            s.variation_preview(rev, 2, 1).unwrap().notes(),
            [(240, 240, 120, 96)]
        );
        assert_eq!(s.save(), source);
        assert!(s.undo.is_empty());
        s.apply_variation(rev, 2, 0).unwrap();
        assert_eq!(s.save(), thin.save());
        assert_eq!(s.undo.len(), 1);
        assert!(s.apply_variation(rev, 0, 0).is_err());
        s.history(false);
        assert_eq!(s.save(), source);
        assert!(s.apply_variation(rev, 0, 0).is_err());
        s.history(true);
        assert_eq!(s.save(), thin.save());
    }

    #[test]
    fn identical_alternates_cannot_be_auditioned_or_applied() {
        let mut s = MidiStudio::default();
        s.pattern.notes.push(Note {
            start: 0,
            duration: 101,
            key: 127,
            velocity: 90,
        });
        let source = s.save();
        for index in 0..3 {
            assert!(s.variation_preview(0, index, 0).is_ok());
            assert!(s.variation_preview(0, index, 1).is_err());
            assert!(s.apply_variation(0, index, 1).is_err());
        }
        assert_eq!(s.save(), source);
        assert!(s.undo.is_empty());
    }

    #[test]
    fn odd_gate_fill_and_inactive_rejection() {
        let mut s = MidiStudio::default();
        s.pattern.notes.push(Note {
            start: 0,
            key: 60,
            velocity: 95,
            duration: 101,
        });
        assert_eq!(
            s.variation_preview(0, 2, 0).unwrap().notes(),
            [(0, 51, 60, 95), (51, 50, 60, 47)]
        );
        s.set_editor_focus(false);
        assert!(s.apply_variation(0, 2, 0).is_err());
        assert!(s.undo.is_empty());
    }
}
