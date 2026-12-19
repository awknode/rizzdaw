//! One source bar at a time. The view never owns a mutable copy of the roll.
use super::{Controller, Page, Palette, Studio};
use rizz_core::{Clip, ClipId, time::TICKS_PER_BAR as BAR};
use rizzdaw_rune::controller::{MidiNote, MidiTransform};
use rune::{El, FileDialogOptions, Tx, el};
use std::cell::Cell;
use std::sync::{Arc, Weak};

#[path = "notes/batch.rs"]
mod batch;
#[cfg(test)]
#[path = "notes/group_journey.rs"]
mod group_journey;

/// Progressive layout tiers for small panels, mirroring the mixer strip
/// philosophy: positions always derive from the panel bounds, and lower-value
/// control groups hide as space runs out instead of overlapping or escaping.
/// Written by `view` through interior mutability so the toolbar model, the
/// key handler and construction always agree on what exists.
#[derive(Clone, Copy, Default)]
struct NotesTiers {
    /// h < 230: the whole bottom control strip and the velocity lane hide.
    cramped: bool,
    /// w < 1050: the quantize/shift-all pattern cluster hides.
    narrow: bool,
    /// w < 850: the grid-step buttons hide; w < 950 hides edit-row velocity.
    slim: bool,
}

#[derive(Default)]
pub struct State {
    window: Option<(ClipId, i64, u8)>,
    selected: Option<(Weak<Clip>, usize)>,
    batch: batch::Batch,
    new_velocity: Option<u8>,
    fine: bool,
    stroke: Option<Stroke>,
    drag: Option<Drag>,
    create: Option<Create>,
    /// Roving cursor of the toolbar composite: the key of the control arrows
    /// last moved to. `None` resolves to the first enabled control.
    toolbar_cursor: Option<String>,
    tiers: Cell<NotesTiers>,
}

struct Drag {
    source: Weak<Clip>,
    index: usize,
    group: Vec<usize>,
    delta: MidiTransform,
}

/// A drag-create on empty cells: press in empty space, sweep right or left to
/// size, release to publish one note. Stays in memory until pointer-up so a
/// cancelled gesture writes nothing; a click that never leaves the click slop
/// is left to the press handler, which adds the same one-step note.
struct Create {
    source: Weak<Clip>,
    bar: i64,
    key: u8,
    column: usize,
    span: (usize, usize),
    // Shift-drag from an empty cell selects attacks rather than drawing.
    marquee_to: Option<u8>,
}

impl Create {
    fn matches(&self, clip: &Arc<Clip>, bar: i64) -> bool {
        self.bar == bar && self.source.upgrade().is_some_and(|c| Arc::ptr_eq(&c, clip))
    }
}

struct Stroke {
    source: Weak<Clip>,
    bar: i64,
    low: u8,
    last: (usize, u8),
    values: Vec<Option<u8>>,
}

impl Stroke {
    fn matches(&self, clip: &Arc<Clip>, bar: i64, low: u8) -> bool {
        self.bar == bar
            && self.low == low
            && self.source.upgrade().is_some_and(|c| Arc::ptr_eq(&c, clip))
    }
}

// Interpolate skipped columns on quick sweeps, including reverse strokes.
fn paint(values: &mut [Option<u8>], from: (usize, u8), to: (usize, u8)) {
    let (a, b) = if from.0 <= to.0 {
        (from, to)
    } else {
        (to, from)
    };
    if a.0 == b.0 {
        values[to.0] = Some(to.1);
        return;
    }
    let span = b.0 - a.0;
    for (i, slot) in values[a.0..=b.0].iter_mut().enumerate() {
        *slot =
            Some(((usize::from(a.1) * (span - i) + usize::from(b.1) * i + span / 2) / span) as u8);
    }
}

fn current(s: &Studio) -> Option<&Arc<Clip>> {
    s.song.doc().tracks().get(s.track)?.clips().get(s.clip)
}

pub fn import(s: &mut Studio, tx: &mut Tx) {
    super::link::before_chooser(s);
    let Some(track) = s.song.doc().tracks().get(s.track) else {
        s.notice = "Add a track before importing MIDI".into();
        return;
    };
    let id = track.id();
    let session = s.session_id;
    let snapshot = Arc::downgrade(s.song.doc());
    let opts = FileDialogOptions {
        title: "Append MIDI notes at project tempo".into(),
        ..Default::default()
    }
    .filter("Standard MIDI", &["mid", "midi"]);
    tx.open_file(opts, move |s: &mut Studio, answer, tx| {
        if session != s.session_id || s.prompt.is_some() {
            return;
        }
        match answer {
            Ok(Some(path)) => {
                if !snapshot.ptr_eq(&Arc::downgrade(s.song.doc()))
                    || s.song
                        .doc()
                        .tracks()
                        .get(s.track)
                        .is_none_or(|t| t.id() != id)
                    || s.record.active()
                {
                    s.notice = "Session changed · retry MIDI import".into();
                    return;
                }
                let mut added = None;
                s.run(|ctl| {
                    added = Some(ctl.import_midi(id, &path)?);
                    Ok(())
                });
                if let Some(cid) = added
                    && let Some(index) = s.song.doc().tracks()[s.track]
                        .clips()
                        .iter()
                        .position(|c| c.id() == cid)
                {
                    s.select_clip(s.track, index);
                    batch::reset_clip(s);
                    s.switch(Page::Notes);
                    s.notice = "Imported MIDI notes at project tempo".into();
                    tx.instant();
                }
            }
            Ok(None) => {}
            Err(e) => s.notice = format!("Import MIDI: {e}"),
        }
    });
}

pub fn export(s: &mut Studio, tx: &mut Tx) {
    super::link::before_chooser(s);
    let Some(source) = current(s)
        .filter(|c| Controller::midi_grid(c).is_ok_and(|g| !g.notes.is_empty()))
        .cloned()
    else {
        s.notice = "Select a synth pattern with notes to export".into();
        return;
    };
    let session = s.session_id;
    let snapshot = Arc::downgrade(s.song.doc());
    let opts = FileDialogOptions {
        title: "Export full MIDI pattern to a new file".into(),
        file_name: Some("Pattern.mid".into()),
        ..Default::default()
    }
    .filter("Standard MIDI", &["mid", "midi"]);
    tx.save_file(opts, move |s: &mut Studio, answer, _| {
        if session != s.session_id || s.prompt.is_some() {
            return;
        }
        match answer {
            Ok(Some(mut path)) => {
                if !snapshot.ptr_eq(&Arc::downgrade(s.song.doc()))
                    || current(s).is_none_or(|c| !Arc::ptr_eq(c, &source))
                {
                    s.notice = "Selection changed · retry MIDI export".into();
                    return;
                }
                if path.extension().is_none() {
                    path.set_extension("mid");
                }
                s.notice = match s.song.ctl.export_midi(&source, &path) {
                    Ok(()) => format!("Exported MIDI · {}", path.display()),
                    Err(e) => format!("Export MIDI: {e:#}"),
                };
            }
            Ok(None) => {}
            Err(e) => s.notice = format!("Export MIDI: {e}"),
        }
    });
}

fn select(s: &mut Studio, index: usize) {
    s.notes.batch.clear();
    s.notes.selected = current(s).map(|c| (Arc::downgrade(c), index));
}

// Only follow an index across a successful, order-preserving edit of its
// exact source. Undo, clip replacement and stale callbacks invalidate it.
fn edit(
    s: &mut Studio,
    source: &Arc<Clip>,
    index: Option<usize>,
    command: impl FnOnce(&mut Controller) -> anyhow::Result<()>,
) {
    if current(s).is_none_or(|c| !Arc::ptr_eq(c, source)) {
        return;
    }
    s.run(command);
    if s.notice.is_empty()
        && let Some(i) = index
        && let Some(clip) = current(s).filter(|c| c.id() == source.id())
        && let Ok(grid) = Controller::midi_grid(clip)
        && let Some(note) = grid.notes.get(i)
    {
        s.notes.window = Some((source.id(), note.start / BAR, note.key / 12 * 12));
        select(s, i);
    }
}

fn neighbors(
    mut order: Vec<(i64, u8, usize)>,
    selected: Option<usize>,
) -> [Option<(i64, u8, usize)>; 2] {
    if order.is_empty() {
        return [None; 2];
    }
    order.sort_unstable();
    let len = order.len();
    let pos = order.iter().position(|&(_, _, i)| Some(i) == selected);
    [
        Some(order[pos.map_or(len - 1, |i| (i + len - 1) % len)]),
        Some(order[pos.map_or(0, |i| (i + 1) % len)]),
    ]
}

fn selected_note_index(s: &Studio, clip: &Arc<Clip>) -> Option<usize> {
    s.notes
        .selected
        .as_ref()
        .and_then(|(source, i)| Arc::ptr_eq(&source.upgrade()?, clip).then_some(*i))
}

fn choose_note(s: &mut Studio, tx: &mut rune::Tx, index: usize) -> bool {
    let Some((id, start, key)) = current(s).and_then(|clip| {
        Controller::midi_grid(clip)
            .ok()
            .and_then(|grid| grid.notes.get(index).copied())
            .map(|note| (clip.id(), note.start, note.key))
    }) else {
        return false;
    };
    s.notes.window = Some((id, start / BAR, key / 12 * 12));
    select(s, index);
    tx.instant();
    true
}

fn ordered_note(s: &Studio, pitch_order: bool, forward: bool) -> Option<usize> {
    let clip = current(s)?;
    let grid = Controller::midi_grid(clip).ok()?;
    if grid.notes.is_empty() {
        return None;
    }
    let selected = selected_note_index(s, clip);
    let mut order: Vec<(i64, i64, usize)> = grid
        .notes
        .iter()
        .enumerate()
        .map(|(i, note)| {
            if pitch_order {
                (i64::from(note.key), note.start, i)
            } else {
                (note.start, i64::from(note.key), i)
            }
        })
        .collect();
    order.sort_unstable();
    let len = order.len();
    let pos = order.iter().position(|&(_, _, i)| Some(i) == selected);
    let next = if forward {
        pos.map_or(0, |i| (i + 1) % len)
    } else {
        pos.map_or(len - 1, |i| (i + len - 1) % len)
    };
    order.get(next).map(|&(_, _, i)| i)
}

fn edge_note(s: &Studio, last: bool) -> Option<usize> {
    let clip = current(s)?;
    let grid = Controller::midi_grid(clip).ok()?;
    let notes = grid.notes.iter().enumerate();
    if last {
        notes.max_by_key(|(_, note)| (note.start, note.key))
    } else {
        notes.min_by_key(|(_, note)| (note.start, note.key))
    }
    .map(|(i, _)| i)
}

fn activate_note(s: &mut Studio, tx: &mut rune::Tx) -> bool {
    let Some((clip, index)) =
        current(s).and_then(|clip| selected_note_index(s, clip).map(|index| (clip.clone(), index)))
    else {
        return false;
    };
    let Some(note) = Controller::midi_grid(&clip)
        .ok()
        .and_then(|grid| grid.notes.get(index).copied())
    else {
        return false;
    };
    s.seek(clip.start().get() + note.start);
    tx.instant();
    true
}

fn note_cell_key(id: ClipId, key: u8, start: i64, base: i64, step: i64) -> String {
    let column = ((start - base).max(0) / step) * step;
    format!("notes-cell-{id}-{key}-{}", base + column)
}

fn grid_key(s: &mut Studio, event: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
    if batch::shortcut(s, event, tx) {
        return true;
    }
    if event.mods.cmd || event.mods.alt || event.mods.ctrl || event.mods.logo || event.mods.shift {
        return false;
    }
    let target = match event.key {
        rune::Key::Left => ordered_note(s, false, false),
        rune::Key::Right => ordered_note(s, false, true),
        rune::Key::Down => ordered_note(s, true, false),
        rune::Key::Up => ordered_note(s, true, true),
        rune::Key::Home => edge_note(s, false),
        rune::Key::End => edge_note(s, true),
        rune::Key::Enter => return activate_note(s, tx),
        rune::Key::Text(ref key) if key == " " => return activate_note(s, tx),
        _ => return false,
    };
    target.is_some_and(|index| choose_note(s, tx, index))
}

fn pitch(key: u8) -> String {
    let names = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!("{}{}", names[(key % 12) as usize], (key / 12) as i8 - 1)
}

// ---------- Toolbar composite ----------
//
// Every toolbar control of the editor is a roving item of the `notes-toolbar`
// composite: never an independent keyboard stop, always present by name in the
// tree. The composite container is the single focus stop; it owns arrow keys
// (roving the virtual cursor) and Enter/Space activation. Pointer pressing an
// item also publishes its key as the cursor, so keyboard and pointer stay in
// sync. `toolbar_model` is the one ordered map shared by construction, the key
// handler and tests — spatial order, top row first, rows left to right.

const GRID_STEPS: [i64; 6] = [960, 480, 320, 240, 160, 120];
const PATTERN_DELTAS: [i8; 3] = [0, -1, 1];
const VELOCITY_DELTAS: [i8; 4] = [-10, -1, 1, 10];
const SNAP_ACTIONS: [(&str, u8); 2] = [("notes-snap-50", 50), ("notes-snap-100", 100)];
/// (shift, resize, pitch) tuples mirroring the edit-row construction order.
const EDIT_ACTIONS: [(i64, i64, i8); 8] = [
    (-1, 0, 0),
    (1, 0, 0),
    (0, -1, 0),
    (0, 1, 0),
    (0, 0, -1),
    (0, 0, 1),
    (0, 0, -12),
    (0, 0, 12),
];

fn edit_delta((shift, resize, pitch): (i64, i64, i8), step: i64) -> MidiTransform {
    MidiTransform {
        ticks: shift * step,
        length: resize * step,
        semitones: pitch.into(),
        velocity: 0,
    }
}

// Keep the existing single-note edge clamping. A group uses the exact same
// delta on every note, so a short pickup cannot silently change the rhythm.
fn apply_delta(
    s: &mut Studio,
    source: &Arc<Clip>,
    i: usize,
    n: MidiNote,
    end: i64,
    delta: MidiTransform,
) {
    if s.notes.batch.multiple() && s.notes.batch.contains(selected_note_index(s, source), i) {
        let group = batch::indices(s, source);
        batch::transform(s, source, &group, delta);
        return;
    }
    edit(s, source, Some(i), |ctl| {
        if delta.velocity != 0 {
            let velocity = (i16::from(n.velocity) + delta.velocity).clamp(1, 127) as u8;
            ctl.set_note_velocity(source, i, velocity)
        } else if delta.length != 0 {
            ctl.resize_note(
                source,
                i,
                (n.duration + delta.length).clamp(1, end - n.start),
            )
        } else {
            let start = (n.start + delta.ticks).clamp(0, end - n.duration);
            let key = (i16::from(n.key) + delta.semitones).clamp(0, 127) as u8;
            ctl.move_note(source, i, start, key)
        }
    });
}

/// The ordered `(key, enabled)` map of every toolbar control for the current
/// state, or an empty vector when no track is selected. Mirrors the
/// construction sites exactly; the consistency test enforces that. Groups the
/// compact tiers hide are absent here too, so keyboard navigation never roves
/// to an invisible control.
fn toolbar_model(s: &Studio) -> Vec<(String, bool)> {
    let tiers = s.notes.tiers.get();
    let mut items = Vec::new();
    let Some(track) = s.song.doc().tracks().get(s.track) else {
        return items;
    };
    if rizz_engine::freeze::is_frozen(track) {
        return items;
    }
    items.push(("notes-import".to_owned(), true));
    let Some(clip) = current(s).cloned() else {
        items.push(("notes-new".to_owned(), true));
        return items;
    };
    let Ok(grid) = Controller::midi_grid(&clip) else {
        items.push(("notes-new".to_owned(), true));
        return items;
    };
    if !tiers.slim {
        items.push(("notes-export".to_owned(), !grid.notes.is_empty()));
    }
    items.push(("notes-new".to_owned(), true));
    let id = clip.id();
    let (_, bar, low) = s
        .notes
        .window
        .filter(|&(cid, b, _)| cid == id && b < grid.bars)
        .unwrap_or_else(|| {
            let first = grid.notes.iter().min_by_key(|n| n.start);
            (
                id,
                first.map_or(0, |n| n.start / BAR),
                first.map_or(60, |n| n.key / 12 * 12),
            )
        });
    for (key, b, k) in [
        ("notes-prev-bar", bar - 1, Some(low)),
        ("notes-next-bar", bar + 1, Some(low)),
        ("notes-down", bar, low.checked_sub(12)),
        ("notes-up", bar, low.checked_add(12)),
    ] {
        let enabled = (0..grid.bars).contains(&b) && k.is_some_and(|key| key < 128);
        items.push((key.to_owned(), enabled));
    }
    if !tiers.slim {
        for step in GRID_STEPS {
            items.push((format!("notes-grid-{step}"), true));
        }
    }
    if !tiers.narrow {
        for delta in PATTERN_DELTAS {
            items.push((format!("notes-pattern-{delta}"), !grid.notes.is_empty()));
        }
    }
    let selected = selected_note_index(s, &clip);
    if selected.is_some() {
        items.extend(SNAP_ACTIONS.map(|(key, _)| (key.to_owned(), true)));
    }
    let nav = neighbors(
        grid.notes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.start, n.key, i))
            .collect(),
        selected,
    );
    if !tiers.narrow && !tiers.cramped {
        for (j, target) in nav.iter().enumerate() {
            items.push((format!("notes-choose-{j}"), target.is_some()));
        }
    }
    let velocity = s.notes.new_velocity.unwrap_or(96);
    if !tiers.cramped {
        for delta in VELOCITY_DELTAS {
            let v = velocity.saturating_add_signed(delta).clamp(1, 127);
            items.push((format!("notes-new-velocity-{delta}"), v != velocity));
        }
    }
    if let Some(i) = selected
        && let Some(&n) = grid.notes.get(i)
    {
        let group = batch::indices(s, &clip);
        if !tiers.narrow && !tiers.cramped {
            items.push(("notes-fine".to_owned(), true));
        }
        let step = if s.notes.fine { 1 } else { grid.step };
        if !tiers.cramped && !tiers.slim {
            for (j, action) in EDIT_ACTIONS.into_iter().enumerate() {
                let delta = edit_delta(action, step);
                let end = grid.bars * BAR;
                let enabled = if group.len() == 1 && delta.length != 0 {
                    (n.duration + delta.length).clamp(1, end - n.start) != n.duration
                } else {
                    batch::enabled(&grid.notes, &group, end, delta)
                };
                items.push((format!("notes-edit-{j}"), enabled));
            }
        }
        if !tiers.narrow && !tiers.cramped {
            for delta in VELOCITY_DELTAS {
                let change = MidiTransform {
                    velocity: delta.into(),
                    ..Default::default()
                };
                items.push((
                    format!("notes-velocity-{delta}"),
                    batch::enabled(&grid.notes, &group, grid.bars * BAR, change),
                ));
            }
        }
    }
    if !tiers.cramped {
        items.push(("notes-remove".to_owned(), selected.is_some()));
    }
    items
}

/// Resolve the cursor against the model: the stored cursor key when it is
/// present and enabled, else the first enabled control, else none.
fn toolbar_cursor_index(s: &Studio, items: &[(String, bool)]) -> Option<usize> {
    items
        .iter()
        .position(|(key, enabled)| *enabled && Some(key) == s.notes.toolbar_cursor.as_ref())
        .or_else(|| items.iter().position(|(_, enabled)| *enabled))
}

/// Key handling of the `notes-toolbar` composite container: Left/Right rove
/// the virtual cursor circularly over enabled controls, Home/End jump to the
/// first/last, Enter or Space activates the cursor control. Modifier chords
/// fall through to shortcuts and focus traversal.
fn toolbar_key(s: &mut Studio, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if batch::shortcut(s, event, tx) {
        return true;
    }
    if event.mods.cmd || event.mods.alt || event.mods.ctrl || event.mods.logo || event.mods.shift {
        return false;
    }
    let items = toolbar_model(s);
    let Some(cursor) = toolbar_cursor_index(s, &items) else {
        return false;
    };
    let len = items.len();
    let step = |from: usize, forward: bool| -> usize {
        for offset in 1..=len {
            let next = if forward {
                (from + offset) % len
            } else {
                (from + len - offset % len) % len
            };
            if items[next].1 {
                return next;
            }
        }
        from
    };
    match event.key {
        rune::Key::Left | rune::Key::Right => {
            let next = step(cursor, event.key == rune::Key::Right);
            s.notes.toolbar_cursor = Some(items[next].0.clone());
            tx.instant();
            true
        }
        rune::Key::Home => {
            if let Some(first) = items.iter().position(|(_, enabled)| *enabled) {
                s.notes.toolbar_cursor = Some(items[first].0.clone());
                tx.instant();
            }
            true
        }
        rune::Key::End => {
            if let Some(last) = items.iter().rposition(|(_, enabled)| *enabled) {
                s.notes.toolbar_cursor = Some(items[last].0.clone());
                tx.instant();
            }
            true
        }
        rune::Key::Enter => activate_toolbar(s, tx, &items[cursor].0.clone()),
        rune::Key::Text(ref key) if key == " " => activate_toolbar(s, tx, &items[cursor].0.clone()),
        _ => false,
    }
}

/// Perform the cursor control's action, replicating its press behavior with
/// context re-derived from current state. Only called for enabled controls.
fn activate_toolbar(s: &mut Studio, tx: &mut Tx, key: &str) -> bool {
    match key {
        "notes-import" => {
            import(s, tx);
            true
        }
        "notes-export" => {
            export(s, tx);
            true
        }
        "notes-new" => {
            let Some(tid) = s.song.doc().tracks().get(s.track).map(|t| t.id()) else {
                return true;
            };
            let mut added = None;
            s.run(|ctl| {
                added = Some(ctl.append_midi(tid)?);
                Ok(())
            });
            if let Some(id) = added
                && let Some(index) = s
                    .song
                    .doc()
                    .tracks()
                    .get(s.track)
                    .and_then(|t| t.clips().iter().position(|c| c.id() == id))
            {
                s.select_clip(s.track, index);
                batch::reset_clip(s);
            }
            true
        }
        "notes-remove" => {
            let Some(source) = current(s).cloned() else {
                return true;
            };
            batch::remove(s, &source);
            true
        }
        "notes-fine" => {
            s.notes.fine = !s.notes.fine;
            tx.instant();
            true
        }
        _ => activate_toolbar_parameterized(s, tx, key),
    }
}

fn activate_toolbar_parameterized(s: &mut Studio, tx: &mut Tx, key: &str) -> bool {
    let Some(clip) = current(s).cloned() else {
        return true;
    };
    let Ok(grid) = Controller::midi_grid(&clip) else {
        return true;
    };
    let id = clip.id();
    let (_, bar, low) = s
        .notes
        .window
        .filter(|&(cid, b, _)| cid == id && b < grid.bars)
        .unwrap_or_else(|| {
            let first = grid.notes.iter().min_by_key(|n| n.start);
            (
                id,
                first.map_or(0, |n| n.start / BAR),
                first.map_or(60, |n| n.key / 12 * 12),
            )
        });
    let selected = selected_note_index(s, &clip);
    if let Some((_, strength)) = SNAP_ACTIONS.iter().find(|(id, _)| *id == key) {
        batch::snap(s, &clip, *strength);
        return true;
    }
    if let Some(rest) = key.strip_prefix("notes-grid-") {
        let Ok(step) = rest.parse::<i64>() else {
            return true;
        };
        batch::edit_selection(s, &clip, |ctl, _| ctl.set_midi_step(&clip, step));
        return true;
    }
    if let Some(rest) = key.strip_prefix("notes-pattern-") {
        let Ok(delta) = rest.parse::<i8>() else {
            return true;
        };
        let source = clip.clone();
        edit(s, &source, selected, |ctl| {
            if delta == 0 {
                ctl.quantize_midi(&source)
            } else {
                ctl.transpose_midi(&source, delta)
            }
        });
        return true;
    }
    if let Some(rest) = key.strip_prefix("notes-choose-") {
        let Ok(j) = rest.parse::<usize>() else {
            return true;
        };
        let nav = neighbors(
            grid.notes
                .iter()
                .enumerate()
                .map(|(i, n)| (n.start, n.key, i))
                .collect(),
            selected,
        );
        if let Some(Some((start, key, i))) = nav.get(j) {
            s.notes.window = Some((id, start / BAR, key / 12 * 12));
            select(s, *i);
            tx.instant();
        }
        return true;
    }
    if let Some(rest) = key.strip_prefix("notes-new-velocity-") {
        let Ok(delta) = rest.parse::<i8>() else {
            return true;
        };
        let velocity = s.notes.new_velocity.unwrap_or(96);
        s.notes.new_velocity = Some(velocity.saturating_add_signed(delta).clamp(1, 127));
        tx.instant();
        return true;
    }
    if let Some(rest) = key.strip_prefix("notes-edit-") {
        let Ok(j) = rest.parse::<usize>() else {
            return true;
        };
        let Some(&action) = EDIT_ACTIONS.get(j) else {
            return true;
        };
        let Some(i) = selected else {
            return true;
        };
        let Some(&n) = grid.notes.get(i) else {
            return true;
        };
        let step = if s.notes.fine { 1 } else { grid.step };
        apply_delta(s, &clip, i, n, grid.bars * BAR, edit_delta(action, step));
        return true;
    }
    if let Some(rest) = key.strip_prefix("notes-velocity-") {
        let Ok(delta) = rest.parse::<i8>() else {
            return true;
        };
        let Some(i) = selected else {
            return true;
        };
        let Some(&n) = grid.notes.get(i) else {
            return true;
        };
        apply_delta(
            s,
            &clip,
            i,
            n,
            grid.bars * BAR,
            MidiTransform {
                velocity: delta.into(),
                ..Default::default()
            },
        );
        return true;
    }
    // Bar/octave navigation: notes-prev-bar, notes-next-bar, notes-down, notes-up.
    let target = match key {
        "notes-prev-bar" => Some((bar - 1, Some(low))),
        "notes-next-bar" => Some((bar + 1, Some(low))),
        "notes-down" => Some((bar, low.checked_sub(12))),
        "notes-up" => Some((bar, low.checked_add(12))),
        _ => None,
    };
    if let Some((b, k)) = target
        && (0..grid.bars).contains(&b)
        && let Some(key) = k.filter(|&key| key < 128)
    {
        s.notes.window = Some((id, b, key));
        s.notes.batch.clear();
        s.notes.selected = None;
        tx.instant();
    }
    true
}

/// Wire one toolbar control as a roving item: never itself a keyboard stop,
/// publishes its key as the cursor when pressed, and carries the composite's
/// focus ring when it is the active descendant.
fn toolbar_wire(el: El, key: &str, active: bool, accent: rune::Color) -> El {
    let owned = key.to_owned();
    let mut el = el.focusable(false).chain_on_press(move |s: &mut Studio| {
        s.notes.toolbar_cursor = Some(owned.clone());
    });
    if active {
        el = el.focus_ring_for("notes-toolbar", 2., 1., accent);
    }
    el
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    // The piano-roll cells form one composite keyboard stop. Toolbar actions
    // remain separate controls; note navigation lives on `notes-grid` below.
    let mut panel = el().key("notes-editor").size(w, h).fill(p.bg);
    let Some(track) = s.song.doc().tracks().get(s.track) else {
        return panel.child(
            p.label("Add a track to create MIDI", 15., 600., p.dim)
                .absolute(22., 24.),
        );
    };
    let tid = track.id();
    let title = format!(
        "{:02}    {}    /    {}",
        s.track + 1,
        track.name().chars().take(18).collect::<String>(),
        current(s).map_or_else(
            || "No clip".to_owned(),
            |c| c.name().chars().take(20).collect()
        )
    );
    // Leave room for the selection summary and the file actions at narrow widths.
    let title_width = if w < 850. * u {
        w - 266. * u
    } else {
        w - 640. * u
    };
    let title = title
        .chars()
        .take((title_width / (9. * u)) as usize)
        .collect::<String>();
    panel = panel.child(
        p.label(title, 14., 650., p.accent)
            .absolute(16. * u, 16. * u),
    );
    if rizz_engine::freeze::is_frozen(track) {
        return panel.child(
            p.label(
                "Frozen track   /   Unfreeze before editing notes",
                14.,
                600.,
                p.dim,
            )
            .absolute(16. * u, 64. * u),
        );
    }
    // Progressive compact tiers, computed before the toolbar model so the
    // model, the key handler and construction always agree on what exists:
    // compressed chrome first, then the bottom control strip and velocity
    // lane yield their space to the rows. Every position derives from the
    // panel bounds, so nothing escapes the panel and the rows keep a
    // positive, usable height at any size.
    let compact = h < 340. * u;
    let cramped = h < 230. * u;
    let tiers = NotesTiers {
        cramped,
        narrow: w < 1050. * u,
        slim: w < 850. * u,
    };
    s.notes.tiers.set(tiers);
    // All toolbar controls are roving items of one composite keyboard stop.
    let items = toolbar_model(s);
    let cursor_key = toolbar_cursor_index(s, &items).map(|i| items[i].0.clone());
    let mut toolbar = el()
        .key("notes-toolbar")
        .role("toolbar")
        .label("Note editor toolbar. Left and Right move between controls; Enter activates.")
        .focusable(true)
        .on_key(toolbar_key)
        .size(w, h)
        .absolute(0., 0.);
    if let Some(key) = &cursor_key {
        toolbar = toolbar.active_descendant(key.clone());
    }
    // Every toolbar control is a tree child of the composite so assistive
    // technology sees the grouping. The container takes no pointer hits
    // itself, so its empty regions fall through to the grid below.
    toolbar = toolbar
        .child(
            toolbar_wire(
                p.control("notes-import", "Import .mid", 94., false, |_| {})
                    .on_press(import),
                "notes-import",
                cursor_key.as_deref() == Some("notes-import"),
                p.accent,
            )
            .absolute(w - if tiers.slim { 238. } else { 338. } * u, 10. * u),
        )
        .child(
            toolbar_wire(
                p.control("notes-new", "+ MIDI at end", 122., false, move |s| {
                    if s.song
                        .doc()
                        .tracks()
                        .get(s.track)
                        .is_none_or(|t| t.id() != tid)
                    {
                        return;
                    }
                    let mut added = None;
                    s.run(|ctl| {
                        added = Some(ctl.append_midi(tid)?);
                        Ok(())
                    });
                    if let Some(id) = added
                        && let Some(index) = s
                            .song
                            .doc()
                            .tracks()
                            .get(s.track)
                            .and_then(|t| t.clips().iter().position(|c| c.id() == id))
                    {
                        s.select_clip(s.track, index);
                        batch::reset_clip(s);
                    }
                }),
                "notes-new",
                cursor_key.as_deref() == Some("notes-new"),
                p.accent,
            )
            .absolute(w - 138. * u, 10. * u),
        );
    let Some(clip) = current(s) else {
        return panel.child(toolbar).child(
            p.label(
                "Start a one-bar MIDI pattern with + MIDI at end",
                15.,
                600.,
                p.dim,
            )
            .absolute(16. * u, 64. * u),
        );
    };
    let grid = match Controller::midi_grid(clip) {
        Ok(grid) => grid,
        Err(e) => {
            return panel.child(toolbar).child(
                p.label(e.to_string(), 15., 600., p.dim)
                    .absolute(16. * u, 64. * u),
            );
        }
    };
    let id = clip.id();
    let (_, bar, low) = s
        .notes
        .window
        .filter(|&(cid, b, _)| cid == id && b < grid.bars)
        .unwrap_or_else(|| {
            let first = grid.notes.iter().min_by_key(|n| n.start);
            (
                id,
                first.map_or(0, |n| n.start / BAR),
                first.map_or(60, |n| n.key / 12 * 12),
            )
        });
    let selected = selected_note_index(s, clip);
    if !tiers.slim {
        toolbar = toolbar.child(
            toolbar_wire(
                p.control("notes-export", "Export .mid", 94., false, |_| {})
                    .on_press(export)
                    .disabled(grid.notes.is_empty()),
                "notes-export",
                cursor_key.as_deref() == Some("notes-export"),
                p.accent,
            )
            .absolute(w - 238. * u, 10. * u),
        );
    }
    if let Some(primary) = selected {
        // Reuse the summary slot, or the hidden grid-step cluster at compact
        // widths. Keep the full-pattern action distinct from selection edits.
        if !tiers.slim {
            panel = panel.child(
                p.label(
                    format!("{} selected", s.notes.batch.count()),
                    12.,
                    600.,
                    p.accent,
                )
                .absolute(w - 610. * u, 17. * u),
            );
        }
        for (j, (key, strength)) in SNAP_ACTIONS.into_iter().enumerate() {
            let source = clip.clone();
            let (x, y, width) = if tiers.slim {
                (486. * u, 48. * u, 72.)
            } else {
                (w - 516. * u, 10. * u, 82.)
            };
            toolbar = toolbar.child(
                toolbar_wire(
                    p.control(key, &format!("Snap {strength}%"), width, false, move |s| {
                        if selected_note_index(s, &source) == Some(primary) {
                            batch::snap(s, &source, strength);
                        }
                    })
                    .label(format!(
                        "Move selected notes {strength}% toward the nearest grid step"
                    )),
                    key,
                    cursor_key.as_deref() == Some(key),
                    p.accent,
                )
                .absolute(x + j as f32 * (width + 4.) * u, y),
            );
        }
    } else if !tiers.slim {
        panel = panel.child(
            p.label(
                format!(
                    "{}    ·    {} notes    ·    {} ticks / step",
                    grid.tone,
                    grid.notes.len(),
                    grid.step
                ),
                12.,
                550.,
                p.dim,
            )
            .absolute(w - 610. * u, 17. * u),
        );
    }
    for (key, name, x, b, k) in [
        ("notes-prev-bar", "‹ Bar", 16., bar - 1, Some(low)),
        ("notes-next-bar", "Bar ›", 180., bar + 1, Some(low)),
        ("notes-down", "− Oct", 262., bar, low.checked_sub(12)),
        ("notes-up", "+ Oct", 418., bar, low.checked_add(12)),
    ] {
        let enabled = (0..grid.bars).contains(&b) && k.is_some_and(|key| key < 128);
        toolbar = toolbar.child(
            toolbar_wire(
                p.control(key, name, 62., false, move |s| {
                    if enabled && let Some(key) = k {
                        s.notes.window = Some((id, b, key));
                        s.notes.batch.clear();
                        s.notes.selected = None;
                    }
                })
                .disabled(!enabled),
                key,
                cursor_key.as_deref() == Some(key),
                p.accent,
            )
            .absolute(x * u, 48. * u),
        );
    }
    panel = panel
        .child(
            p.label(
                format!("{}   /   {}", bar + 1, grid.bars),
                13.,
                650.,
                p.accent,
            )
            .absolute(104. * u, 54. * u),
        )
        .child(
            p.label(
                format!("{}–{}", pitch(low), pitch((low + 11).min(127))),
                12.,
                600.,
                p.dim,
            )
            .absolute(334. * u, 55. * u),
        );

    if !tiers.slim {
        panel = panel.child(
            p.label("Grid", 12., 600., p.dim)
                .absolute(502. * u, 55. * u),
        );
        for (j, (step, name)) in [
            (960, "1/4"),
            (480, "1/8"),
            (320, "1/8T"),
            (240, "1/16"),
            (160, "1/16T"),
            (120, "1/32"),
        ]
        .into_iter()
        .enumerate()
        {
            let source = clip.clone();
            let key = format!("notes-grid-{step}");
            toolbar = toolbar.child(
                toolbar_wire(
                    p.control(&key, name, 48., grid.step == step, move |s| {
                        batch::edit_selection(s, &source, |ctl, _| {
                            ctl.set_midi_step(&source, step)
                        });
                    }),
                    &key,
                    cursor_key.as_deref() == Some(key.as_str()),
                    p.accent,
                )
                .absolute((542. + j as f32 * 52.) * u, 48. * u),
            );
        }
    }
    if !tiers.narrow {
        for (name, delta, x, width) in [
            ("Quantize all", 0, 854., 86.),
            ("All −1", -1, 944., 50.),
            ("All +1", 1, 998., 50.),
        ] {
            let source = clip.clone();
            let key = format!("notes-pattern-{delta}");
            toolbar = toolbar.child(
                toolbar_wire(
                    p.control(&key, name, width, false, move |s| {
                        edit(s, &source, selected, |ctl| {
                            if delta == 0 {
                                ctl.quantize_midi(&source)
                            } else {
                                ctl.transpose_midi(&source, delta)
                            }
                        });
                    })
                    .label(if delta == 0 {
                        "Quantize all notes".to_owned()
                    } else {
                        format!("Transpose all notes {delta:+} semitone")
                    })
                    .disabled(grid.notes.is_empty()),
                    &key,
                    cursor_key.as_deref() == Some(key.as_str()),
                    p.accent,
                )
                .absolute(x * u, 48. * u),
            );
        }
    }

    let cols = BAR / grid.step;
    let (top, lane_h, slack) = if cramped {
        (78. * u, 0., 8. * u)
    } else if compact {
        (82. * u, 30. * u, 44. * u)
    } else {
        (106. * u, 46. * u, 96. * u)
    };
    let row_h = ((h - top - slack - lane_h) / 12.).max(2. * u);
    let cell_w = (w - 84. * u) / cols as f32;
    let left = 68. * u;
    let mut hits = vec![None; 12 * cols as usize];
    let mut tails = vec![false; hits.len()];
    let mut attacks = Vec::new();
    let base = bar * BAR;
    let velocity = s.notes.new_velocity.unwrap_or(96);
    let mut preview_cells = vec![false; hits.len()];
    if let Some(drag) = s
        .notes
        .drag
        .as_ref()
        .filter(|drag| drag.source.upgrade().is_some_and(|c| Arc::ptr_eq(&c, clip)))
    {
        // Bin the whole moving phrase once per frame, including notes entering
        // the viewport. Neither preview nor cancellation touches the score.
        for &i in &drag.group {
            let n = grid.notes[i];
            let row = i16::from(n.key) + drag.delta.semitones - i16::from(low);
            if !(0..12).contains(&row) {
                continue;
            }
            let start = n.start + drag.delta.ticks - base;
            let end = start + n.duration + drag.delta.length;
            if end <= start || end <= 0 || start >= BAR {
                continue;
            }
            let from = start.max(0) / grid.step;
            let to = (end.min(BAR) - 1) / grid.step;
            let offset = i64::from(row) * cols;
            preview_cells[(offset + from) as usize..=(offset + to) as usize].fill(true);
        }
    }
    let create = s.notes.create.as_ref().filter(|c| c.matches(clip, bar));
    // Bin attacks only for hit testing. Never snap an imported onset, change
    // note order, or split a note that sustains across a bar line.
    for (index, n) in grid.notes.iter().enumerate() {
        if !(low..low + 12).contains(&n.key) {
            continue;
        }
        let offset = (n.key - low) as i64 * cols;
        let relative = n.start - base;
        if (0..BAR).contains(&relative) {
            attacks.push((index, (relative / grid.step) as usize, n.velocity));
            let hit = &mut hits[(offset + relative / grid.step) as usize];
            if *hit != selected || hit.is_none() {
                *hit = Some(index);
            }
        }
        for col in 0..cols {
            if relative < col * grid.step && relative + n.duration > col * grid.step {
                tails[(offset + col) as usize] = true;
            }
        }
    }
    let active_cell = selected
        .and_then(|i| grid.notes.get(i))
        .filter(|note| (low..low + 12).contains(&note.key))
        .filter(|note| (base..base + BAR).contains(&note.start))
        .map(|note| note_cell_key(id, note.key, note.start, base, grid.step));
    let mut note_grid = el()
        .key("notes-grid")
        .role("grid")
        .label(format!(
            "Piano roll for {}. Arrows select, Enter seeks. Shift-click toggles notes; Shift-drag empty cells selects a rectangle. Ctrl+A selects the pattern, Ctrl+C copies, Ctrl+V pastes, Ctrl+D duplicates. Delete removes selection.",
            clip.name()
        ))
        .row_count(12)
        .column_count(cols as usize)
        .focusable(true)
        .focus_ring(2., -2., p.accent)
        .on_key(grid_key)
        .size(cell_w * cols as f32, row_h * 12.)
        .absolute(left, top);
    if let Some(key) = active_cell {
        note_grid = note_grid.active_descendant(key);
    }
    for col in 0..cols {
        let x = left + cell_w * col as f32;
        let beat = col % (cols / 4) == 0;
        if beat {
            panel = panel.child(
                p.label(
                    format!("{}.{}", bar + 1, 1 + col / (cols / 4)),
                    12.,
                    650.,
                    p.accent,
                )
                .absolute(x + 3., top - 22. * u),
            );
        }
        for row in 0..12u8 {
            let key = low + row;
            if key > 127 {
                continue;
            }
            let y = top + row_h * f32::from(11 - row);
            let black = matches!(key % 12, 1 | 3 | 6 | 8 | 10);
            if col == 0 {
                panel = panel.child(
                    p.label(
                        pitch(key),
                        12.,
                        650.,
                        if key.is_multiple_of(12) {
                            p.accent
                        } else {
                            p.dim
                        },
                    )
                    .absolute(19. * u, y + (row_h - 15. * u) / 2.),
                );
            }
            let slot = (i64::from(row) * cols + col) as usize;
            let hit = hits[slot];
            let tick = base + col * grid.step;
            let active = hit.is_some_and(|i| s.notes.batch.contains(selected, i));
            let preview = preview_cells[slot]
                || create.is_some_and(|c| {
                    let last = c.marquee_to.unwrap_or(c.key);
                    (c.key.min(last)..=c.key.max(last)).contains(&key)
                        && (c.span.0..=c.span.1).contains(&(col as usize))
                });
            let fill = if preview {
                p.dim.mix(p.accent, 0.75)
            } else if active {
                p.accent
            } else if let Some(i) = hit {
                p.panel
                    .mix(p.accent, 0.38 + f32::from(grid.notes[i].velocity) / 230.)
            } else if s.notes.batch.insertion(clip) == Some(tick) {
                p.panel.mix(p.accent, 0.32)
            } else if tails[slot] {
                p.panel.mix(p.accent, 0.24)
            } else {
                p.panel.mix(
                    p.dim,
                    if beat {
                        0.15
                    } else if black {
                        0.
                    } else {
                        0.065
                    },
                )
            };
            let source = clip.clone();
            let count = grid.notes.len();
            let mut cell = el()
                .key(format!("notes-cell-{id}-{key}-{tick}"))
                .size(cell_w - 2., row_h - 2.)
                .radius(2.)
                .fill(fill)
                .hover_fill(fill.mix(p.accent, 0.5))
                .role("gridcell")
                .focusable(false)
                .focus_selected(active)
                .row_index(usize::from(row) + 1)
                .column_index(col as usize + 1)
                .label(format!(
                    "{} · tick {tick} · {}",
                    pitch(key),
                    if hit.is_some() {
                        "Select or move · Shift-click to toggle · Shift-drag to resize"
                    } else {
                        "Add note · Shift-click to place paste · Shift-drag to select"
                    }
                ))
                .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                    if current(s).is_none_or(|c| !Arc::ptr_eq(c, &source)) {
                        return;
                    }
                    s.notes.window = Some((id, bar, low));
                    if tx.mods().shift {
                        if let Some(i) = hit {
                            batch::toggle(s, &source, i);
                        } else {
                            batch::anchor(s, &source, tick);
                        }
                    } else if let Some(i) = hit {
                        select(s, i);
                    } else {
                        edit(s, &source, Some(count), |ctl| {
                            ctl.add_note(&source, tick, key, velocity)
                        });
                    }
                    tx.instant();
                });
            if hit.is_none() {
                let source = clip.clone();
                let step = grid.step;
                let length = grid.bars * BAR;
                cell = cell.on_drag(move |s: &mut Studio, d, tx| {
                    tx.instant();
                    if d.cancelled() || current(s).is_none_or(|c| !Arc::ptr_eq(c, &source)) {
                        s.notes.create = None;
                        return;
                    }
                    if d.phase == rune::Phase::Down {
                        s.notes.create = Some(Create {
                            source: Arc::downgrade(&source),
                            bar,
                            key,
                            column: col as usize,
                            span: (col as usize, col as usize),
                            marquee_to: d.press_mods().shift.then_some(key),
                        });
                    }
                    let Some(mut sketch) = s
                        .notes
                        .create
                        .take()
                        .filter(|c| c.matches(&source, bar) && c.key == key)
                    else {
                        return;
                    };
                    let end = (col + (d.dx / cell_w).round() as i64).clamp(0, cols - 1) as usize;
                    sketch.span = (sketch.column.min(end), sketch.column.max(end));
                    if let Some(last) = &mut sketch.marquee_to {
                        *last = key
                            .saturating_add_signed((-d.dy / row_h).round() as i8)
                            .clamp(low, (low + 11).min(127));
                    }
                    if d.phase == rune::Phase::Up {
                        // A press that never left the click slop belongs to
                        // on_press, which adds the same one-step note.
                        if d.dx.abs() > 4. || d.dy.abs() > 4. {
                            let start = base + sketch.span.0 as i64 * step;
                            if let Some(last) = sketch.marquee_to {
                                let end = base + (sketch.span.1 as i64 + 1) * step;
                                batch::marquee(s, &source, start..end, key, last);
                                tx.focus("notes-grid", false);
                                return;
                            }
                            let duration = ((sketch.span.1 - sketch.span.0 + 1) as i64 * step)
                                .min(length - start);
                            let same = current(s)
                                .and_then(|c| Controller::midi_grid(c).ok())
                                .is_some_and(|grid| grid.notes.len() == count);
                            if same && duration >= 1 {
                                edit(s, &source, Some(count), |ctl| {
                                    ctl.begin_gesture("Add note");
                                    let added = ctl.add_note(&source, start, key, velocity);
                                    // add_note republishes the clip, so the
                                    // resize must re-resolve the fresh Arc.
                                    if added.is_ok() && duration != step {
                                        let fresh = ctl
                                            .project()
                                            .tracks()
                                            .iter()
                                            .find_map(|t| t.clip(source.id()))
                                            .cloned();
                                        if let Some(fresh) = fresh {
                                            let _ = ctl.resize_note(&fresh, count, duration);
                                        }
                                    }
                                    ctl.end_gesture();
                                    added
                                });
                            }
                        }
                    } else {
                        s.notes.create = Some(sketch);
                    }
                });
            } else {
                let source = clip.clone();
                cell = cell.on_secondary_press(move |s: &mut Studio, _, tx| {
                    if current(s).is_none_or(|c| !Arc::ptr_eq(c, &source)) {
                        return;
                    }
                    if let Some(i) = hit {
                        s.run(|ctl| ctl.remove_note(&source, i));
                        tx.instant();
                    }
                });
            }
            if let Some(i) = hit {
                let source = clip.clone();
                let n = grid.notes[i];
                let step = grid.step;
                let length = grid.bars * BAR;
                cell = cell
                    .center()
                    .child(p.label(n.velocity.to_string(), 11., 750., p.bg))
                    .on_drag(move |s: &mut Studio, d, tx| {
                        tx.instant();
                        if d.cancelled() || current(s).is_none_or(|c| !Arc::ptr_eq(c, &source)) {
                            s.notes.drag = None;
                            return;
                        }
                        if d.phase == rune::Phase::Down {
                            s.notes.drag = Some(Drag {
                                source: Arc::downgrade(&source),
                                index: i,
                                group: if s.notes.batch.contains(selected_note_index(s, &source), i)
                                {
                                    batch::indices(s, &source)
                                } else {
                                    vec![i]
                                },
                                delta: MidiTransform::default(),
                            });
                        }
                        let Some(mut drag) = s.notes.drag.take().filter(|drag| {
                            drag.index == i
                                && drag
                                    .source
                                    .upgrade()
                                    .is_some_and(|c| Arc::ptr_eq(&c, &source))
                        }) else {
                            return;
                        };
                        // Move relative to the original attack, preserving any
                        // off-grid offset. Only commit once the pointer lifts.
                        let delta = (d.dx / cell_w).round().clamp(-32., 32.) as i64 * step;
                        let grouped = drag.group.len() > 1;
                        if d.press_mods().shift {
                            drag.delta.length = if grouped {
                                delta
                            } else {
                                delta.clamp(1 - n.duration, length - n.start - n.duration)
                            };
                        } else {
                            let pitch = (-d.dy / row_h).round().clamp(-128., 128.) as i16;
                            drag.delta.ticks = if grouped {
                                delta
                            } else {
                                delta.clamp(-n.start, length - n.duration - n.start)
                            };
                            drag.delta.semitones = if grouped {
                                pitch
                            } else {
                                pitch.clamp(-i16::from(key), 127 - i16::from(key))
                            };
                        }
                        if d.phase == rune::Phase::Up {
                            let change = drag.delta;
                            if (change.ticks, change.length, change.semitones) == (0, 0, 0) {
                                return;
                            }
                            if grouped {
                                batch::transform(s, &source, &drag.group, change);
                            } else if !s.notes.batch.multiple()
                                || !s.notes.batch.contains(selected_note_index(s, &source), i)
                            {
                                apply_delta(s, &source, i, n, length, change);
                            }
                        } else {
                            s.notes.drag = Some(drag);
                        }
                    });
            }
            if active {
                cell = cell.focus_ring_for("notes-grid", 2., 1., p.ink);
            }
            note_grid = note_grid.child(cell.absolute(x - left, y - top));
        }
    }
    panel = panel.child(note_grid);
    // Paint every visible attack in a column together, including chords.
    // The preview lives only in Studio; publish once at pointer-up. The lane
    // hides in the cramped tier, yielding its space to the rows.
    let lane_y = if compact {
        h - 44. * u - lane_h
    } else {
        h - 90. * u - lane_h
    };
    let source = clip.clone();
    let stroke = s
        .notes
        .stroke
        .as_ref()
        .filter(|v| v.matches(clip, bar, low));
    let mut shape = rune::Shape::new();
    for col in 0..cols as usize {
        let x = col as f32 * cell_w;
        let preview = stroke.and_then(|v| v.values[col]);
        shape = shape.rect(
            [x, 0., cell_w - 2., lane_h],
            if preview.is_some() {
                p.panel.mix(p.accent, 0.18)
            } else {
                p.panel
            },
        );
    }
    for &(i, col, v) in &attacks {
        let value = stroke.and_then(|s| s.values[col]).unwrap_or(v);
        let height = (lane_h * f32::from(value) / 127.).max(2.);
        let x = col as f32 * cell_w;
        shape = shape
            .rect(
                [x + 2., lane_h - height, cell_w - 6., height],
                p.accent.alpha(0.32),
            )
            .rect(
                [x + 2., lane_h - height, cell_w - 6., 2.],
                if selected == Some(i) { p.accent } else { p.dim },
            );
    }
    let lane_w = cell_w * cols as f32;
    if !cramped {
        panel = panel
            .child(
                p.label("Drag", 12., 550., p.dim)
                    .absolute(16. * u, lane_y + 6. * u),
            )
            .child(
                p.label("Vel", 12., 650., p.accent)
                    .absolute(16. * u, lane_y + 23. * u),
            )
            .child(
                el().key("notes-velocity-lane")
                    .size(lane_w, lane_h)
                    .label("Drag to paint velocities for visible notes by column")
                    .child(rune::canvas(shape.view_box(lane_w, lane_h)).size(lane_w, lane_h))
                    .on_drag(move |s: &mut Studio, d, tx| {
                        tx.instant();
                        if d.cancelled() || current(s).is_none_or(|c| !Arc::ptr_eq(c, &source)) {
                            s.notes.stroke = None;
                            return;
                        }
                        let col = ((d.x / cell_w) as usize).min(cols as usize - 1);
                        let v = ((1. - d.y / lane_h) * 127.).round().clamp(1., 127.) as u8;
                        let point = (col, v);
                        if d.phase == rune::Phase::Down {
                            s.notes.stroke = Some(Stroke {
                                source: Arc::downgrade(&source),
                                bar,
                                low,
                                last: point,
                                values: vec![None; cols as usize],
                            });
                        }
                        let Some(mut stroke) = s
                            .notes
                            .stroke
                            .take()
                            .filter(|v| v.matches(&source, bar, low))
                        else {
                            return;
                        };
                        paint(&mut stroke.values, stroke.last, point);
                        stroke.last = point;
                        if d.phase == rune::Phase::Up {
                            let changes: Vec<_> = attacks
                                .iter()
                                .filter_map(|&(i, col, _)| stroke.values[col].map(|v| (i, v)))
                                .collect();
                            if !changes.is_empty() {
                                edit(s, &source, selected, |ctl| {
                                    ctl.set_note_velocities(&source, &changes)
                                });
                            }
                        } else {
                            s.notes.stroke = Some(stroke);
                        }
                    })
                    .absolute(left, lane_y),
            );
    }
    let y = if compact { h - 38. * u } else { h - 43. * u };
    let nav = neighbors(
        grid.notes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.start, n.key, i))
            .collect(),
        selected,
    );
    for (j, target) in nav.into_iter().enumerate() {
        if tiers.narrow || tiers.cramped {
            break;
        }
        let source = clip.clone();
        let key = format!("notes-choose-{j}");
        toolbar = toolbar.child(
            toolbar_wire(
                p.control(
                    &key,
                    if j == 0 { "‹ Note" } else { "Note ›" },
                    66.,
                    false,
                    move |s| {
                        if let Some((start, key, i)) = target
                            && current(s).is_some_and(|c| Arc::ptr_eq(c, &source))
                        {
                            s.notes.window = Some((id, start / BAR, key / 12 * 12));
                            select(s, i);
                        }
                    },
                )
                .disabled(target.is_none()),
                &key,
                cursor_key.as_deref() == Some(key.as_str()),
                p.accent,
            )
            .absolute((16. + j as f32 * 70.) * u, y - 36. * u),
        );
    }
    if !cramped {
        panel = panel.child(
            p.label(format!("New velocity   {velocity}"), 12., 600., p.dim)
                .absolute(w - 380. * u, y - 30. * u),
        );
        for (j, delta) in [-10i8, -1, 1, 10].into_iter().enumerate() {
            let v = velocity.saturating_add_signed(delta).clamp(1, 127);
            let key = format!("notes-new-velocity-{delta}");
            toolbar = toolbar.child(
                toolbar_wire(
                    p.control(&key, &format!("{delta:+}"), 48., false, move |s| {
                        s.notes.new_velocity = Some(v);
                    })
                    .label(format!("New note velocity {delta:+}"))
                    .disabled(v == velocity),
                    &key,
                    cursor_key.as_deref() == Some(key.as_str()),
                    p.accent,
                )
                .absolute(w - (220. - j as f32 * 52.) * u, y - 36. * u),
            );
        }
    }
    if let Some(i) = selected
        && let Some(&n) = grid.notes.get(i)
        && !cramped
    {
        let end = grid.bars * BAR;
        let enabled = |key: &str| items.iter().any(|(name, on)| name == key && *on);
        panel = panel.child(
            p.label(
                if s.notes.batch.multiple() {
                    format!(
                        "{} notes selected   ·   Ctrl+C / X / V / D",
                        s.notes.batch.count()
                    )
                } else {
                    format!(
                        "#{}    ·    {}    ·    Tick {}    ·    Length {}    ·    Velocity {}",
                        i + 1,
                        pitch(n.key),
                        n.start,
                        n.duration,
                        n.velocity
                    )
                },
                13.,
                650.,
                p.accent,
            )
            .absolute(172. * u, y - 30. * u),
        );
        let step = if s.notes.fine { 1 } else { grid.step };
        if !tiers.narrow {
            toolbar = toolbar.child(
                toolbar_wire(
                    p.control("notes-fine", "1 tick", 60., s.notes.fine, |s| {
                        s.notes.fine = !s.notes.fine
                    }),
                    "notes-fine",
                    cursor_key.as_deref() == Some("notes-fine"),
                    p.accent,
                )
                .absolute(16. * u, y),
            );
        }
        if !tiers.slim {
            for (j, name) in [
                "Move ‹",
                "Move ›",
                "Length −",
                "Length +",
                "Pitch −1",
                "Pitch +1",
                "Oct −",
                "Oct +",
            ]
            .into_iter()
            .enumerate()
            {
                let source = clip.clone();
                let change = edit_delta(EDIT_ACTIONS[j], step);
                let edit_key = format!("notes-edit-{j}");
                let enabled = enabled(&edit_key);
                toolbar = toolbar.child(
                    toolbar_wire(
                        p.control(&edit_key, name, 72., false, move |s| {
                            if enabled && selected_note_index(s, &source) == Some(i) {
                                apply_delta(s, &source, i, n, end, change);
                            }
                        })
                        .disabled(!enabled),
                        &edit_key,
                        cursor_key.as_deref() == Some(edit_key.as_str()),
                        p.accent,
                    )
                    .absolute((82. + j as f32 * 76.) * u, y),
                );
            }
        }
        if !tiers.narrow {
            panel = panel.child(
                p.label("Velocity", 12., 600., p.dim)
                    .absolute(w - 406. * u, y + 6. * u),
            );
            for (j, delta) in VELOCITY_DELTAS.into_iter().enumerate() {
                let change = MidiTransform {
                    velocity: delta.into(),
                    ..Default::default()
                };
                let source = clip.clone();
                let vel_key = format!("notes-velocity-{delta}");
                let enabled = enabled(&vel_key);
                toolbar = toolbar.child(
                    toolbar_wire(
                        p.control(&vel_key, &format!("{delta:+}"), 50., false, move |s| {
                            if enabled && selected_note_index(s, &source) == Some(i) {
                                apply_delta(s, &source, i, n, end, change);
                            }
                        })
                        .label(format!("Selected velocity {delta:+}"))
                        .disabled(!enabled),
                        &vel_key,
                        cursor_key.as_deref() == Some(vel_key.as_str()),
                        p.accent,
                    )
                    .absolute(w - (344. - j as f32 * 56.) * u, y),
                );
            }
        }
    } else if !cramped {
        panel = panel.child(
            p.label(
                if tiers.slim { "Shift-click notes to select · Ctrl+C / V / D" } else {
                    "Shift-click notes to select   ·   Shift-drag empty cells to select or a note to resize   ·   Ctrl+C / V / D   ·   Drag Vel to paint"
                },
                12.,
                550.,
                p.dim,
            )
            .absolute(16. * u, y + 6. * u),
        );
    }
    // Keep the pressed key mounted across deletion, even for the last note.
    let source = clip.clone();
    if !cramped {
        toolbar = toolbar.child(
            toolbar_wire(
                p.control("notes-remove", "Remove", 90., false, move |s| {
                    if selected.is_some() && current(s).is_some_and(|c| Arc::ptr_eq(c, &source)) {
                        batch::remove(s, &source);
                    }
                })
                .disabled(selected.is_none()),
                "notes-remove",
                cursor_key.as_deref() == Some("notes-remove"),
                p.accent,
            )
            .absolute(w - 106. * u, y),
        );
    }
    // The composite wraps the panel rather than nesting inside it: as the
    // first-painted sibling its empty regions sit below every interactive
    // element of the editor in hit-testing's reverse paint order, while its
    // children (the toolbar controls) remain true tree descendants.
    el().size(w, h).child(toolbar).child(panel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_reverse_strokes_interpolate_and_allow_vertical_correction() {
        let mut values = [None; 5];
        paint(&mut values, (3, 127), (1, 1));
        assert_eq!(values, [None, Some(1), Some(64), Some(127), None]);
        paint(&mut values, (1, 1), (1, 99));
        assert_eq!(values[1], Some(99));
    }

    #[test]
    fn note_choice_cycles_by_time_then_pitch_including_identical_attacks() {
        let notes = vec![(3840, 60, 0), (73, 70, 1), (73, 60, 2), (73, 60, 3)];
        assert_eq!(
            neighbors(notes.clone(), None),
            [Some((3840, 60, 0)), Some((73, 60, 2))]
        );
        assert_eq!(
            neighbors(notes, Some(3)),
            [Some((73, 60, 2)), Some((73, 70, 1))]
        );
        assert_eq!(neighbors(vec![], None), [None, None]);
    }

    use rune::{Cx, Env, Runtime};
    use std::path::Path;

    pub(super) fn studio_runtime() -> anyhow::Result<Runtime<Studio>> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/night-market/Night Market.rizz.json");
        let song = crate::Score::load(&path, true)?;
        Ok(Runtime::new(
            Studio::new(song),
            |s, _: &mut Cx<Studio>| {
                let p = Palette::new(s.style, 1100., 620., 1.);
                view(s, &p, 1100., 620.)
            },
            (1100., 620.),
            Env::new(true, 1.),
        ))
    }

    pub(super) fn cell_key(s: &Studio, key: u8, tick: i64) -> String {
        let id = s.song.doc().tracks()[s.track].clips()[s.clip].id();
        format!("notes-cell-{id}-{key}-{tick}")
    }

    fn grid_len(s: &Studio) -> usize {
        Controller::midi_grid(&s.song.doc().tracks()[s.track].clips()[s.clip])
            .expect("midi clip")
            .notes
            .len()
    }

    fn note_shape(s: &Studio, key: u8, start: i64) -> Option<(i64, i64)> {
        let grid = Controller::midi_grid(&s.song.doc().tracks()[s.track].clips()[s.clip])
            .expect("midi clip");
        grid.notes
            .iter()
            .find(|n| n.key == key && n.start == start)
            .map(|n| (n.duration, grid.step))
    }

    fn focused_key(rt: &Runtime<Studio>) -> Option<String> {
        let tree = rt.accessibility_tree();
        tree.nodes
            .iter()
            .find(|(id, _)| *id == tree.focus)
            .and_then(|(_, node)| node.author_id().map(str::to_owned))
    }

    pub(super) fn key(rt: &mut Runtime<Studio>, key: rune::Key) {
        let event = rune::KeyEvent::from(key);
        rt.key(event.clone());
        rt.key_up(event);
        rt.frame(0.016);
    }

    #[test]
    fn note_grid_is_one_keyboard_stop_and_arrows_move_between_notes() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        rt.frame(0.0);
        let first = cell_key(&rt.state, 64, 240);
        let cell = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(first.as_str()))
            .expect("piano-roll cell");
        assert_eq!(cell.role, "gridcell");
        assert!(!cell.focusable, "cells are not independent tab stops");
        assert!(
            rt.elements()
                .into_iter()
                .any(|element| element.key.as_deref() == Some("notes-grid") && element.focusable)
        );

        rt.click(&first);
        rt.frame(0.016);
        assert_eq!(focused_key(&rt).as_deref(), Some("notes-grid"));
        let selected_start = |rt: &Runtime<Studio>| {
            let clip = &rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip];
            let grid = Controller::midi_grid(clip).expect("midi clip");
            rt.state
                .notes
                .selected
                .as_ref()
                .and_then(|(_, i)| grid.notes.get(*i))
                .map(|note| note.start)
        };
        assert_eq!(selected_start(&rt), Some(240));

        key(&mut rt, rune::Key::Right);
        assert_eq!(selected_start(&rt), Some(720));
        key(&mut rt, rune::Key::Left);
        assert_eq!(selected_start(&rt), Some(240));
        key(&mut rt, rune::Key::Enter);
        assert_eq!(focused_key(&rt).as_deref(), Some("notes-grid"));
        Ok(())
    }

    #[test]
    fn right_click_erases_only_the_note_under_the_pointer() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        rt.frame(0.0);
        // Lantern call's C4 row is empty at the start of bar 1.
        let before = grid_len(&rt.state);
        let cell = cell_key(&rt.state, 60, 0);
        rt.click(&cell);
        rt.frame(0.016);
        assert_eq!(grid_len(&rt.state), before + 1, "click adds");
        let (x, y) = rt.find(&cell).expect("cell");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(0.016);
        assert_eq!(grid_len(&rt.state), before, "right-click erases the note");
        assert_eq!(
            rt.state.notice, "",
            "erase is a clean edit: {}",
            rt.state.notice
        );
        assert!(rt.state.song.ctl.undo()?, "erase undoes");
        assert_eq!(grid_len(&rt.state), before + 1);
        Ok(())
    }

    #[test]
    fn delete_key_removes_the_selected_note() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        rt.frame(0.0);
        let before = grid_len(&rt.state);
        let cell = cell_key(&rt.state, 60, 0);
        rt.click(&cell);
        rt.frame(0.016);
        assert_eq!(grid_len(&rt.state), before + 1);
        assert!(rt.state.notes.selected.is_some(), "a new note is selected");
        rt.key(rune::KeyEvent::from(rune::Key::Delete));
        rt.key_up(rune::KeyEvent::from(rune::Key::Delete));
        rt.frame(0.016);
        assert_eq!(grid_len(&rt.state), before);
        // With nothing selected the key falls through for other handlers.
        rt.state.notes.selected = None;
        rt.frame(0.016);
        let len = grid_len(&rt.state);
        rt.key(rune::KeyEvent::from(rune::Key::Delete));
        rt.frame(0.016);
        assert_eq!(grid_len(&rt.state), len, "no selection, no delete");
        Ok(())
    }

    #[test]
    fn note_batch_shift_copy_anchor_duplicate_and_undo() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        rt.frame(0.);
        let before = current(&rt.state).unwrap().clone();
        let n = grid_len(&rt.state);
        let shift = |rt: &mut Runtime<Studio>, shift| {
            rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods {
                shift,
                ..Default::default()
            }));
            rt.frame(0.016);
        };
        rt.click(&cell_key(&rt.state, 64, 240));
        shift(&mut rt, true);
        rt.click(&cell_key(&rt.state, 66, 720));
        shift(&mut rt, false);
        assert_eq!(rt.state.notes.batch.count(), 2);
        key(&mut rt, rune::Key::Command('c'));
        shift(&mut rt, true);
        rt.click(&cell_key(&rt.state, 60, 1440));
        shift(&mut rt, false);
        assert!(Arc::ptr_eq(&before, current(&rt.state).unwrap()));
        key(&mut rt, rune::Key::Command('v'));
        let pasted = current(&rt.state).unwrap().clone();
        let grid = Controller::midi_grid(&pasted)?;
        assert_eq!(grid.notes.len(), n + 2, "{}", rt.state.notice);
        let actual = grid.notes[n..]
            .iter()
            .map(|note| (note.start, note.key, note.duration, note.velocity))
            .collect::<Vec<_>>();
        assert_eq!(actual, [(1440, 64, 360, 87), (1920, 66, 194, 96)]);
        key(&mut rt, rune::Key::Command('d'));
        let grid = Controller::midi_grid(current(&rt.state).unwrap())?;
        assert_eq!(grid.notes.len(), n + 4);
        assert_eq!(
            (grid.notes[n + 2].start, grid.notes[n + 3].start),
            (2160, 2640)
        );
        assert!(rt.state.song.ctl.undo()?);
        assert!(Arc::ptr_eq(&pasted, current(&rt.state).unwrap()));
        assert!(rt.state.song.ctl.undo()?);
        assert!(Arc::ptr_eq(&before, current(&rt.state).unwrap()));
        Ok(())
    }

    #[test]
    fn note_batch_reverse_marquee_selects_attacks_without_drawing() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        rt.frame(0.);
        let before = current(&rt.state).unwrap().clone();
        let n = grid_len(&rt.state);
        let start = rt.find(&cell_key(&rt.state, 67, 960)).unwrap();
        let end = rt.find(&cell_key(&rt.state, 63, 0)).unwrap();
        rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods {
            shift: true,
            ..Default::default()
        }));
        rt.pointer_down(start.0, start.1);
        rt.frame(0.016);
        rt.pointer_move(end.0, end.1);
        rt.frame(0.016);
        rt.pointer_up(end.0, end.1);
        rt.frame(0.016);
        rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods::default()));
        rt.frame(0.016);
        assert!(Arc::ptr_eq(&before, current(&rt.state).unwrap()));
        assert_eq!(rt.state.notes.batch.count(), 2);
        key(&mut rt, rune::Key::Command('x'));
        assert_eq!(grid_len(&rt.state), n - 2);
        assert!(note_shape(&rt.state, 73, 960).is_some());
        assert!(rt.state.song.ctl.undo()?);
        assert!(Arc::ptr_eq(&before, current(&rt.state).unwrap()));
        Ok(())
    }

    #[test]
    fn drag_create_sizes_one_note_as_one_undo_step() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        rt.frame(0.0);
        let before = grid_len(&rt.state);
        let start_key = cell_key(&rt.state, 60, 0);
        let end_key = cell_key(&rt.state, 60, 720);
        let start = rt.find(&start_key).expect("start cell");
        let end = rt.find(&end_key).expect("end cell");
        rt.pointer_down(start.0, start.1);
        rt.frame(0.016);
        assert_eq!(
            grid_len(&rt.state),
            before,
            "the sweep previews in memory before any edit"
        );
        rt.pointer_move((start.0 + end.0) / 2., start.1);
        rt.frame(0.016);
        rt.pointer_move(end.0, end.1);
        rt.frame(0.016);
        rt.pointer_up(end.0, end.1);
        rt.frame(0.016);
        assert_eq!(
            grid_len(&rt.state),
            before + 1,
            "exactly one note, never a duplicate"
        );
        let (duration, step) = note_shape(&rt.state, 60, 0).expect("note");
        assert_eq!(duration, 4 * step, "four columns sized by the sweep");
        assert!(rt.state.song.ctl.undo()?, "one undo for the whole create");
        assert_eq!(grid_len(&rt.state), before);
        Ok(())
    }

    #[test]
    fn click_without_a_sweep_adds_a_single_step_note() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        rt.frame(0.0);
        let before = grid_len(&rt.state);
        rt.click(&cell_key(&rt.state, 60, 0));
        rt.frame(0.016);
        assert_eq!(grid_len(&rt.state), before + 1);
        let (duration, step) = note_shape(&rt.state, 60, 0).expect("note");
        assert_eq!(duration, step);
        Ok(())
    }

    #[test]
    fn toolbar_is_one_keyboard_stop_and_items_stay_named() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        rt.frame(0.0);
        let elements = rt.elements();
        // Exactly the composite container is focusable — every named toolbar
        // control stays in the tree but is never an independent stop.
        assert!(
            elements
                .iter()
                .any(|e| e.key.as_deref() == Some("notes-toolbar") && e.focusable),
            "the composite container is the one toolbar stop"
        );
        for key in [
            "notes-import",
            "notes-new",
            "notes-export",
            "notes-prev-bar",
            "notes-grid-240",
            "notes-pattern-0",
            "notes-choose-0",
            "notes-remove",
        ] {
            let item = elements
                .iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("{key} stays present by name"));
            assert!(!item.focusable, "{key} is not an independent tab stop");
        }
        // The model covers exactly the toolbar control keys present in the tree.
        let model: std::collections::BTreeSet<String> = toolbar_model(&rt.state)
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        let tree: std::collections::BTreeSet<String> = elements
            .iter()
            .filter_map(|e| e.key.as_deref())
            .filter(|key| {
                key.starts_with("notes-")
                    && *key != "notes-toolbar"
                    && *key != "notes-grid"
                    && *key != "notes-editor"
                    && *key != "notes-velocity-lane"
                    && !key.starts_with("notes-cell-")
            })
            .map(str::to_owned)
            .collect();
        assert_eq!(model, tree, "model and tree agree on the toolbar controls");
        // Every toolbar control is a tree descendant of the composite — the
        // grouping assistive technology and tools/tree_check.py must see.
        let composite = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("notes-toolbar"))
            .expect("composite present");
        let prefix = format!("{}/", composite.path);
        for key in &model {
            let item = elements
                .iter()
                .find(|e| e.key.as_deref() == Some(key.as_str()))
                .unwrap_or_else(|| panic!("{key} present"));
            assert!(
                item.path.starts_with(&prefix),
                "{key} is a descendant of the composite: {} vs {prefix}",
                item.path
            );
        }
        Ok(())
    }

    #[test]
    fn toolbar_arrows_rove_and_enter_activates() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        rt.frame(0.0);
        rt.update(|_, tx| tx.focus("notes-toolbar", true));
        rt.frame(0.016);
        assert_eq!(focused_key(&rt).as_deref(), Some("notes-toolbar"));
        // The initial cursor is the first enabled control.
        assert_eq!(
            rt.state
                .notes
                .toolbar_cursor
                .as_deref()
                .or(Some("notes-import")),
            Some("notes-import")
        );
        // Right roves to the next enabled control in spatial order.
        key(&mut rt, rune::Key::Right);
        assert_eq!(
            rt.state.notes.toolbar_cursor.as_deref(),
            Some("notes-export"),
            "Right moves one step through the spatial order"
        );
        key(&mut rt, rune::Key::Right);
        assert_eq!(rt.state.notes.toolbar_cursor.as_deref(), Some("notes-new"));
        key(&mut rt, rune::Key::Left);
        assert_eq!(
            rt.state.notes.toolbar_cursor.as_deref(),
            Some("notes-export"),
            "Left moves back"
        );
        // Focus stays on the composite container the whole time.
        assert_eq!(focused_key(&rt).as_deref(), Some("notes-toolbar"));
        // Enter activates: aim the cursor at the 1/16 grid step and activate.
        rt.state.notes.toolbar_cursor = Some("notes-grid-240".to_owned());
        rt.frame(0.016);
        key(&mut rt, rune::Key::Enter);
        let clip = &rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip];
        let grid = Controller::midi_grid(clip).expect("midi clip");
        assert_eq!(grid.step, 240, "Enter performs the control's action");
        Ok(())
    }

    #[test]
    fn click_then_arrows_and_enter_stay_in_sync() -> anyhow::Result<()> {
        // Linux review 7814108354: after clicking a Notes control, Right then
        // Enter must reach the intended control exactly once.
        let mut rt = studio_runtime()?;
        rt.frame(0.0);
        let before = rt.state.notes.window;
        rt.click("notes-next-bar");
        rt.frame(0.016);
        assert_eq!(
            rt.state.notes.toolbar_cursor.as_deref(),
            Some("notes-next-bar"),
            "the click publishes the cursor"
        );
        assert_ne!(rt.state.notes.window, before, "the click activates once");
        let after_click = rt.state.notes.window;
        // Keyboard takes over from the clicked position: Right roves exactly
        // one step past it, Enter activates that control exactly once.
        rt.update(|_, tx| tx.focus("notes-toolbar", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Right);
        assert_eq!(
            rt.state.notes.toolbar_cursor.as_deref(),
            Some("notes-down"),
            "Right continues from the clicked control, not the start"
        );
        key(&mut rt, rune::Key::Enter);
        let window = rt.state.notes.window.expect("window set");
        let clicked = after_click.expect("window set by click");
        assert_eq!(
            window.1, clicked.1,
            "same bar: Enter did not re-fire the click"
        );
        assert_eq!(
            window.2 + 12,
            clicked.2,
            "one Enter activation moves the octave down exactly once"
        );
        Ok(())
    }

    #[test]
    fn toolbar_cursor_follows_pointer_presses() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        rt.frame(0.0);
        rt.click("notes-grid-120");
        rt.frame(0.016);
        assert_eq!(
            rt.state.notes.toolbar_cursor.as_deref(),
            Some("notes-grid-120"),
            "pressing an item publishes it as the keyboard cursor"
        );
        let clip = &rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip];
        let grid = Controller::midi_grid(clip).expect("midi clip");
        assert_eq!(grid.step, 120, "pointer behavior is unchanged");
        Ok(())
    }

    #[test]
    fn the_whole_editor_costs_exactly_two_keyboard_stops() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        rt.frame(0.0);
        let total = rt.elements().into_iter().filter(|e| e.focusable).count();
        assert_eq!(
            total, 2,
            "the notes editor is exactly two keyboard stops: the toolbar composite and the piano-roll grid"
        );
        Ok(())
    }

    fn studio_runtime_sized(w: f32, h: f32) -> anyhow::Result<Runtime<Studio>> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/night-market/Night Market.rizz.json");
        let song = crate::Score::load(&path, true)?;
        Ok(Runtime::new(
            Studio::new(song),
            |s, cx: &mut Cx<Studio>| {
                let (w, h) = cx.window_size();
                let p = Palette::new(s.style, w, h, 1.);
                view(s, &p, w, h)
            },
            (w, h),
            Env::new(true, 1.),
        ))
    }

    #[test]
    fn compact_heights_keep_positive_rows_and_on_panel_controls() -> anyhow::Result<()> {
        // The dock cap leaves about 209 points at a 910x512 work area and 133
        // at the 640x400 floor: rows must stay positive and every visible
        // control on the panel, whatever the size.
        for (w, h) in [(1050., 460.), (910., 209.), (850., 209.), (640., 133.)] {
            let mut rt = studio_runtime_sized(w, h)?;
            rt.frame(0.0);
            // Select a real attack: clicking the first empty cell would draw a note.
            rt.click(&cell_key(&rt.state, 64, 240));
            rt.frame(0.016);
            assert!(rt.find("notes-snap-100").is_some(), "{w}x{h}");
            let elements = rt.elements();
            let grid = elements
                .iter()
                .find(|e| e.key.as_deref() == Some("notes-grid"))
                .expect("grid present");
            assert!(
                grid.rect[3] > 0.,
                "{w}x{h}: piano-roll rows keep a positive height, got {}",
                grid.rect[3]
            );
            for e in elements
                .iter()
                .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("notes-")))
                .filter(|e| e.role == "button")
            {
                let [x, y, ew, eh] = e.rect;
                assert!(
                    x >= -1. && x + ew <= w + 1. && y >= -1. && y + eh <= h + 1.,
                    "{w}x{h}: {:?} stays on the panel, rect {x},{y} {ew}x{eh}",
                    e.key
                );
            }
            // No two visible toolbar buttons overlap each other.
            let mut buttons: Vec<_> = elements
                .iter()
                .filter(|e| e.role == "button")
                .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("notes-")))
                .map(|e| (e.key.clone().unwrap(), e.rect))
                .collect();
            buttons.sort_by(|a, b| a.0.cmp(&b.0));
            for i in 0..buttons.len() {
                for j in i + 1..buttons.len() {
                    let (ka, [ax, ay, aw, ah]) = (&buttons[i].0, buttons[i].1);
                    let (kb, [bx, by, bw, bh]) = (&buttons[j].0, buttons[j].1);
                    let overlap = ax.min(ax + aw).max(bx.min(bx + bw));
                    let x_overlap = (ax + aw).min(bx + bw) - ax.max(bx);
                    let y_overlap = (ay + ah).min(by + bh) - ay.max(by);
                    let _ = overlap;
                    assert!(
                        x_overlap <= 0.5 || y_overlap <= 0.5,
                        "{w}x{h}: {ka} and {kb} do not overlap"
                    );
                }
            }
        }
        Ok(())
    }
}
