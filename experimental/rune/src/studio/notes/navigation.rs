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

// Unlike normal navigation, step carry may not skip even a single tick or
// silently land on top of another attack. Check before clearing selection.
fn carry_target(s: &Studio) -> Result<(usize, i64), &'static str> {
    if s.notes.drag.is_some() || s.notes.create.is_some() || s.notes.stroke.is_some() {
        return Err("Finish the note gesture first");
    }
    let source = current(s).ok_or("Select a MIDI clip first")?;
    let track = &s.song.doc().tracks()[s.track];
    let grid =
        Controller::editable_midi_grid(track, source).map_err(|_| "Select editable MIDI first")?;
    let played = s.song.ctl.midi_window(source);
    if played.is_empty() || step_tick(s, source) != played.end || played.end > grid.bars * BAR {
        return Err("Finish the current clip before continuing");
    }
    let edge = source.end();
    let mut adjacent = track
        .clips()
        .iter()
        .enumerate()
        .filter(|(_, c)| c.start() <= edge && c.end() > edge);
    let (index, dest) = adjacent
        .next()
        .ok_or("No adjacent clip · step cursor unchanged")?;
    if adjacent.next().is_some() || dest.start() != edge {
        return Err("Clips overlap at the boundary");
    }
    let next =
        Controller::editable_midi_grid(track, dest).map_err(|_| "Next clip needs editable MIDI")?;
    let window = s.song.ctl.midi_window(dest);
    let tick = window.start;
    let length = s
        .notes
        .gate
        .ticks(s.notes.step_duration.unwrap_or(480))
        .ok_or("Gate needs whole ticks")?;
    let tones = step_tones(s);
    if !next.stamp_fits(&window, tick, length, &tones) {
        return Err("Step cannot fit in the next clip");
    }
    if next
        .notes
        .iter()
        .any(|n| tones.contains(&n.key) && n.start < tick + length && n.start + n.duration > tick)
    {
        return Err("Pitch occupied in the next clip · choose another pitch");
    }
    // A third clip beginning inside the proposed step also makes the
    // destination ambiguous. Account for a partial tick at the slipped head.
    let until = s
        .song
        .ctl
        .midi_placement(dest)
        .and_then(|p| p.release_tick(tick, length))
        .ok_or("No playable step at the next clip")?;
    if track
        .clips()
        .iter()
        .any(|c| c.start() > edge && c.start().get() < until)
    {
        return Err("Clips overlap the next step");
    }
    Ok((index, tick))
}

pub(super) fn carry(s: &mut Studio) {
    match carry_target(s) {
        Ok((index, tick)) => {
            if let Some(hop) =
                neighbor(s, true).filter(|hop| hop.index == index && hop.skipped == 0)
            {
                navigate(s, true, hop, Some(tick));
            } else {
                s.notice = "Resolve the overlapping clips first".into();
            }
        }
        Err(reason) => s.notice = reason.into(),
    }
}

pub(super) fn jump(s: &mut Studio, forward: bool) {
    if let Some(hop) = neighbor(s, forward) {
        navigate(s, forward, hop, None);
    }
}

fn navigate(s: &mut Studio, forward: bool, hop: Hop, carry: Option<i64>) {
    let Hop {
        index,
        skipped,
        gap,
    } = hop;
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
    let tick = carry.unwrap_or_else(|| step_tick(s, source).clamp(playable.start.min(end), end));
    window.clip = dest.id();
    let rows = visible_rows(s);
    let root = s.notes.step_key.unwrap_or(60);
    window.reveal(next.bars, rows, tick, root);
    // A carried chord is already validated. With the root at the top row
    // a root-only reveal hid every upper ghost while Insert wrote them all.
    if carry.is_some()
        && let Some(&highest) = step_tones(s).last()
        && highest.saturating_sub(root) < rows
    {
        window.reveal(next.bars, rows, tick, highest);
    }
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
    if carry.is_some() {
        notice.push_str(&format!(" · step at tick {tick} · Insert to write"));
    }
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
