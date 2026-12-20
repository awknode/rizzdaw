//! Timeline-order navigation; clip storage order need not match the song.
use super::*;
use rizz_core::Track;
use std::cell::RefCell;

#[derive(Clone, Copy)]
struct Hop {
    index: usize,
    skipped: usize,
    gap: i64,
}

struct Neighbors {
    track: Weak<Track>,
    index: usize,
    hops: [Option<Hop>; 2],
}

#[derive(Default)]
pub(super) struct Cache(RefCell<Option<Neighbors>>);

// Decode only as far as the first writable clip on each side. A weak key
// invalidates on trim, paste, lock or undo and never pins an old document.
fn neighbor(s: &Studio, forward: bool) -> Option<Hop> {
    let track = s.song.doc().tracks().get(s.track)?;
    let clips = track.clips();
    let current = clips.get(s.clip)?;
    let mut cache = s.notes.navigation.0.borrow_mut();
    if let Some(saved) = cache.as_ref()
        && saved.index == s.clip
        && saved
            .track
            .upgrade()
            .is_some_and(|old| Arc::ptr_eq(&old, track))
    {
        return saved.hops[usize::from(forward)];
    }
    let mut order: Vec<_> = (0..clips.len()).collect();
    order.sort_unstable_by_key(|&i| (clips[i].start().get(), i));
    let here = order.iter().position(|&i| i == s.clip)?;
    let find = |next: bool| {
        let mut at = here;
        for skipped in 0..order.len() {
            at = if next { at + 1 } else { at.checked_sub(1)? };
            let index = *order.get(at)?;
            let clip = &clips[index];
            if Controller::editable_midi_grid(track, clip).is_ok() {
                let gap = if next {
                    clip.start().get().saturating_sub(current.end().get())
                } else {
                    current.start().get().saturating_sub(clip.end().get())
                };
                return Some(Hop {
                    index,
                    skipped,
                    gap,
                });
            }
        }
        None
    };
    let hops = [find(false), find(true)];
    *cache = Some(Neighbors {
        track: Arc::downgrade(track),
        index: s.clip,
        hops,
    });
    hops[usize::from(forward)]
}

pub(super) fn available(s: &Studio, forward: bool) -> bool {
    neighbor(s, forward).is_some()
}

pub(super) fn jump(s: &mut Studio, forward: bool) {
    let Some(Hop {
        index,
        skipped,
        gap,
    }) = neighbor(s, forward)
    else {
        return;
    };
    let Some(source) = current(s) else { return };
    let Ok(grid) = Controller::midi_grid(source) else {
        return;
    };
    let mut window = viewport(s, source, &grid);
    let track = &s.song.doc().tracks()[s.track];
    let dest = &track.clips()[index];
    let Ok(next) = Controller::editable_midi_grid(track, dest) else {
        return;
    };
    let playable = s.song.ctl.midi_window(dest);
    let end = (next.bars * BAR).min(playable.end);
    let tick = step_tick(s, source).clamp(playable.start.min(end), end);
    window.clip = dest.id();
    window.reveal(
        next.bars,
        visible_rows(s),
        tick,
        s.notes.step_key.unwrap_or(60),
    );
    let direction = if forward { "later" } else { "earlier" };
    let distance = if gap < 0 {
        "overlap".to_owned()
    } else if gap == 0 {
        "adjacent".to_owned()
    } else {
        let (n, unit) = if gap % BAR == 0 {
            (gap / BAR, "bar")
        } else if gap % (BAR / 4) == 0 {
            (gap / (BAR / 4), "beat")
        } else {
            (gap, "tick")
        };
        format!("{n} {unit}{} {direction}", if n == 1 { "" } else { "s" })
    };
    let mut notice = format!("{} — {distance}", dest.name());
    if skipped != 0 {
        notice.push_str(&format!(
            " · skipped {skipped} audio or read-only clip{}",
            if skipped == 1 { "" } else { "s" }
        ));
    }
    s.select_clip(s.track, index);
    s.notes.step_cursor = Some((window.clip, tick));
    s.notes.window = Some(window);
    s.notes.selected = None;
    s.notes.batch.clear();
    s.notes.drag = None;
    s.notes.stroke = None;
    s.notes.create = None;
    s.notice = notice;
}
