//! Explicit cross-clip paste. Plan against one document, then compile and
//! publish once. A held note cannot be split into two attacks at a seam.
use super::*;
use std::ops::Range;

struct Plan {
    next: Arc<Document>,
    first: Range<usize>,
    changed: usize,
}

impl DocumentController {
    fn aligned_offset(&self, clip: &Clip) -> Result<i64> {
        self.midi_placement(clip)
            .and_then(|p| p.aligned_offset())
            .context("Paste across clips needs a tick-aligned source offset")
    }

    fn plan_across(&self, source: &Arc<Clip>, phrase: &[Note], at: i64) -> Result<Plan> {
        self.ensure_midi_batch_ready()?;
        ensure!(
            !phrase.is_empty() && phrase.len() <= MAX_NOTES,
            "Copy 1–4096 notes first"
        );
        ensure!(
            phrase.iter().all(|n| n.fits(MAX_BARS * BAR)),
            "Invalid clipboard note"
        );
        let doc = self.project();
        let (index, track) = doc
            .tracks()
            .iter()
            .enumerate()
            .find(|(_, t)| t.clip(source.id()).is_some_and(|c| Arc::ptr_eq(c, source)))
            .context("MIDI clip changed · choose the paste point again")?;
        ensure!(!self.track_locked(track.id())?, "Unlock the track first");
        ensure!(
            track.native_instrument().is_none() || super::super::forge::live_midi(track),
            "Choose editable MIDI instead of a Forge print"
        );
        ensure!(
            self.midi_window(source).contains(&at),
            "Choose a paste point inside the clip"
        );
        let offset = self.aligned_offset(source)?;
        let start = source
            .start()
            .get()
            .checked_add(at - offset)
            .context("Paste time overflow")?;
        let earliest = phrase
            .iter()
            .map(|n| n.start)
            .min()
            .context("Empty clipboard")?;
        let span = phrase
            .iter()
            .map(|n| n.start + n.duration - earliest)
            .max()
            .context("Empty clipboard")?;
        let stop = start.checked_add(span).context("Paste time overflow")?;
        // Keep document order intact. Check the entire span, including rests,
        // for gaps, overlaps, audio, locked clips and linked recipes.
        let mut path: Vec<_> = track
            .clips()
            .iter()
            .enumerate()
            .filter(|(_, c)| c.start().get() < stop && c.end().get() > start)
            .collect();
        path.sort_unstable_by_key(|(_, c)| c.start().get());
        ensure!(
            path.first().is_some_and(|(_, c)| Arc::ptr_eq(c, source)),
            "Paste point is covered by another clip"
        );
        for pair in path.windows(2) {
            let end = pair[0].1.end().get();
            let next = pair[1].1.start().get();
            ensure!(end >= next, "Gap between clips at tick {end}");
            ensure!(end == next, "Clips overlap at tick {next}");
        }
        ensure!(
            path.last().is_some_and(|(_, c)| c.end().get() >= stop),
            "Phrase extends beyond the last clip"
        );
        let mut assigned = vec![Vec::new(); path.len()];
        for note in phrase {
            let tick = start + (note.start - earliest);
            let dest = path.partition_point(|(_, c)| c.end().get() <= tick);
            let (_, clip) = path[dest];
            ensure!(
                tick + note.duration <= clip.end().get(),
                "Note at tick {tick} crosses a clip boundary · shorten it first"
            );
            assigned[dest].push(Note {
                start: tick - clip.start().get(),
                ..*note
            });
        }
        let mut clips = track.clips().to_vec();
        let mut first = 0..0;
        let mut changed = 0;
        for ((slot, clip), notes) in path.into_iter().zip(assigned) {
            let mut grid = Self::editable_midi_grid(track, clip)?;
            if notes.is_empty() {
                continue;
            }
            let offset = self.aligned_offset(clip)?;
            let window = self.midi_window(clip);
            let begin = grid.notes.len();
            ensure!(
                notes.len() <= MAX_NOTES - begin,
                "Too many notes in destination clip"
            );
            // Score::place restarts a partially trimmed sustain at the
            // placement edge. A release exactly on that edge is silent.
            let existing: HashSet<_> = grid
                .notes
                .iter()
                .filter(|n| n.start + n.duration > offset)
                .map(|n| (n.start.max(offset), n.key))
                .collect();
            for mut note in notes {
                note.start = note
                    .start
                    .checked_add(offset)
                    .context("Source offset overflow")?;
                ensure!(
                    window.contains(&note.start) && note.fits(window.end.min(grid.bars * BAR)),
                    "Note falls outside the played pattern"
                );
                ensure!(
                    !existing.contains(&(note.start, note.key)),
                    "A note already starts here at this pitch"
                );
                grid.notes.push(note);
            }
            if changed == 0 {
                first = begin..grid.notes.len();
            }
            clips[slot] = grid.write(clip)?;
            changed += 1;
        }
        let mut tracks = doc.tracks().to_vec();
        tracks[index] = Arc::new((**track).clone().with_clips(clips));
        Ok(Plan {
            next: Arc::new((**doc).clone().with_tracks(tracks)),
            first,
            changed,
        })
    }

    /// `at` is a source tick on the selected clip. Return the newly added
    /// indices local to that clip and the number of changed clips. Never
    /// re-use indices from a second clip in the current piano-roll selection.
    pub fn paste_notes_across(
        &mut self,
        source: &Arc<Clip>,
        phrase: &[Note],
        at: i64,
    ) -> Result<(Range<usize>, usize)> {
        let plan = self.plan_across(source, phrase, at)?;
        self.publish_midi(plan.next, "Paste notes across clips")?;
        Ok((plan.first, plan.changed))
    }
}
