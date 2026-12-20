//! A scrolling, zooming viewport over the whole clip: four bars and three
//! octaves by default, navigating through bar 16. The view never owns a
//! mutable copy of the roll.
use super::{Controller, Page, Palette, Studio};
#[cfg(test)]
use rizz_core::PPQ;
use rizz_core::{Clip, ClipId, time::TICKS_PER_BAR as BAR};
use rizzdaw_rune::controller::{ratchet_strikes_gated, repeat_velocities};
use rizzdaw_rune::design::Direction;
use rune::{El, FileDialogOptions, TextEdit, TextStyle, Tx, el};
use std::cell::Cell;
use std::sync::{Arc, Weak};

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
    /// The exact-length control fits its edit-row band without overlapping
    /// the velocity cluster. Derived per-frame from the width; the toolbar
    /// model and the construction read this one flag so they never disagree.
    length: bool,
    /// w < 850: the grid-step buttons hide; w < 950 hides edit-row velocity.
    slim: bool,
    /// w >= 1080 with the strip visible: the gate control fits after the
    /// chord control without touching the right-anchored velocity label.
    gate: bool,
    /// w >= 1190: the key/scale controls fit their top-band position right
    /// of the pattern cluster completely inside the window. Unlike the
    /// pattern cluster's small overflow, these would lose the whole root
    /// control offscreen at intermediate widths, so they mount only when
    /// they truly fit.
    key_controls: bool,
    /// w >= 1400 with the strip visible: the strip's free band holds the
    /// release readout and the inversion control with verified clearance
    /// before the right-anchored velocity cluster.
    wide: bool,
    /// w >= 1420 with the strip visible: the octave pair completes the
    /// band ahead of the velocity label with verified clearance.
    octave: bool,
    /// Visible rows: three octaves at full height, two when compact, one
    /// when cramped — the viewport contract yields rows to the panel before
    /// it ever lets them overlap or escape.
    rows: u8,
}

/// Visible slice of the roll: `zoom` bars starting at `bar`, three octaves
/// starting at `low`. Zoom steps through 1, 2, 4 and 8 bars; scrolling moves
/// one bar or one key at a time so positions never snap out from under the
/// musician. Bar stays whole-bar aligned — beat math and hit testing derive
/// from it — while keys scroll freely because pitch labels are per-row.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Viewport {
    clip: ClipId,
    bar: i64,
    low: u8,
    zoom: i64,
}

/// Three octaves of rows in the canonical viewport.
const ROWS: u8 = 36;

/// Visible row count for the current layout tier: three octaves at full
/// height, degrading to two then one as the panel compresses. Zero-height
/// tier state (before the first layout) means the canonical viewport.
fn visible_rows(s: &Studio) -> u8 {
    let rows = s.notes.tiers.get().rows;
    if rows == 0 { ROWS } else { rows }
}
/// Highest bottom key the viewport may hold for a live row count: the top
/// row never exceeds 127, so compact tiers clamp *higher* than the canonical
/// three-octave ceiling (92 at 36 rows) — fewer rows reach further up the
/// keyboard, and every one of the 128 keys stays reachable at any height.
fn max_low(rows: u8) -> u8 {
    127u8.saturating_sub(rows.saturating_sub(1))
}
const ZOOMS: [i64; 4] = [1, 2, 4, 8];

impl Viewport {
    fn start(self) -> i64 {
        self.bar * BAR
    }

    fn span(self) -> i64 {
        self.zoom * BAR
    }

    fn clamped(mut self, bars: i64, rows: u8) -> Self {
        self.zoom = self.zoom.clamp(1, 8);
        self.bar = self.bar.clamp(0, (bars - self.zoom).max(0));
        self.low = self.low.min(max_low(rows));
        self
    }

    /// Minimal scroll bringing tick `start` and `key` inside the viewport;
    /// already-visible notes never move the view.
    fn reveal(&mut self, bars: i64, rows: u8, start: i64, key: u8) {
        if start < self.start() {
            self.bar = start / BAR;
        } else if start >= self.start() + self.span() {
            self.bar = start / BAR - (self.zoom - 1);
        }
        if key < self.low {
            self.low = key;
        } else if key >= self.low + rows {
            self.low = key - (rows - 1);
        }
        *self = self.clamped(bars, rows);
    }
}

/// Resolve the visible viewport for the current clip: the stored window when
/// it belongs to this clip, else a canonical default centred on the first
/// note. Always clamped against the clip's real length so shrunken clips
/// never strand the view outside the music.
fn viewport(s: &Studio, clip: &Arc<Clip>, grid: &rizzdaw_rune::controller::Grid) -> Viewport {
    let id = clip.id();
    s.notes
        .window
        .filter(|vp| vp.clip == id)
        .unwrap_or_else(|| {
            let first = grid.notes.iter().min_by_key(|n| n.start);
            Viewport {
                clip: id,
                bar: first.map_or(0, |n| n.start / BAR),
                low: first.map_or(60, |n| n.key / 12 * 12),
                zoom: 4,
            }
        })
        .clamped(grid.bars, visible_rows(s))
}

/// Scroll the viewport just enough that the note at `start`/`key` is
/// visible, then store it. Already-visible notes never move the view.
fn reveal_note(s: &mut Studio, clip: &Arc<Clip>, start: i64, key: u8) {
    if let Ok(grid) = Controller::midi_grid(clip) {
        let rows = visible_rows(s);
        let mut vp = viewport(s, clip, &grid);
        vp.reveal(grid.bars, rows, start, key);
        s.notes.window = Some(vp);
    }
}

/// The selected note's release readout, in exact document coordinates.
/// Grid (material) and timeline coordinates are never conflated: slipping
/// the clip shifts the material against the window, so a note's grid tick
/// and its timeline tick differ exactly by the slip plus the clip start.
pub struct ReleaseReadout {
    /// Note-off in grid (material) ticks: start + duration, as written.
    pub grid_end: i64,
    /// Note-off on the arrangement timeline in ticks.
    pub timeline_end: i64,
    /// Audible duration in tenths of milliseconds, rounded half away from
    /// zero over the whole length - never accumulated per tick.
    pub audible_ms_x10: i64,
    /// The clip window cuts the note short: something sounds, but the
    /// written release never arrives.
    pub partial: bool,
    /// Nothing sounds: the note lies entirely outside the clip window.
    pub inaudible: bool,
    /// Played onset on the arrangement timeline in ticks: where the audible
    /// portion starts sounding, after the clip window's cut.
    pub played_start: i64,
    /// Played release on the arrangement timeline in ticks: where the
    /// audible portion stops, possibly before the written note-off.
    pub played_end: i64,
}

/// Compute the release readout for one note. `offset_ticks` is the clip's
/// source slip expressed in grid ticks; the audible window in material
/// coordinates is `[offset, offset + clip_len)`, and material tick `m`
/// sounds at timeline tick `clip_start + m - offset`.
fn release_readout(
    note_start: i64,
    note_duration: i64,
    clip_start: i64,
    clip_len: i64,
    offset_ticks: i64,
    tempo_bpm: f64,
) -> ReleaseReadout {
    let grid_end = note_start + note_duration;
    let window_end = offset_ticks + clip_len;
    let audible_start = note_start.max(offset_ticks);
    let audible_end = grid_end.min(window_end);
    let audible_ticks = (audible_end - audible_start).max(0);
    let inaudible = audible_ticks == 0;
    let partial = !inaudible && audible_ticks < note_duration;
    // Tenths of a millisecond: ticks * 600000 / (bpm * 960) = ticks * 625 /
    // bpm exactly, rounded half away from zero at the final step only.
    let audible_ms_x10 = if audible_ticks == 0 {
        0
    } else {
        (audible_ticks as f64 * 625.0 / tempo_bpm).round() as i64
    };
    ReleaseReadout {
        grid_end,
        timeline_end: clip_start + grid_end - offset_ticks,
        audible_ms_x10,
        partial,
        inaudible,
        played_start: clip_start + audible_start - offset_ticks,
        played_end: clip_start + audible_end - offset_ticks,
    }
}

/// Resolve the readout for the currently selected note, converting the
/// clip's slip from media-native frames to grid ticks with the same
/// tempo map direction the slip gesture itself uses.
fn selected_release(
    s: &Studio,
    clip: &Arc<Clip>,
    grid: &rizzdaw_rune::controller::Grid,
) -> Option<ReleaseReadout> {
    let index = s
        .notes
        .selected
        .as_ref()
        .and_then(|(source, i)| Arc::ptr_eq(&source.upgrade()?, clip).then_some(*i))?;
    let note = grid.notes.get(index)?;
    let doc = s.song.doc();
    let offset_ticks = doc
        .media()
        .get(&clip.media())
        .and_then(|media| rizz_core::ConstantTempoMap::new(doc.tempo(), media.native_rate()).ok())
        .map_or(0, |map| {
            rizz_core::TimeMap::samples_to_ticks(&map, clip.source_offset()).get()
        });
    Some(release_readout(
        note.start,
        note.duration,
        clip.start().get(),
        clip.length().get(),
        offset_ticks,
        doc.tempo().get(),
    ))
}

impl State {
    /// Every selected index, primary first: the anchor plus the unison
    /// extras exactly as gathered. Membership is index-exact - same-key
    /// doubles count separately.
    fn unison_selection(&self) -> Vec<usize> {
        let mut all = Vec::with_capacity(self.unison.len() + 1);
        if let Some((_, i)) = &self.selected {
            all.push(*i);
        }
        all.extend(self.unison.iter().copied());
        all
    }
}

#[derive(Default)]
pub struct State {
    window: Option<Viewport>,
    selected: Option<(Weak<Clip>, usize)>,
    /// Extra simultaneous attacks beyond the primary, gathered by the U
    /// action: indices into the same clip's grid sharing the primary's
    /// onset exactly, doubles distinct. Emptied by any selection change or
    /// note write - membership is re-established explicitly, never carried.
    unison: Vec<usize>,
    new_velocity: Option<u8>,
    fine: bool,
    stroke: Option<Stroke>,
    drag: Option<Drag>,
    create: Option<Create>,
    /// Step-entry cursor: the clip tick the next inserted note lands at.
    /// Keyed by clip so switching clips never carries a foreign position.
    step_cursor: Option<(ClipId, i64)>,
    /// Armed chord shape for the step stamp; `None` inserts single notes.
    chord: Option<ChordShape>,
    /// Chord inversion for stamping: 0 root position, 1 first, 2 second.
    /// Session-only like the shape itself - never document state.
    inversion: Option<u8>,
    /// Octave offset of the step voicing in whole octaves, independent of
    /// the key so shifting never corrupts the root pitch itself; `None`
    /// is zero. Session-only like the inversion.
    step_octave: Option<i8>,
    /// Pitch of the next step-inserted note; `None` is middle C (60).
    step_key: Option<u8>,
    /// Duration of the next step-inserted note in ticks, always one of
    /// [`GRID_STEPS`]; `None` is an eighth note (480).
    step_duration: Option<i64>,
    /// Gate of the next step-inserted note as a fraction of the step;
    /// `None` is full. The cursor advance never uses it.
    step_gate: Option<StepGate>,
    /// Roving cursor of the toolbar composite: the key of the control arrows
    /// last moved to. `None` resolves to the first enabled control.
    toolbar_cursor: Option<String>,
    /// Exact-length entry draft for the selected note, open only while the
    /// field is edited. Nothing writes until the entry validates completely.
    length_entry: Option<LengthEntry>,
    /// Strum-entry draft for the multi-selection, open only while edited.
    strum_entry: Option<RepeatEntry>,
    /// Accent-entry draft for the multi-selection, open only while edited.
    accent_entry: Option<RepeatEntry>,
    /// Repeat-entry draft for the selected note, open only while edited.
    /// The copies validate as a whole before anything writes.
    repeat_entry: Option<RepeatEntry>,
    ratchet_entry: Option<RepeatEntry>,
    tiers: Cell<NotesTiers>,
    /// Sub-notch wheel remainders (keys, bars, zoom lines) so high-resolution
    /// trackpads scroll smoothly while notches keep their chunk.
    wheel_keys: f32,
    wheel_bars: f32,
    wheel_zoom: f32,
}

struct LengthEntry {
    edit: TextEdit,
    error: bool,
}

struct RepeatEntry {
    edit: TextEdit,
    error: bool,
}

struct Drag {
    source: Weak<Clip>,
    index: usize,
    start: i64,
    duration: i64,
    key: u8,
}

/// A drag-create on empty cells: press in empty space, sweep right or left to
/// size, release to publish one note. Stays in memory until pointer-up so a
/// cancelled gesture writes nothing; a click that never leaves the click slop
/// is left to the press handler, which adds the same one-step note.
struct Create {
    source: Weak<Clip>,
    /// (first bar, zoom) the gesture's viewport-relative columns belong to.
    view: (i64, i64),
    key: u8,
    column: usize,
    span: (usize, usize),
}

impl Create {
    fn matches(&self, clip: &Arc<Clip>, view: (i64, i64)) -> bool {
        self.view == view && self.source.upgrade().is_some_and(|c| Arc::ptr_eq(&c, clip))
    }
}

struct Stroke {
    source: Weak<Clip>,
    /// (first bar, lowest key, zoom) the painted columns belong to.
    view: (i64, u8, i64),
    last: (usize, u8),
    values: Vec<Option<u8>>,
}

impl Stroke {
    fn matches(&self, clip: &Arc<Clip>, view: (i64, u8, i64)) -> bool {
        self.view == view && self.source.upgrade().is_some_and(|c| Arc::ptr_eq(&c, clip))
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
                    s.notes = State::default();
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

/// Open the exact-length draft for the selected note, seeded with its current
/// duration: the musician types whole ticks and Enter validates completely
/// before anything writes.
fn open_length_entry(s: &mut Studio, tx: &mut Tx) {
    let Some(duration) = current(s).and_then(|clip| {
        let i = selected_note_index(s, clip)?;
        Controller::midi_grid(clip)
            .ok()?
            .notes
            .get(i)
            .map(|n| n.duration)
    }) else {
        return;
    };
    let mut edit = TextEdit::new(duration.to_string());
    edit.anchor = 0;
    edit.focus = edit.text.len();
    s.notes.repeat_entry = None;
    s.notes.ratchet_entry = None;
    s.notes.strum_entry = None;
    s.notes.accent_entry = None;
    s.notes.length_entry = Some(LengthEntry { edit, error: false });
    tx.focus("notes-length-entry".to_owned(), false);
    tx.select_all_text("notes-length-entry");
}

/// The entered length writes exactly as typed or not at all: whole ticks in
/// `1..=clip end - onset`, so the onset is preserved by construction and a
/// value the clip cannot hold is rejected with the exact bound instead of a
/// clamped partial write.
fn submit_length_entry(s: &mut Studio, tx: &mut Tx) {
    let Some(entry) = s.notes.length_entry.take() else {
        return;
    };
    let resolved = current(s).and_then(|clip| {
        let i = selected_note_index(s, clip)?;
        let grid = Controller::midi_grid(clip).ok()?;
        let n = grid.notes.get(i)?;
        Some((clip.clone(), i, grid.bars * BAR - n.start))
    });
    let Some((source, i, max)) = resolved else {
        return;
    };
    let parsed = entry
        .edit
        .text
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|v| (1..=max).contains(v));
    match parsed {
        Some(duration) => {
            edit(s, &source, Some(i), |ctl| {
                ctl.resize_note(&source, i, duration)
            });
            tx.focus("notes-toolbar".to_owned(), false);
        }
        None => {
            s.notice = format!("Length is whole ticks in 1..={max} · nothing was written");
            s.notes.length_entry = Some(LengthEntry {
                edit: entry.edit,
                error: true,
            });
            tx.focus("notes-length-entry".to_owned(), false);
        }
    }
}

/// Exact decimal beats to whole ticks: the digits are exact decimal
/// arithmetic, never floating point, and the conversion only succeeds when
/// the interval lands on a whole tick - `1`, `0.5` and `1.25` convert,
/// `0.001` does not.
fn parse_beats(text: &str, beat: i64) -> Option<i64> {
    let (whole, frac) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty()
        || frac.len() > 6
        || !whole.chars().all(|c| c.is_ascii_digit())
        || !frac.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let scale = 10i64.pow(frac.len() as u32);
    let numerator = whole.parse::<i64>().ok()? * scale
        + if frac.is_empty() {
            0
        } else {
            frac.parse::<i64>().ok()?
        };
    let ticks = numerator.checked_mul(beat)?;
    (ticks % scale == 0).then_some(ticks / scale)
}

/// The parsed repeat draft: how many copies at which tick interval.
/// `count` is a whole number of repeats, the interval a positive decimal
/// beat count converting exactly to whole ticks.
/// Why a repeat draft cannot write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RepeatRejection {
    Malformed,
}

/// The parsed repeat draft: a copy count, the beat interval between
/// copies, and the signed velocity increment applied cumulatively per
/// strike - copy `k` sounds at `base + k * increment`. The increment is
/// optional; leaving it out is the zero step. Anything beyond the third
/// token, or a token that is not a whole signed number, is malformed.
fn parse_repeat(text: &str, beat: i64) -> Result<(usize, i64, i64), RepeatRejection> {
    let malformed = RepeatRejection::Malformed;
    let mut parts = text.split_whitespace();
    let count: usize = parts
        .next()
        .and_then(|token| token.parse().ok())
        .ok_or(malformed)?;
    let interval = parse_beats(parts.next().ok_or(malformed)?, beat).ok_or(malformed)?;
    let increment = match parts.next() {
        None => 0,
        Some(token) => {
            if token.len() < 2 && (token.starts_with('+') || token.starts_with('-')) {
                return Err(malformed);
            }
            token.parse::<i64>().map_err(|_| malformed)?
        }
    };
    if parts.next().is_some() || count < 1 || interval < 1 {
        return Err(malformed);
    }
    Ok((count, interval, increment))
}

/// Why a ratchet draft cannot write. The zero gate is its own rejection
/// because the musician asked for something exact - silence - that the
/// operation refuses to write as if it were sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RatchetRejection {
    Malformed,
    ZeroGate,
}

/// The parsed ratchet draft: a whole strike count and the gate every
/// strike sounds at, as the exact fraction `numerator/denominator` of its
/// attack spacing. A bare count is the full legato gate; the fraction
/// token is exact or the draft is nothing. Subdividing into a single
/// strike is no ratchet, so the count starts at two, and a gate above
/// full would overlap sibling strikes, so it is malformed like zero
/// denominators and trailing tokens.
fn parse_ratchet(text: &str) -> Result<(usize, i64, i64), RatchetRejection> {
    let mut parts = text.split_whitespace();
    let count: usize = parts
        .next()
        .and_then(|token| token.parse().ok())
        .ok_or(RatchetRejection::Malformed)?;
    let gate = match parts.next() {
        None => (1, 1),
        Some(token) => {
            if token == "0" {
                return Err(RatchetRejection::ZeroGate);
            }
            let mut half = token.split('/');
            let numerator: i64 = half
                .next()
                .and_then(|n| n.parse().ok())
                .ok_or(RatchetRejection::Malformed)?;
            let denominator: i64 = half
                .next()
                .and_then(|n| n.parse().ok())
                .ok_or(RatchetRejection::Malformed)?;
            if half.next().is_some() || denominator < 1 || numerator > denominator {
                return Err(RatchetRejection::Malformed);
            }
            if numerator == 0 {
                return Err(RatchetRejection::ZeroGate);
            }
            (numerator, denominator)
        }
    };
    if parts.next().is_some() || count < 2 {
        return Err(RatchetRejection::Malformed);
    }
    Ok((count, gate.0, gate.1))
}

fn ratchet_entry_text(s: &Studio) -> &str {
    s.notes
        .ratchet_entry
        .as_ref()
        .map_or("", |entry| entry.edit.text.trim())
}

/// The strikes a valid open ratchet draft would write - attack, key and
/// length of each - or `None` whenever the subdivision cannot write as a
/// whole, so the preview never promises a partial ratchet.
fn ratchet_preview(
    s: &Studio,
    clip: &Arc<Clip>,
    grid: &rizzdaw_rune::controller::Grid,
) -> Option<Vec<(i64, u8, i64)>> {
    s.notes.ratchet_entry.as_ref()?;
    let i = selected_note_index(s, clip)?;
    let note = grid.notes.get(i)?;
    let (count, numerator, denominator) = parse_ratchet(ratchet_entry_text(s)).ok()?;
    let strikes = ratchet_strikes_gated(note.start, note.duration, count, numerator, denominator)?;
    // The preview promises only what can write: the note ceiling holds and
    // no attack collides with a stationary same-pitch note, exactly the
    // controller's own validation.
    if grid.notes.len() + count - 1 > 4096 {
        return None;
    }
    for (attack, _) in &strikes {
        let collides = grid.notes.iter().enumerate().any(|(other, n)| {
            other != i && n.key == note.key && (n.start..n.start + n.duration).contains(attack)
        });
        if collides {
            return None;
        }
    }
    Some(
        strikes
            .iter()
            .map(|(attack, len)| (*attack, note.key, *len))
            .collect(),
    )
}

/// The exact first and last release a valid open ratchet draft would
/// write, in grid ticks - the two numbers a legato ratchet makes obvious
/// and a gated one does not.
fn ratchet_release_line(s: &Studio) -> Option<String> {
    s.notes.ratchet_entry.as_ref()?;
    let clip = current(s)?;
    let grid = Controller::midi_grid(clip).ok()?;
    let strikes = ratchet_preview(s, clip, &grid)?;
    let first = strikes.first()?;
    let last = strikes.last()?;
    Some(format!(
        "first rel {} · last rel {}",
        first.0 + first.2,
        last.0 + last.2
    ))
}

/// The exact first and last velocity a valid open repeat draft would
/// write - the two numbers a flat repeat makes obvious and a stepped one
/// does not.
fn repeat_velocity_line(s: &Studio) -> Option<String> {
    s.notes.repeat_entry.as_ref()?;
    let clip = current(s)?;
    let grid = Controller::midi_grid(clip).ok()?;
    let i = selected_note_index(s, clip)?;
    let note = grid.notes.get(i)?;
    let (count, _, increment) = parse_repeat(entry_text(s), BAR / 4).ok()?;
    let ladder = repeat_velocities(note.velocity, count, increment)?;
    if increment == 0 {
        return None;
    }
    Some(format!(
        "first vel {} · last vel {}",
        ladder.first()?,
        ladder.last()?
    ))
}

/// Open the ratchet draft for the selected note: the musician types the
/// strike count, the ghost previews the exact subdivision while the draft
/// parses, and Enter validates the whole batch before anything writes.
fn open_ratchet_entry(s: &mut Studio, tx: &mut Tx) -> bool {
    if current(s)
        .and_then(|clip| selected_note_index(s, clip).map(|index| (clip.clone(), index)))
        .is_none()
    {
        return false;
    }
    s.notes.length_entry = None;
    s.notes.repeat_entry = None;
    s.notes.strum_entry = None;
    s.notes.accent_entry = None;
    s.notes.ratchet_entry = Some(RepeatEntry {
        edit: TextEdit::new(String::new()),
        error: false,
    });
    tx.focus("notes-ratchet-entry".to_owned(), false);
    true
}

/// The ratchet writes every strike exactly or not at all: the batch
/// validates as a whole in the controller, and malformed input never
/// reaches it - the rejection names what the entry expects instead.
fn submit_ratchet_entry(s: &mut Studio, tx: &mut Tx) {
    let Some(entry) = s.notes.ratchet_entry.take() else {
        return;
    };
    let resolved = current(s).and_then(|clip| {
        let i = selected_note_index(s, clip)?;
        Controller::midi_grid(clip).ok()?;
        Some((clip.clone(), i))
    });
    let Some((source, i)) = resolved else {
        return;
    };
    match parse_ratchet(entry.edit.text.trim()) {
        Ok((count, numerator, denominator)) => {
            edit(s, &source, Some(i), |ctl| {
                ctl.ratchet_note(&source, i, count, (numerator, denominator))
            });
            if s.notice.is_empty() {
                tx.focus("notes-toolbar".to_owned(), false);
            } else {
                s.notes.ratchet_entry = Some(RepeatEntry {
                    edit: entry.edit,
                    error: true,
                });
                tx.focus("notes-ratchet-entry".to_owned(), false);
            }
        }
        Err(rejection) => {
            s.notice = match rejection {
                RatchetRejection::ZeroGate => {
                    "A zero gate would write silent strikes - the ratchet refuses it · nothing was written".to_owned()
                }
                RatchetRejection::Malformed => {
                    "Ratchet is a strike count of two or more with an optional gate - like 3 or 16 1/2 - subdividing the note inside its own span · nothing was written".to_owned()
                }
            };
            s.notes.ratchet_entry = Some(RepeatEntry {
                edit: entry.edit,
                error: true,
            });
            tx.focus("notes-ratchet-entry".to_owned(), false);
        }
    }
}

/// The copies a valid open repeat draft would write - start, key and
/// duration of each - or `None` whenever the batch cannot write as a whole,
/// so the preview never promises a partial repeat.
fn repeat_preview(
    s: &Studio,
    clip: &Arc<Clip>,
    grid: &rizzdaw_rune::controller::Grid,
) -> Option<Vec<(i64, u8, i64)>> {
    s.notes.repeat_entry.as_ref()?;
    let i = selected_note_index(s, clip)?;
    let note = grid.notes.get(i)?;
    let (count, interval, increment) = parse_repeat(entry_text(s), BAR / 4).ok()?;
    repeat_velocities(note.velocity, count, increment)?;
    let len = grid.bars * BAR;
    if count > 4096usize.saturating_sub(grid.notes.len()) {
        return None;
    }
    let mut copies = Vec::new();
    for k in 1..=count {
        let start = (k as i64)
            .checked_mul(interval)
            .and_then(|offset| note.start.checked_add(offset))?;
        if start + note.duration > len {
            return None;
        }
        copies.push((start, note.key, note.duration));
    }
    Some(copies)
}

fn entry_text(s: &Studio) -> &str {
    s.notes
        .repeat_entry
        .as_ref()
        .map_or("", |entry| entry.edit.text.trim())
}

/// Open the repeat draft for the selected note: the musician types the
/// count and the beat interval, the ghost previews every copy position
/// while the draft parses, and Enter validates the whole batch before
/// anything writes.
fn open_repeat_entry(s: &mut Studio, tx: &mut Tx) -> bool {
    if current(s)
        .and_then(|clip| selected_note_index(s, clip).map(|index| (clip.clone(), index)))
        .is_none()
    {
        return false;
    }
    s.notes.length_entry = None;
    s.notes.ratchet_entry = None;
    s.notes.strum_entry = None;
    s.notes.accent_entry = None;
    s.notes.repeat_entry = Some(RepeatEntry {
        edit: TextEdit::new(String::new()),
        error: false,
    });
    tx.focus("notes-repeat-entry".to_owned(), false);
    true
}

/// The repeat writes every copy exactly or not at all: the batch validates
/// as a whole in the controller, and malformed input never reaches it -
/// the rejection names what the entry expects instead.
fn submit_repeat_entry(s: &mut Studio, tx: &mut Tx) {
    let Some(entry) = s.notes.repeat_entry.take() else {
        return;
    };
    let resolved = current(s).and_then(|clip| {
        let i = selected_note_index(s, clip)?;
        Controller::midi_grid(clip).ok()?;
        Some((clip.clone(), i))
    });
    let Some((source, i)) = resolved else {
        return;
    };
    let beat = BAR / 4;
    match parse_repeat(entry.edit.text.trim(), beat) {
        Ok((count, interval, increment)) => {
            edit(s, &source, Some(i), |ctl| {
                ctl.repeat_note(&source, i, count, interval, increment)
            });
            if s.notice.is_empty() {
                tx.focus("notes-toolbar".to_owned(), false);
            } else {
                s.notes.repeat_entry = Some(RepeatEntry {
                    edit: entry.edit,
                    error: true,
                });
                tx.focus("notes-repeat-entry".to_owned(), false);
            }
        }
        Err(_) => {
            s.notice = "Repeat is a count, a beat interval and an optional velocity step - like 3 1 or 2 0.5 -5 - every copy must fit the clip · nothing was written".to_owned();
            s.notes.repeat_entry = Some(RepeatEntry {
                edit: entry.edit,
                error: true,
            });
            tx.focus("notes-repeat-entry".to_owned(), false);
        }
    }
}

fn select(s: &mut Studio, index: usize) {
    s.notes.length_entry = None;
    s.notes.repeat_entry = None;
    s.notes.ratchet_entry = None;
    s.notes.strum_entry = None;
    s.notes.accent_entry = None;
    s.notes.unison.clear();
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
    let resolved = if s.notice.is_empty() {
        index.and_then(|i| {
            let clip = current(s).filter(|c| c.id() == source.id())?.clone();
            let grid = Controller::midi_grid(&clip).ok()?;
            let note = grid.notes.get(i)?;
            Some((clip, i, note.start, note.key))
        })
    } else {
        None
    };
    if let Some((clip, i, start, key)) = resolved {
        reveal_note(s, &clip, start, key);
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

/// Chord shapes the step stamp offers, in cycle order. The intervals are
/// semitones above the configured root: major and minor triads, and the
/// dominant seventh - major triad with the minor seventh - which is what
/// an unqualified "seventh chord" means in lead-sheet notation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChordShape {
    Major,
    Minor,
    Seventh,
}

impl ChordShape {
    fn intervals(self) -> &'static [u8] {
        match self {
            ChordShape::Major => &[0, 4, 7],
            ChordShape::Minor => &[0, 3, 7],
            ChordShape::Seventh => &[0, 4, 7, 10],
        }
    }

    fn face(self) -> &'static str {
        match self {
            ChordShape::Major => "Maj",
            ChordShape::Minor => "Min",
            ChordShape::Seventh => "7th",
        }
    }

    fn name(self) -> &'static str {
        match self {
            ChordShape::Major => "major",
            ChordShape::Minor => "minor",
            ChordShape::Seventh => "seventh",
        }
    }
}

/// The voicing of a chord shape at an inversion: root position is the
/// shape as written; each inversion rotates the lowest tone up an octave.
/// The exact intervals, sorted low to high - the voicing the musician
/// reads is the voicing that writes.
fn inversion_intervals(shape: ChordShape, inversion: u8) -> Vec<u8> {
    let base = shape.intervals();
    let rotate = (inversion as usize) % base.len();
    let mut voiced: Vec<u8> = base
        .iter()
        .enumerate()
        .map(
            |(i, interval)| {
                if i < rotate { interval + 12 } else { *interval }
            },
        )
        .collect();
    voiced.sort_unstable();
    voiced
}

/// Whether shifting the voicing of `shape` at `inversion` rooted at `key`
/// by `shift` semitones keeps every tone inside the MIDI pitch range. The
/// move is all-or-nothing: one inverted tone overflowing disables the
/// whole action, and the exact boundary - a tone landing on 0 or 127 -
/// still writes.
fn octave_shift_fits(key: u8, shape: ChordShape, inversion: u8, octave: i8, shift: i16) -> bool {
    let base = i32::from(key) + i32::from(octave) * 12;
    inversion_intervals(shape, inversion)
        .iter()
        .all(|interval| {
            let tone = base + i32::from(*interval) + i32::from(shift);
            (0..=127).contains(&tone)
        })
}

/// The exact absolute tones of the armed voicing right now, before the
/// write-fit check: every pitch the octave controls reveal.
fn voicing_tones(s: &Studio) -> Vec<u8> {
    let key = s.notes.step_key.unwrap_or(60);
    let octave = i32::from(s.notes.step_octave.unwrap_or(0)) * 12;
    match s.notes.chord {
        None => {
            let tone = i32::from(key) + octave;
            (0..=127)
                .contains(&tone)
                .then_some(tone as u8)
                .into_iter()
                .collect()
        }
        Some(shape) => inversion_intervals(shape, s.notes.inversion.unwrap_or(0))
            .iter()
            .filter_map(|interval| {
                let tone = i32::from(key) + octave + i32::from(*interval);
                (0..=127).contains(&tone).then_some(tone as u8)
            })
            .collect(),
    }
}

/// What Insert would write right now: the single configured tone, or every
/// tone of the armed chord. `None` when any part of the shape cannot write -
/// outside the clip or past the pitch ceiling - so the control, the ghost
/// and the toolbar model never promise an unwritable shape.
fn insert_tones(s: &Studio, bars: i64, tick: i64) -> Option<Vec<u8>> {
    let key = s.notes.step_key.unwrap_or(60);
    let duration = s.notes.step_duration.unwrap_or(480);
    // What writes is the gated note, so the fit check uses the gated
    // length: a full step that overshoots the clip end no longer rejects
    // a gated note that lands exactly inside it.
    let gate = s.notes.step_gate.unwrap_or(StepGate::Full);
    let write_duration = gate_ticks(duration, gate)?;
    if !step_insert_fits(bars, tick, write_duration) {
        return None;
    }
    let octave = s.notes.step_octave.unwrap_or(0);
    match s.notes.chord {
        None => {
            let tone = i32::from(key) + i32::from(octave) * 12;
            (0..=127).contains(&tone).then_some(vec![tone as u8])
        }
        Some(shape) => inversion_intervals(shape, s.notes.inversion.unwrap_or(0))
            .iter()
            .map(|interval| {
                let tone = i32::from(key) + i32::from(octave) * 12 + i32::from(*interval);
                (0..=127).contains(&tone).then_some(tone as u8)
            })
            .collect(),
    }
}

/// The step-entry cursor position for `clip`: zero until the first insert.
fn step_tick(s: &Studio, clip: &Arc<Clip>) -> i64 {
    s.notes
        .step_cursor
        .filter(|(id, _)| *id == clip.id())
        .map_or(0, |(_, tick)| tick)
}

/// A step insert writes only when the whole note fits inside the clip: never
/// a partial write, never a silent skip. Ending exactly on the clip end is
/// valid — the end is exclusive.
fn step_insert_fits(bars: i64, tick: i64, duration: i64) -> bool {
    let len = bars * BAR;
    (0..len).contains(&tick) && duration >= 1 && tick + duration <= len
}

fn choose_note(s: &mut Studio, tx: &mut rune::Tx, index: usize) -> bool {
    let Some((clip, start, key)) = current(s).and_then(|clip| {
        Controller::midi_grid(clip)
            .ok()
            .and_then(|grid| grid.notes.get(index).copied())
            .map(|note| (clip.clone(), note.start, note.key))
    }) else {
        return false;
    };
    reveal_note(s, &clip, start, key);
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

/// Adopt the selected note's pitch and velocity into the step-entry
/// configuration. Timing is deliberately not part of the bargain: the step
/// cursor, the configured duration and the document stay exactly as they
/// were - only the musical identity of the note carries over.
fn keep_step_config(s: &mut Studio, tx: &mut rune::Tx) -> bool {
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
    s.notes.step_key = Some(note.key);
    s.notes.step_octave = None;
    s.notes.new_velocity = Some(note.velocity);
    s.notice = format!(
        "Step entry keeps {} · velocity {}",
        pitch(note.key),
        note.velocity
    );
    tx.instant();
    true
}

/// Pick up the step cursor at the selected note's onset: continue a
/// figure from exactly where an existing note starts. Pure view state -
/// no note data changes, no undo entry - and the viewport reveals the
/// cursor horizontally when the onset sits outside the visible bars.
fn pickup_step_cursor(s: &mut Studio, tx: &mut rune::Tx) -> bool {
    let Some((clip, index)) =
        current(s).and_then(|clip| selected_note_index(s, clip).map(|index| (clip.clone(), index)))
    else {
        return false;
    };
    // A stale selection - an index past the end after edits - refuses
    // quietly instead of placing the cursor at a phantom position.
    let Some(note) = Controller::midi_grid(&clip)
        .ok()
        .and_then(|grid| grid.notes.get(index).copied())
    else {
        return false;
    };
    s.notes.step_cursor = Some((clip.id(), note.start));
    reveal_step_cursor(s, &clip, note.start);
    s.notice = format!(
        "Step cursor picks up {} at tick {}",
        pitch(note.key),
        note.start
    );
    tx.instant();
    true
}

/// WI-POINTERGATE-94 pure decomposition: the advance/gate pair whose
/// product is exactly `duration`, or None when no known combination
/// reaches it. The preference is deterministic - full gate first, the
/// plain reading of a length, then three-quarter, then half - because a
/// duration like 720 is the dotted quarter at full gate before it is the
/// half note at half. Within a gate the scan order is the preset ladder's,
/// so the largest matching advance wins exactly.
fn duration_pickup(duration: i64) -> Option<(i64, StepGate)> {
    for gate in [StepGate::Full, StepGate::ThreeQuarter, StepGate::Half] {
        for &advance in GRID_STEPS.iter() {
            if gate_ticks(advance, gate) == Some(duration) {
                return Some((advance, gate));
            }
        }
    }
    None
}

/// WI-POINTERGATE-94: adopt the primary note's duration into step entry as
/// an exact advance/gate pair - writing notes of that length next, with
/// the cursor advancing the decomposition's advance. Pure view state like
/// the keep key: no edit, no undo entry. A duration no known combination
/// reaches - longer than any advance, or off the lattice altogether -
/// preserves the settings exactly and the notice names the offending
/// length.
fn pickup_step_duration(s: &mut Studio, tx: &mut rune::Tx) -> bool {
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
    match duration_pickup(note.duration) {
        Some((advance, gate)) => {
            s.notes.step_duration = Some(advance);
            s.notes.step_gate = Some(gate);
            s.notice = format!(
                "Step entry picks up {} ticks · advance {} at {} gate",
                note.duration,
                advance,
                gate.face()
            );
        }
        None => {
            s.notice = format!(
                "{} ticks is no known advance/gate combination - step entry keeps its settings",
                note.duration
            );
        }
    }
    tx.instant();
    true
}

/// WI-LOOPEDGE-87: set the rehearsal loop to the selected note's played
/// edges exactly - the audible span in arrangement timeline ticks, after
/// the clip window's cut. A note hidden entirely outside the window is
/// rejected with an explanation and the key is consumed, never falling
/// through to the global loop toggle; with no valid selection the key does
/// fall through and keeps its toggle meaning. The note itself is never
/// written and the loop change is one edit, one undo.
fn loop_from_selected_note(s: &mut Studio, tx: &mut rune::Tx) -> bool {
    let Some(clip) = current(s).cloned() else {
        return false;
    };
    let Some((source, index)) = s
        .notes
        .selected
        .as_ref()
        .and_then(|(w, i)| w.upgrade().map(|c| (c, *i)))
    else {
        return false;
    };
    if !Arc::ptr_eq(&source, &clip) {
        return false;
    }
    let Ok(grid) = Controller::midi_grid(&source) else {
        return false;
    };
    let Some(note) = grid.notes.get(index).copied() else {
        return false;
    };
    let doc = s.song.doc();
    let offset_ticks = doc
        .media()
        .get(&clip.media())
        .and_then(|media| rizz_core::ConstantTempoMap::new(doc.tempo(), media.native_rate()).ok())
        .map_or(0, |map| {
            rizz_core::TimeMap::samples_to_ticks(&map, clip.source_offset()).get()
        });
    let readout = release_readout(
        note.start,
        note.duration,
        clip.start().get(),
        clip.length().get(),
        offset_ticks,
        doc.tempo().get(),
    );
    let name = pitch(note.key);
    if readout.inaudible {
        s.notice =
            format!("No loop: {name} is hidden outside the clip window - nothing of it plays");
        tx.instant();
        return true;
    }
    let (start, end) = (readout.played_start, readout.played_end);
    s.run(|ctl| ctl.set_loop(Some((start, end)), true));
    let applied = s.song.doc().loop_range().map(|(a, b)| (a.get(), b.get())) == Some((start, end))
        && s.song.doc().loop_enabled();
    if applied {
        s.notice = if readout.partial {
            format!(
                "Loop covers only part of {name}: ticks {start}-{end} of the written {}-{} - the clip window hides the rest",
                readout.timeline_end - note.duration,
                readout.timeline_end,
            )
        } else {
            format!("Loop follows {name}'s played edges: ticks {start}-{end}")
        };
    }
    tx.instant();
    true
}

/// WI-UNISON-90: gather every simultaneous attack of the primary on the
/// roll into the selection. Membership is onset equality in exact grid
/// ticks, index-distinct so same-key doubles count separately and rows
/// scrolled offscreen join exactly like visible ones. The primary never
/// moves - it stays the anchor every single-note operation reads - and
/// any navigation or write collapses the set back to it alone.
fn unison_attacks(s: &mut Studio, tx: &mut rune::Tx) -> bool {
    let Some(clip) = current(s).cloned() else {
        return false;
    };
    let Some(index) = selected_note_index(s, &clip) else {
        return false;
    };
    let Ok(grid) = Controller::midi_grid(&clip) else {
        return false;
    };
    let Some(primary) = grid.notes.get(index).copied() else {
        return false;
    };
    s.notes.unison = grid
        .notes
        .iter()
        .enumerate()
        .filter(|(i, n)| *i != index && n.start == primary.start)
        .map(|(i, _)| i)
        .collect();
    let total = s.notes.unison.len() + 1;
    s.notice = if total > 1 {
        format!(
            "{} simultaneous attacks selected at tick {}",
            total, primary.start
        )
    } else {
        format!(
            "{} attacks alone at tick {} - nothing simultaneous",
            pitch(primary.key),
            primary.start
        )
    };
    tx.instant();
    true
}

/// What a strum rejection means for the musician. Every variant refuses
/// the whole batch: nothing writes partially, ever.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StrumRejection {
    /// The entry is not a signed nonzero whole tick interval.
    Malformed,
    /// A shift would reach or pass its release, or leave the clip.
    ZeroLength,
    /// A moved span would overlap a stationary same-key note.
    Collision,
}

/// The exact spread a signed interval writes over the selected members:
/// (index, new start, new duration) per note, in pitch order with index
/// tie-breaks. Releases never move - the duration is the fixed end minus
/// the shifted onset. The whole plan validates before anything writes:
/// zero or negative lengths, attacks leaving the clip, and collisions
/// against stationary same-key notes all refuse atomically. Members may
/// overlap each other exactly as they did - separating doubles is the
/// point of the gesture.
fn strum_plan(
    notes: &[rizzdaw_rune::controller::Note],
    members: &[usize],
    interval: i64,
    clip_len: i64,
) -> Result<Vec<(usize, i64, i64)>, StrumRejection> {
    if interval == 0 || members.is_empty() {
        return Err(StrumRejection::Malformed);
    }
    // Pitch order, ties broken by index so same-key doubles spread
    // deterministically.
    let mut order: Vec<usize> = members.to_vec();
    order.sort_by_key(|&i| {
        notes
            .get(i)
            .map(|n| (n.key, i))
            .unwrap_or((u8::MAX, usize::MAX))
    });
    let member_set: std::collections::BTreeSet<usize> = members.iter().copied().collect();
    let mut plan = Vec::with_capacity(order.len());
    for (rank, &index) in order.iter().enumerate() {
        let Some(note) = notes.get(index).copied() else {
            return Err(StrumRejection::Malformed);
        };
        let shift = (rank as i64)
            .checked_mul(interval)
            .ok_or(StrumRejection::ZeroLength)?;
        let new_start = note
            .start
            .checked_add(shift)
            .ok_or(StrumRejection::ZeroLength)?;
        let end = note.start + note.duration;
        let duration = end - new_start;
        if new_start < 0 || new_start >= clip_len || duration < 1 {
            return Err(StrumRejection::ZeroLength);
        }
        let span = new_start..new_start + duration;
        let collides = notes.iter().enumerate().any(|(i, n)| {
            !member_set.contains(&i)
                && i != index
                && n.key == note.key
                && n.start < span.end
                && span.start < n.start + n.duration
        });
        if collides {
            return Err(StrumRejection::Collision);
        }
        plan.push((index, new_start, duration));
    }
    // The plan is ordered by rank for reading, but the write is index-keyed.
    plan.sort_by_key(|(i, _, _)| *i);
    Ok(plan)
}

/// Parse the strum draft: a signed nonzero whole tick interval, nothing
/// else. Trailing garbage never parses.
fn parse_strum(text: &str) -> Result<i64, StrumRejection> {
    match text.parse::<i64>() {
        Ok(interval) if interval != 0 => Ok(interval),
        _ => Err(StrumRejection::Malformed),
    }
}

/// The preview line of a valid open strum draft: both extremes exactly -
/// the anchored lowest voice and the furthest landing of the highest.
fn strum_preview_line(s: &Studio) -> Option<String> {
    s.notes.strum_entry.as_ref()?;
    let clip = current(s)?;
    let grid = Controller::midi_grid(clip).ok()?;
    let members = s.notes.unison_selection();
    let interval = parse_strum(&s.notes.strum_entry.as_ref()?.edit.text).ok()?;
    let plan = strum_plan(&grid.notes, &members, interval, grid.bars * BAR).ok()?;
    // Extremes in pitch order: the lowest voice anchors the figure, the
    // highest lands furthest from it.
    let mut by_pitch: Vec<usize> = members.clone();
    by_pitch.sort_by_key(|&i| {
        grid.notes
            .get(i)
            .map(|n| (n.key, i))
            .unwrap_or((u8::MAX, usize::MAX))
    });
    let lowest = by_pitch.first()?;
    let highest = by_pitch.last()?;
    let first = plan.iter().find(|(i, _, _)| i == lowest)?;
    let last = plan.iter().find(|(i, _, _)| i == highest)?;
    Some(format!(
        "first {} at {} · last {} at {}",
        pitch(grid.notes[first.0].key),
        first.1,
        pitch(grid.notes[last.0].key),
        last.1,
    ))
}

/// Open the strum draft for the multi-selection: the musician types the
/// signed tick interval, the preview names both extremes while the draft
/// parses, and Enter validates the whole batch before anything writes.
/// Without a gathered set the key explains itself instead of opening.
fn open_strum_entry(s: &mut Studio, tx: &mut Tx) -> bool {
    if current(s).is_none() {
        return false;
    }
    if s.notes.unison.is_empty() {
        let has_selection = current(s)
            .and_then(|clip| selected_note_index(s, clip))
            .is_some();
        if has_selection {
            s.notice = "Strum spreads a gathered attack set - press U first".into();
            tx.instant();
            return true;
        }
        return false;
    }
    s.notes.length_entry = None;
    s.notes.repeat_entry = None;
    s.notes.ratchet_entry = None;
    s.notes.strum_entry = Some(RepeatEntry {
        edit: TextEdit::new(String::new()),
        error: false,
    });
    tx.focus("notes-strum-entry".to_owned(), false);
    true
}

/// The strum writes every voice exactly or not at all: indices never
/// reorder under the move, so the spread set stays selected across the
/// write - the foundation the accent row counts on.
fn submit_strum_entry(s: &mut Studio, tx: &mut Tx) {
    let Some(entry) = s.notes.strum_entry.take() else {
        return;
    };
    let resolved = current(s).and_then(|clip| {
        Controller::midi_grid(clip).ok()?;
        Some(clip.clone())
    });
    let Some(source) = resolved else {
        return;
    };
    let members = s.notes.unison_selection();
    let interval = parse_strum(&entry.edit.text);
    let planned = match interval {
        Err(rejection) => Err(rejection),
        Ok(interval) => match Controller::midi_grid(&source) {
            Ok(grid) => strum_plan(&grid.notes, &members, interval, grid.bars * BAR),
            Err(_) => Err(StrumRejection::Malformed),
        },
    };
    let plan = match planned {
        Ok(plan) => plan,
        Err(rejection) => {
            s.notice = match rejection {
                StrumRejection::Malformed => "Strum is a signed whole tick interval like 30 or -15 - positive spreads forward in pitch order, negative backward · nothing was written".to_owned(),
                StrumRejection::ZeroLength => "The strum would reach a voice's release or the clip edge - use a smaller interval · nothing was written".to_owned(),
                StrumRejection::Collision => "The strum collides with a stationary note - move it or use a smaller interval · nothing was written".to_owned(),
            };
            s.notes.strum_entry = Some(RepeatEntry {
                edit: entry.edit,
                error: true,
            });
            tx.focus("notes-strum-entry".to_owned(), false);
            tx.instant();
            return;
        }
    };
    let moves: Vec<(usize, i64)> = plan.iter().map(|(i, start, _)| (*i, *start)).collect();
    s.run(|ctl| ctl.strum_notes(&source, &moves));
    if s.notice.is_empty() {
        // The write replaces the clip's Arc: re-anchor the primary against
        // it exactly where it was - the move never reorders indices - so
        // the whole spread set stays a live selection rather than orphaning
        // against the retired Arc. The unison extras are plain indices and
        // need no anchoring.
        if let Some((_, i)) = s.notes.selected.clone() {
            s.notes.selected = current(s).map(|c| (Arc::downgrade(c), i));
        }
        let lowest = plan
            .iter()
            .min_by_key(|(_, start, _)| *start)
            .map(|(_, start, _)| *start);
        let highest = plan
            .iter()
            .max_by_key(|(_, start, _)| *start)
            .map(|(_, start, _)| *start);
        if let (Some(first), Some(last)) = (lowest, highest) {
            s.notice = format!(
                "Strummed {} voices across ticks {first}-{last} - releases fixed",
                plan.len()
            );
        }
        tx.focus("notes-toolbar".to_owned(), false);
    } else {
        s.notes.strum_entry = Some(RepeatEntry {
            edit: entry.edit,
            error: true,
        });
        tx.focus("notes-strum-entry".to_owned(), false);
    }
    tx.instant();
}

/// Why an accent refuses. The batch always refuses as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AccentRejection {
    /// The entry is not a step count plus a signed velocity offset.
    Malformed,
    /// Some resulting velocity would pass the 1..=127 range.
    OutOfRange,
}

/// The exact velocities an accent writes: simultaneous onsets collapse
/// into one rhythmic step, the steps count from 1 in time order, and
/// every nth step's voices all move by the signed offset. Positions are
/// the literal reading - every 2nd accents steps 2, 4, 6 - so the first
/// step accents only when the count is 1. Any voice landing outside
/// 1..=127 refuses the whole batch; boundaries write exactly. A count
/// beyond the selection is no error - nothing is the nth step.
fn accent_plan(
    notes: &[rizzdaw_rune::controller::Note],
    members: &[usize],
    every: i64,
    offset: i64,
) -> Result<Vec<(usize, u8)>, AccentRejection> {
    if every < 1 || members.is_empty() {
        return Err(AccentRejection::Malformed);
    }
    // Group member indices by onset exactly: simultaneous attacks are one
    // rhythmic step however many voices it carries.
    let mut steps: std::collections::BTreeMap<i64, Vec<usize>> = std::collections::BTreeMap::new();
    for &index in members {
        let Some(note) = notes.get(index) else {
            return Err(AccentRejection::Malformed);
        };
        steps.entry(note.start).or_default().push(index);
    }
    let mut plan = Vec::new();
    for (position, (_, voices)) in steps.iter().enumerate() {
        let position = position as i64 + 1;
        if position % every != 0 {
            continue;
        }
        for &index in voices {
            let velocity = i64::from(notes[index].velocity) + offset;
            if !(1..=127).contains(&velocity) {
                return Err(AccentRejection::OutOfRange);
            }
            plan.push((index, velocity as u8));
        }
    }
    plan.sort_by_key(|(i, _)| *i);
    Ok(plan)
}

/// Parse the accent draft: a positive step count and a signed velocity
/// offset, exactly two tokens.
fn parse_accent(text: &str) -> Result<(i64, i64), AccentRejection> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.len() != 2 {
        return Err(AccentRejection::Malformed);
    }
    let every = tokens[0]
        .parse::<i64>()
        .map_err(|_| AccentRejection::Malformed)?;
    let offset = tokens[1]
        .parse::<i64>()
        .map_err(|_| AccentRejection::Malformed)?;
    if every < 1 {
        return Err(AccentRejection::Malformed);
    }
    Ok((every, offset))
}

/// Open the accent draft for the multi-selection. Without a gathered set
/// the key explains itself instead of opening.
fn open_accent_entry(s: &mut Studio, tx: &mut Tx) -> bool {
    if current(s).is_none() {
        return false;
    }
    if s.notes.unison.is_empty() {
        let has_selection = current(s)
            .and_then(|clip| selected_note_index(s, clip))
            .is_some();
        if has_selection {
            s.notice = "Accent works on a gathered attack set - press U first".into();
            tx.instant();
            return true;
        }
        return false;
    }
    s.notes.length_entry = None;
    s.notes.repeat_entry = None;
    s.notes.ratchet_entry = None;
    s.notes.strum_entry = None;
    s.notes.accent_entry = Some(RepeatEntry {
        edit: TextEdit::new(String::new()),
        error: false,
    });
    tx.focus("notes-accent-entry".to_owned(), false);
    true
}

/// The accent writes every voice of every nth step or nothing at all.
/// Velocities never reorder the grid, so the selection carries across.
fn submit_accent_entry(s: &mut Studio, tx: &mut Tx) {
    let Some(entry) = s.notes.accent_entry.take() else {
        return;
    };
    let resolved = current(s).and_then(|clip| {
        Controller::midi_grid(clip).ok()?;
        Some(clip.clone())
    });
    let Some(source) = resolved else {
        return;
    };
    let members = s.notes.unison_selection();
    let planned = match parse_accent(&entry.edit.text) {
        Err(rejection) => Err(rejection),
        Ok((every, offset)) => match Controller::midi_grid(&source) {
            Ok(grid) => accent_plan(&grid.notes, &members, every, offset),
            Err(_) => Err(AccentRejection::Malformed),
        },
    };
    let plan = match planned {
        Ok(plan) => plan,
        Err(rejection) => {
            s.notice = match rejection {
                AccentRejection::Malformed => "Accent is a step count and a signed velocity offset, like 2 -10 or 4 20 · nothing was written".to_owned(),
                AccentRejection::OutOfRange => "The accent would push a voice out of the velocity range - use a smaller offset · nothing was written".to_owned(),
            };
            s.notes.accent_entry = Some(RepeatEntry {
                edit: entry.edit,
                error: true,
            });
            tx.focus("notes-accent-entry".to_owned(), false);
            tx.instant();
            return;
        }
    };
    if plan.is_empty() {
        s.notice = "No attack in the selection is the nth step - nothing was written".into();
        tx.focus("notes-toolbar".to_owned(), false);
        tx.instant();
        return;
    }
    let accented = plan.len();
    s.run(|ctl| ctl.set_note_velocities(&source, &plan));
    if s.notice.is_empty() {
        // Velocity writes replace the clip's Arc but never reorder indices:
        // re-anchor the primary exactly where it was so the spread set
        // survives the stroke and further passes chain onto it.
        if let Some((_, i)) = s.notes.selected.clone() {
            s.notes.selected = current(s).map(|c| (Arc::downgrade(c), i));
        }
        s.notice = format!("Accented {accented} voices exactly");
        tx.focus("notes-toolbar".to_owned(), false);
    } else {
        s.notes.accent_entry = Some(RepeatEntry {
            edit: entry.edit,
            error: true,
        });
        tx.focus("notes-accent-entry".to_owned(), false);
    }
    tx.instant();
}

fn grid_key(s: &mut Studio, event: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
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
        rune::Key::Text(ref key) if key == "k" => return keep_step_config(s, tx),
        rune::Key::Text(ref key) if key == "r" => return open_repeat_entry(s, tx),
        rune::Key::Text(ref key) if key == "t" => return open_ratchet_entry(s, tx),
        rune::Key::Text(ref key) if key == "p" => return pickup_step_cursor(s, tx),
        rune::Key::Text(ref key) if key == "d" => return pickup_step_duration(s, tx),
        rune::Key::Text(ref key) if key == "l" => return loop_from_selected_note(s, tx),
        rune::Key::Text(ref key) if key == "u" => return unison_attacks(s, tx),
        rune::Key::Text(ref key) if key == "s" => return open_strum_entry(s, tx),
        rune::Key::Text(ref key) if key == "a" => return open_accent_entry(s, tx),
        rune::Key::Text(ref key) if key == "n" => {
            step_rest(s);
            tx.instant();
            return true;
        }
        rune::Key::Text(ref key) if key == "c" => {
            chain_rest(s);
            tx.instant();
            return true;
        }
        rune::Key::Text(ref key) if key == "b" => {
            chain_back(s);
            tx.instant();
            return true;
        }
        rune::Key::Delete | rune::Key::Backspace => {
            let Some((weak, i)) = s.notes.selected.clone() else {
                return false;
            };
            let Some(source) = weak.upgrade() else {
                return false;
            };
            if current(s).is_none_or(|c| !Arc::ptr_eq(c, &source))
                || !Controller::midi_grid(&source).is_ok_and(|g| i < g.notes.len())
            {
                return false;
            }
            s.run(|ctl| ctl.remove_note(&source, i));
            s.notes.unison.clear();
            tx.instant();
            return true;
        }
        _ => return false,
    };
    target.is_some_and(|index| choose_note(s, tx, index))
}

/// The clip's key/scale, exactly the v1 document contract. `Chromatic`
/// highlights nothing; the rest tint the rows that belong to the key.
/// Interval tables are music-theory data, never derived from the renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyScale {
    Chromatic,
    Major,
    Minor,
    Dorian,
    Pentatonic,
}

impl KeyScale {
    fn parse(name: &str) -> KeyScale {
        match name {
            "Major" => KeyScale::Major,
            "Minor" => KeyScale::Minor,
            "Dorian" => KeyScale::Dorian,
            "Pentatonic" => KeyScale::Pentatonic,
            _ => KeyScale::Chromatic,
        }
    }
    fn name(self) -> &'static str {
        match self {
            KeyScale::Chromatic => "Chromatic",
            KeyScale::Major => "Major",
            KeyScale::Minor => "Minor",
            KeyScale::Dorian => "Dorian",
            KeyScale::Pentatonic => "Pentatonic",
        }
    }
    fn intervals(self) -> &'static [u8] {
        match self {
            KeyScale::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            KeyScale::Major => &[0, 2, 4, 5, 7, 9, 11],
            KeyScale::Minor => &[0, 2, 3, 5, 7, 8, 10],
            KeyScale::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            KeyScale::Pentatonic => &[0, 2, 4, 7, 9],
        }
    }
    /// Cycle order for the scale control: the contract order, chromatic
    /// first so one click arms the most common key and the cycle returns
    /// to chromatic - never destructive, always reversible.
    fn next(self) -> KeyScale {
        match self {
            KeyScale::Chromatic => KeyScale::Major,
            KeyScale::Major => KeyScale::Minor,
            KeyScale::Minor => KeyScale::Dorian,
            KeyScale::Dorian => KeyScale::Pentatonic,
            KeyScale::Pentatonic => KeyScale::Chromatic,
        }
    }
}

/// Whether `key` (absolute MIDI pitch) belongs to the scale rooted at
/// `root`. Octave-invariant by construction.
fn in_scale(root: u8, scale: KeyScale, key: u8) -> bool {
    let class = key % 12;
    scale.intervals().iter().any(|i| (root + i) % 12 == class)
}

/// The diatonic degree a pitch class sounds as in the clip's key, spelled
/// for musicians: scale members read as their plain degree number, and
/// out-of-scale accidentals read as the alteration of the nearest scale
/// degree - sharp of the degree below or flat of the degree above, ties
/// flattening upward. The tonic is degree 1 in every scale. Chromatic
/// carries no key, so it labels nothing.
fn degree_label(root: u8, scale: KeyScale, key: u8) -> Option<String> {
    if scale == KeyScale::Chromatic {
        return None;
    }
    let intervals = scale.intervals();
    let len = intervals.len();
    let offset = (key + 12 - root) % 12;
    if let Some(position) = intervals.iter().position(|i| *i == offset) {
        return Some((position + 1).to_string());
    }
    // Nearest degree below and above, circular within the octave. Every
    // gap in these scales is at most three semitones, so each accidental
    // sits within one semitone of a degree on at least one side - which
    // keeps every pitch class's spelling distinct.
    let below = (0..len)
        .map(|i| (i, (offset + 12 - intervals[i]) % 12))
        .filter(|(_, d)| *d != 0)
        .min_by_key(|(_, d)| *d)
        .map(|(i, d)| (i + 1, d));
    let above = (0..len)
        .map(|i| (i, (intervals[i] + 12 - offset) % 12))
        .filter(|(_, d)| *d != 0)
        .min_by_key(|(_, d)| *d)
        .map(|(i, d)| (i + 1, d));
    match (below, above) {
        (Some((degree, db)), Some((degree_a, da))) => {
            if da <= db {
                Some(format!("♭{degree_a}"))
            } else {
                Some(format!("♯{degree}"))
            }
        }
        _ => None,
    }
}

/// Step-entry gate: the fraction of the step duration a written note
/// sounds for. The advance never uses it - the cursor always moves the
/// full step, which is what keeps Back symmetric.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StepGate {
    Half,
    ThreeQuarter,
    Full,
}

impl StepGate {
    fn next(self) -> StepGate {
        match self {
            StepGate::Full => StepGate::ThreeQuarter,
            StepGate::ThreeQuarter => StepGate::Half,
            StepGate::Half => StepGate::Full,
        }
    }
    fn face(self) -> &'static str {
        match self {
            StepGate::Half => "1/2",
            StepGate::ThreeQuarter => "3/4",
            StepGate::Full => "1/1",
        }
    }
}

/// The gated length of a note in exact whole ticks. Fractions that do not
/// land on a whole tick refuse rather than round: fractional ticks never
/// write, and every canonical grid step divides exactly.
fn gate_ticks(duration: i64, gate: StepGate) -> Option<i64> {
    let (numerator, denominator) = match gate {
        StepGate::Half => (1, 2),
        StepGate::ThreeQuarter => (3, 4),
        StepGate::Full => (1, 1),
    };
    let scaled = duration.checked_mul(numerator)?;
    (scaled % denominator == 0).then_some(scaled / denominator)
}

fn root_name(root: u8) -> &'static str {
    match root % 12 {
        0 => "C",
        1 => "C#",
        2 => "D",
        3 => "D#",
        4 => "E",
        5 => "F",
        6 => "F#",
        7 => "G",
        8 => "G#",
        9 => "A",
        10 => "A#",
        _ => "B",
    }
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

const GRID_STEPS: [i64; 10] = [1440, 960, 720, 480, 360, 320, 240, 180, 160, 120];
/// The snap cluster's resolutions: the editing grid the notes align to,
/// a separate concern from the step-entry advance presets above.
const SNAP_STEPS: [i64; 6] = [960, 480, 320, 240, 160, 120];

/// The short musical label of a canonical grid step: dotted values carry a
/// `D`, triplets a `T`, in the sequencer notation musicians read elsewhere.
/// Non-canonical durations - which the cycling controls never produce -
/// have no label and fall back to raw ticks in the readout.
fn grid_step_label(ticks: i64) -> Option<&'static str> {
    Some(match ticks {
        1440 => "1/4D",
        960 => "1/4",
        720 => "1/8D",
        480 => "1/8",
        360 => "1/16D",
        320 => "1/8T",
        240 => "1/16",
        180 => "1/32D",
        160 => "1/16T",
        120 => "1/32",
        _ => return None,
    })
}
const PATTERN_DELTAS: [i8; 3] = [0, -1, 1];
const VELOCITY_DELTAS: [i8; 4] = [-10, -1, 1, 10];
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
    if !tiers.slim {
        items.push(("notes-import".to_owned(), true));
    }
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
    items.push((
        "notes-clip-prev".to_owned(),
        clip_neighbor(s, false).is_some(),
    ));
    items.push((
        "notes-clip-next".to_owned(),
        clip_neighbor(s, true).is_some(),
    ));
    let vp = viewport(s, &clip, &grid);
    for (key, enabled) in [
        ("notes-prev-bar", vp.bar > 0),
        ("notes-next-bar", vp.bar < (grid.bars - vp.zoom).max(0)),
        ("notes-down", vp.low > 0),
        ("notes-up", vp.low < max_low(visible_rows(s))),
        ("notes-zoom-out", vp.zoom < 8 && vp.zoom < grid.bars),
        ("notes-zoom-in", vp.zoom > 1),
    ] {
        items.push((key.to_owned(), enabled));
    }
    if tiers.key_controls {
        items.push(("notes-scale".to_owned(), true));
        items.push(("notes-scale-root".to_owned(), true));
    }
    if !tiers.slim {
        for step in SNAP_STEPS {
            items.push((format!("notes-grid-{step}"), true));
        }
    }
    if !tiers.narrow {
        for delta in PATTERN_DELTAS {
            items.push((format!("notes-pattern-{delta}"), !grid.notes.is_empty()));
        }
    }
    let selected = selected_note_index(s, &clip);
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
    if !tiers.narrow && !tiers.cramped {
        let key = s.notes.step_key.unwrap_or(60);
        let duration = s.notes.step_duration.unwrap_or(480);
        let position = GRID_STEPS.iter().position(|&step| step == duration);
        let tick = step_tick(s, &clip);
        items.push(("notes-step-key-down".to_owned(), key > 0));
        items.push(("notes-step-key-up".to_owned(), key < 127));
        items.push((
            "notes-step-dur-down".to_owned(),
            position.is_some_and(|p| p + 1 < GRID_STEPS.len()),
        ));
        items.push((
            "notes-step-dur-up".to_owned(),
            position.is_some_and(|p| p > 0),
        ));
        items.push((
            "notes-step-insert".to_owned(),
            insert_tones(s, grid.bars, tick).is_some(),
        ));
        items.push(("notes-step-back".to_owned(), tick > 0));
        items.push(("notes-chord".to_owned(), true));
        if tiers.wide && s.notes.chord.is_some() {
            items.push(("notes-inversion".to_owned(), true));
            let octave = s.notes.step_octave.unwrap_or(0);
            let key = s.notes.step_key.unwrap_or(60);
            let inversion = s.notes.inversion.unwrap_or(0);
            if tiers.octave
                && let Some(shape) = s.notes.chord
            {
                items.push((
                    "notes-octave-down".to_owned(),
                    octave_shift_fits(key, shape, inversion, octave, -12),
                ));
                items.push((
                    "notes-octave-up".to_owned(),
                    octave_shift_fits(key, shape, inversion, octave, 12),
                ));
            }
        }
        if tiers.gate {
            items.push(("notes-step-gate".to_owned(), true));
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
        if !tiers.narrow && !tiers.cramped {
            items.push(("notes-fine".to_owned(), true));
        }
        let step = if s.notes.fine { 1 } else { grid.step };
        if !tiers.cramped && !tiers.slim {
            for (j, (shift_unit, resize_unit, pitch)) in EDIT_ACTIONS.into_iter().enumerate() {
                let shift = if shift_unit != 0 {
                    shift_unit * step
                } else {
                    0
                };
                let resize = if resize_unit != 0 {
                    resize_unit * step
                } else {
                    0
                };
                let start = n.start + shift;
                let duration = (n.duration + resize).clamp(1, grid.bars * BAR - n.start);
                let key = n.key.checked_add_signed(pitch).filter(|&k| k < 128);
                let enabled = key.is_some()
                    && (0..=grid.bars * BAR - n.duration).contains(&start)
                    && (resize == 0 || duration != n.duration);
                items.push((format!("notes-edit-{j}"), enabled));
            }
        }
        if tiers.length {
            items.push(("notes-length".to_owned(), true));
        }
        if !tiers.narrow && !tiers.cramped {
            for delta in VELOCITY_DELTAS {
                let v = n.velocity.saturating_add_signed(delta).clamp(1, 127);
                items.push((format!("notes-velocity-{delta}"), v != n.velocity));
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

/// The one step-insert path shared by the strip button and keyboard
/// activation: write exactly the configured note at the cursor, advance by
/// its duration, and keep the cursor inside the viewport.
fn step_insert(s: &mut Studio) {
    let Some(source) = current(s).cloned() else {
        return;
    };
    let Ok(grid) = Controller::midi_grid(&source) else {
        return;
    };
    let tick = step_tick(s, &source);
    let key = s.notes.step_key.unwrap_or(60);
    let duration = s.notes.step_duration.unwrap_or(480);
    // The gate shortens the written note, never the advance: the cursor
    // moves the full step either way, which keeps Back exactly symmetric.
    // Fractions that cannot land on whole ticks refuse to write at all.
    let gate = s.notes.step_gate.unwrap_or(StepGate::Full);
    let Some(note_duration) = gate_ticks(duration, gate) else {
        s.notice = "Gate does not land on whole ticks · nothing was written".to_owned();
        return;
    };
    if !step_insert_fits(grid.bars, tick, note_duration) {
        return;
    }
    let velocity = s.notes.new_velocity.unwrap_or(96);
    let id = source.id();
    // The whole chord validates before anything writes: when any tone
    // cannot fit, nothing writes at all - never the root alone as a
    // silent partial chord.
    let Some(tones) = insert_tones(s, grid.bars, tick) else {
        return;
    };
    if tones.len() > 1 {
        s.run(|ctl| ctl.insert_notes(&source, tick, &tones, note_duration, velocity));
    } else {
        s.run(|ctl| ctl.insert_note(&source, tick, key, note_duration, velocity));
    }
    if !s.notice.is_empty() {
        return;
    }
    let cursor = tick + duration;
    s.notes.step_cursor = Some((id, cursor));
    reveal_step_cursor(s, &source, cursor);
}

/// Keep the step cursor inside the viewport after it moves: the musician
/// never loses the position they are editing.
fn reveal_step_cursor(s: &mut Studio, source: &Arc<Clip>, cursor: i64) {
    if let Ok(grid) = Controller::midi_grid(source) {
        let mut vp = viewport(s, source, &grid);
        let base = vp.bar * BAR;
        let span = vp.zoom * BAR;
        if !(base..base + span).contains(&cursor) {
            vp.bar = (cursor / BAR).clamp(0, (grid.bars - vp.zoom).max(0));
            s.notes.window = Some(vp);
        }
    }
}

/// Step the cursor backward by the chosen duration without touching the
/// document: no deletion, no undo entry, the configured pitch and velocity
/// untouched. The retreat clamps exactly to the origin instead of going
/// negative, so the musician can lean on it to get home.
fn step_back(s: &mut Studio) {
    let Some(source) = current(s).cloned() else {
        return;
    };
    if Controller::midi_grid(&source).is_err() {
        return;
    }
    let tick = step_tick(s, &source);
    if tick == 0 {
        return;
    }
    let duration = s.notes.step_duration.unwrap_or(480);
    let cursor = (tick - duration).max(0);
    s.notes.step_cursor = Some((source.id(), cursor));
    reveal_step_cursor(s, &source, cursor);
}

/// Advance the step cursor by the chosen duration without writing a note:
/// a rest. Pure view state like Back - no edit, no undo entry, pitch and
/// velocity untouched - clamped exactly at the clip end instead of
/// overshooting it, so the cursor never rests past the last writable tick.
fn step_rest(s: &mut Studio) {
    let Some(source) = current(s).cloned() else {
        return;
    };
    let Ok(grid) = Controller::midi_grid(&source) else {
        return;
    };
    let tick = step_tick(s, &source);
    let len = grid.bars * BAR;
    if tick >= len {
        return;
    }
    let duration = s.notes.step_duration.unwrap_or(480);
    let cursor = (tick + duration).min(len);
    s.notes.step_cursor = Some((source.id(), cursor));
    reveal_step_cursor(s, &source, cursor);
}

/// WI-CHAINREST-91 pure scan: the next empty step for `key`, scanning in
/// exact `step` increments measured from the cursor - never grid-aligned,
/// because step entry itself advances relative to wherever the cursor is.
/// A step is empty when no note of the pitch overlaps its whole cell
/// `[p, p + step)` at all: attacks inside the cell and sustained overlaps
/// both fill it, and the half-open edges are exact - a note ending
/// precisely at the step's start leaves it free. The scan stops at the
/// clip edge and the end itself is never a candidate, because nothing can
/// be written there.
fn chain_rest_step(
    notes: &[rizzdaw_rune::controller::Note],
    key: u8,
    from: i64,
    step: i64,
    len: i64,
) -> Option<i64> {
    let mut candidate = from + step;
    while candidate < len {
        let end = candidate + step;
        let occupied = notes
            .iter()
            .any(|n| n.key == key && n.start < end && candidate < n.start + n.duration);
        if !occupied {
            return Some(candidate);
        }
        candidate += step;
    }
    None
}

/// WI-ROLLBACK-98 pure math: the previous empty step for `key`, scanning
/// backward from the actual cursor in exact `step` strides. Half-open edges
/// are free both ways, same as forward. The scan never lands below `lower` -
/// the clip start, or the slipped-in edge of the audible window where a
/// written note would never sound.
fn chain_back_step(
    notes: &[rizzdaw_rune::controller::Note],
    key: u8,
    from: i64,
    step: i64,
    lower: i64,
) -> Option<i64> {
    let mut candidate = from - step;
    while candidate >= lower {
        let end = candidate + step;
        let occupied = notes
            .iter()
            .any(|n| n.key == key && n.start < end && candidate < n.start + n.duration);
        if !occupied {
            return Some(candidate);
        }
        candidate -= step;
    }
    None
}

/// WI-CHAINREST-91: advance the step cursor to the next empty step for the
/// configured pitch - a chain of rests in one keystroke. Pure view state
/// like the single rest: no edit, no undo entry, pitch, duration and
/// velocity untouched. A wall reaching the clip edge is a failure, not a
/// landing: the cursor retains its last valid position exactly and the
/// notice says why.
fn chain_rest(s: &mut Studio) {
    let Some(source) = current(s).cloned() else {
        return;
    };
    let Ok(grid) = Controller::midi_grid(&source) else {
        return;
    };
    let tick = step_tick(s, &source);
    let key = s.notes.step_key.unwrap_or(60);
    let duration = s.notes.step_duration.unwrap_or(480);
    let len = grid.bars * BAR;
    match chain_rest_step(&grid.notes, key, tick, duration, len) {
        Some(cursor) => {
            s.notes.step_cursor = Some((source.id(), cursor));
            reveal_step_cursor(s, &source, cursor);
        }
        None => {
            s.notice = format!(
                "No empty step for {} before the clip edge - the cursor stays at the last valid position",
                pitch(key)
            );
        }
    }
}

/// WI-ROLLBACK-98: retreat the step cursor to the previous empty step for
/// the configured pitch - the mirror of the forward chain. Pure view state:
/// no edit, no undo entry, settings untouched. The lower bound is the
/// slipped-in edge of the audible window, not bare material zero: landing
/// below it would write a note that never sounds. A wall is a failure, not
/// a landing - the cursor retains its position and the notice names the
/// real wall.
fn chain_back(s: &mut Studio) {
    let Some(source) = current(s).cloned() else {
        return;
    };
    let Ok(grid) = Controller::midi_grid(&source) else {
        return;
    };
    let tick = step_tick(s, &source);
    let key = s.notes.step_key.unwrap_or(60);
    let duration = s.notes.step_duration.unwrap_or(480);
    let doc = s.song.doc();
    let slip = doc
        .media()
        .get(&source.media())
        .and_then(|media| rizz_core::ConstantTempoMap::new(doc.tempo(), media.native_rate()).ok())
        .map_or(0, |map| {
            rizz_core::TimeMap::samples_to_ticks(&map, source.source_offset()).get()
        })
        .max(0);
    match chain_back_step(&grid.notes, key, tick, duration, slip) {
        Some(cursor) => {
            s.notes.step_cursor = Some((source.id(), cursor));
            reveal_step_cursor(s, &source, cursor);
        }
        None => {
            let wall = if slip > 0 {
                "the clip's audible edge"
            } else {
                "the clip start"
            };
            s.notice = format!(
                "No empty step for {} before {} - the cursor stays at the last valid position",
                pitch(key),
                wall
            );
        }
    }
}

/// The previous or next editable MIDI clip on the same track in timeline
/// order, skipping anything the notes editor cannot write: the clip index,
/// how many non-editable clips the jump passes over, and the empty timeline
/// between the two clips in ticks — zero when they are adjacent.
fn clip_neighbor(s: &Studio, forward: bool) -> Option<(usize, usize, i64)> {
    let track = s.song.doc().tracks().get(s.track)?;
    let clips = track.clips();
    let current = clips.get(s.clip)?;
    let mut ordered: Vec<(usize, i64, i64, bool)> = clips
        .iter()
        .enumerate()
        .map(|(i, c)| {
            (
                i,
                c.start().get(),
                c.end().get(),
                Controller::midi_grid(c).is_ok(),
            )
        })
        .collect();
    ordered.sort_by_key(|(_, start, _, _)| *start);
    let here = ordered.iter().position(|(i, ..)| *i == s.clip)?;
    let (cur_start, cur_end) = (current.start().get(), current.end().get());
    let scan: Vec<&(usize, i64, i64, bool)> = if forward {
        ordered[here + 1..].iter().collect()
    } else {
        ordered[..here].iter().rev().collect()
    };
    // Every clip scanned before the first editable one is non-editable by
    // construction, so the scan index is exactly the skipped-audio count.
    for (skipped, &(i, start, end, editable)) in scan.into_iter().enumerate() {
        if editable {
            let gap = if forward {
                start - cur_end
            } else {
                cur_start - end
            };
            return Some((i, skipped, gap.max(0)));
        }
    }
    None
}

/// Explicit adjacent-clip navigation: move the selection to the neighboring
/// editable MIDI clip and carry the musical cursor — the step tick and the
/// viewport — so the musician keeps their place in the music instead of
/// falling back to the destination's first note. The carried tick clamps
/// into a shorter destination exactly onto the visible clip-end stop.
fn jump_clip(s: &mut Studio, forward: bool) {
    let Some((index, skipped, gap)) = clip_neighbor(s, forward) else {
        return;
    };
    let Some(source) = current(s).cloned() else {
        return;
    };
    let Ok(grid) = Controller::midi_grid(&source) else {
        return;
    };
    let tick = step_tick(s, &source);
    let vp = viewport(s, &source, &grid);
    s.select_clip(s.track, index);
    let Some(dest) = current(s).cloned() else {
        return;
    };
    let Ok(dgrid) = Controller::midi_grid(&dest) else {
        return;
    };
    let len = dgrid.bars * BAR;
    s.notes.step_cursor = Some((dest.id(), tick.clamp(0, len)));
    let mut window = vp;
    window.clip = dest.id();
    s.notes.window = Some(window.clamped(dgrid.bars, visible_rows(s)));
    s.notes.selected = None;
    s.notes.unison.clear();
    let beat = BAR / 4;
    let direction = if forward { "later" } else { "earlier" };
    let rel = if gap == 0 {
        "adjacent".to_owned()
    } else if gap % BAR == 0 {
        let n = gap / BAR;
        format!("{n} bar{} {direction}", if n == 1 { "" } else { "s" })
    } else if gap % beat == 0 {
        let n = gap / beat;
        format!("{n} beat{} {direction}", if n == 1 { "" } else { "s" })
    } else {
        format!("{gap} ticks {direction}")
    };
    let skip = if skipped == 0 {
        String::new()
    } else {
        format!(
            " · skipped {skipped} audio clip{}",
            if skipped == 1 { "" } else { "s" }
        )
    };
    s.notice = format!("{} — {rel}{skip}", dest.name());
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
                s.notes = State::default();
            }
            true
        }
        "notes-remove" => {
            let Some(source) = current(s).cloned() else {
                return true;
            };
            if let Some(i) = selected_note_index(s, &source) {
                s.run(|ctl| ctl.remove_note(&source, i));
            }
            true
        }
        "notes-fine" => {
            s.notes.fine = !s.notes.fine;
            tx.instant();
            true
        }
        "notes-step-key-down" => {
            let key = s.notes.step_key.unwrap_or(60);
            s.notes.step_key = Some(key.saturating_sub(1));
            tx.instant();
            true
        }
        "notes-step-key-up" => {
            let key = s.notes.step_key.unwrap_or(60);
            s.notes.step_key = Some((key + 1).min(127));
            tx.instant();
            true
        }
        "notes-step-dur-up" | "notes-step-dur-down" => {
            let duration = s.notes.step_duration.unwrap_or(480);
            if let Some(position) = GRID_STEPS.iter().position(|&step| step == duration) {
                let next = if key == "notes-step-dur-up" {
                    position.saturating_sub(1)
                } else {
                    (position + 1).min(GRID_STEPS.len() - 1)
                };
                s.notes.step_duration = Some(GRID_STEPS[next]);
                tx.instant();
            }
            true
        }
        "notes-clip-prev" | "notes-clip-next" => {
            jump_clip(s, key == "notes-clip-next");
            tx.instant();
            true
        }
        "notes-step-insert" => {
            step_insert(s);
            tx.instant();
            true
        }
        "notes-step-back" => {
            step_back(s);
            tx.instant();
            true
        }
        "notes-step-gate" => {
            let gate = s.notes.step_gate.unwrap_or(StepGate::Full);
            s.notes.step_gate = Some(gate.next());
            tx.instant();
            true
        }
        "notes-chord" => {
            s.notes.chord = match s.notes.chord {
                None => Some(ChordShape::Major),
                Some(ChordShape::Major) => Some(ChordShape::Minor),
                Some(ChordShape::Minor) => Some(ChordShape::Seventh),
                Some(ChordShape::Seventh) => None,
            };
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
    let selected = selected_note_index(s, &clip);
    if let Some(rest) = key.strip_prefix("notes-grid-") {
        let Ok(step) = rest.parse::<i64>() else {
            return true;
        };
        let source = clip.clone();
        edit(s, &source, selected, |ctl| ctl.set_midi_step(&source, step));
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
    if key == "notes-scale" || key == "notes-scale-root" {
        let (root, scale) = if key == "notes-scale" {
            (grid.root, KeyScale::parse(grid.scale).next().name())
        } else {
            ((grid.root + 1) % 12, grid.scale)
        };
        let source = clip.clone();
        edit(s, &source, selected, |ctl| {
            ctl.set_midi_key(&source, root, scale)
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
            reveal_note(s, &clip, *start, *key);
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
    if key == "notes-length" {
        open_length_entry(s, tx);
        return true;
    }
    if let Some(rest) = key.strip_prefix("notes-edit-") {
        let Ok(j) = rest.parse::<usize>() else {
            return true;
        };
        let Some(&(shift_unit, resize_unit, pitch)) = EDIT_ACTIONS.get(j) else {
            return true;
        };
        let Some(i) = selected else {
            return true;
        };
        let Some(&n) = grid.notes.get(i) else {
            return true;
        };
        let step = if s.notes.fine { 1 } else { grid.step };
        let shift = if shift_unit != 0 {
            shift_unit.signum() * step
        } else {
            0
        };
        let resize = if resize_unit != 0 {
            resize_unit.signum() * step
        } else {
            0
        };
        let start = n.start + shift;
        let duration = (n.duration + resize).clamp(1, grid.bars * BAR - n.start);
        let Some(key) = n.key.checked_add_signed(pitch).filter(|&k| k < 128) else {
            return true;
        };
        let source = clip.clone();
        edit(s, &source, Some(i), |ctl| {
            if resize != 0 {
                ctl.resize_note(&source, i, duration)
            } else {
                ctl.move_note(&source, i, start, key)
            }
        });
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
        let v = n.velocity.saturating_add_signed(delta).clamp(1, 127);
        let source = clip.clone();
        edit(s, &source, Some(i), |ctl| {
            ctl.set_note_velocity(&source, i, v)
        });
        return true;
    }
    if scroll_viewport(s, key) {
        tx.instant();
    }
    true
}

/// Viewport navigation shared by pointer presses and the keyboard composite:
/// one bar or octave per step, zoom through the canonical powers of two.
/// Every move clamps against the real clip so a shrunken clip never strands
/// the view outside the music. Returns whether the viewport actually moved.
fn scroll_viewport(s: &mut Studio, key: &str) -> bool {
    let Some(clip) = current(s).cloned() else {
        return false;
    };
    let Ok(grid) = Controller::midi_grid(&clip) else {
        return false;
    };
    let vp = viewport(s, &clip, &grid);
    let mut next = vp;
    match key {
        "notes-prev-bar" => next.bar -= 1,
        "notes-next-bar" => next.bar += 1,
        "notes-down" => next.low = next.low.saturating_sub(12),
        "notes-up" => next.low = next.low.saturating_add(12),
        "notes-zoom-in" => {
            let i = ZOOMS.iter().position(|&z| z == vp.zoom).unwrap_or(2);
            next.zoom = ZOOMS[i.saturating_sub(1)];
        }
        "notes-zoom-out" => {
            let i = ZOOMS.iter().position(|&z| z == vp.zoom).unwrap_or(2);
            next.zoom = ZOOMS[(i + 1).min(3)];
        }
        _ => return false,
    }
    apply_viewport(s, &clip, &grid, next)
}

/// Store a scrolled/zoomed viewport when it actually moves, dropping the
/// selection only when its note scrolled out of view — the selection
/// survives scrolling while its note stays visible.
fn apply_viewport(
    s: &mut Studio,
    clip: &Arc<Clip>,
    grid: &rizzdaw_rune::controller::Grid,
    next: Viewport,
) -> bool {
    let rows = visible_rows(s);
    let vp = viewport(s, clip, grid);
    let next = next.clamped(grid.bars, rows);
    if next == vp {
        return false;
    }
    s.notes.window = Some(next);
    if let Some(i) = selected_note_index(s, clip)
        && let Some(n) = grid.notes.get(i)
    {
        let visible = (next.low..next.low + rows).contains(&n.key)
            && (next.start()..next.start() + next.span()).contains(&n.start);
        if !visible {
            s.notes.selected = None;
            s.notes.unison.clear();
        }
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
    // Editable MIDI clips gain explicit adjacent-clip navigation at the
    // left of the title band; the title shifts right exactly by the buttons.
    let clip_nav = current(s).is_some_and(|c| Controller::midi_grid(c).is_ok());
    let title = format!(
        "{:02}    {}    /    {}",
        s.track + 1,
        track.name().chars().take(18).collect::<String>(),
        current(s).map_or_else(
            || "No clip".to_owned(),
            |c| c.name().chars().take(20).collect()
        )
    );
    panel = panel.child(
        p.label(title, 14., 560., p.accent)
            .absolute((if clip_nav { 100. } else { 16. }) * u, 16. * u),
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
    let narrow = w < 1050. * u;
    let slim = w < 850. * u;
    let tiers = NotesTiers {
        cramped,
        narrow,
        slim,
        // The control spans 690..752 scaled units of the edit row. The
        // velocity cluster starts at w-344, so they collide whenever the
        // cluster is visible below w=1100 - but the cluster never mounts
        // when narrow, freeing the band again. Below w=860 the remove
        // button at w-106 crowds the band, so the control yields there.
        length: !cramped && (w >= 1100. * u || (narrow && w >= 860. * u)),
        // The pair spans 1092..1182 scaled units of the top band.
        key_controls: w >= 1190. * u,
        // The gate control spans 668..696 of the step strip; the velocity
        // label anchors at w-380, so they clear each other from w=1080 up.
        gate: !cramped && w >= 1080. * u,
        // The release readout spans 710..~920 and the inversion control
        // 940..968 of the strip's free band; the velocity cluster anchors
        // at w-380, so the band holds both from w=1400 up with margin.
        wide: !cramped && w >= 1400. * u,
        // The octave pair extends the band to 1032; the velocity label at
        // w-380 clears it only from w=1416 up, so the pair yields until
        // then rather than printing under the label.
        octave: !cramped && w >= 1420. * u,
        rows: if cramped {
            12
        } else if compact {
            24
        } else {
            ROWS
        },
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
    // Mounted exactly when the model carries them — the editable-MIDI
    // context — so the tree and the roving model never disagree.
    if clip_nav {
        for (key, name, x, forward) in [
            ("notes-clip-prev", "‹", 16., false),
            ("notes-clip-next", "›", 52., true),
        ] {
            let enabled = clip_neighbor(s, forward).is_some();
            toolbar = toolbar.child(
                toolbar_wire(
                    p.control(key, name, 32., false, move |s: &mut Studio| {
                        jump_clip(s, forward);
                    })
                    .label(if forward {
                        "Next editable clip".to_owned()
                    } else {
                        "Previous editable clip".to_owned()
                    })
                    .disabled(!enabled),
                    key,
                    cursor_key.as_deref() == Some(key),
                    p.accent,
                )
                .absolute(x * u, 10. * u),
            );
        }
    }
    if !tiers.slim {
        toolbar = toolbar.child(
            toolbar_wire(
                p.control("notes-import", "Import .mid", 94., false, |_| {})
                    .on_press(import),
                "notes-import",
                cursor_key.as_deref() == Some("notes-import"),
                p.accent,
            )
            .absolute(w - 338. * u, 10. * u),
        );
    }
    toolbar = toolbar.child(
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
                    s.notes = State::default();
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
    let vp = viewport(s, clip, &grid);
    let (bar, low, zoom) = (vp.bar, vp.low, vp.zoom);
    let selected = s
        .notes
        .selected
        .as_ref()
        .and_then(|(source, i)| Arc::ptr_eq(&source.upgrade()?, clip).then_some(*i));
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
    if !tiers.slim {
        panel = panel.child(
            p.label(
                format!(
                    "{}    ·    {} notes{}    ·    {} ticks / step",
                    grid.tone,
                    grid.notes.len(),
                    if selected.is_some() {
                        "    ·    1 selected"
                    } else {
                        ""
                    },
                    grid.step
                ),
                12.,
                550.,
                p.dim,
            )
            .absolute(w - 610. * u, 17. * u),
        );
    }
    // Viewport navigation: scrolling moves one bar or octave per press and
    // zoom steps the visible bar count through the canonical powers of two.
    // Pointer presses run the same scroll_viewport path as the keyboard
    // composite, so both inputs always agree on what is enabled.
    for (key, name, width, x, enabled) in [
        ("notes-prev-bar", "‹ Bar", 58., 16., vp.bar > 0),
        (
            "notes-next-bar",
            "Bar ›",
            58.,
            142.,
            vp.bar < (grid.bars - vp.zoom).max(0),
        ),
        ("notes-down", "− Oct", 58., 206., vp.low > 0),
        (
            "notes-up",
            "+ Oct",
            58.,
            336.,
            vp.low < max_low(visible_rows(s)),
        ),
        (
            "notes-zoom-out",
            "−",
            32.,
            400.,
            vp.zoom < 8 && vp.zoom < grid.bars,
        ),
        ("notes-zoom-in", "+", 32., 436., vp.zoom > 1),
    ] {
        toolbar = toolbar.child(
            toolbar_wire(
                p.control(key, name, width, false, move |s| {
                    if enabled {
                        scroll_viewport(s, key);
                    }
                })
                .label(match key {
                    "notes-zoom-out" => "Zoom out: show more bars".to_owned(),
                    "notes-zoom-in" => "Zoom in: show fewer bars".to_owned(),
                    _ => name.to_owned(),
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
                format!(
                    "{}–{}   /   {}",
                    bar + 1,
                    (bar + zoom).min(grid.bars),
                    grid.bars
                ),
                12.,
                650.,
                p.accent,
            )
            .absolute(80. * u, 55. * u),
        )
        .child(
            p.label(
                format!(
                    "{}–{}",
                    pitch(low),
                    pitch((low + visible_rows(s) - 1).min(127))
                ),
                12.,
                600.,
                p.dim,
            )
            .absolute(270. * u, 55. * u),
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
                        edit(s, &source, selected, |ctl| ctl.set_midi_step(&source, step));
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
            ("Quantize all", 0, 862., 98.),
            ("All −1", -1, 964., 58.),
            ("All +1", 1, 1026., 58.),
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

    if tiers.key_controls {
        // Key/scale: the clip's document key, cycled as an ordinary undoable
        // edit. The scale highlights rows without ever constraining them -
        // chromatic writing is exactly as free with a key set as without.
        let key_scale = KeyScale::parse(grid.scale);
        let scale_face = match key_scale {
            KeyScale::Chromatic => "Key off",
            KeyScale::Major => "Maj",
            KeyScale::Minor => "Min",
            KeyScale::Dorian => "Dor",
            KeyScale::Pentatonic => "Pent",
        };
        for (key, face, x, width, is_root) in [
            ("notes-scale", scale_face, 1092., 52., false),
            ("notes-scale-root", root_name(grid.root), 1148., 34., true),
        ] {
            let key_owned = key.to_owned();
            let source = clip.clone();
            let (root, next_scale) = if is_root {
                ((grid.root + 1) % 12, grid.scale)
            } else {
                (grid.root, key_scale.next().name())
            };
            toolbar = toolbar.child(
                toolbar_wire(
                    p.control(&key_owned, face, width, key_scale != KeyScale::Chromatic, move |s| {
                        edit(s, &source, selected, |ctl| {
                            ctl.set_midi_key(&source, root, next_scale)
                        });
                    })
                    .label(if is_root {
                        format!(
                            "Key center {} - cycle one semitone up",
                            root_name(grid.root)
                        )
                    } else {
                        "Scale for row highlighting - cycles chromatic, major, minor, dorian, pentatonic; never constrains editing"
                            .to_owned()
                    }),
                    &key_owned,
                    cursor_key.as_deref() == Some(key_owned.as_str()),
                    p.accent,
                )
                .absolute(x * u, 48. * u),
            );
        }
    }
    // The viewport shows `zoom` bars of `cols` columns each and three
    // octaves of rows; every position below derives from that visible slice
    // while note identity stays in absolute ticks and keys, so scrolling and
    // zooming never rewrite the music.
    let cols = BAR / grid.step;
    let vis_cols = cols * zoom;
    // Vertical budget, computed honestly in both directions instead of
    // independent magic numbers that collided under compression. Top-down:
    // the nav row ends at 76 and the beat ruler needs its 22-point band
    // directly below — except in the cramped tier, where ruler labels yield
    // with the rest of the secondary chrome and only the grid's painted bar
    // lines keep the beat layout. Bottom-up: the strip's upper row (row A)
    // sits 36 points above its baseline, and the velocity lane ends just
    // above it — never inside it, the compact overlap QA-ROLL-56 showed.
    let top = if cramped { 80. * u } else { 102. * u };
    let rows = visible_rows(s);
    let strip_y = if compact { h - 38. * u } else { h - 43. * u };
    let row_a_top = strip_y - 36. * u;
    let full_lane_h = if cramped {
        0.
    } else if compact {
        30. * u
    } else {
        46. * u
    };
    // The lane renders only when the grid keeps at least floor-height rows
    // beneath it; otherwise it yields first, the same progressive order in
    // which cramped already drops the secondary chrome.
    let lane_visible = full_lane_h > 0.
        && row_a_top - 4. * u - full_lane_h - 2. * u - top >= f32::from(rows) * 2. * u;
    let lane_h = if lane_visible { full_lane_h } else { 0. };
    let lane_bottom = row_a_top - 4. * u;
    let lane_y = lane_bottom - lane_h;
    let grid_bottom = if cramped {
        h - 8. * u
    } else if lane_visible {
        lane_y - 2. * u
    } else {
        row_a_top - 2. * u
    };
    let row_h = ((grid_bottom - top) / f32::from(rows)).max(2. * u);
    let cell_w = (w - 84. * u) / vis_cols as f32;
    let left = 68. * u;
    let mut hits = vec![None; rows as usize * vis_cols as usize];
    let mut tails = vec![false; hits.len()];
    let mut attacks = Vec::new();
    let base = bar * BAR;
    let span = zoom * BAR;
    let velocity = s.notes.new_velocity.unwrap_or(96);
    let ghost = s
        .notes
        .drag
        .as_ref()
        .filter(|drag| drag.source.upgrade().is_some_and(|c| Arc::ptr_eq(&c, clip)));
    let create = s
        .notes
        .create
        .as_ref()
        .filter(|c| c.matches(clip, (bar, zoom)));
    // Bin attacks only for hit testing. Never snap an imported onset, change
    // note order, or split a note that sustains across a bar line.
    for (index, n) in grid.notes.iter().enumerate() {
        if !(low..low + rows).contains(&n.key) {
            continue;
        }
        let offset = (n.key - low) as i64 * vis_cols;
        let relative = n.start - base;
        if (0..span).contains(&relative) {
            attacks.push((index, (relative / grid.step) as usize, n.velocity));
            let hit = &mut hits[(offset + relative / grid.step) as usize];
            if *hit != selected || hit.is_none() {
                *hit = Some(index);
            }
        }
        for col in 0..vis_cols {
            if relative < col * grid.step && relative + n.duration > col * grid.step {
                tails[(offset + col) as usize] = true;
            }
        }
    }
    let active_cell = selected
        .and_then(|i| grid.notes.get(i))
        .filter(|note| (low..low + rows).contains(&note.key))
        .filter(|note| (base..base + span).contains(&note.start))
        .map(|note| note_cell_key(id, note.key, note.start, base, grid.step));
    let mut note_grid = el()
        .key("notes-grid")
        .role("grid")
        .label(format!(
            "Piano roll for {}. Arrow keys move between notes; Enter seeks to the selected note; Delete erases it; K adopts its pitch and velocity for step entry; R repeats it at a beat interval with an optional velocity step; T ratchets it into gated strikes inside its span; P picks the step cursor up at its onset; D adopts its duration as an exact advance and gate pair; N rests the cursor forward by the chosen duration without writing; C chains rests to the next empty step for the configured pitch; B chains back to the previous empty step, never below the audible edge; L loops the selected note's played span; U selects every simultaneous attack of the selection; S strums a gathered set in pitch order by a signed interval; A accents every nth attack of the set.{}{}",
            clip.name(),
            match KeyScale::parse(grid.scale) {
                KeyScale::Chromatic => String::new(),
                scale => format!(
                    " Rows are highlighted in {} {}; highlighting never constrains chromatic editing.",
                    root_name(grid.root),
                    scale.name()
                ),
            },
            if s.notes.unison.is_empty() {
                String::new()
            } else {
                format!(
                    " {} simultaneous attacks selected.",
                    s.notes.unison_selection().len()
                )
            }
        ))
        .row_count(rows as usize)
        .column_count(vis_cols as usize)
        .focusable(true)
        .focus_ring(2., -2., p.accent)
        .on_key(grid_key)
        // Wheel contract mirrors the arrangement: Ctrl wheel zooms, plain
        // wheel scrolls keys, Shift or horizontal wheel scrolls bars.
        // Horizontal scrolling stays bar-granular — the grid's bar lines
        // never drift out of column alignment — while keys pan smoothly.
        .on_wheel(move |s: &mut Studio, ev, tx| {
            if ev.cancelled {
                return false;
            }
            let Some(clip) = current(s).cloned() else {
                return false;
            };
            let Ok(grid) = Controller::midi_grid(&clip) else {
                return false;
            };
            let vp = viewport(s, &clip, &grid);
            let mut next = vp;
            let precise = ev.ticks.is_none();
            if (ev.mods.ctrl || ev.mods.cmd) && ev.dy != 0. {
                s.notes.wheel_zoom += ev.ticks.unwrap_or(ev.dy / 40.);
                let steps = (s.notes.wheel_zoom / 3.).trunc() as i32;
                if steps == 0 {
                    return true;
                }
                s.notes.wheel_zoom -= steps as f32 * 3.;
                let i = ZOOMS.iter().position(|&z| z == vp.zoom).unwrap_or(2) as i32;
                next.zoom = ZOOMS[(i - steps).clamp(0, 3) as usize];
            } else if ev.mods.shift || ev.dx.abs() > ev.dy.abs() {
                let delta = if ev.dx != 0. { ev.dx } else { ev.dy };
                s.notes.wheel_bars += if precise {
                    delta / (cell_w * cols as f32)
                } else {
                    delta / 3.
                };
                let bars = s.notes.wheel_bars.trunc() as i64;
                if bars == 0 {
                    return true;
                }
                s.notes.wheel_bars -= bars as f32;
                next.bar -= bars;
            } else {
                s.notes.wheel_keys += ev.ticks.unwrap_or(ev.dy / row_h);
                let keys = s.notes.wheel_keys.trunc() as i64;
                if keys == 0 {
                    return true;
                }
                s.notes.wheel_keys -= keys as f32;
                next.low =
                    (i64::from(next.low) + keys).clamp(0, i64::from(max_low(rows))) as u8;
            }
            if apply_viewport(s, &clip, &grid, next) {
                tx.instant();
            }
            true
        })
        .size(cell_w * vis_cols as f32, row_h * f32::from(rows))
        .absolute(left, top);
    if let Some(key) = active_cell {
        note_grid = note_grid.active_descendant(key);
    }
    // Beat rulers read absolute bar.beat across the whole viewport. Zoomed
    // out past the width a beat label needs, only bar starts are labelled —
    // the bar lines below keep the subdivision readable without overlap.
    let beat_w = cell_w * (cols / 4) as f32;
    for col in 0..vis_cols {
        let x = left + cell_w * col as f32;
        let in_bar = col % cols;
        let bar_start = in_bar == 0;
        let beat = col % (cols / 4) == 0;
        if beat && (beat_w >= 40. * u || bar_start) && !cramped {
            panel = panel.child(
                p.label(
                    format!("{}.{}", bar + col / cols + 1, 1 + in_bar / (cols / 4)),
                    12.,
                    650.,
                    p.accent,
                )
                .absolute(x + 3., top - 22. * u),
            );
        }
        for row in 0..rows {
            let key = low + row;
            if key > 127 {
                continue;
            }
            let y = top + row_h * f32::from(rows - 1 - row);
            let black = matches!(key % 12, 1 | 3 | 6 | 8 | 10);
            if col == 0 {
                // Beside the pitch name, the degree the row sounds as in
                // the clip's key: plain numerals for scale members,
                // sharpened or flattened degrees for accidentals, and the
                // tonic accented so the key center reads at a glance. The
                // pitch itself is never truncated or recolored away, and
                // the label is paint only - hit areas are exactly the
                // cells'.
                let degree = degree_label(grid.root, KeyScale::parse(grid.scale), key);
                let tonic = degree.as_deref() == Some("1");
                let text = match &degree {
                    Some(d) => format!("{} {d}", pitch(key)),
                    None => pitch(key),
                };
                panel = panel.child(
                    p.label(
                        text,
                        12.,
                        650.,
                        if tonic || key.is_multiple_of(12) {
                            p.accent
                        } else {
                            p.dim
                        },
                    )
                    .absolute(19. * u, y + (row_h - 15. * u) / 2.),
                );
            }
            let slot = (i64::from(row) * vis_cols + col) as usize;
            let hit = hits[slot];
            let tick = base + col * grid.step;
            let active = hit.is_some() && hit == selected;
            // Unison membership validates lazily against the live grid by
            // index alone: a strummed set legitimately spans onsets, so only
            // writes that reorder or remove notes drop the stale extras.
            let unisoned = !active
                && hit.is_some_and(|i| s.notes.unison.contains(&i) && grid.notes.get(i).is_some());
            let preview = (ghost.is_some_and(|drag| {
                drag.key == key
                    && drag.start < tick + grid.step
                    && drag.start + drag.duration > tick
            })) || (create
                .is_some_and(|c| c.key == key && (c.span.0..=c.span.1).contains(&(col as usize))));
            let fill = if preview {
                p.dim.mix(p.accent, 0.75)
            } else if active || unisoned {
                // The whole simultaneous set paints as selected: the exact
                // attack group reads as one gesture.
                p.accent
            } else if let Some(i) = hit {
                p.panel
                    .mix(p.accent, 0.38 + f32::from(grid.notes[i].velocity) / 230.)
            } else if tails[slot] {
                p.panel.mix(p.accent, 0.24)
            } else {
                let base_fill = p.panel.mix(
                    p.dim,
                    if bar_start {
                        0.22
                    } else if beat {
                        0.15
                    } else if black {
                        0.
                    } else {
                        0.065
                    },
                );
                // Scale highlighting tints empty rows only - painted notes,
                // previews and the active cell keep their exact colors so the
                // highlight can never disguise content.
                match KeyScale::parse(grid.scale) {
                    KeyScale::Chromatic => base_fill,
                    scale if in_scale(grid.root, scale, key) => base_fill.mix(p.accent, 0.10),
                    _ => base_fill.mix(p.panel, 0.55),
                }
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
                .focus_selected(active || unisoned)
                .row_index(usize::from(row) + 1)
                .column_index(col as usize + 1)
                .label(format!(
                    "{} · tick {tick} · {}",
                    pitch(key),
                    if hit.is_some() {
                        "Select or drag note · Shift-drag to resize"
                    } else {
                        "Add note"
                    }
                ))
                .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                    if current(s).is_none_or(|c| !Arc::ptr_eq(c, &source)) {
                        return;
                    }
                    s.notes.window = Some(vp);
                    if let Some(i) = hit {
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
                            view: (bar, zoom),
                            key,
                            column: col as usize,
                            span: (col as usize, col as usize),
                        });
                    }
                    let Some(mut sketch) = s
                        .notes
                        .create
                        .take()
                        .filter(|c| c.matches(&source, (bar, zoom)) && c.key == key)
                    else {
                        return;
                    };
                    let end =
                        (col + (d.dx / cell_w).round() as i64).clamp(0, vis_cols - 1) as usize;
                    sketch.span = (sketch.column.min(end), sketch.column.max(end));
                    if d.phase == rune::Phase::Up {
                        // A press that never left the click slop belongs to
                        // on_press, which adds the same one-step note.
                        if d.dx.abs() > 4. || d.dy.abs() > 4. {
                            let start = base + sketch.span.0 as i64 * step;
                            let wanted = (sketch.span.1 - sketch.span.0 + 1) as i64 * step;
                            // Columns past the clip end exist whenever the
                            // zoom spans further than the music. A draw that
                            // starts there writes nothing - and says so;
                            // a draw crossing the boundary trims at the end
                            // and says that too. Never a silent skip.
                            let fits = length - start;
                            let same = current(s)
                                .and_then(|c| Controller::midi_grid(c).ok())
                                .is_some_and(|grid| grid.notes.len() == count);
                            if same && fits < 1 {
                                s.notice =
                                    "Nothing written — the draw is outside the clip end".into();
                            } else if same {
                                let duration = wanted.min(fits);
                                let trimmed = wanted > fits;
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
                                if trimmed && s.notice.is_empty() {
                                    s.notice = "Note trimmed at the clip end".into();
                                }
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
                if row_h >= 13. * u {
                    cell = cell
                        .center()
                        .child(p.label(n.velocity.to_string(), 11., 750., p.bg));
                }
                cell = cell.on_drag(move |s: &mut Studio, d, tx| {
                    tx.instant();
                    if d.cancelled() || current(s).is_none_or(|c| !Arc::ptr_eq(c, &source)) {
                        s.notes.drag = None;
                        return;
                    }
                    if d.phase == rune::Phase::Down {
                        s.notes.drag = Some(Drag {
                            source: Arc::downgrade(&source),
                            index: i,
                            start: n.start,
                            duration: n.duration,
                            key,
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
                    if d.press_mods().shift {
                        drag.duration = (n.duration + delta).clamp(1, length - n.start);
                    } else {
                        drag.start = (n.start + delta).clamp(0, length - n.duration);
                        drag.key = key
                            .saturating_add_signed((-d.dy / row_h).round() as i8)
                            .min(127);
                    }
                    if d.phase == rune::Phase::Up {
                        if drag.duration != n.duration {
                            edit(s, &source, Some(i), |ctl| {
                                ctl.resize_note(&source, i, drag.duration)
                            });
                        } else if (drag.start, drag.key) != (n.start, key) {
                            edit(s, &source, Some(i), |ctl| {
                                ctl.move_note(&source, i, drag.start, drag.key)
                            });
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
    // The step-entry cursor: a vertical marker at the exact insertion tick
    // plus a ghost of the note Insert would write — pitch row, duration
    // width — so the visible stop at the clip end is apparent before the
    // control even disables.
    let cursor = step_tick(s, clip);
    // The end is inclusive here: the stopped cursor sits exactly on the clip
    // end, and hiding the marker there would erase the visible stop.
    if (base..=base + span).contains(&cursor) {
        let cx =
            ((cursor - base) as f32 / grid.step as f32 * cell_w).min(vis_cols as f32 * cell_w - 2.);
        let height = row_h * f32::from(rows);
        note_grid = note_grid.child(
            el().key("notes-step-cursor")
                .size(1.5, height)
                .fill(p.accent.alpha(0.55))
                .absolute(cx, 0.),
        );
        let duration = s.notes.step_duration.unwrap_or(480);
        let gate = s.notes.step_gate.unwrap_or(StepGate::Full);
        let ghost_duration = gate_ticks(duration, gate).unwrap_or(duration);
        // The ghost only ever promises a write that fits as a whole: a
        // chord with any unwritable tone shows nothing at all, and past the
        // clip end the bare cursor line remains as the visible stop.
        if let Some(tones) = insert_tones(s, grid.bars, cursor) {
            let root = s.notes.step_key.unwrap_or(60);
            for tone in tones {
                let row = tone.wrapping_sub(low);
                if tone < low || row >= rows {
                    continue;
                }
                let gw = (ghost_duration as f32 / grid.step as f32 * cell_w - 2.).max(2.);
                let gy = row_h * f32::from(rows - 1 - row);
                let key = if tone == root {
                    "notes-step-ghost".to_owned()
                } else {
                    format!("notes-step-ghost-{tone}")
                };
                note_grid = note_grid.child(
                    el().key(key)
                        .size(gw, (row_h - 2.).max(2.))
                        .fill(p.accent.alpha(0.28))
                        .absolute(cx + 1., gy + 1.),
                );
            }
        }
    }
    // The repeat preview: while the entry draft parses and the whole batch
    // fits, every copy position shows as a ghost keyed by its copy index -
    // the musician sees exactly where the repeats land before committing.
    // The ratchet preview: while the draft parses, every strike of the
    // subdivision shows as a ghost inside the original note's span - the
    // musician sees the exact attacks and gates before committing.
    if let Some(strikes) = ratchet_preview(s, clip, &grid) {
        for (k, (attack, key, len)) in strikes.iter().enumerate() {
            let row = key.wrapping_sub(low);
            if *key < low || row >= rows {
                continue;
            }
            let in_bars = (base..base + span).contains(attack);
            if !in_bars {
                continue;
            }
            let gx = ((*attack - base) as f32 / grid.step as f32 * cell_w)
                .min(vis_cols as f32 * cell_w - 2.);
            let gw = (*len as f32 / grid.step as f32 * cell_w - 2.).max(2.);
            let gy = row_h * f32::from(rows - 1 - row);
            note_grid = note_grid.child(
                el().key(format!("notes-ratchet-ghost-{}", k + 1))
                    .size(gw, (row_h - 2.).max(2.))
                    .fill(p.accent.alpha(0.28))
                    .absolute(gx + 1., gy + 1.),
            );
        }
    }
    if let Some(copies) = repeat_preview(s, clip, &grid) {
        for (k, (start, key, duration)) in copies.iter().enumerate() {
            let in_bars = (base..base + span).contains(start);
            let row = key.wrapping_sub(low);
            if !in_bars || *key < low || row >= rows {
                continue;
            }
            let gx = ((start - base) as f32 / grid.step as f32 * cell_w)
                .min(vis_cols as f32 * cell_w - 2.);
            let gw = (*duration as f32 / grid.step as f32 * cell_w - 2.).max(2.);
            let gy = row_h * f32::from(rows - 1 - row);
            note_grid = note_grid.child(
                el().key(format!("notes-repeat-ghost-{}", k + 1))
                    .size(gw, (row_h - 2.).max(2.))
                    .fill(p.accent.alpha(0.2))
                    .absolute(gx + 1., gy + 1.),
            );
        }
    }
    panel = panel.child(note_grid);
    // Paint every visible attack in a column together, including chords.
    // The preview lives only in Studio; publish once at pointer-up. The lane
    // hides in the cramped tier, yielding its space to the rows.
    let source = clip.clone();
    let stroke = s
        .notes
        .stroke
        .as_ref()
        .filter(|v| v.matches(clip, (bar, low, zoom)));
    let mut shape = rune::Shape::new();
    for col in 0..vis_cols as usize {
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
    let lane_w = cell_w * vis_cols as f32;
    if lane_visible {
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
                        let col = ((d.x / cell_w) as usize).min(vis_cols as usize - 1);
                        let v = ((1. - d.y / lane_h) * 127.).round().clamp(1., 127.) as u8;
                        let point = (col, v);
                        if d.phase == rune::Phase::Down {
                            s.notes.stroke = Some(Stroke {
                                source: Arc::downgrade(&source),
                                view: (bar, low, zoom),
                                last: point,
                                values: vec![None; vis_cols as usize],
                            });
                        }
                        let Some(mut stroke) = s
                            .notes
                            .stroke
                            .take()
                            .filter(|v| v.matches(&source, (bar, low, zoom)))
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
    let y = strip_y;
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
                            reveal_note(s, &source, start, key);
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
    if !tiers.narrow && !cramped {
        // Step entry: pitch, duration and insert-and-advance read left to
        // right between the note navigation and the velocity cluster, one
        // transport-independent way to write exactly the intended note.
        let step_key = s.notes.step_key.unwrap_or(60);
        let step_duration = s.notes.step_duration.unwrap_or(480);
        let cursor = step_tick(s, clip);
        let fits = step_insert_fits(grid.bars, cursor, step_duration);
        let tones = insert_tones(s, grid.bars, cursor);
        panel = panel.child(
            p.label("Step", 12., 650., p.dim)
                .absolute(176. * u, y - 30. * u),
        );
        for (j, (suffix, face)) in [("down", "\u{2212}"), ("up", "+")].into_iter().enumerate() {
            let key = format!("notes-step-key-{suffix}");
            let enabled = if j == 0 { step_key > 0 } else { step_key < 127 };
            toolbar = toolbar.child(
                toolbar_wire(
                    p.control(&key, face, 28., false, move |s| {
                        let key = s.notes.step_key.unwrap_or(60);
                        s.notes.step_key = Some(if j == 0 {
                            key.saturating_sub(1)
                        } else {
                            (key + 1).min(127)
                        });
                    })
                    .label(format!(
                        "Step pitch {}",
                        if j == 0 {
                            "down one semitone"
                        } else {
                            "up one semitone"
                        }
                    ))
                    .disabled(!enabled),
                    &key,
                    cursor_key.as_deref() == Some(key.as_str()),
                    p.accent,
                )
                .absolute((204. + j as f32 * 62.) * u, y - 36. * u),
            );
        }
        panel = panel.child(
            p.label(pitch(step_key), 12., 700., p.ink)
                .absolute(238. * u, y - 30. * u),
        );
        for (j, suffix) in ["down", "up"].into_iter().enumerate() {
            let key = format!("notes-step-dur-{suffix}");
            let position = GRID_STEPS.iter().position(|&step| step == step_duration);
            let enabled = position.is_some_and(|p| {
                if j == 0 {
                    p + 1 < GRID_STEPS.len()
                } else {
                    p > 0
                }
            });
            let length = position.map_or(step_duration, |p| {
                GRID_STEPS[if j == 0 {
                    (p + 1).min(GRID_STEPS.len() - 1)
                } else {
                    p.saturating_sub(1)
                }]
            });
            toolbar = toolbar.child(
                toolbar_wire(
                    p.control(
                        &key,
                        if j == 0 { "\u{2212}" } else { "+" },
                        28.,
                        false,
                        move |s| {
                            s.notes.step_duration = Some(length);
                        },
                    )
                    .label(format!(
                        "Step duration {} to {length} ticks",
                        if j == 0 { "shorten" } else { "lengthen" }
                    ))
                    .disabled(!enabled),
                    &key,
                    cursor_key.as_deref() == Some(key.as_str()),
                    p.accent,
                )
                .absolute((292. + j as f32 * 128.) * u, y - 36. * u),
            );
        }
        // The readout names the advance musically and states exactly how
        // many ticks the next note sounds after the gate - the two numbers
        // a musician needs to write deliberately. Non-canonical durations
        // fall back to raw ticks; a gate that cannot land on whole ticks
        // says so instead of showing a rounded number.
        let gate_now = s.notes.step_gate.unwrap_or(StepGate::Full);
        let sounding = gate_ticks(step_duration, gate_now);
        let length_text = match (grid_step_label(step_duration), sounding) {
            (Some(musical), Some(exact)) => format!("{musical} \u{b7} {exact}"),
            (Some(musical), None) => format!("{musical} \u{b7} fractional"),
            (None, Some(exact)) => format!("{step_duration} \u{b7} {exact}"),
            (None, None) => format!("{step_duration} \u{b7} fractional"),
        };
        panel = panel.child(
            p.label(length_text, 12., 600., p.dim)
                .absolute(326. * u, y - 30. * u),
        );
        toolbar = toolbar.child(
            toolbar_wire(
                p.control("notes-step-insert", "Insert", 64., false, move |s| {
                    step_insert(s)
                })
                .label(match sounding {
                    Some(exact) => format!(
                        "Insert note at the step cursor and advance - the note sounds exactly {exact} of {step_duration} ticks"
                    ),
                    None => "Step insert unavailable - the gate does not land on whole ticks".to_owned(),
                })
                .disabled(tones.is_none()),
                "notes-step-insert",
                cursor_key.as_deref() == Some("notes-step-insert"),
                p.accent,
            )
            .absolute(448. * u, y - 36. * u),
        );
        toolbar = toolbar.child(
            toolbar_wire(
                p.control("notes-step-back", "Back", 52., false, step_back)
                    .label("Move the step cursor back by the chosen duration, deleting nothing")
                    .disabled(cursor == 0),
                "notes-step-back",
                cursor_key.as_deref() == Some("notes-step-back"),
                p.accent,
            )
            .absolute(516. * u, y - 36. * u),
        );
        let shape = s.notes.chord;
        toolbar = toolbar.child(
            toolbar_wire(
                p.control(
                    "notes-chord",
                    shape.map_or("Off", ChordShape::face),
                    50.,
                    shape.is_some(),
                    move |s| {
                        s.notes.chord = match s.notes.chord {
                            None => Some(ChordShape::Major),
                            Some(ChordShape::Major) => Some(ChordShape::Minor),
                            Some(ChordShape::Minor) => Some(ChordShape::Seventh),
                            Some(ChordShape::Seventh) => None,
                        };
                    },
                )
                .label(match shape {
                    None => "Chord stamp off. Activate for a major triad.".to_owned(),
                    Some(shape) => {
                        format!("Chord stamp {}. Activate for the next shape.", shape.name())
                    }
                }),
                "notes-chord",
                cursor_key.as_deref() == Some("notes-chord"),
                p.accent,
            )
            .absolute(614. * u, y - 36. * u),
        );
        // The selected note's release, exact in both coordinate systems:
        // the grid tick is material time, the timeline tick is arrangement
        // time, and the two differ exactly by clip start and slip. The ms
        // figure is what actually sounds after the clip window cuts the
        // note - partial and inaudible releases say so explicitly. The
        // readout mounts in the strip's free band and yields before it
        // could crowd the velocity cluster.
        if tiers.wide
            && let Some(readout) = selected_release(s, clip, &grid)
        {
            let ms = readout.audible_ms_x10 as f64 / 10.;
            let marker = if readout.inaudible {
                "  inaudible"
            } else if readout.partial {
                "  partial"
            } else {
                ""
            };
            panel = panel.child(
                p.label(
                    format!(
                        "rel {} tl / {} grid  {ms:.1} ms{marker}",
                        readout.timeline_end, readout.grid_end
                    ),
                    12.,
                    600.,
                    if readout.inaudible || readout.partial {
                        p.accent
                    } else {
                        p.dim
                    },
                )
                .absolute(710. * u, y - 30. * u),
            );
        }
        let bar = cursor / BAR + 1;
        let beat = (cursor % BAR) / (BAR / 4) + 1;
        panel = panel.child(
            p.label(
                if fits {
                    format!("at {bar}.{beat}")
                } else {
                    "at clip end".to_owned()
                },
                12.,
                600.,
                if fits { p.dim } else { p.accent },
            )
            .absolute(584. * u, y - 30. * u),
        );
    }
    if tiers.wide
        && let Some(shape) = s.notes.chord
    {
        // The inversion cycle: root position, first, second. The face is
        // the exact inversion, the accessible label names the exact voicing
        // that writes - the pitches the ghost already previews in place.
        // Out-of-range top notes disable nothing here because insert_tones
        // already refuses the whole shape, so control, ghost and model
        // never promise an unwritable voicing.
        let inversion = s.notes.inversion.unwrap_or(0);
        let voiced = inversion_intervals(shape, inversion);
        let key = s.notes.step_key.unwrap_or(60);
        let names: Vec<String> = voicing_tones(s).iter().map(|t| pitch(*t)).collect();
        let face = ["R", "1", "2"][(inversion % 3) as usize];
        toolbar = toolbar.child(
            toolbar_wire(
                p.control("notes-inversion", face, 28., inversion != 0, move |s| {
                    let current = s.notes.inversion.unwrap_or(0);
                    s.notes.inversion = Some((current + 1) % 3);
                })
                .label(format!(
                    "Chord inversion {} - exact voicing {}. Activate for the next inversion.",
                    match inversion {
                        0 => "root position",
                        1 => "first",
                        _ => "second",
                    },
                    names.join(" ")
                )),
                "notes-inversion",
                cursor_key.as_deref() == Some("notes-inversion"),
                p.accent,
            )
            .absolute(940. * u, y - 36. * u),
        );
        if tiers.octave {
            // The octave actions shift the whole voicing one octave each way.
            // The entire move disables when any inverted tone would overflow -
            // the exact boundary still writes - and each label reveals every
            // tone of the resulting voicing, so the musician reads the exact
            // pitches before committing. Duration and dynamics are no part of
            // the move: it touches the voicing offset alone.
            for (key_name, face, shift, x) in [
                ("notes-octave-down", "8v", -12i16, 972.),
                ("notes-octave-up", "8^", 12i16, 1004.),
            ] {
                let octave = s.notes.step_octave.unwrap_or(0);
                let fits = octave_shift_fits(key, shape, inversion, octave, shift);
                let tones: Vec<String> = voiced
                    .iter()
                    .filter_map(|i| {
                        let tone = i32::from(key)
                            + i32::from(octave) * 12
                            + i32::from(*i)
                            + i32::from(shift);
                        (0..=127).contains(&tone).then(|| pitch(tone as u8))
                    })
                    .collect();
                let direction = if shift > 0 { "up" } else { "down" };
                toolbar = toolbar.child(
                toolbar_wire(
                    p.control(key_name, face, 28., false, move |s| {
                        if octave_shift_fits(
                            s.notes.step_key.unwrap_or(60),
                            shape,
                            s.notes.inversion.unwrap_or(0),
                            s.notes.step_octave.unwrap_or(0),
                            shift,
                        ) {
                            let octave = s.notes.step_octave.unwrap_or(0);
                            s.notes.step_octave = Some(octave + shift as i8 / 12);
                        }
                    })
                    .label(if fits {
                        format!(
                            "Octave {direction} - exact voicing {}. Activate to shift the voicing one octave {direction}.",
                            tones.join(" ")
                        )
                    } else {
                        format!(
                            "Octave {direction} - unavailable: a tone of the voicing would pass the pitch {}.",
                            if shift > 0 { "ceiling" } else { "floor" }
                        )
                    })
                    .disabled(!fits),
                    key_name,
                    cursor_key.as_deref() == Some(key_name),
                    p.accent,
                )
                .absolute(x * u, y - 36. * u),
            );
            }
        }
    }
    if tiers.gate {
        // The gate separates how long the written note sounds from how far
        // the cursor advances: the face is the exact fraction of the step
        // the next note will hold, and cycling never touches the advance.
        let gate = s.notes.step_gate.unwrap_or(StepGate::Full);
        toolbar = toolbar.child(
            toolbar_wire(
                p.control("notes-step-gate", gate.face(), 28., gate != StepGate::Full, move |s| {
                    let gate = s.notes.step_gate.unwrap_or(StepGate::Full);
                    s.notes.step_gate = Some(gate.next());
                })
                .label(
                    "Step gate - cycles full, three-quarter, half of the step duration; the advance never changes"
                        .to_owned(),
                ),
                "notes-step-gate",
                cursor_key.as_deref() == Some("notes-step-gate"),
                p.accent,
            )
            .absolute(668. * u, y - 36. * u),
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
        panel = panel.child(
            p.label(
                format!(
                    "#{}    ·    {}    ·    Tick {}    ·    Length {}    ·    Velocity {}",
                    i + 1,
                    pitch(n.key),
                    n.start,
                    n.duration,
                    n.velocity
                ),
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
            for (j, (name, shift, resize, pitch)) in [
                ("Move ‹", -step, 0, 0i8),
                ("Move ›", step, 0, 0),
                ("Length −", 0, -step, 0),
                ("Length +", 0, step, 0),
                ("Pitch −1", 0, 0, -1),
                ("Pitch +1", 0, 0, 1),
                ("Oct −", 0, 0, -12),
                ("Oct +", 0, 0, 12),
            ]
            .into_iter()
            .enumerate()
            {
                let source = clip.clone();
                let start = n.start + shift;
                let duration = (n.duration + resize).clamp(1, grid.bars * BAR - n.start);
                let key = n.key.checked_add_signed(pitch).filter(|&k| k < 128);
                let enabled = key.is_some()
                    && (0..=grid.bars * BAR - n.duration).contains(&start)
                    && (resize == 0 || duration != n.duration);
                let edit_key = format!("notes-edit-{j}");
                toolbar = toolbar.child(
                    toolbar_wire(
                        p.control(&edit_key, name, 72., false, move |s| {
                            if enabled && let Some(key) = key {
                                edit(s, &source, Some(i), |ctl| {
                                    if resize != 0 {
                                        ctl.resize_note(&source, i, duration)
                                    } else {
                                        ctl.move_note(&source, i, start, key)
                                    }
                                });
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
        if tiers.length {
            toolbar = toolbar.child(
                toolbar_wire(
                    p.control(
                        "notes-length",
                        &format!("={}", n.duration),
                        62.,
                        false,
                        |_| {},
                    )
                    .label("Exact length in ticks")
                    .on_press(open_length_entry),
                    "notes-length",
                    cursor_key.as_deref() == Some("notes-length"),
                    p.accent,
                )
                .absolute(690. * u, y),
            );
        }
        if let Some(entry) = &s.notes.length_entry {
            let error = entry.error;
            let t = match s.style {
                super::Style::Precision => Direction::Precision,
                super::Style::Instrument => Direction::Instrument,
                super::Style::Minimal => Direction::Technical,
            }
            .tokens();
            panel = panel.child(
                rune::text_input(&entry.edit, TextStyle::new(11., 600.).mono().lh(14.))
                    .key("notes-length-entry")
                    .label("Exact length in ticks")
                    .single_line()
                    .size(62. * u, 22. * u)
                    .padding(3.0)
                    .color(t.text)
                    .fill(t.background)
                    .radius(3.0)
                    .border(1.0, if error { t.danger } else { t.accent })
                    .focus_ring(2.0, 1.0, if error { t.danger } else { t.text })
                    .help(if error {
                        "Whole ticks inside the clip only. Correct it, or press Escape to cancel."
                    } else {
                        "Type the exact length in ticks and press Enter."
                    })
                    .on_edit(|s: &mut Studio| {
                        &mut s
                            .notes
                            .length_entry
                            .as_mut()
                            .expect("length entry field exists only while editing")
                            .edit
                    })
                    .on_submit(submit_length_entry)
                    .on_focus_change(move |s: &mut Studio, focused, _| {
                        if !focused {
                            s.notes.length_entry = None;
                        }
                    })
                    .on_key_preview(move |s: &mut Studio, event, tx: &mut Tx| {
                        if event.key == rune::Key::Escape {
                            s.notes.length_entry = None;
                            tx.focus("notes-toolbar".to_owned(), false);
                            true
                        } else {
                            false
                        }
                    })
                    .absolute(690. * u, y),
            );
        }
        // Same band and same yield rule as the ratchet release readout.
        if w >= 1100. * u
            && let Some(line) = repeat_velocity_line(s)
        {
            panel = panel.child(
                p.label(line, 11., 550., p.dim)
                    .key("notes-repeat-velocity")
                    .absolute(830. * u, y + 5. * u),
            );
        }
        if let Some(entry) = &s.notes.repeat_entry {
            let error = entry.error;
            let t = match s.style {
                super::Style::Precision => Direction::Precision,
                super::Style::Instrument => Direction::Instrument,
                super::Style::Minimal => Direction::Technical,
            }
            .tokens();
            panel = panel.child(
                rune::text_input(&entry.edit, TextStyle::new(11., 600.).mono().lh(14.))
                    .key("notes-repeat-entry")
                    .label("Repeat count and beat interval")
                    .single_line()
                    .size(120. * u, 22. * u)
                    .padding(3.0)
                    .color(t.text)
                    .fill(t.background)
                    .radius(3.0)
                    .border(1.0, if error { t.danger } else { t.accent })
                    .focus_ring(2.0, 1.0, if error { t.danger } else { t.text })
                    .help(if error {
                        "A count, a beat interval and an optional velocity step, like 3 1 or 2 0.5 -5. Correct it, or press Escape to cancel."
                    } else {
                        "Type the repeat count, the beat interval and an optional velocity step, like 3 1 -5, then Enter. The ghosts show where copies land."
                    })
                    .on_edit(|s: &mut Studio| {
                        &mut s
                            .notes
                            .repeat_entry
                            .as_mut()
                            .expect("repeat entry field exists only while editing")
                            .edit
                    })
                    .on_submit(submit_repeat_entry)
                    .on_focus_change(move |s: &mut Studio, focused, _| {
                        if !focused {
                            s.notes.repeat_entry = None;
                        }
                    })
                    .on_key_preview(move |s: &mut Studio, event, tx: &mut Tx| {
                        if event.key == rune::Key::Escape {
                            s.notes.repeat_entry = None;
                            tx.focus("notes-toolbar".to_owned(), false);
                            true
                        } else {
                            false
                        }
                    })
                    .absolute(690. * u, y),
            );
        }
        // While a ratchet draft parses exactly, the readout names the first
        // and last release the gate would write - the two numbers a legato
        // ratchet makes obvious and a gated one does not.
        // The readout yields below w=1100, where the velocity cluster and
        // the remove button slide into its band - the writes stay exact at
        // every width, the display is what yields.
        if w >= 1100. * u
            && let Some(line) = ratchet_release_line(s)
        {
            panel = panel.child(
                p.label(line, 11., 550., p.dim)
                    .key("notes-ratchet-release")
                    .absolute(830. * u, y + 5. * u),
            );
        }
        if w >= 1100. * u
            && let Some(line) = strum_preview_line(s)
        {
            panel = panel.child(
                p.label(line, 11., 550., p.dim)
                    .key("notes-strum-preview")
                    .absolute(830. * u, y + 5. * u),
            );
        }
        if let Some(entry) = &s.notes.accent_entry {
            let error = entry.error;
            let t = match s.style {
                super::Style::Precision => Direction::Precision,
                super::Style::Instrument => Direction::Instrument,
                super::Style::Minimal => Direction::Technical,
            }
            .tokens();
            panel = panel.child(
                rune::text_input(&entry.edit, TextStyle::new(11., 600.).mono().lh(14.))
                    .key("notes-accent-entry")
                    .label("Accent step count and velocity offset")
                    .single_line()
                    .size(120. * u, 22. * u)
                    .padding(3.0)
                    .color(t.text)
                    .fill(t.background)
                    .radius(3.0)
                    .border(1.0, if error { t.danger } else { t.accent })
                    .focus_ring(2.0, 1.0, if error { t.danger } else { t.text })
                    .help(if error {
                        "A step count and signed velocity offset, like 2 -10. Correct it, or press Escape to cancel."
                    } else {
                        "Type the step count and signed velocity offset, then Enter. Simultaneous attacks count as one step and move together."
                    })
                    .on_edit(|s: &mut Studio| {
                        &mut s
                            .notes
                            .accent_entry
                            .as_mut()
                            .expect("accent entry field exists only while editing")
                            .edit
                    })
                    .on_submit(submit_accent_entry)
                    .on_focus_change(move |s: &mut Studio, focused, _| {
                        if !focused {
                            s.notes.accent_entry = None;
                        }
                    })
                    .on_key_preview(move |s: &mut Studio, event, tx: &mut Tx| {
                        if event.key == rune::Key::Escape {
                            s.notes.accent_entry = None;
                            tx.focus("notes-toolbar".to_owned(), false);
                            true
                        } else {
                            false
                        }
                    })
                    .absolute(690. * u, y),
            );
        }
        if let Some(entry) = &s.notes.strum_entry {
            let error = entry.error;
            let t = match s.style {
                super::Style::Precision => Direction::Precision,
                super::Style::Instrument => Direction::Instrument,
                super::Style::Minimal => Direction::Technical,
            }
            .tokens();
            panel = panel.child(
                rune::text_input(&entry.edit, TextStyle::new(11., 600.).mono().lh(14.))
                    .key("notes-strum-entry")
                    .label("Strum tick interval")
                    .single_line()
                    .size(120. * u, 22. * u)
                    .padding(3.0)
                    .color(t.text)
                    .fill(t.background)
                    .radius(3.0)
                    .border(1.0, if error { t.danger } else { t.accent })
                    .focus_ring(2.0, 1.0, if error { t.danger } else { t.text })
                    .help(if error {
                        "A signed whole tick interval like 30 or -15. Correct it, or press Escape to cancel."
                    } else {
                        "Type the signed tick interval, then Enter. The preview names the exact first and last attacks."
                    })
                    .on_edit(|s: &mut Studio| {
                        &mut s
                            .notes
                            .strum_entry
                            .as_mut()
                            .expect("strum entry field exists only while editing")
                            .edit
                    })
                    .on_submit(submit_strum_entry)
                    .on_focus_change(move |s: &mut Studio, focused, _| {
                        if !focused {
                            s.notes.strum_entry = None;
                        }
                    })
                    .on_key_preview(move |s: &mut Studio, event, tx: &mut Tx| {
                        if event.key == rune::Key::Escape {
                            s.notes.strum_entry = None;
                            tx.focus("notes-toolbar".to_owned(), false);
                            true
                        } else {
                            false
                        }
                    })
                    .absolute(690. * u, y),
            );
        }
        if let Some(entry) = &s.notes.ratchet_entry {
            let error = entry.error;
            let t = match s.style {
                super::Style::Precision => Direction::Precision,
                super::Style::Instrument => Direction::Instrument,
                super::Style::Minimal => Direction::Technical,
            }
            .tokens();
            panel = panel.child(
                rune::text_input(&entry.edit, TextStyle::new(11., 600.).mono().lh(14.))
                    .key("notes-ratchet-entry")
                    .label("Ratchet strike count")
                    .single_line()
                    .size(120. * u, 22. * u)
                    .padding(3.0)
                    .color(t.text)
                    .fill(t.background)
                    .radius(3.0)
                    .border(1.0, if error { t.danger } else { t.accent })
                    .focus_ring(2.0, 1.0, if error { t.danger } else { t.text })
                    .help(if error {
                        "A strike count of two or more with an optional gate, like 3 or 16 1/2. Correct it, or press Escape to cancel."
                    } else {
                        "Type the strike count and an optional gate fraction, then Enter. The ghosts show the exact sounding lengths inside the note."
                    })
                    .on_edit(|s: &mut Studio| {
                        &mut s
                            .notes
                            .ratchet_entry
                            .as_mut()
                            .expect("ratchet entry field exists only while editing")
                            .edit
                    })
                    .on_submit(submit_ratchet_entry)
                    .on_focus_change(move |s: &mut Studio, focused, _| {
                        if !focused {
                            s.notes.ratchet_entry = None;
                        }
                    })
                    .on_key_preview(move |s: &mut Studio, event, tx: &mut Tx| {
                        if event.key == rune::Key::Escape {
                            s.notes.ratchet_entry = None;
                            tx.focus("notes-toolbar".to_owned(), false);
                            true
                        } else {
                            false
                        }
                    })
                    .absolute(690. * u, y),
            );
        }
        // The velocity label's slot collides with the exact-length control
        // until w=1162; it yields there rather than printing over the
        // control, and returns once the width fits both.
        if !tiers.narrow && (!tiers.length || w >= 1162. * u) {
            panel = panel.child(
                p.label("Velocity", 12., 600., p.dim)
                    .absolute(w - 406. * u, y + 6. * u),
            );
            for (j, delta) in [-10i8, -1, 1, 10].into_iter().enumerate() {
                let v = n.velocity.saturating_add_signed(delta).clamp(1, 127);
                let source = clip.clone();
                let vel_key = format!("notes-velocity-{delta}");
                toolbar = toolbar.child(
                    toolbar_wire(
                        p.control(&vel_key, &format!("{delta:+}"), 50., false, move |s| {
                            edit(s, &source, Some(i), |ctl| {
                                ctl.set_note_velocity(&source, i, v)
                            });
                        })
                        .label(format!("Selected velocity {delta:+}"))
                        .disabled(v == n.velocity),
                        &vel_key,
                        cursor_key.as_deref() == Some(vel_key.as_str()),
                        p.accent,
                    )
                    .absolute(w - (344. - j as f32 * 56.) * u, y),
                );
            }
        }
    } else if !cramped && !tiers.slim {
        panel = panel.child(
            p.label(
                "Click or drag to add   ·   Drag to move   ·   Shift-drag to resize   ·   Right-click or Delete erases   ·   Drag Vel to paint visible chords",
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
                    if let Some(i) = selected
                        && current(s).is_some_and(|c| Arc::ptr_eq(c, &source))
                    {
                        s.run(|ctl| ctl.remove_note(&source, i));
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
    // The composite wraps the panel rather than nesting inside it, keeping
    // the toolbar controls true tree descendants without re-flowing the
    // editor layout. Ordering is load-bearing in both directions: the
    // composite is the first-painted sibling so hit registration, which
    // follows paint order and prefers the last registration at a point,
    // walks every interactive element of the editor before the composite's
    // focusable (and therefore hit-opaque) empty regions; and because the
    // first-painted toolbar would render invisibly beneath the panel's
    // opaque fill, the background moves to the composite itself - its fill
    // paints beneath all children - while the panel's own fill is
    // overridden transparent in this flow. The early-return flows above
    // keep the panel fill: they nest the toolbar inside the panel, where
    // the fill already paints beneath it.
    el().size(w, h)
        .fill(p.bg)
        .child(toolbar)
        .child(panel.fill(rune::Color::TRANSPARENT))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizzdaw_rune::controller::ratchet_strikes;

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

    fn studio_runtime() -> anyhow::Result<Runtime<Studio>> {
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

    fn cell_key(s: &Studio, key: u8, tick: i64) -> String {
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

    fn key(rt: &mut Runtime<Studio>, key: rune::Key) {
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
                    && *key != "notes-step-cursor"
                    && *key != "notes-step-ghost"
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
        // The fixture clip fits the default four-bar viewport exactly, so
        // bar scrolling only exists once the view is zoomed in.
        rt.click("notes-zoom-in");
        rt.frame(0.016);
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
            window.bar, clicked.bar,
            "same bar: Enter did not re-fire the click"
        );
        assert_eq!(
            window.low + 12,
            clicked.low,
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
    fn viewport_scrolls_zooms_through_sixteen_bars_preserving_gestures() -> anyhow::Result<()> {
        use midly::{
            Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind,
        };
        // A sixteen-bar clip through the real import path, with anchor notes
        // placed so every viewport position has a distinct oracle. SMF ticks
        // map 1:1 at the project PPQ.
        let folder =
            std::env::temp_dir().join(format!("rune-notes-roll-{}", rizz_core::ProjectId::new()));
        std::fs::create_dir(&folder)?;
        let path = folder.join("Song.rizz");
        crate::Controller::create(&path)?;
        let mut s = Studio::new(crate::score::Score::load(&path, true)?);
        let track = s.song.doc().tracks()[0].id();
        let mut events: Vec<(i64, u8, u8, bool)> = Vec::new();
        for (key, start, duration) in [
            (60u8, 0i64, 240i64),      // bar 1 first column: anchor + stroke target
            (62, BAR, 240),            // bar 2 first column: stroke target
            (96, 240, 240),            // bar 1, three octaves up: vertical scroll target
            (64, 12 * BAR, 240),       // bar 13 boundary: cross-bar drag target
            (60, 15 * BAR + 240, 240), // bar 16: end-of-clip verification
        ] {
            events.push((start, key, 100, true));
            events.push((start + duration, key, 0, false));
        }
        events.sort_by_key(|e| e.0);
        let mut smf = Smf::new(Header::new(
            Format::SingleTrack,
            Timing::Metrical((PPQ as u16).into()),
        ));
        let mut prev = 0;
        let mut track_events: Vec<TrackEvent> = events
            .iter()
            .map(|&(tick, key, vel, on)| {
                let delta = ((tick - prev) as u32).into();
                prev = tick;
                TrackEvent {
                    delta,
                    kind: TrackEventKind::Midi {
                        channel: 0.into(),
                        message: if on {
                            MidiMessage::NoteOn {
                                key: key.into(),
                                vel: vel.into(),
                            }
                        } else {
                            MidiMessage::NoteOff {
                                key: key.into(),
                                vel: 0.into(),
                            }
                        },
                    },
                }
            })
            .collect();
        track_events.push(TrackEvent {
            delta: 0u32.into(),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });
        smf.tracks.push(track_events);
        let midi = folder.join("sixteen.mid");
        let mut bytes = vec![];
        smf.write_std(&mut bytes)?;
        std::fs::write(&midi, &bytes)?;
        let imported = s.song.ctl.import_midi(track, &midi)?;
        let index = s.song.doc().tracks()[0]
            .clips()
            .iter()
            .position(|c| c.id() == imported)
            .expect("imported clip");
        s.select_clip(0, index);
        let mut rt = Runtime::new(s, crate::view, (1100., 620.), Env::new(true, 1.));
        rt.frame(0.0);
        rt.frame(0.016);
        let cell = |key: u8, tick: i64| format!("notes-cell-{imported}-{key}-{tick}");
        let window = |rt: &Runtime<Studio>| {
            let clip = rt.state.song.doc().tracks()[0].clips()[index].clone();
            let g = Controller::midi_grid(&clip).expect("midi clip");
            viewport(&rt.state, &clip, &g)
        };
        let grid = |rt: &Runtime<Studio>| {
            Controller::midi_grid(&rt.state.song.doc().tracks()[0].clips()[index])
                .expect("midi clip")
        };
        assert_eq!(grid(&rt).bars, 16, "the import builds a sixteen-bar clip");

        // Canonical opening viewport: four bars and three octaves anchored
        // on the first note. Everything outside the slice is absent.
        let vp = window(&rt);
        assert_eq!((vp.bar, vp.zoom, vp.low), (0, 4, 60), "opening viewport");
        assert!(rt.find(&cell(60, 0)).is_some(), "bar-1 note visible");
        assert!(
            rt.find(&cell(96, 240)).is_none(),
            "three octaves up is outside"
        );
        assert!(rt.find(&cell(64, 12 * BAR)).is_none(), "bar 13 is outside");
        assert_eq!(grid(&rt).notes.len(), 5);

        // Vertical scrolling moves one octave per press without snapping:
        // the high note enters exactly after one octave scroll while the
        // lowest rows leave the slice.
        let rows = visible_rows(&rt.state);
        let mut presses = 0;
        let mut last = window(&rt).low;
        while rt.find(&cell(96, 240)).is_none() && presses < 4 {
            rt.click("notes-up");
            rt.frame(0.016);
            presses += 1;
            let low = window(&rt).low;
            assert_eq!(low, last + 12, "one octave per press");
            last = low;
        }
        assert!(
            rt.find(&cell(96, 240)).is_some() && last + rows > 96,
            "high note scrolled in after {presses} octave presses"
        );
        assert!(rt.find(&cell(60, 0)).is_none(), "lowest row scrolled out");
        for _ in 0..presses {
            rt.click("notes-down");
            rt.frame(0.016);
        }
        assert_eq!(window(&rt).low, 60);
        assert!(rt.find(&cell(60, 0)).is_some(), "scrolling back restores");

        // Zoom steps the visible bars through the canonical powers of two
        // and the grid's column count follows exactly.
        let cells = |rt: &Runtime<Studio>| {
            rt.elements()
                .into_iter()
                .filter(|e| {
                    !e.exiting
                        && e.key
                            .as_deref()
                            .is_some_and(|k| k.starts_with("notes-cell-"))
                })
                .count()
        };
        let rows = visible_rows(&rt.state) as usize;
        let wide = cells(&rt);
        assert_eq!(wide, rows * 64, "four bars at sixteen columns each");
        rt.click("notes-zoom-in");
        rt.frame(0.016);
        assert_eq!(window(&rt).zoom, 2);
        assert_eq!(cells(&rt), rows * 32, "zoom-in halves the columns");
        assert!(rt.find(&cell(64, 12 * BAR)).is_none());
        rt.click("notes-zoom-in");
        rt.click("notes-zoom-out");
        rt.click("notes-zoom-out");
        rt.frame(0.016);
        assert_eq!(window(&rt).zoom, 4, "zoom round-trips through the steps");

        // The wheel contract mirrors the arrangement: Ctrl wheel zooms in
        // place, plain wheel scrolls keys.
        let grid_rect = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("notes-grid"))
            .expect("grid")
            .rect;
        let (gx, gy) = (
            grid_rect[0] + grid_rect[2] / 2.,
            grid_rect[1] + grid_rect[3] / 2.,
        );
        rt.wheel_event(rune::WheelEvent::new(0., 120.).at(gx, gy).mods(rune::Mods {
            ctrl: true,
            ..Default::default()
        }));
        rt.frame(0.016);
        assert_eq!(window(&rt).zoom, 2, "Ctrl wheel zooms in one step");
        rt.wheel_event(
            rune::WheelEvent::new(0., -120.)
                .at(gx, gy)
                .mods(rune::Mods {
                    ctrl: true,
                    ..Default::default()
                }),
        );
        rt.frame(0.016);
        assert_eq!(window(&rt).zoom, 4, "Ctrl wheel back zooms out");
        rt.wheel_event(rune::WheelEvent::new(0., -120.).at(gx, gy));
        rt.frame(0.016);
        assert!(
            window(&rt).low < 60,
            "plain wheel scrolls keys smoothly: low {}",
            window(&rt).low
        );
        rt.wheel_event(rune::WheelEvent::new(0., 120.).at(gx, gy));
        rt.frame(0.016);
        assert_eq!(window(&rt).low, 60, "wheel scrolling reverses exactly");

        // Bar scrolling moves exactly one bar per press and clamps at the
        // end of the clip: bar 12 is the last position showing bar 16.
        for _ in 0..12 {
            rt.click("notes-next-bar");
            rt.frame(0.016);
        }
        assert_eq!(window(&rt).bar, 12, "twelve presses scroll twelve bars");
        assert!(
            rt.find(&cell(60, 15 * BAR + 240)).is_some(),
            "bar 16 visible at the clamped end position"
        );
        let end_cells = cells(&rt);
        rt.click("notes-next-bar");
        rt.frame(0.016);
        assert_eq!(
            (window(&rt).bar, cells(&rt)),
            (12, end_cells),
            "the end of the clip clamps scrolling"
        );

        // Cross-bar move: drag the bar-13 note twenty columns right, across
        // the bar 14 line. The move stays snapped to the grid step.
        let from = rt.find(&cell(64, 12 * BAR)).expect("drag source cell");
        let to = rt
            .find(&cell(64, 12 * BAR + 20 * 240))
            .expect("drag target cell");
        rt.pointer_down(from.0, from.1);
        rt.frame(0.016);
        rt.pointer_move((from.0 + to.0) / 2., from.1);
        rt.frame(0.016);
        rt.pointer_move(to.0, to.1);
        rt.frame(0.016);
        rt.pointer_up(to.0, to.1);
        rt.frame(0.016);
        let moved = grid(&rt)
            .notes
            .iter()
            .find(|n| n.key == 64)
            .copied()
            .expect("the dragged note");
        assert_eq!(
            (moved.start, moved.duration),
            (12 * BAR + 20 * 240, 240),
            "the move crosses the bar line exactly on the grid"
        );
        assert!(rt.state.song.ctl.undo()?, "the move is one undoable edit");
        assert_eq!(
            grid(&rt)
                .notes
                .iter()
                .find(|n| n.key == 64)
                .map(|n| n.start),
            Some(12 * BAR),
            "undo restores the pre-drag position"
        );

        // Keyboard navigation reveals offscreen notes: Home selects the
        // first note and the viewport scrolls back to bar 1 on its own.
        rt.click(&cell(64, 12 * BAR));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Home);
        rt.frame(0.016);
        assert_eq!(
            window(&rt).bar,
            0,
            "Home reveals the first note at bar 1 without a manual scroll"
        );
        // End reveals the last note, jumping the viewport to the final bars.
        key(&mut rt, rune::Key::End);
        rt.frame(0.016);
        let end_vp = window(&rt);
        assert!(
            end_vp.bar + end_vp.zoom >= 16 && end_vp.bar > 0,
            "End reveals bar 16: {end_vp:?}"
        );
        assert!(rt.find(&cell(60, 15 * BAR + 240)).is_some());

        // Velocity strokes paint across bar lines: one sweep over the bar
        // 1/2 boundary retargets the attacks of both bars in one edit.
        key(&mut rt, rune::Key::Home);
        rt.frame(0.016);
        let lane = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("notes-velocity-lane"))
            .expect("velocity lane")
            .rect;
        let vis_cols = 64f32;
        let cw = lane[2] / vis_cols;
        let mid_y = lane[1] + lane[3] * 0.5;
        rt.pointer_down(lane[0] + cw * 0.5, mid_y);
        rt.frame(0.016);
        rt.pointer_move(lane[0] + cw * 8.5, mid_y);
        rt.frame(0.016);
        rt.pointer_move(lane[0] + cw * 17.5, mid_y);
        rt.frame(0.016);
        rt.pointer_up(lane[0] + cw * 17.5, mid_y);
        rt.frame(0.016);
        let velocities: Vec<Option<u8>> = [60u8, 62]
            .iter()
            .map(|k| {
                grid(&rt)
                    .notes
                    .iter()
                    .find(|n| n.key == *k)
                    .map(|n| n.velocity)
            })
            .collect();
        assert!(
            velocities[0] == velocities[1] && velocities[0] != Some(100),
            "one stroke paints both sides of the bar line: {velocities:?}"
        );
        assert!(rt.state.song.ctl.undo()?, "the stroke is one undoable edit");
        assert_eq!(
            grid(&rt)
                .notes
                .iter()
                .find(|n| n.key == 60)
                .map(|n| n.velocity),
            Some(100),
            "undo restores the imported velocity"
        );
        Ok(())
    }

    /// WI-LENGTH-58: the exact-length entry writes the entered ticks exactly,
    /// keeps the onset, and is exactly one undo entry.
    #[test]
    fn exact_length_entry_writes_ticks_preserving_onset_as_one_edit() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        rt.frame(0.0);
        let cells: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|k| k.starts_with("notes-cell-"))
            .collect();
        let cell = cells.first().expect("imported notes").clone();
        rt.click(&cell);
        rt.frame(0.016);
        let (start, before) = {
            let clip = &rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip];
            let grid = Controller::midi_grid(clip)?;
            let i = rt
                .state
                .notes
                .selected
                .as_ref()
                .map(|(_, i)| *i)
                .expect("a selected note");
            (grid.notes[i].start, grid.notes[i].duration)
        };
        assert!(
            rt.find("notes-length").is_some(),
            "exact-length control visible"
        );
        let depth0 = rt.state.song.ctl.undo_stack().undo_len();
        rt.click("notes-length");
        rt.frame(0.016);
        rt.paste("333");
        rt.frame(0.016);
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        let clip = &rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip];
        let grid = Controller::midi_grid(clip)?;
        let written = grid
            .notes
            .iter()
            .find(|n| n.start == start)
            .expect("onset preserved: the note still starts at its original tick");
        assert_eq!(written.duration, 333, "exact entered ticks written");
        assert_ne!(before, 333, "non-vacuous: the duration really changed");
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            depth0 + 1,
            "the write is exactly one undo entry"
        );
        assert!(rt.state.song.ctl.undo()?, "one undo entry");
        let clip = &rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip];
        let grid = Controller::midi_grid(clip)?;
        assert_eq!(
            grid.notes
                .iter()
                .find(|n| n.start == start)
                .map(|n| n.duration),
            Some(before),
            "undo restores the original duration exactly"
        );
        Ok(())
    }

    /// WI-LENGTH-58: an entry that cannot be written exactly as entered -
    /// overflowing the clip end, zero, negative or non-numeric - is rejected
    /// with an explanation and never partially writes.
    #[test]
    fn exact_length_entry_rejects_unwritable_values_without_partial_writes() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        rt.frame(0.0);
        let cells: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|k| k.starts_with("notes-cell-"))
            .collect();
        rt.click(cells.first().unwrap());
        rt.frame(0.016);
        fn snapshot(rt: &Runtime<Studio>) -> Vec<(i64, i64)> {
            let clip = &rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip];
            Controller::midi_grid(clip)
                .expect("midi")
                .notes
                .iter()
                .map(|n| (n.start, n.duration))
                .collect()
        }
        let original = snapshot(&rt);
        let depth0 = rt.state.song.ctl.undo_stack().undo_len();
        let clip_len = {
            let clip = &rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip];
            Controller::midi_grid(clip)?.bars * BAR
        };
        let start = {
            let i = rt
                .state
                .notes
                .selected
                .as_ref()
                .map(|(_, i)| *i)
                .expect("a selected note");
            original[i].0
        };
        for bad in [
            format!("{}", clip_len - start + 1),
            "0".to_owned(),
            "-5".to_owned(),
            "loud".to_owned(),
            "12.5".to_owned(),
        ] {
            rt.click("notes-length");
            rt.frame(0.016);
            key(&mut rt, rune::Key::Command('a'));
            rt.paste(&bad);
            rt.frame(0.016);
            key(&mut rt, rune::Key::Enter);
            rt.frame(0.016);
            assert_eq!(
                snapshot(&rt),
                original,
                "rejected input {bad:?} writes nothing"
            );
            assert!(
                !rt.state.notice.is_empty(),
                "rejected input {bad:?} explains itself"
            );
            key(&mut rt, rune::Key::Escape);
            rt.frame(0.016);
        }
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            depth0,
            "no edit ever committed through rejections"
        );
        // The exact boundary value - ending precisely on the exclusive clip
        // end - is writable, and it is the exact entered shape.
        rt.click("notes-length");
        rt.frame(0.016);
        key(&mut rt, rune::Key::Command('a'));
        rt.paste(format!("{}", clip_len - start).as_str());
        rt.frame(0.016);
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        assert!(
            snapshot(&rt).contains(&(start, clip_len - start)),
            "the exact boundary duration writes exactly"
        );
        Ok(())
    }

    /// The exact-length control owns its band: no text or control prints
    /// over it at any width - the velocity label yields until the width fits
    /// both, then returns.
    #[test]
    fn exact_length_control_band_is_never_printed_over() -> anyhow::Result<()> {
        for (w, velocity_label) in [(1100., false), (1130., false), (1162., true), (1920., true)] {
            let mut rt = studio_runtime_sized(w, 620.)?;
            rt.frame(0.0);
            let cells: Vec<String> = rt
                .elements()
                .into_iter()
                .filter_map(|e| e.key)
                .filter(|k| k.starts_with("notes-cell-"))
                .collect();
            rt.click(cells.first().expect("imported notes"));
            rt.frame(0.016);
            let elements = rt.elements();
            let control = elements
                .iter()
                .find(|e| e.key.as_deref() == Some("notes-length"))
                .expect("length control visible at these widths");
            let [cx, cy, cw, ch] = control.rect;
            for e in elements
                .iter()
                .filter(|e| matches!(e.role, "text" | "button"))
                .filter(|e| e.key.as_deref() != Some("notes-length"))
                .filter(|e| {
                    // Only the row band matters: chrome elsewhere legitimately
                    // shares nothing with it.
                    e.rect[1] < cy + ch && e.rect[1] + e.rect[3] > cy
                })
            {
                let [x, _y, ew, _eh] = e.rect;
                // Control faces are children of the control: they sit inside
                // its rect and are the one allowed overlap.
                let inside = x >= cx && x + ew <= cx + cw;
                assert!(
                    x + ew <= cx + 1. || x >= cx + cw - 1. || inside,
                    "w={w}: {:?} {:?} prints over the exact-length control",
                    e.role,
                    e.key
                );
            }
            // The velocity label text itself: present exactly when the width
            // fits both. Identify it by position - labels carry no keys - at
            // the label slot left of the velocity buttons.
            let label_present = elements.iter().any(|e| {
                e.role == "text"
                    && (e.rect[0] - (w - 406.)).abs() < 2.
                    && (e.rect[1] - 583.).abs() < 30.
            });
            assert_eq!(
                label_present, velocity_label,
                "w={w}: velocity label visibility follows the yield rule"
            );
        }
        Ok(())
    }

    /// WI-LENGTH-58: the exact-length control yields before it ever overlaps
    /// the velocity cluster or escapes the panel - visible at full width and
    /// in the narrow tier where the cluster is gone, hidden in the collision
    /// band 1050..1100 and at slim widths where it would overflow the panel.
    #[test]
    fn exact_length_control_never_overlaps_velocity_or_overflows() -> anyhow::Result<()> {
        for (w, visible) in [
            (1100., true),
            (1075., false),
            (1000., true),
            (900., true),
            (860., true),
            (849., false),
            (820., false),
        ] {
            let mut rt = studio_runtime_sized(w, 620.)?;
            rt.frame(0.0);
            let cells: Vec<String> = rt
                .elements()
                .into_iter()
                .filter_map(|e| e.key)
                .filter(|k| k.starts_with("notes-cell-"))
                .collect();
            rt.click(cells.first().expect("imported notes"));
            rt.frame(0.016);
            let elements = rt.elements();
            let control = elements
                .iter()
                .find(|e| e.key.as_deref() == Some("notes-length"));
            assert_eq!(
                control.is_some(),
                visible,
                "w={w}: exact-length control visibility"
            );
            if let Some(control) = control {
                let [x, _y, cw, _ch] = control.rect;
                assert!(
                    x + cw <= w + 1.,
                    "w={w}: control stays on the panel, ends at {}",
                    x + cw
                );
                for other in elements.iter().filter(|e| {
                    e.role == "button"
                        && e.key
                            .as_deref()
                            .is_some_and(|k| k.starts_with("notes-velocity") || k == "notes-remove")
                }) {
                    let [ox, _oy, ow, _oh] = other.rect;
                    assert!(
                        x + cw <= ox + 1. || ox + ow <= x + 1.,
                        "w={w}: control never overlaps {:?}",
                        other.key
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn compact_heights_keep_positive_rows_and_on_panel_controls() -> anyhow::Result<()> {
        // The dock cap leaves about 209 points at a 910x512 work area and 133
        // at the 640x400 floor: rows must stay positive and every visible
        // control on the panel, whatever the size.
        for (w, h) in [(910., 209.), (640., 133.)] {
            let mut rt = studio_runtime_sized(w, h)?;
            rt.frame(0.0);
            // Select a note so the per-note edit row is visible: worst case.
            let cells: Vec<String> = rt
                .elements()
                .into_iter()
                .filter_map(|e| e.key)
                .filter(|k| k.starts_with("notes-cell-"))
                .collect();
            if let Some(cell) = cells.first() {
                rt.click(cell);
                rt.frame(0.016);
            }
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

    /// QA-ROLL-56 defect 3, generalized: the toolbar model and the rendered
    /// tree must agree at every tier, or roving keyboard navigation either
    /// strands focus on invisible controls or leaves visible ones
    /// unreachable. The full-size consistency test covers 1100x620; this
    /// sweeps the slim, narrow, compact and cramped tier combinations.
    #[test]
    fn toolbar_model_matches_rendered_tree_at_every_tier() -> anyhow::Result<()> {
        for (w, h, tier) in [
            (1100., 620., "full"),
            (1000., 620., "narrow"),
            (740., 520., "slim"),
            (1100., 330., "compact"),
            (740., 330., "slim-compact"),
            (1100., 220., "cramped"),
            (740., 220., "slim-cramped"),
        ] {
            let mut rt = studio_runtime_sized(w, h)?;
            rt.frame(0.0);
            let model: std::collections::BTreeSet<String> = toolbar_model(&rt.state)
                .into_iter()
                .map(|(key, _)| key)
                .collect();
            let tree: std::collections::BTreeSet<String> = rt
                .elements()
                .iter()
                .filter_map(|e| e.key.as_deref())
                .filter(|key| {
                    key.starts_with("notes-")
                        && *key != "notes-toolbar"
                        && *key != "notes-grid"
                        && *key != "notes-editor"
                        && *key != "notes-velocity-lane"
                        && *key != "notes-step-cursor"
                        && *key != "notes-step-ghost"
                        && !key.starts_with("notes-cell-")
                })
                .map(str::to_owned)
                .collect();
            assert_eq!(
                model, tree,
                "{tier}: model and tree agree on the toolbar controls"
            );
        }
        Ok(())
    }

    /// QA-ROLL-56 defect 1: compact layouts clamped the bottom key to the
    /// 36-row ceiling (92), so at 24 visible rows the top row capped at 115
    /// and keys 116..=127 were unreachable by any input. The clamp must
    /// follow the live row count: at 24 rows the bottom key reaches 104,
    /// putting key 127 inside the viewport.
    #[test]
    fn compact_viewport_reaches_all_128_pitches() -> anyhow::Result<()> {
        let mut rt = studio_runtime_sized(1100., 300.)?;
        rt.frame(0.0);
        assert_eq!(
            rt.state.notes.tiers.get().rows,
            24,
            "300pt height is the compact 24-row tier"
        );
        for _ in 0..8 {
            if rt.find("notes-up").is_none() {
                break;
            }
            rt.click("notes-up");
            rt.frame(0.016);
        }
        let vp = rt.state.notes.window.expect("scrolled viewport");
        assert_eq!(
            vp.low, 104,
            "24-row compact clamp: bottom key reaches 127 - 24 + 1"
        );
        assert!(
            vp.low + 24 - 1 == 127,
            "the top visible row is key 127 itself"
        );
        // Positive control at full height: 36 rows clamp at 92 exactly.
        let mut full = studio_runtime()?;
        full.frame(0.0);
        for _ in 0..8 {
            if full.find("notes-up").is_none() {
                break;
            }
            full.click("notes-up");
            full.frame(0.016);
        }
        let vp = full.state.notes.window.expect("scrolled viewport");
        assert_eq!(vp.low, 92, "36-row clamp unchanged");
        Ok(())
    }

    /// QA-ROLL-56 defects 2+3: at slim widths the toolbar model omits
    /// notes-import yet construction still painted it, and notes-new was
    /// relocated to x16 where it collided with the title label. Geometry
    /// must be consistent at every tier: no control overlaps another keyed
    /// surface, the velocity strip never paints over the velocity lane, and
    /// the ruler band stays clear of the nav row.
    #[test]
    fn slim_layout_geometry_has_no_collisions() -> anyhow::Result<()> {
        for (w, h, tier) in [
            (740., 520., "slim"),
            (860., 330., "compact"),
            (740., 330., "slim-compact"),
        ] {
            let mut rt = studio_runtime_sized(w, h)?;
            rt.frame(0.0);
            let elements = rt.elements();
            let rect = |key: &str| -> Option<(f32, f32, f32, f32)> {
                elements
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key))
                    .map(|e| {
                        let [x, y, w, h] = e.rect;
                        (x, y, w, h)
                    })
            };
            if w < 850. {
                assert!(
                    rect("notes-import").is_none(),
                    "{tier}: slim width omits Import .mid per the toolbar model"
                );
            } else {
                assert!(
                    rect("notes-import").is_some(),
                    "{tier}: full width keeps Import .mid"
                );
            }
            // notes-new stays right-anchored clear of the title zone.
            let (nx, _, _nw, _) = rect("notes-new").expect("notes-new exists");
            assert!(
                nx >= 212.,
                "{tier}: notes-new x {nx} clears the title label zone (~211pt)"
            );
            // Nav row bottom must leave the 22pt ruler band clear above the
            // grid: ruler labels render at grid.top - 22.
            let grid = rect("notes-grid").expect("grid");
            for nav in ["notes-prev-bar", "notes-next-bar", "notes-up", "notes-down"] {
                let (_, ny, _, nh) = rect(nav).unwrap_or((0., 0., 0., 0.));
                if nh == 0.0 {
                    continue;
                }
                assert!(
                    ny + nh <= grid.1 - 20.,
                    "{tier}: {nav} bottom {} must clear the ruler band above grid top {}",
                    ny + nh,
                    grid.1
                );
            }
            // Velocity delta buttons never intersect the velocity lane.
            if let Some((lx, ly, lw, lh)) = rect("notes-velocity-lane") {
                for delta in ["-10", "-1", "1", "10"] {
                    if let Some((bx, by, bw, bh)) = rect(&format!("notes-new-velocity-{delta}")) {
                        let overlap = bx < lx + lw && bx + bw > lx && by < ly + lh && by + bh > ly;
                        assert!(
                            !overlap,
                            "{tier}: velocity button {delta} intersects the velocity lane"
                        );
                    }
                }
            }
        }
        Ok(())
    }
    fn step_runtime() -> anyhow::Result<Runtime<Studio>> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/night-market/Night Market.rizz.json");
        let song = crate::Score::load(&path, true)?;
        Ok(Runtime::new(
            Studio::new(song),
            |s, _: &mut Cx<Studio>| {
                let p = Palette::new(s.style, 1920., 1080., 1.);
                view(s, &p, 1920., 1080.)
            },
            (1920., 1080.),
            Env::new(true, 1.),
        ))
    }

    fn step_grid(s: &Studio) -> rizzdaw_rune::controller::Grid {
        Controller::midi_grid(&s.song.doc().tracks()[s.track].clips()[s.clip]).expect("midi clip")
    }

    fn back_disabled(rt: &mut Runtime<Studio>) -> Option<bool> {
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("notes-step-back"))
            .map(|element| element.disabled)
    }

    /// WI-PICKUP-76: p places the step cursor at the selected note's onset
    /// exactly - no note data changes, no undo entry, focus untouched.
    #[test]
    fn pickup_places_cursor_at_selected_onset_without_writes() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        // Move the cursor well away first: two inserts advance it to 960.
        rt.click("notes-step-insert");
        rt.frame(0.016);
        rt.click("notes-step-insert");
        rt.frame(0.016);
        assert_eq!(rt.state.notes.step_cursor.expect("cursor").1, 960);
        // Select the fixture's first-cell note, which starts at tick 0.
        let cells: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|k| k.starts_with("notes-cell-"))
            .collect();
        rt.click(cells.first().expect("imported notes"));
        rt.frame(0.016);
        let onset = {
            let grid = step_grid(&rt.state);
            let i = rt
                .state
                .notes
                .selected
                .as_ref()
                .map(|(_, i)| *i)
                .expect("a selected note");
            grid.notes[i].start
        };
        let grid_before: Vec<_> = step_grid(&rt.state)
            .notes
            .iter()
            .map(|n| (n.start, n.key, n.duration, n.velocity))
            .collect();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("p".into()));
        assert_eq!(
            rt.state.notes.step_cursor.expect("cursor").1,
            onset,
            "the cursor picks up the selected onset exactly"
        );
        assert_eq!(onset, 0, "non-vacuous: the cursor moved 960 -> onset");
        let grid_after: Vec<_> = step_grid(&rt.state)
            .notes
            .iter()
            .map(|n| (n.start, n.key, n.duration, n.velocity))
            .collect();
        assert_eq!(grid_before, grid_after, "no note data changed");
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "picking up the cursor is not an edit"
        );
        let grid_focused = rt
            .elements()
            .into_iter()
            .any(|e| e.key.as_deref() == Some("notes-grid") && e.focused);
        assert!(grid_focused, "keyboard focus stays exactly where it was");
        Ok(())
    }

    /// WI-PICKUP-76: with no selection - or a selection gone stale - the
    /// key is a quiet no-op and the cursor keeps its position.
    #[test]
    fn pickup_without_selection_or_stale_selection_changes_nothing() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        rt.state.notes.selected = None;
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let cursor_before = rt.state.notes.step_cursor;
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("p".into()));
        assert_eq!(
            rt.state.notes.step_cursor, cursor_before,
            "no selection: cursor untouched"
        );
        // Stale selection: an index past the end of the grid.
        rt.state.notes.selected = rt.state.notes.selected.clone();
        let cells: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|k| k.starts_with("notes-cell-"))
            .collect();
        rt.click(cells.first().expect("cell"));
        rt.frame(0.016);
        let (weak, _) = rt.state.notes.selected.clone().expect("selected");
        rt.state.notes.selected = Some((weak, usize::MAX - 1));
        let cursor_before = rt.state.notes.step_cursor;
        key(&mut rt, rune::Key::Text("p".into()));
        assert_eq!(
            rt.state.notes.step_cursor, cursor_before,
            "stale index: the phantom onset is refused, cursor untouched"
        );
        Ok(())
    }

    /// WI-PICKUP-76: on a long score the pickup reveals the cursor
    /// horizontally - the viewport follows the onset back into view.
    #[test]
    fn pickup_reveals_the_cursor_horizontally_on_long_scores() -> anyhow::Result<()> {
        use midly::{Format, Header, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};
        // A sixteen-bar clip with one anchor note at bar 13, through the
        // real import path.
        let folder =
            std::env::temp_dir().join(format!("rune-notes-pickup-{}", rizz_core::ProjectId::new()));
        std::fs::create_dir(&folder)?;
        let path = folder.join("Song.rizz");
        crate::Controller::create(&path)?;
        let mut s = Studio::new(crate::score::Score::load(&path, true)?);
        let track = s.song.doc().tracks()[0].id();
        let start = 12 * BAR;
        let mut events: Vec<(i64, u8, u8, bool)> = vec![
            (0, 60, 100, true),
            (240, 60, 0, false),
            (start, 64, 100, true),
            (start + 240, 64, 0, false),
        ];
        events.sort_by_key(|e| e.0);
        let mut smf = Smf::new(Header::new(
            Format::SingleTrack,
            Timing::Metrical((PPQ as u16).into()),
        ));
        let mut prev = 0;
        let mut track_events: Vec<TrackEvent> = events
            .iter()
            .map(|&(tick, key, vel, on)| {
                let delta = ((tick - prev) as u32).into();
                prev = tick;
                TrackEvent {
                    delta,
                    kind: TrackEventKind::Midi {
                        channel: 0.into(),
                        message: if on {
                            MidiMessage::NoteOn {
                                key: key.into(),
                                vel: vel.into(),
                            }
                        } else {
                            MidiMessage::NoteOff {
                                key: key.into(),
                                vel: 0.into(),
                            }
                        },
                    },
                }
            })
            .collect();
        track_events.push(TrackEvent {
            delta: 0u32.into(),
            kind: TrackEventKind::Meta(midly::MetaMessage::EndOfTrack),
        });
        smf.tracks.push(track_events);
        let midi = folder.join("sixteen.mid");
        let mut bytes = vec![];
        smf.write_std(&mut bytes)?;
        std::fs::write(&midi, &bytes)?;
        let imported = s.song.ctl.import_midi(track, &midi)?;
        let index = s.song.doc().tracks()[0]
            .clips()
            .iter()
            .position(|c| c.id() == imported)
            .expect("imported clip");
        s.select_clip(0, index);
        let mut rt = Runtime::new(s, crate::view, (1100., 620.), Env::new(true, 1.));
        rt.frame(0.0);
        let window = |rt: &Runtime<Studio>| {
            let clip = rt.state.song.doc().tracks()[0].clips()[index].clone();
            let g = Controller::midi_grid(&clip).expect("midi clip");
            viewport(&rt.state, &clip, &g)
        };
        assert_eq!(window(&rt).bar, 0, "the viewport opens at bar 0");
        // Scroll right until the bar-13 note is visible, select it there.
        while rt
            .find(&format!("notes-cell-{imported}-64-{start}"))
            .is_none()
        {
            rt.click("notes-next-bar");
            rt.frame(0.016);
        }
        rt.click(&format!("notes-cell-{imported}-64-{start}"));
        rt.frame(0.016);
        assert!(
            rt.state.notes.selected.is_some(),
            "the bar-13 note is selected"
        );
        // Scrolling the note offscreen clears the selection by design, so
        // the reveal scenario arrives through paths that move the viewport
        // without a scroll gesture - modeled here by rewriting the window
        // directly, the same state every such path writes.
        let mut vp = window(&rt);
        vp.bar = 0;
        rt.state.notes.window = Some(vp);
        rt.frame(0.016);
        assert_eq!(window(&rt).bar, 0, "the onset is outside the viewport");
        assert!(
            rt.state.notes.selected.is_some(),
            "the selection survives: no scroll gesture cleared it"
        );
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("p".into()));
        assert_eq!(
            rt.state.notes.step_cursor.expect("cursor").1,
            start,
            "the cursor picks up the bar-13 onset"
        );
        let vp = window(&rt);
        let base = vp.bar * BAR;
        assert!(
            (base..base + vp.zoom * BAR).contains(&start),
            "the viewport reveals the cursor horizontally: bar {} zoom {} covers tick {start}",
            vp.bar,
            vp.zoom
        );
        Ok(())
    }

    /// WI-STEPGATE-75: gate fractions land on exact whole ticks for every
    /// canonical step, and non-divisible durations refuse rather than
    /// rounding - fractional ticks never write.
    #[test]
    fn gate_ticks_are_exact_wholes_or_refused() {
        // Every canonical grid step is divisible by four, so all three
        // gates are exact at every step.
        for step in [960i64, 480, 320, 240, 160, 120] {
            assert_eq!(
                gate_ticks(step, StepGate::Half),
                Some(step / 2),
                "half of {step}"
            );
            assert_eq!(
                gate_ticks(step, StepGate::ThreeQuarter),
                Some(step * 3 / 4),
                "three quarters of {step}"
            );
            assert_eq!(gate_ticks(step, StepGate::Full), Some(step), "full {step}");
        }
        // A duration that does not divide refuses instead of rounding.
        assert_eq!(gate_ticks(481, StepGate::Half), None);
        assert_eq!(gate_ticks(482, StepGate::ThreeQuarter), None);
        assert_eq!(gate_ticks(3, StepGate::ThreeQuarter), None);
        // Full is always exact - it is the identity.
        assert_eq!(gate_ticks(481, StepGate::Full), Some(481));
    }

    /// WI-STEPGATE-75: the gate shortens the written note but the cursor
    /// still advances the full step - advance and gate are independent.
    #[test]
    fn step_gate_writes_fraction_notes_and_advances_the_full_step() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        // The default step duration is 480; cycling the gate control once
        // arms three-quarter, twice half, three times full again.
        assert!(rt.find("notes-step-gate").is_some(), "gate control mounted");
        let before = step_grid(&rt.state).notes.len();
        // Three-quarter gate: note is 360 ticks, cursor advances 480.
        rt.click("notes-step-gate");
        rt.frame(0.016);
        rt.click("notes-step-insert");
        rt.frame(0.016);
        // Half gate: note is 240 ticks at the advanced position.
        rt.click("notes-step-gate");
        rt.frame(0.016);
        rt.click("notes-step-insert");
        rt.frame(0.016);
        // Third click returns to full: note is 480 again.
        rt.click("notes-step-gate");
        rt.frame(0.016);
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        let added = &grid.notes[before..];
        assert_eq!(added.len(), 3, "three inserts write three notes");
        assert!(
            added
                .iter()
                .any(|n| n.start == 0 && n.duration == 360 && n.velocity == 96),
            "three quarters of 480 exactly, chosen velocity retained: {added:?}"
        );
        assert!(
            added.iter().any(|n| n.start == 480 && n.duration == 240),
            "the second note starts where the cursor advanced - the full step, not the gate - and holds half of 480: {added:?}"
        );
        assert!(
            added.iter().any(|n| n.start == 960 && n.duration == 480),
            "the cycle returns to full gate at the third position: {added:?}"
        );
        assert_eq!(
            rt.state.notes.step_cursor.expect("cursor").1,
            1440,
            "three full-step advances regardless of the gates written"
        );
        Ok(())
    }

    /// WI-STEPGATE-75: Back stays exactly symmetric with the advance under
    /// any gate - it moves the full step backward, never the gated length.
    #[test]
    fn step_back_stays_symmetric_with_the_full_step_under_gate() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        // Arm half gate and insert twice: cursor at 960.
        rt.click("notes-step-gate");
        rt.frame(0.016);
        rt.click("notes-step-gate");
        rt.frame(0.016);
        rt.click("notes-step-insert");
        rt.frame(0.016);
        rt.click("notes-step-insert");
        rt.frame(0.016);
        assert_eq!(rt.state.notes.step_cursor.expect("cursor").1, 960);
        // One Back moves exactly one full step back, not the 240-tick gate.
        rt.click("notes-step-back");
        rt.frame(0.016);
        assert_eq!(
            rt.state.notes.step_cursor.expect("cursor").1,
            480,
            "Back mirrors the advance, not the gate"
        );
        rt.click("notes-step-back");
        rt.frame(0.016);
        assert_eq!(
            rt.state.notes.step_cursor.expect("cursor").1,
            0,
            "back to the origin"
        );
        assert!(
            back_disabled(&mut rt).expect("back mounted"),
            "Back disables at the origin as before"
        );
        Ok(())
    }

    /// WI-SCALE-61: scale membership is exact for every contract scale -
    /// these are the music-theory tables, never derived from the rendering.
    #[test]
    fn scale_membership_matches_the_theory_tables() {
        // C major: the white keys exactly.
        for (key, member) in [
            (0u8, true),
            (1, false),
            (2, true),
            (3, false),
            (4, true),
            (5, true),
            (6, false),
            (7, true),
            (8, false),
            (9, true),
            (10, false),
            (11, true),
        ] {
            assert_eq!(
                in_scale(0, KeyScale::Major, key),
                member,
                "C major key {key}"
            );
        }
        // A natural minor: A, B, C, D, E, F, G.
        for key in [9u8, 11, 0, 2, 4, 5, 7] {
            assert!(in_scale(9, KeyScale::Minor, key), "A minor contains {key}");
        }
        for key in [1u8, 3, 6, 8, 10] {
            assert!(!in_scale(9, KeyScale::Minor, key), "A minor excludes {key}");
        }
        // D dorian: D, E, F, G, A, B, C.
        for key in [2u8, 4, 5, 7, 9, 11, 0] {
            assert!(
                in_scale(2, KeyScale::Dorian, key),
                "D dorian contains {key}"
            );
        }
        for key in [1u8, 3, 6, 8, 10] {
            assert!(
                !in_scale(2, KeyScale::Dorian, key),
                "D dorian excludes {key}"
            );
        }
        // E pentatonic (major pentatonic per the contract): E, F#, G#, B, C#.
        for key in [4u8, 6, 8, 11, 1] {
            assert!(
                in_scale(4, KeyScale::Pentatonic, key),
                "E pentatonic contains {key}"
            );
        }
        for key in [0u8, 2, 3, 5, 7, 9, 10] {
            assert!(
                !in_scale(4, KeyScale::Pentatonic, key),
                "E pentatonic excludes {key}"
            );
        }
        // Chromatic contains everything; membership is octave-invariant
        // across the whole MIDI range.
        for key in 0..=127u8 {
            assert!(in_scale(0, KeyScale::Chromatic, key));
        }
        for octave in 0..10u8 {
            assert!(in_scale(0, KeyScale::Major, octave * 12), "C in any octave");
            assert!(
                !in_scale(0, KeyScale::Major, octave * 12 + 1),
                "C# never in C major"
            );
        }
    }

    /// WI-SCALE-61: the key/scale controls write the document key as an
    /// ordinary undoable edit, and the highlight never constrains chromatic
    /// editing - out-of-scale notes still write exactly, and the row key
    /// names stay correct.
    #[test]
    fn scale_highlight_writes_document_key_and_never_constrains_editing() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        assert!(
            rt.find("notes-scale").is_some(),
            "scale control mounted in the top band"
        );
        assert!(
            rt.find("notes-scale-root").is_some(),
            "scale root control mounted"
        );
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        let initial = KeyScale::parse(step_grid(&rt.state).scale);
        let initial_root = step_grid(&rt.state).root;
        // One click advances the document scale exactly one cycle step,
        // as one undo entry, without touching the root.
        rt.click("notes-scale");
        rt.frame(0.016);
        assert_eq!(
            KeyScale::parse(step_grid(&rt.state).scale),
            initial.next(),
            "click advances the document scale one step"
        );
        assert_eq!(
            step_grid(&rt.state).root,
            initial_root,
            "root untouched by scale cycling"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before + 1,
            "the key write is exactly one undo entry"
        );
        // Root cycling advances chromatically through the same document edit.
        rt.click("notes-scale-root");
        rt.frame(0.016);
        assert_eq!(
            step_grid(&rt.state).root,
            (initial_root + 1) % 12,
            "root cycles one semitone up"
        );
        assert_eq!(
            KeyScale::parse(step_grid(&rt.state).scale),
            initial.next(),
            "root cycling keeps the scale"
        );
        // Chromatic editing is unconstrained: step-insert writes exactly as
        // before no matter what key the rows highlight.
        let before = step_grid(&rt.state).notes.len();
        rt.click("notes-step-insert");
        rt.frame(0.016);
        assert_eq!(
            step_grid(&rt.state).notes.len(),
            before + 1,
            "chromatic notes write regardless of the highlight"
        );
        // Cycling fully around returns to the starting scale - the cycle is
        // never destructive.
        for _ in 0..4 {
            rt.click("notes-scale");
            rt.frame(0.016);
        }
        assert_eq!(
            KeyScale::parse(step_grid(&rt.state).scale),
            initial,
            "five clicks complete the cycle"
        );
        // The row key names are intact: the cells still carry their pitch
        // names in their labels.
        let named = rt
            .elements()
            .into_iter()
            .filter(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("notes-cell-"))
            })
            .any(|e| e.label.is_some_and(|l| l.starts_with('C')));
        assert!(named, "row key names still render with the highlight armed");
        Ok(())
    }

    /// WI-SCALE-61: key writes are granular document edits - one undo
    /// reverts exactly one click, never a silent batch.
    #[test]
    fn scale_key_writes_undo_one_click_at_a_time() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let initial_root = step_grid(&rt.state).root;
        rt.click("notes-scale-root");
        rt.frame(0.016);
        rt.click("notes-scale-root");
        rt.frame(0.016);
        assert_eq!(
            step_grid(&rt.state).root,
            (initial_root + 2) % 12,
            "two clicks advance two semitones"
        );
        assert!(rt.state.song.ctl.undo()?, "the root click undoes");
        rt.frame(0.016);
        assert_eq!(
            step_grid(&rt.state).root,
            (initial_root + 1) % 12,
            "one undo reverts exactly one semitone click"
        );
        Ok(())
    }

    /// WI-REPEAT-60: pressing r with a note selected opens the repeat entry;
    /// the typed count and beat interval stamp exact copies as one commit.
    #[test]
    fn repeat_entry_stamps_exact_copies_as_one_commit() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let cells: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|k| k.starts_with("notes-cell-"))
            .collect();
        rt.click(cells.first().expect("imported notes"));
        rt.frame(0.016);
        let (start, key0, duration, velocity) = {
            let grid = step_grid(&rt.state);
            let i = rt
                .state
                .notes
                .selected
                .as_ref()
                .map(|(_, i)| *i)
                .expect("a selected note");
            let n = grid.notes[i];
            (n.start, n.key, n.duration, n.velocity)
        };
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("r".into()));
        rt.frame(0.016);
        assert!(
            rt.find("notes-repeat-entry").is_some(),
            "the repeat entry opens"
        );
        rt.paste("3 1");
        rt.frame(0.016);
        // The ghost preview shows every copy position before committing.
        for k in 1..=3usize {
            assert!(
                rt.find(&format!("notes-repeat-ghost-{k}")).is_some(),
                "ghost previews copy {k} before the commit"
            );
        }
        let before = step_grid(&rt.state).notes.len();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        assert_eq!(grid.notes.len(), before + 3, "three copies stamp");
        let beat = BAR / 4;
        for k in 1..=3i64 {
            let expect = start + k * beat;
            assert!(
                grid.notes.iter().any(|n| {
                    n.start == expect
                        && n.key == key0
                        && n.duration == duration
                        && n.velocity == velocity
                }),
                "copy {k} at exactly {expect} with the original shape"
            );
        }
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before + 1,
            "the whole repeat is exactly one undo entry"
        );
        assert!(
            rt.find("notes-repeat-ghost-1").is_none(),
            "the preview clears after the commit"
        );
        assert!(rt.state.song.ctl.undo()?, "undo applies");
        assert_eq!(
            step_grid(&rt.state).notes.len(),
            before,
            "one undo reverts every copy at once"
        );
        Ok(())
    }

    /// WI-REPEAT-60: a repeat that would cross the clip end is rejected
    /// whole with an explanation - never a partial batch - and malformed
    /// input explains the format without writing anything.
    #[test]
    fn repeat_entry_rejects_overflow_and_bad_input() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let cells: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|k| k.starts_with("notes-cell-"))
            .collect();
        rt.click(cells.first().expect("imported notes"));
        rt.frame(0.016);
        let original: Vec<(i64, u8)> = step_grid(&rt.state)
            .notes
            .iter()
            .map(|n| (n.start, n.key))
            .collect();
        let len = step_grid(&rt.state).bars * BAR;
        let beat = BAR / 4;
        let over = len / beat + 2;
        for (input, why) in [
            (format!("{over} 1"), "overflow past the clip end"),
            ("x".to_owned(), "non-numeric"),
            ("0 1".to_owned(), "zero count"),
            ("1 0".to_owned(), "zero interval"),
            ("2 0.001".to_owned(), "interval below one tick"),
        ] {
            rt.update(|_, tx| tx.focus("notes-grid", true));
            rt.frame(0.016);
            key(&mut rt, rune::Key::Text("r".into()));
            rt.frame(0.016);
            rt.paste(&input);
            rt.frame(0.016);
            key(&mut rt, rune::Key::Enter);
            rt.frame(0.016);
            let now: Vec<(i64, u8)> = step_grid(&rt.state)
                .notes
                .iter()
                .map(|n| (n.start, n.key))
                .collect();
            assert_eq!(
                now, original,
                "{why}: nothing writes, never a partial batch"
            );
            assert!(
                !rt.state.notice.is_empty(),
                "{why}: the rejection explains itself"
            );
            key(&mut rt, rune::Key::Escape);
            rt.frame(0.016);
        }
        Ok(())
    }

    /// WI-CHORD-59: the chord control cycles off, major, minor, seventh;
    /// while armed the ghost previews every tone and Insert stamps the whole
    /// chord as exactly one undo entry.
    #[test]
    fn chord_stamp_writes_every_tone_as_one_commit() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        assert!(rt.find("notes-chord").is_some(), "chord control mounted");
        // One click arms major: root 60 -> 60, 64, 67.
        rt.click("notes-chord");
        rt.frame(0.016);
        for pitch in [
            "notes-step-ghost",
            "notes-step-ghost-64",
            "notes-step-ghost-67",
        ] {
            assert!(rt.find(pitch).is_some(), "major ghost tone {pitch} visible");
        }
        let before = step_grid(&rt.state).notes.len();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        assert_eq!(
            grid.notes.len(),
            before + 3,
            "a major triad stamps three tones"
        );
        for key in [60u8, 64, 67] {
            assert!(
                grid.notes
                    .iter()
                    .any(|n| n.start == 0 && n.key == key && n.duration == 480 && n.velocity == 96),
                "tone {key} stamped at the cursor with the configured shape"
            );
        }
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before + 1,
            "the whole chord is exactly one undo entry"
        );
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(480),
            "the cursor advances once by the chosen duration, not per tone"
        );
        assert!(rt.state.song.ctl.undo()?, "undo applies");
        assert_eq!(
            step_grid(&rt.state).notes.len(),
            before,
            "one undo reverts the whole chord at once"
        );
        Ok(())
    }

    /// WI-CHORD-59: minor and seventh shapes stamp their exact intervals.
    #[test]
    fn chord_minor_and_seventh_shapes_stamp_exact_intervals() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        // Two clicks arm minor: 0, 3, 7.
        rt.click("notes-chord");
        rt.frame(0.016);
        rt.click("notes-chord");
        rt.frame(0.016);
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        for key in [60u8, 63, 67] {
            assert!(
                grid.notes.iter().any(|n| n.start == 0 && n.key == key),
                "minor tone {key} stamped"
            );
        }
        assert!(
            !grid.notes.iter().any(|n| n.start == 0 && n.key == 70),
            "a minor triad has no seventh tone"
        );
        // Three clicks from off arm seventh: 0, 4, 7, 10.
        rt.click("notes-chord");
        rt.frame(0.016);
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        for key in [60u8, 64, 67, 70] {
            assert!(
                grid.notes.iter().any(|n| n.start == 480 && n.key == key),
                "seventh tone {key} stamped at the advanced cursor"
            );
        }
        // A fourth click disarms: insert writes single notes again.
        rt.click("notes-chord");
        rt.frame(0.016);
        let before = step_grid(&rt.state).notes.len();
        rt.click("notes-step-insert");
        rt.frame(0.016);
        assert_eq!(
            step_grid(&rt.state).notes.len(),
            before + 1,
            "disarmed insert writes a single note again"
        );
        Ok(())
    }

    /// WI-CHORD-59: the whole chord validates before anything writes - a
    /// tone past the pitch ceiling or the clip end rejects the stamp whole,
    /// with an explanation, never a partial chord.
    #[test]
    fn chord_stamp_validates_wholly_before_committing() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        rt.click("notes-chord");
        rt.frame(0.016);
        // Raise the root until the major fifth (root+7) crosses 127: root
        // 121 gives tones 121, 125, 128 - the fifth invalid.
        while rt.state.notes.step_key.unwrap_or(60) < 121 {
            rt.click("notes-step-key-up");
            rt.frame(0.016);
        }
        assert_eq!(rt.state.notes.step_key, Some(121));
        let before = step_grid(&rt.state).notes.len();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        let insert = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("notes-step-insert"))
            .expect("insert mounted");
        assert!(
            insert.disabled,
            "insert disables when the whole chord cannot fit"
        );
        assert!(
            rt.find("notes-step-ghost").is_none(),
            "no ghost promises a chord that cannot write"
        );
        rt.click("notes-step-insert");
        rt.frame(0.016);
        assert_eq!(
            step_grid(&rt.state).notes.len(),
            before,
            "nothing writes - never a partial chord"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "no undo entry for the rejected stamp"
        );
        // Root 120 is the exact boundary: tones 120, 124, 127 all valid.
        rt.click("notes-step-key-down");
        rt.frame(0.016);
        assert_eq!(rt.state.notes.step_key, Some(120));
        let insert = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("notes-step-insert"))
            .expect("insert mounted");
        assert!(
            !insert.disabled,
            "insert enables at the exact pitch boundary"
        );
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        for key in [120u8, 124, 127] {
            assert!(
                grid.notes.iter().any(|n| n.key == key),
                "boundary tone {key} stamped"
            );
        }
        Ok(())
    }

    /// WI-KEEP-72: pressing k with a note selected adopts that note's pitch
    /// and velocity into the step-entry configuration - timing, cursor and
    /// document all untouched.
    #[test]
    fn keep_key_adopts_selected_pitch_and_velocity_into_step_entry() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let cells: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|k| k.starts_with("notes-cell-"))
            .collect();
        rt.click(cells.first().expect("imported notes"));
        rt.frame(0.016);
        let (note_key, note_velocity) = {
            let grid = step_grid(&rt.state);
            let i = rt
                .state
                .notes
                .selected
                .as_ref()
                .map(|(_, i)| *i)
                .expect("a selected note");
            (grid.notes[i].key, grid.notes[i].velocity)
        };
        // Move the step configuration away from the note's values first so
        // the adoption is non-vacuous whichever note the fixture selects.
        rt.click("notes-step-key-down");
        rt.frame(0.016);
        rt.click("notes-new-velocity--10");
        rt.frame(0.016);
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        let cursor_before = rt.state.notes.step_cursor;
        let duration_before = rt.state.notes.step_duration;
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("k".into()));
        assert_eq!(
            rt.state.notes.step_key,
            Some(note_key),
            "k adopts the selected note's pitch exactly"
        );
        assert_eq!(
            rt.state.notes.new_velocity,
            Some(note_velocity),
            "k adopts the selected note's velocity exactly"
        );
        assert_eq!(
            rt.state.notes.step_duration, duration_before,
            "timing retained: the configured duration is untouched"
        );
        assert_eq!(
            rt.state.notes.step_cursor, cursor_before,
            "the clip cursor stays exactly where it was"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "adopting configuration is not an edit"
        );
        // End to end: the next insert writes the adopted pitch and velocity.
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        assert!(
            grid.notes
                .iter()
                .any(|n| n.key == note_key && n.velocity == note_velocity && n.start == 0),
            "the next insert carries the adopted pitch and velocity"
        );
        Ok(())
    }

    /// WI-KEEP-72: with nothing selected the key is a quiet no-op - the
    /// configuration keeps exactly what the musician set.
    #[test]
    fn keep_key_without_selection_changes_nothing() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        rt.state.notes.selected = None;
        rt.click("notes-step-key-up");
        rt.frame(0.016);
        let key_before = rt.state.notes.step_key;
        let velocity_before = rt.state.notes.new_velocity;
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("k".into()));
        assert_eq!(
            rt.state.notes.step_key, key_before,
            "pitch configuration untouched"
        );
        assert_eq!(
            rt.state.notes.new_velocity, velocity_before,
            "velocity configuration untouched"
        );
        Ok(())
    }

    /// WI-STEPBACK-71: the step-back control retreats the cursor by exactly
    /// the chosen duration without deleting anything - pitch, velocity and
    /// the document untouched, undo depth unchanged - and clamps exactly to
    /// the origin instead of going negative.
    #[test]
    fn step_back_retreats_the_cursor_without_deletion_or_edits() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        // At the origin there is nowhere to retreat to: the control either
        // hides or mounts disabled, but never moves the cursor negative.
        assert_eq!(
            rt.state
                .notes
                .step_cursor
                .map(|(_, tick)| tick)
                .unwrap_or(0),
            0,
            "the cursor starts at the origin"
        );
        assert_eq!(
            back_disabled(&mut rt),
            Some(true),
            "back mounts disabled at the origin"
        );
        // Build a phrase: two eighth inserts then a longer third - the
        // cursor lands at 480+480+720=1680 with the dotted eighth configured.
        rt.click("notes-step-insert");
        rt.frame(0.016);
        rt.click("notes-step-insert");
        rt.frame(0.016);
        rt.click("notes-step-dur-up");
        rt.frame(0.016);
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let notes_before = step_grid(&rt.state).notes.len();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        let pitch_before = rt.state.notes.step_key;
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(1680),
            "three inserts advance the cursor by their durations"
        );
        // One back retreats by the chosen duration - 720 - exactly.
        assert_eq!(
            back_disabled(&mut rt),
            Some(false),
            "back is enabled away from the origin"
        );
        rt.click("notes-step-back");
        rt.frame(0.016);
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(960),
            "back retreats by exactly the chosen duration"
        );
        assert_eq!(
            step_grid(&rt.state).notes.len(),
            notes_before,
            "back deletes nothing"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "back is not an edit: undo depth unchanged"
        );
        assert_eq!(
            rt.state.notes.step_key, pitch_before,
            "back preserves the configured pitch"
        );
        // Re-inserting at the retreated position writes there - the whole
        // point of retreating - still exactly one undo entry for the write.
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        assert!(
            grid.notes
                .iter()
                .any(|n| n.start == 960 && n.duration == 720),
            "the re-insert lands at the retreated cursor"
        );
        Ok(())
    }

    /// WI-STEPBACK-71: retreating past the origin clamps exactly to zero
    /// instead of going negative, and the zeroed cursor still inserts at
    /// the clip start.
    #[test]
    fn step_back_clamps_exactly_to_the_origin() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        // One default eighth insert leaves the cursor at 480 with duration
        // 480; a longer configured duration then retreats past the origin.
        rt.click("notes-step-insert");
        rt.frame(0.016);
        rt.click("notes-step-dur-up");
        rt.frame(0.016);
        rt.click("notes-step-dur-up");
        rt.frame(0.016);
        assert_eq!(rt.state.notes.step_duration, Some(960));
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        rt.click("notes-step-back");
        rt.frame(0.016);
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(0),
            "retreating 960 from 480 clamps exactly to the origin"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "the clamped retreat is still not an edit"
        );
        assert_eq!(
            back_disabled(&mut rt),
            Some(true),
            "back disables at the clamped origin"
        );
        Ok(())
    }

    /// WI-STEP-55: the step-entry strip writes exactly the configured pitch,
    /// duration and velocity at the cursor, advances by the written duration,
    /// and every insert is exactly one undo entry — by pointer and keyboard.
    #[test]
    fn step_entry_phrase_inserts_advance_and_undo_exactly() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let before = step_grid(&rt.state).notes.len();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        // The strip is present with its pitch, duration, velocity and insert
        // controls, and the cursor marker is visible in the grid.
        for key in [
            "notes-step-key-down",
            "notes-step-key-up",
            "notes-step-dur-down",
            "notes-step-dur-up",
            "notes-step-insert",
        ] {
            assert!(rt.find(key).is_some(), "strip control {key} mounted");
        }
        assert!(
            rt.find("notes-step-cursor").is_some(),
            "the step cursor is visible in the grid"
        );
        // A pickup-style phrase: eighth, eighth, then a quarter a semitone
        // up — default velocity 96, default pitch 60, default duration 480.
        rt.click("notes-step-insert");
        rt.frame(0.016);
        rt.click("notes-step-insert");
        rt.frame(0.016);
        rt.click("notes-step-dur-up");
        rt.frame(0.016);
        rt.click("notes-step-dur-up");
        rt.frame(0.016);
        rt.click("notes-step-key-up");
        rt.frame(0.016);
        rt.click("notes-new-velocity-10");
        rt.frame(0.016);
        // The third insert goes through the keyboard: the strip controls are
        // roving items of the toolbar composite.
        rt.update(|_, tx| tx.focus("notes-toolbar", true));
        rt.state.notes.toolbar_cursor = Some("notes-step-insert".to_owned());
        rt.frame(0.016);
        key(&mut rt, rune::Key::Enter);
        let grid = step_grid(&rt.state);
        let added = &grid.notes[before..];
        assert_eq!(added.len(), 3, "three inserts write three notes");
        assert!(
            added
                .iter()
                .any(|n| n.start == 0 && n.duration == 480 && n.key == 60 && n.velocity == 96),
            "first eighth at the cursor origin: {added:?}"
        );
        assert!(
            added
                .iter()
                .any(|n| n.start == 480 && n.duration == 480 && n.key == 60),
            "the cursor advanced by the written duration, not the grid step"
        );
        assert!(
            added
                .iter()
                .any(|n| n.start == 960 && n.duration == 960 && n.key == 61 && n.velocity == 106),
            "duration, pitch and velocity controls shape the third note: {added:?}"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before + 3,
            "every insert is exactly one undo entry"
        );
        // Three undos revert the phrase note by note.
        for expect in [2, 1, 0] {
            assert!(rt.state.song.ctl.undo()?, "undo applies");
            let grid = step_grid(&rt.state);
            assert_eq!(grid.notes.len() - before, expect);
        }
        Ok(())
    }

    /// WI-STEP-55: the final insert may end exactly on the clip end, but the
    /// next one is visibly refused — disabled control, explicit readout, no
    /// silent skip and no partial write.
    #[test]
    fn step_entry_stops_visibly_at_clip_end_without_losing_notes() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let before = step_grid(&rt.state).notes.len();
        let len = step_grid(&rt.state).bars * BAR;
        // Quarter notes to the exact end: len / 960 inserts, the last of
        // which ends exactly on the clip end and must still write.
        rt.click("notes-step-dur-up");
        rt.frame(0.016);
        rt.click("notes-step-dur-up");
        rt.frame(0.016);
        let writes = (len / 960) as usize;
        for _ in 0..writes {
            rt.click("notes-step-insert");
            rt.frame(0.016);
        }
        let grid = step_grid(&rt.state);
        assert_eq!(
            grid.notes.len() - before,
            writes,
            "the exact-end final insert is never refused"
        );
        assert!(
            grid.notes.iter().any(|n| n.start + n.duration == len),
            "the last written note ends exactly on the clip end"
        );
        // The next insert is visibly stopped before going out of clip.
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("notes-step-insert") && e.disabled),
            "insert disables at the clip end"
        );
        assert!(
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains("clip end"))),
            "the stop explains itself in the strip"
        );
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("notes-step-cursor") && !e.exiting),
            "the cursor line stays visible as the stop marker"
        );
        assert!(
            rt.elements()
                .iter()
                .all(|e| e.exiting || e.key.as_deref() != Some("notes-step-ghost")),
            "the ghost never promises a write that cannot fit"
        );
        let count = step_grid(&rt.state).notes.len();
        rt.click("notes-step-insert");
        rt.frame(0.016);
        assert_eq!(
            step_grid(&rt.state).notes.len(),
            count,
            "a stopped insert never silently skips or partially writes"
        );
        Ok(())
    }

    /// WI-STEP-55 reopen: step-entered notes persist exactly through save and
    /// project reopen — start, duration, key and velocity.
    #[test]
    fn step_entry_notes_survive_save_and_reopen() -> anyhow::Result<()> {
        use std::fs;
        let original = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/night-market");
        let temp = std::env::temp_dir().join(format!("rune-step-{}", rizz_core::ProjectId::new()));
        fs::create_dir(&temp)?;
        for entry in fs::read_dir(&original)? {
            let entry = entry?;
            if entry.path().is_file() {
                fs::copy(entry.path(), temp.join(entry.file_name()))?;
            }
        }
        let source = temp.join("Night Market.rizz.json");
        let song = crate::Score::load(&source, true)?;
        let mut rt = Runtime::new(
            Studio::new(song),
            |s, _: &mut Cx<Studio>| {
                let p = Palette::new(s.style, 1920., 1080., 1.);
                view(s, &p, 1920., 1080.)
            },
            (1920., 1080.),
            Env::new(true, 1.),
        );
        rt.frame(0.);
        rt.click("notes-step-key-up");
        rt.frame(0.016);
        rt.click("notes-step-insert");
        rt.frame(0.016);
        rt.click("notes-step-dur-up");
        rt.frame(0.016);
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let edited = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].id();
        let saved = temp.join("Stepped.rizz");
        rt.state.song.ctl.save_as_verified(&saved)?;
        drop(rt);
        let reopened = crate::Score::load(&saved, true)?;
        let clip = reopened.doc().tracks()[0]
            .clips()
            .iter()
            .find(|c| c.id() == edited)
            .expect("the edited clip survives reopen");
        let grid = Controller::midi_grid(clip).expect("midi clip");
        assert!(
            grid.notes
                .iter()
                .any(|n| n.start == 0 && n.duration == 480 && n.key == 61 && n.velocity == 96),
            "the first step-entered note persists exactly: {:?}",
            grid.notes
        );
        assert!(
            grid.notes
                .iter()
                .any(|n| n.start == 480 && n.duration == 720 && n.key == 61),
            "the advanced cursor position persists with the note: {:?}",
            grid.notes
        );
        let _ = fs::remove_dir_all(&temp);
        Ok(())
    }

    #[test]
    fn clip_navigation_moves_between_editable_clips_retaining_the_musical_cursor()
    -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        // The default selection is track 0 clip 1, 'Lantern call' — one of
        // the contiguous MIDI clips on Lanterns. The navigation controls
        // mount as roving toolbar items.
        assert_eq!((rt.state.track, rt.state.clip), (0, 1));
        for key in ["notes-clip-prev", "notes-clip-next"] {
            assert!(rt.find(key).is_some(), "clip navigation control {key}");
        }
        // Two step inserts put the musical cursor at tick 960.
        rt.click("notes-step-insert");
        rt.frame(0.016);
        rt.click("notes-step-insert");
        rt.frame(0.016);
        // Navigate to the next editable clip — contiguous on this track.
        rt.click("notes-clip-next");
        rt.frame(0.016);
        assert_eq!(
            (rt.state.track, rt.state.clip),
            (0, 2),
            "next lands on 'Over the roofs'"
        );
        assert!(
            rt.state.notice.contains("Over the roofs"),
            "the notice names the destination: {}",
            rt.state.notice
        );
        assert!(
            rt.state.notice.contains("adjacent"),
            "contiguous clips report no gap: {}",
            rt.state.notice
        );
        // The musical cursor is retained across the jump: the next insert
        // lands at tick 960 of the destination clip, never back at zero.
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        assert!(
            grid.notes
                .iter()
                .any(|n| n.start == 960 && n.duration == 480),
            "the carried cursor writes at 960 in the destination: {:?}",
            grid.notes
        );
        // Navigate back through the keyboard composite: the strip controls
        // are roving items, so Enter activates the cursor item.
        rt.update(|_, tx| tx.focus("notes-toolbar", true));
        rt.state.notes.toolbar_cursor = Some("notes-clip-prev".to_owned());
        rt.frame(0.016);
        key(&mut rt, rune::Key::Enter);
        assert_eq!(
            (rt.state.track, rt.state.clip),
            (0, 1),
            "prev returns to 'Lantern call' through keyboard activation"
        );
        Ok(())
    }

    #[test]
    fn clip_navigation_skips_audio_and_shows_the_gap() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        // Build a mixed track: paste the audio clip 'Sparks' (3840 ticks)
        // from Night bus into the Answer gap between 'Around the corner'
        // (ends 11520) and 'Teahouse' (starts 19200).
        rt.update(|s, _| {
            let audio = s.song.doc().tracks()[1].clips()[0].id();
            let contents = s.song.ctl.copy_clip(audio).expect("copy audio clip");
            let answer = s.song.doc().tracks()[5].id();
            s.song
                .ctl
                .paste_clip(&contents, answer, 11520)
                .expect("the gap fits the audio clip");
            s.select_clip(5, 0);
        });
        rt.frame(0.016);
        assert!(
            rt.find("notes-clip-next").is_some(),
            "navigation mounts on 'Around the corner'"
        );
        rt.click("notes-clip-next");
        rt.frame(0.016);
        let clip = &rt.state.song.doc().tracks()[5].clips()[rt.state.clip];
        assert_eq!(
            clip.name(),
            "Teahouse",
            "navigation skips the pasted audio clip and lands on the next editable MIDI clip"
        );
        assert!(
            rt.state.notice.contains("2 bars"),
            "the jump over empty timeline shows the gap: {}",
            rt.state.notice
        );
        assert!(
            rt.state.notice.contains("audio"),
            "the notice reports the skipped audio clip: {}",
            rt.state.notice
        );
        Ok(())
    }

    #[test]
    fn clip_navigation_stops_visibly_at_track_edges_and_clamps_the_cursor() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        // 'Lights out' is the last editable clip on Lanterns: next disables.
        rt.update(|s, _| s.select_clip(0, 6));
        rt.frame(0.016);
        assert!(
            rt.elements()
                .into_iter()
                .any(|e| e.key.as_deref() == Some("notes-clip-next") && e.disabled),
            "no editable clip after the last one: next disables"
        );
        let count = rt.state.song.ctl.undo_stack().undo_len();
        rt.click("notes-clip-next");
        rt.frame(0.016);
        assert_eq!(
            (rt.state.track, rt.state.clip),
            (0, 6),
            "a disabled jump never moves the selection"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            count,
            "a disabled jump never writes"
        );
        // The carried musical cursor clamps into a shorter destination:
        // 'Lights out' is three bars, so a cursor past its end lands exactly
        // on the visible stop rather than writing outside the music.
        rt.update(|s, _| s.select_clip(0, 5));
        rt.frame(0.016);
        let id = rt.state.song.doc().tracks()[0].clips()[5].id();
        rt.update(|s, _| {
            s.notes.step_cursor = Some((id, 14400));
        });
        rt.frame(0.016);
        rt.click("notes-clip-next");
        rt.frame(0.016);
        assert_eq!((rt.state.track, rt.state.clip), (0, 6));
        let clip = rt.state.song.doc().tracks()[0].clips()[6].clone();
        let len = Controller::midi_grid(&clip).expect("midi").bars * BAR;
        assert_eq!(
            step_tick(&rt.state, &clip),
            len.min(14400),
            "the carried cursor clamps at the destination clip end ({len})"
        );
        assert!(
            rt.elements()
                .into_iter()
                .any(|e| e.key.as_deref() == Some("notes-step-insert") && e.disabled),
            "the clamped cursor sits on the visible stop: insert disabled"
        );
        // And at the first clip, prev disables symmetrically.
        rt.update(|s, _| s.select_clip(0, 0));
        rt.frame(0.016);
        assert!(
            rt.elements()
                .into_iter()
                .any(|e| e.key.as_deref() == Some("notes-clip-prev") && e.disabled),
            "no editable clip before the first one: prev disables"
        );
        Ok(())
    }

    /// WI-GATENAME-83: the selected note's release readout is exact in both
    /// coordinate systems. The fixture oracle: 'Lantern call' starts at
    /// tick 15360 unslipped; its first note (start 240, duration 360) ends
    /// at grid tick 600, timeline tick 15960, and sounds for exactly
    /// 187.5 ms at the fixture's 120 bpm.
    #[test]
    fn release_readout_is_exact_in_grid_and_timeline_coordinates() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        assert!(
            !rt.elements()
                .into_iter()
                .filter_map(|e| e.text)
                .any(|t| t.contains(" tl / ")),
            "nothing selected reads as no release readout"
        );
        rt.click(&cell_key(&rt.state, 64, 240));
        rt.frame(0.016);
        let line = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .find(|t| t.contains(" tl / "))
            .expect("release readout appears with the selection");
        assert!(
            line.contains("rel 15960 tl / 600 grid"),
            "release tick exact in both coordinates: {line}"
        );
        assert!(
            line.contains("187.5 ms"),
            "audible duration exact in ms: {line}"
        );
        assert!(
            !line.contains("partial") && !line.contains("inaudible"),
            "a fully audible note carries no marker: {line}"
        );
        // The readout never overlaps any other text and clears the toolbar's
        // second control row.
        let elements = rt.elements();
        let mine = elements
            .iter()
            .find(|e| e.text.as_deref().is_some_and(|t| t.contains(" tl / ")))
            .expect("release readout element");
        for other in &elements {
            if other.text.is_some() && !std::ptr::eq(other, mine) {
                let overlap = mine.rect[0] < other.rect[0] + other.rect[2]
                    && other.rect[0] < mine.rect[0] + mine.rect[2]
                    && mine.rect[1] < other.rect[1] + other.rect[3]
                    && other.rect[1] < mine.rect[1] + mine.rect[3];
                assert!(
                    !overlap,
                    "release readout {:?} overlaps {:?}",
                    mine.rect,
                    (other.rect, other.text.as_deref())
                );
            }
        }
        Ok(())
    }

    /// WI-LOOPEDGE-87: the L key sets the rehearsal loop to the selected
    /// note's played edges exactly, keeps the note byte-exact and undoes in
    /// one step.
    #[test]
    fn loop_from_note_sets_exact_played_edges_with_one_undo() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let before_range = rt
            .state
            .song
            .doc()
            .loop_range()
            .map(|(a, b)| (a.get(), b.get()));
        let before_enabled = rt.state.song.doc().loop_enabled();
        rt.click(&cell_key(&rt.state, 64, 240));
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        let recipe_before = (
            rt.state.notes.step_duration,
            rt.state.notes.new_velocity,
            rt.state.notes.step_key,
        );
        key(&mut rt, rune::Key::Text("l".into()));
        rt.frame(0.016);
        // The note sits at material 240..600, the clip starts at 15360
        // unslipped: the played edges are exactly 15600..15960.
        assert_eq!(
            rt.state
                .song
                .doc()
                .loop_range()
                .map(|(a, b)| (a.get(), b.get())),
            Some((15600, 15960)),
            "loop follows the played edges exactly"
        );
        assert!(rt.state.song.doc().loop_enabled(), "the loop switches on");
        let notice = rt.state.notice.clone();
        assert!(
            notice.contains("15600") && notice.contains("15960"),
            "the notice names the exact edges: {notice}"
        );
        assert!(
            !notice.contains("part of"),
            "a fully audible note claims no partial coverage: {notice}"
        );
        // The original note is byte-exact: same onset, duration, key,
        // velocity.
        let grid = step_grid(&rt.state);
        let note = grid
            .notes
            .iter()
            .find(|n| n.key == 64 && n.start == 240)
            .expect("the original note survives");
        assert_eq!(note.duration, 360, "duration untouched");
        // The step-entry recipe survives byte-exact: duration, velocity and
        // pitch are not the loop's business.
        assert_eq!(
            (
                rt.state.notes.step_duration,
                rt.state.notes.new_velocity,
                rt.state.notes.step_key,
            ),
            recipe_before,
            "the step-entry recipe is preserved"
        );
        // Exactly one undo entry, and undoing once restores the unlooped
        // document state.
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before + 1,
            "exactly one undo entry"
        );
        rt.state.song.ctl.undo()?;
        rt.frame(0.016);
        assert_eq!(
            rt.state
                .song
                .doc()
                .loop_range()
                .map(|(a, b)| (a.get(), b.get())),
            before_range,
            "one undo restores the prior range exactly"
        );
        assert_eq!(rt.state.song.doc().loop_enabled(), before_enabled);
        Ok(())
    }

    /// WI-LOOPEDGE-87: a note hidden entirely outside the clip window is
    /// rejected - the key is consumed by the refusal and never falls through
    /// to the global loop toggle.
    #[test]
    fn loop_from_note_rejects_hidden_notes_without_toggling() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let before_range = rt
            .state
            .song
            .doc()
            .loop_range()
            .map(|(a, b)| (a.get(), b.get()));
        let before_enabled = rt.state.song.doc().loop_enabled();
        let id = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].id();
        rt.state
            .song
            .ctl
            .trim_clip(id, rizz_core::edit::TrimEdge::End, -1920)?;
        rt.state.song.ctl.slip_clip(id, 960)?;
        rt.frame(0.016);
        // The note at material 240..600 now lies entirely before the window
        // [960, ...): nothing of it plays.
        rt.click(&cell_key(&rt.state, 64, 240));
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Text("l".into()));
        rt.frame(0.016);
        assert_eq!(
            rt.state
                .song
                .doc()
                .loop_range()
                .map(|(a, b)| (a.get(), b.get())),
            before_range,
            "no loop is written"
        );
        assert_eq!(
            rt.state.song.doc().loop_enabled(),
            before_enabled,
            "the refusal never falls through to the toggle"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "a rejection writes no undo entry"
        );
        let notice = rt.state.notice.clone();
        assert!(
            notice.contains("hidden") || notice.contains("No loop"),
            "the refusal explains itself: {notice}"
        );
        Ok(())
    }

    /// WI-LOOPEDGE-87: a partially hidden note loops only its audible part,
    /// and the notice shows the covered span against the written one.
    #[test]
    fn loop_from_note_shows_partial_coverage_exactly() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let id = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].id();
        rt.state
            .song
            .ctl
            .trim_clip(id, rizz_core::edit::TrimEdge::End, -1920)?;
        rt.state.song.ctl.slip_clip(id, 480)?;
        rt.frame(0.016);
        // The window is material [480, 13920); the note 240..600 loses its
        // front. Audible material 480..600 sounds at timeline 15360..15480
        // while the written note spans timeline 15120..15480.
        rt.click(&cell_key(&rt.state, 64, 240));
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("l".into()));
        rt.frame(0.016);
        assert_eq!(
            rt.state
                .song
                .doc()
                .loop_range()
                .map(|(a, b)| (a.get(), b.get())),
            Some((15360, 15480)),
            "the loop covers only the audible part exactly"
        );
        assert!(rt.state.song.doc().loop_enabled());
        let notice = rt.state.notice.clone();
        assert!(
            notice.contains("part of"),
            "partial coverage says so: {notice}"
        );
        assert!(
            notice.contains("15360") && notice.contains("15480"),
            "the covered span is named: {notice}"
        );
        assert!(
            notice.contains("15120"),
            "the written onset is named for contrast: {notice}"
        );
        Ok(())
    }

    /// WI-LOOPEDGE-87: with nothing selected the L key is inert on the
    /// Notes page - the global loop toggle is page-gated to Arrange/Edit,
    /// so nothing else owns the key here and no loop write may appear.
    #[test]
    fn loop_key_is_inert_without_a_selection() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        assert!(
            rt.state.notes.selected.is_none(),
            "nothing selected at open"
        );
        let before_range = rt
            .state
            .song
            .doc()
            .loop_range()
            .map(|(a, b)| (a.get(), b.get()));
        let before_enabled = rt.state.song.doc().loop_enabled();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("l".into()));
        rt.frame(0.016);
        assert_eq!(
            rt.state
                .song
                .doc()
                .loop_range()
                .map(|(a, b)| (a.get(), b.get())),
            before_range,
            "no loop write without a selection"
        );
        assert_eq!(rt.state.song.doc().loop_enabled(), before_enabled);
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "no undo entry either"
        );
        Ok(())
    }

    /// WI-UNISON-90: U selects every simultaneous attack of the primary on
    /// the roll, keeps the primary anchored, and paints the whole set as
    /// selected.
    #[test]
    fn unison_selects_all_simultaneous_attacks_exactly() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let clip = current(&rt.state).expect("clip").clone();
        // A controlled chord at tick 4800 plus one foreign attack nearby.
        let occupied: std::collections::BTreeSet<i64> =
            step_grid(&rt.state).notes.iter().map(|n| n.start).collect();
        let onset = (480..4800)
            .step_by(240)
            .find(|t| !occupied.contains(t))
            .expect("a step-aligned onset free of fixture attacks");
        rt.state
            .song
            .ctl
            .insert_notes(&clip, onset, &[60, 64, 67], 240, 90)?;
        let clip = current(&rt.state).expect("clip").clone();
        rt.state
            .song
            .ctl
            .insert_notes(&clip, onset + 240, &[62], 240, 90)?;
        rt.frame(0.016);
        rt.click(&cell_key(&rt.state, 60, onset));
        rt.frame(0.016);
        let primary = rt
            .state
            .notes
            .selected
            .as_ref()
            .map(|(_, i)| *i)
            .expect("primary selected");
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("u".into()));
        rt.frame(0.016);
        // The whole simultaneous set is exactly the three chord tones: the
        // foreign attack at 5040 is never part of it.
        let grid = step_grid(&rt.state);
        let chord_indices: Vec<usize> = grid
            .notes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.start == onset && [60, 64, 67].contains(&n.key))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(chord_indices.len(), 3, "the written chord is exact");
        let selected_set = rt.state.notes.unison_selection();
        assert_eq!(
            selected_set.len(),
            3,
            "exactly the simultaneous attacks are selected: {selected_set:?}"
        );
        for i in &chord_indices {
            assert!(selected_set.contains(i), "index {i} is selected");
        }
        let foreign = grid
            .notes
            .iter()
            .position(|n| n.start == onset + 240 && n.key == 62)
            .expect("foreign note");
        assert!(
            !selected_set.contains(&foreign),
            "the foreign attack is excluded"
        );
        // The primary never moves: the anchor index is byte-exact.
        assert_eq!(
            rt.state.notes.selected.as_ref().map(|(_, i)| *i),
            Some(primary),
            "the original primary is preserved"
        );
        assert!(
            rt.state.notice.contains('3') && rt.state.notice.contains(&onset.to_string()),
            "the notice counts the set and names the onset: {}",
            rt.state.notice
        );
        let label = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("notes-grid"))
            .and_then(|e| e.label)
            .expect("grid label");
        assert!(
            label.contains("3 simultaneous attacks selected"),
            "the grid announces the set: {label}"
        );
        // The whole set paints as selected: extras carry the primary's
        // accent fill exactly, unlike before the press.
        let elements = rt.elements();
        let cell_fill = |key: u8, tick: i64| {
            let wanted = cell_key(&rt.state, key, tick);
            elements
                .iter()
                .find(|e| e.key.as_deref() == Some(wanted.as_str()))
                .map(|e| e.fill)
        };
        let primary_fill = cell_fill(60, onset).expect("primary cell");
        assert_eq!(
            cell_fill(64, onset),
            Some(primary_fill),
            "the simultaneous partner paints selected"
        );
        assert_eq!(
            cell_fill(67, onset),
            Some(primary_fill),
            "the upper partner paints selected"
        );
        assert_ne!(
            cell_fill(62, onset + 240),
            Some(primary_fill),
            "the foreign attack never does"
        );
        Ok(())
    }

    /// WI-UNISON-90: distinct same-key doubles both join the selection, and
    /// simultaneous attacks on rows scrolled offscreen are included.
    #[test]
    fn unison_preserves_doubles_and_offscreen_octaves() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let clip = current(&rt.state).expect("clip").clone();
        // Two distinct doubles: same key, same onset, different durations.
        let occupied: std::collections::BTreeSet<i64> =
            step_grid(&rt.state).notes.iter().map(|n| n.start).collect();
        let onset = (480..4800)
            .step_by(240)
            .find(|t| !occupied.contains(t))
            .expect("a step-aligned onset free of fixture attacks");
        rt.state.song.ctl.insert_note(&clip, onset, 64, 240, 90)?;
        let clip = current(&rt.state).expect("clip").clone();
        rt.state.song.ctl.insert_note(&clip, onset, 64, 480, 70)?;
        // Far above the visible rows: the offscreen octave of the same attack.
        let clip = current(&rt.state).expect("clip").clone();
        rt.state.song.ctl.insert_note(&clip, onset, 100, 240, 90)?;
        rt.frame(0.016);
        rt.click(&cell_key(&rt.state, 64, onset));
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("u".into()));
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        let doubles: Vec<usize> = grid
            .notes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.start == onset && n.key == 64)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(doubles.len(), 2, "both doubles were written");
        let selected_set = rt.state.notes.unison_selection();
        for i in &doubles {
            assert!(
                selected_set.contains(i),
                "distinct double index {i} is preserved in the selection"
            );
        }
        let offscreen = grid
            .notes
            .iter()
            .position(|n| n.start == onset && n.key == 100)
            .expect("offscreen octave written");
        assert!(
            selected_set.contains(&offscreen),
            "the offscreen octave joins the selection"
        );
        assert_eq!(
            selected_set.len(),
            3,
            "exactly the simultaneous attacks, doubles distinct: {selected_set:?}"
        );
        Ok(())
    }

    /// WI-UNISON-90: moving the selection collapses the unison set back to
    /// the single primary, and a lone attack reports itself honestly.
    #[test]
    fn unison_collapses_on_navigation_and_reports_lone_attacks() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let clip = current(&rt.state).expect("clip").clone();
        let occupied: std::collections::BTreeSet<i64> =
            step_grid(&rt.state).notes.iter().map(|n| n.start).collect();
        let onset = (480..4800)
            .step_by(240)
            .find(|t| !occupied.contains(t))
            .expect("a step-aligned onset free of fixture attacks");
        rt.state
            .song
            .ctl
            .insert_notes(&clip, onset, &[60, 64], 240, 90)?;
        rt.frame(0.016);
        rt.click(&cell_key(&rt.state, 60, onset));
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("u".into()));
        rt.frame(0.016);
        assert_eq!(
            rt.state.notes.unison_selection().len(),
            2,
            "the pair is selected"
        );
        key(&mut rt, rune::Key::Right);
        rt.frame(0.016);
        assert_eq!(
            rt.state.notes.unison_selection().len(),
            1,
            "navigation collapses the set back to the primary"
        );
        // A lone attack says so instead of pretending a set.
        rt.click(&cell_key(&rt.state, 64, 240));
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("u".into()));
        rt.frame(0.016);
        assert_eq!(
            rt.state.notes.unison_selection().len(),
            1,
            "a lone attack selects nothing beyond itself"
        );
        assert!(
            rt.state.notice.contains("alone") || rt.state.notice.contains("no simultaneous"),
            "the lone attack is reported honestly: {}",
            rt.state.notice
        );
        Ok(())
    }

    /// WI-STRUM-89 pure math: the pitch-order spread is exact in both
    /// directions, ties break deterministically, and invalid results are
    /// rejected before anything writes.
    #[test]
    fn strum_plan_math_is_exact_in_pitch_order() {
        let notes = vec![
            rizzdaw_rune::controller::Note {
                start: 480,
                duration: 240,
                key: 60,
                velocity: 90,
            },
            rizzdaw_rune::controller::Note {
                start: 480,
                duration: 240,
                key: 64,
                velocity: 90,
            },
            rizzdaw_rune::controller::Note {
                start: 480,
                duration: 240,
                key: 67,
                velocity: 90,
            },
        ];
        let members = vec![0, 1, 2];
        // Ascending pitch order: the lowest anchors, each next voice lands
        // one interval later while its release stays fixed - durations
        // shrink exactly by the shift.
        let plan = strum_plan(&notes, &members, 30, 15360).expect("plan");
        assert_eq!(
            plan,
            vec![(0, 480, 240), (1, 510, 210), (2, 540, 180)],
            "shifts 0/30/60 in pitch order with fixed releases"
        );
        // A negative interval moves the upper voices earlier, lengthening
        // them against the same fixed releases.
        let plan = strum_plan(&notes, &members, -30, 15360).expect("plan");
        assert_eq!(
            plan,
            vec![(0, 480, 240), (1, 450, 270), (2, 420, 300)],
            "negative spread lengthens exactly"
        );
        // Same-key doubles break ties by index, deterministically.
        let notes = vec![
            rizzdaw_rune::controller::Note {
                start: 480,
                duration: 240,
                key: 64,
                velocity: 90,
            },
            rizzdaw_rune::controller::Note {
                start: 480,
                duration: 480,
                key: 64,
                velocity: 70,
            },
        ];
        let plan = strum_plan(&notes, &[0, 1], 30, 15360).expect("plan");
        assert_eq!(
            plan,
            vec![(0, 480, 240), (1, 510, 450)],
            "the lower index anchors, the higher shifts"
        );
        // Zero length: a shift meeting or passing the release is refused
        // before writing.
        let notes = vec![
            rizzdaw_rune::controller::Note {
                start: 480,
                duration: 240,
                key: 60,
                velocity: 90,
            },
            rizzdaw_rune::controller::Note {
                start: 480,
                duration: 240,
                key: 64,
                velocity: 90,
            },
        ];
        assert!(
            strum_plan(&notes, &[0, 1], 240, 15360).is_err(),
            "shift reaching the release refuses"
        );
        // Before zero: negative shifts may never pass the clip origin,
        // while landing exactly on it still writes.
        assert!(
            strum_plan(&notes, &[0, 1], -480, 15360).is_ok(),
            "the upper voice landing exactly on the origin writes"
        );
        assert!(
            strum_plan(&notes, &[0, 1], -490, 15360).is_err(),
            "a negative shift past the origin refuses"
        );
        // Collision: a stationary same-key note in the spread's path refuses.
        let notes = vec![
            rizzdaw_rune::controller::Note {
                start: 480,
                duration: 240,
                key: 60,
                velocity: 90,
            },
            rizzdaw_rune::controller::Note {
                start: 480,
                duration: 240,
                key: 64,
                velocity: 90,
            },
            rizzdaw_rune::controller::Note {
                start: 510,
                duration: 240,
                key: 64,
                velocity: 80,
            },
        ];
        assert!(
            strum_plan(&notes, &[0, 1], 30, 15360).is_err(),
            "the moving span collides with the stationary same-key note"
        );
        // A different key at the same place is no collision at all.
        let notes = vec![
            rizzdaw_rune::controller::Note {
                start: 480,
                duration: 240,
                key: 60,
                velocity: 90,
            },
            rizzdaw_rune::controller::Note {
                start: 480,
                duration: 240,
                key: 64,
                velocity: 90,
            },
            rizzdaw_rune::controller::Note {
                start: 510,
                duration: 240,
                key: 65,
                velocity: 80,
            },
        ];
        assert!(
            strum_plan(&notes, &[0, 1], 30, 15360).is_ok(),
            "other keys never collide"
        );
    }

    /// WI-STRUM-89: the entry spreads the unison selection exactly, keeps
    /// every release fixed, retains the selection across the write and
    /// undoes in one step.
    #[test]
    fn strum_spreads_selection_with_fixed_releases_and_one_undo() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let clip = current(&rt.state).expect("clip").clone();
        // An onset region free of fixture interference at the chord's keys:
        // no same-key span may touch the spread's reach either side.
        let grid = step_grid(&rt.state);
        let onset = (480..4800)
            .step_by(240)
            .find(|&t| {
                grid.notes.iter().all(|n| n.start != t)
                    && [60, 64, 67].iter().all(|&k| {
                        grid.notes.iter().all(|n| {
                            n.key != k || n.start + n.duration <= t - 240 || n.start >= t + 720
                        })
                    })
            })
            .expect("an interference-free onset");
        rt.state
            .song
            .ctl
            .insert_notes(&clip, onset, &[60, 64, 67], 240, 90)?;
        rt.frame(0.016);
        rt.click(&cell_key(&rt.state, 60, onset));
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("u".into()));
        rt.frame(0.016);
        assert_eq!(
            rt.state.notes.unison_selection().len(),
            3,
            "the chord is gathered"
        );
        // Open the strum draft: the entry appears focused.
        key(&mut rt, rune::Key::Text("s".into()));
        rt.frame(0.016);
        rt.paste("30");
        rt.frame(0.016);
        // Both extremes preview exactly before anything writes.
        let preview = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .find(|t| t.contains("first") && t.contains("last"))
            .expect("strum preview line");
        assert!(
            preview.contains(&format!("first C4 at {onset}"))
                && preview.contains(&format!("last G4 at {}", onset + 60)),
            "both extremes exact: {preview}"
        );
        // Nothing has written yet: the onsets are simultaneous still.
        assert!(
            step_grid(&rt.state)
                .notes
                .iter()
                .filter(|n| n.start == onset)
                .count()
                >= 3,
            "preview writes nothing"
        );
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        // The spread is exact: onsets 0/30/60 in pitch order, releases all
        // fixed at onset+240.
        let grid = step_grid(&rt.state);
        for (key, start, duration) in [
            (60u8, onset, 240i64),
            (64, onset + 30, 210),
            (67, onset + 60, 180),
        ] {
            let note = grid
                .notes
                .iter()
                .find(|n| n.key == key && n.start == start)
                .unwrap_or_else(|| panic!("key {key} spread exactly to {start}"));
            assert_eq!(
                note.duration,
                duration,
                "key {key} keeps its release fixed at {}",
                onset + 240
            );
            assert_eq!(note.velocity, 90, "dynamics untouched");
        }
        // The selection survives the write: all three voices remain
        // selected across their new onsets.
        assert_eq!(
            rt.state.notes.unison_selection().len(),
            3,
            "the spread set stays selected"
        );
        // One undo entry, one undo restores the simultaneous chord exactly.
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before + 1,
            "exactly one undo entry"
        );
        rt.state.song.ctl.undo()?;
        rt.frame(0.016);
        assert_eq!(
            step_grid(&rt.state)
                .notes
                .iter()
                .filter(|n| n.start == onset && [60, 64, 67].contains(&n.key))
                .count(),
            3,
            "one undo restores the simultaneous chord"
        );
        Ok(())
    }

    /// WI-STRUM-89: zero lengths and collisions refuse atomically - nothing
    /// writes, the entry reopens with its text intact.
    #[test]
    fn strum_rejects_zero_lengths_and_collisions_atomically() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let clip = current(&rt.state).expect("clip").clone();
        let grid = step_grid(&rt.state);
        let onset = (480..4800)
            .step_by(240)
            .find(|&t| grid.notes.iter().all(|n| n.start != t))
            .expect("a free onset");
        rt.state
            .song
            .ctl
            .insert_notes(&clip, onset, &[60, 64], 240, 90)?;
        rt.frame(0.016);
        rt.click(&cell_key(&rt.state, 60, onset));
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("u".into()));
        rt.frame(0.016);
        let notes_before = step_grid(&rt.state).notes.len();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        // Zero length: 240 reaches the release exactly.
        key(&mut rt, rune::Key::Text("s".into()));
        rt.frame(0.016);
        rt.paste("240");
        rt.frame(0.016);
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        assert_eq!(
            step_grid(&rt.state).notes.len(),
            notes_before,
            "a zero-length refusal writes nothing"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "no undo entry either"
        );
        assert!(
            rt.state.notice.contains("release"),
            "the zero-length refusal names what fails: {}",
            rt.state.notice
        );
        // Malformed input never reaches the controller either, and the
        // entry stays open for correction.
        rt.paste("x");
        rt.frame(0.016);
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        assert_eq!(
            step_grid(&rt.state).notes.len(),
            notes_before,
            "malformed input writes nothing"
        );
        assert!(
            rt.state.notice.contains("signed whole tick interval"),
            "the malformed refusal teaches the format: {}",
            rt.state.notice
        );
        assert!(
            rt.find("notes-strum-entry").is_some(),
            "the entry reopens for correction"
        );
        Ok(())
    }

    /// WI-ACCENT-93 pure math: simultaneous onsets collapse into one
    /// rhythmic step, the nth counting is exact, every voice is retained,
    /// and out-of-range results refuse before writing.
    #[test]
    fn accent_plan_math_collapses_onsets_and_counts_exactly() {
        let notes = vec![
            // Two voices share onset 0 - one rhythmic step, both retained.
            rizzdaw_rune::controller::Note {
                start: 0,
                duration: 240,
                key: 60,
                velocity: 90,
            },
            rizzdaw_rune::controller::Note {
                start: 0,
                duration: 240,
                key: 64,
                velocity: 90,
            },
            rizzdaw_rune::controller::Note {
                start: 240,
                duration: 240,
                key: 67,
                velocity: 90,
            },
            rizzdaw_rune::controller::Note {
                start: 480,
                duration: 240,
                key: 72,
                velocity: 90,
            },
        ];
        let members = vec![0, 1, 2, 3];
        // Every 2nd step: position 2 counting from 1 - the shared onset 0
        // is position 1 exactly once, and only three distinct steps exist.
        let plan = accent_plan(&notes, &members, 2, 20).expect("plan");
        assert_eq!(
            plan,
            vec![(2, 110u8)],
            "position 2 accents, counting the doubled onset once"
        );
        // Every 1st accents every step and retains every voice: the doubled
        // onset contributes both indices.
        let plan = accent_plan(&notes, &members, 1, -30).expect("plan");
        assert_eq!(
            plan,
            vec![(0, 60u8), (1, 60u8), (2, 60u8), (3, 60u8)],
            "every voice of every step moves together"
        );
        // Every 3rd of the three distinct steps accents position 3 alone:
        // onset 480, the fourth index.
        let plan = accent_plan(&notes, &members, 3, 5).expect("plan");
        assert_eq!(plan, vec![(3, 95u8)], "position 3 exactly");
        // A step count beyond the selection accents nothing but is no error.
        let plan = accent_plan(&notes, &members, 9, 5).expect("plan");
        assert!(plan.is_empty(), "no ninth step exists");
        // Out of range in either direction refuses the whole batch.
        assert!(
            accent_plan(&notes, &members, 1, 40).is_err(),
            "90 + 40 passes the ceiling"
        );
        assert!(
            accent_plan(&notes, &members, 1, -95).is_err(),
            "90 - 95 passes the floor"
        );
        // Boundary results exactly on 1 and 127 write.
        assert_eq!(
            accent_plan(&notes, &members, 1, 37).expect("plan")[0].1,
            127,
            "the ceiling itself writes"
        );
        assert_eq!(
            accent_plan(&notes, &members, 1, -89).expect("plan")[0].1,
            1,
            "the floor itself writes"
        );
    }

    /// WI-ACCENT-93: the entry accents every voice of the selected
    /// simultaneous step together - one undo, dynamics exact.
    #[test]
    fn accent_accents_every_voice_of_a_simultaneous_step() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let clip = current(&rt.state).expect("clip").clone();
        let grid = step_grid(&rt.state);
        let onset = (480..4800)
            .step_by(240)
            .find(|&t| grid.notes.iter().all(|n| n.start != t))
            .expect("a free onset");
        rt.state
            .song
            .ctl
            .insert_notes(&clip, onset, &[60, 64, 67], 240, 90)?;
        rt.frame(0.016);
        rt.click(&cell_key(&rt.state, 60, onset));
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("u".into()));
        rt.frame(0.016);
        assert_eq!(rt.state.notes.unison_selection().len(), 3, "gathered");
        // The whole simultaneous set is one rhythmic step: every 1st step
        // accents all three voices together.
        key(&mut rt, rune::Key::Text("a".into()));
        rt.frame(0.016);
        rt.paste("1 15");
        rt.frame(0.016);
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        for key in [60u8, 64, 67] {
            let note = grid
                .notes
                .iter()
                .find(|n| n.key == key && n.start == onset)
                .unwrap_or_else(|| panic!("key {key} present"));
            assert_eq!(note.velocity, 105, "every voice accented exactly");
        }
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before + 1,
            "exactly one undo entry"
        );
        rt.state.song.ctl.undo()?;
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        assert!(
            [60u8, 64, 67].iter().all(|&k| grid
                .notes
                .iter()
                .any(|n| n.key == k && n.start == onset && n.velocity == 90)),
            "one undo restores every voice"
        );
        Ok(())
    }

    /// WI-ACCENT-93 workflow chain: gather, strum, then accent every 2nd
    /// attack of the time-spread selection - positions exact, out-of-range
    /// rejected atomically.
    #[test]
    fn accent_counts_exactly_across_a_strummed_selection() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let clip = current(&rt.state).expect("clip").clone();
        let grid = step_grid(&rt.state);
        let onset = (480..4800)
            .step_by(240)
            .find(|&t| {
                grid.notes.iter().all(|n| n.start != t)
                    && [60, 64, 67, 72].iter().all(|&k| {
                        grid.notes.iter().all(|n| {
                            n.key != k || n.start + n.duration <= t - 240 || n.start >= t + 960
                        })
                    })
            })
            .expect("an interference-free onset");
        rt.state
            .song
            .ctl
            .insert_notes(&clip, onset, &[60, 64, 67, 72], 240, 90)?;
        rt.frame(0.016);
        rt.click(&cell_key(&rt.state, 60, onset));
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("u".into()));
        rt.frame(0.016);
        // Spread into four distinct attacks 30 ticks apart, then accent
        // every 2nd: positions 2 and 4 are keys 64 and 72 exactly.
        key(&mut rt, rune::Key::Text("s".into()));
        rt.frame(0.016);
        rt.paste("30");
        rt.frame(0.016);
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        assert_eq!(
            rt.state.notes.unison_selection().len(),
            4,
            "spread set retained"
        );
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("a".into()));
        rt.frame(0.016);
        rt.frame(0.016);
        rt.paste("2 20");
        rt.frame(0.016);
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        for (key, expected) in [(60u8, 90u8), (64, 110), (67, 90), (72, 110)] {
            let start = onset
                + match key {
                    60 => 0,
                    64 => 30,
                    67 => 60,
                    _ => 90,
                };
            let note = grid
                .notes
                .iter()
                .find(|n| n.key == key && n.start == start)
                .unwrap_or_else(|| panic!("key {key} spread to {start}"));
            assert_eq!(
                note.velocity,
                expected,
                "key {key} at position {} accents exactly",
                match key {
                    60 => 1,
                    64 => 2,
                    67 => 3,
                    _ => 4,
                }
            );
        }
        // Out of range refuses atomically: +40 past 110 crosses the ceiling.
        // The submit landed focus on the toolbar - the musician clicks back
        // into the roll before chaining the next pass.
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("a".into()));
        rt.frame(0.016);
        rt.paste("1 40");
        rt.frame(0.016);
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "an out-of-range accent writes nothing"
        );
        let grid = step_grid(&rt.state);
        assert!(
            grid.notes.iter().any(|n| n.key == 64 && n.velocity == 110),
            "velocities stand exactly as before"
        );
        assert!(
            rt.state.notice.contains("range") || rt.state.notice.contains("velocity"),
            "the refusal names the cause: {}",
            rt.state.notice
        );
        Ok(())
    }

    /// WI-CHAINREST-91 pure math: the scan skips sustained overlaps and
    /// attacks alike, measures emptiness over the whole step cell, and
    /// stops exactly at the clip edge.
    #[test]
    fn chain_rest_math_scans_exactly() {
        use rizzdaw_rune::controller::Note;
        let note = |start: i64, duration: i64, key: u8| Note {
            start,
            duration,
            key,
            velocity: 90,
        };
        // A sustained note covers steps 480..1440 for pitch 60.
        let notes = vec![note(480, 960, 60)];
        // From the origin with eighth steps: 480, 960 and 1200 are inside
        // the sustain or attacked by it; the first empty step is 1440,
        // exactly where the note ends - the half-open edge is free.
        assert_eq!(
            chain_rest_step(&notes, 60, 0, 480, 9600),
            Some(1440),
            "the scan lands exactly where the sustain ends"
        );
        // The same scan for a different pitch ignores the note entirely.
        assert_eq!(
            chain_rest_step(&notes, 61, 0, 480, 9600),
            Some(480),
            "other pitches never block"
        );
        // An attack inside the step cell disqualifies it even when the
        // position itself is uncovered: a note starting at 600 overlaps
        // the step 480..960, so the scan lands on 960.
        let notes = vec![note(600, 120, 60)];
        assert_eq!(
            chain_rest_step(&notes, 60, 0, 480, 9600),
            Some(960),
            "a mid-step attack fills the whole step"
        );
        // A note ending exactly at the step's start leaves it empty.
        let notes = vec![note(0, 480, 60)];
        assert_eq!(
            chain_rest_step(&notes, 60, 0, 480, 9600),
            Some(480),
            "the half-open edge is free exactly"
        );
        // A note starting exactly at the step's end leaves it empty.
        let notes = vec![note(960, 480, 60)];
        assert_eq!(
            chain_rest_step(&notes, 60, 0, 480, 9600),
            Some(480),
            "an attack at the next step starts there, not here"
        );
        // The scan is cursor-relative, not grid-aligned: from 100 the
        // candidates are 580, 1060, ...
        let notes = vec![note(580, 480, 60)];
        assert_eq!(
            chain_rest_step(&notes, 60, 100, 480, 9600),
            Some(1060),
            "steps are measured from the cursor exactly"
        );
        // A solid wall to the clip edge finds nothing.
        let notes = vec![note(0, 9600, 60)];
        assert_eq!(
            chain_rest_step(&notes, 60, 0, 480, 9600),
            None,
            "a solid wall is a failure, not a landing"
        );
        // The edge itself is never a candidate.
        let notes: Vec<Note> = vec![];
        assert_eq!(
            chain_rest_step(&notes, 60, 9120, 480, 9600),
            None,
            "the clip end is not a writable step"
        );
        // The last in-clip step is a candidate exactly.
        assert_eq!(
            chain_rest_step(&notes, 60, 8640, 480, 9600),
            Some(9120),
            "the last in-clip step is reachable exactly"
        );
    }

    /// WI-CHAINREST-91: "c" advances the cursor to the next empty step for
    /// the configured pitch - no writes, no undo, settings untouched.
    #[test]
    fn chain_rest_advances_past_sustained_overlaps_without_writes() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let clip = current(&rt.state).expect("clip").clone();
        // Work on a pitch nothing else uses, fully controlled.
        let probe = 11u8;
        rt.state.song.ctl.insert_note(&clip, 480, probe, 960, 90)?;
        rt.frame(0.016);
        let clip = current(&rt.state).expect("clip").clone();
        rt.state.song.ctl.insert_note(&clip, 2400, probe, 480, 90)?;
        rt.frame(0.016);
        let id = clip.id();
        rt.update(move |s, _| {
            s.notes.step_key = Some(probe);
            s.notes.step_cursor = Some((id, 0));
        });
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        let notes_before = step_grid(&rt.state).notes.len();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Text("c".into()));
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(1440),
            "the scan lands exactly past the sustained wall"
        );
        // Again: the attack at 2400 fills step 2400..2880, so the scan
        // from 1440 passes 1920 (empty) - landing there exactly.
        key(&mut rt, rune::Key::Text("c".into()));
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(1920),
            "the next empty step is exact"
        );
        key(&mut rt, rune::Key::Text("c".into()));
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(2880),
            "the sustained attack's step is skipped exactly"
        );
        assert_eq!(
            step_grid(&rt.state).notes.len(),
            notes_before,
            "chain rests never write"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "chain rests are not edits: undo depth unchanged"
        );
        assert_eq!(
            rt.state.notes.step_key,
            Some(probe),
            "the configured pitch is untouched"
        );
        Ok(())
    }

    /// WI-CHAINREST-91: a wall reaching the clip edge is a failure - the
    /// cursor retains its last valid position exactly and the notice says why.
    #[test]
    fn chain_rest_retains_the_last_valid_cursor_on_failure() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let clip = current(&rt.state).expect("clip").clone();
        let probe = 11u8;
        let len = step_grid(&rt.state).bars * BAR;
        rt.state
            .song
            .ctl
            .insert_note(&clip, 480, probe, len - 480, 90)?;
        rt.frame(0.016);
        let id = clip.id();
        rt.update(move |s, _| {
            s.notes.step_key = Some(probe);
            s.notes.step_cursor = Some((id, 0));
        });
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("c".into()));
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(0),
            "the cursor retains the last valid position exactly"
        );
        assert!(
            rt.state.notice.contains("empty") || rt.state.notice.contains("edge"),
            "the failure explains itself: {}",
            rt.state.notice
        );
        Ok(())
    }

    /// WI-ROLLBACK-98 pure math: the backward scan measures exact steps
    /// from the actual cursor, honors half-open edges both ways, and the
    /// lower bound - clip start or slipped audible edge - exactly.
    #[test]
    fn chain_back_math_scans_exactly() {
        use rizzdaw_rune::controller::Note;
        let note = |start: i64, duration: i64, key: u8| Note {
            start,
            duration,
            key,
            velocity: 90,
        };
        // A sustained note covers material 480..1440 for pitch 60. From
        // 1440 backward in eighth steps: 960 and 480 lie inside the
        // sustain; the scan lands on 0 exactly where the note starts -
        // the half-open edge is free.
        let notes = vec![note(480, 960, 60)];
        assert_eq!(
            chain_back_step(&notes, 60, 1440, 480, 0),
            Some(0),
            "the scan lands exactly where the sustain starts"
        );
        // The same scan for a different pitch ignores the note entirely.
        assert_eq!(
            chain_back_step(&notes, 61, 1440, 480, 0),
            Some(960),
            "other pitches never block"
        );
        // An attack inside the step cell disqualifies it: a note at
        // 600..720 overlaps the step 480..960, so the scan lands on 0.
        let notes = vec![note(600, 120, 60)];
        assert_eq!(
            chain_back_step(&notes, 60, 960, 480, 0),
            Some(0),
            "a mid-step attack fills the whole step"
        );
        // A note ending exactly at the step's start leaves it empty.
        let notes = vec![note(960, 480, 60)];
        assert_eq!(
            chain_back_step(&notes, 60, 1920, 480, 0),
            Some(1440),
            "the half-open edge is free exactly"
        );
        // The scan is cursor-relative, not grid-aligned: from 1060 the
        // candidates are 580, 100, ...
        let notes = vec![note(580, 480, 60)];
        assert_eq!(
            chain_back_step(&notes, 60, 1060, 480, 0),
            Some(100),
            "steps are measured from the actual cursor exactly"
        );
        // A solid wall down to the clip start finds nothing.
        let notes = vec![note(0, 9600, 60)];
        assert_eq!(
            chain_back_step(&notes, 60, 9600, 480, 0),
            None,
            "a solid wall is a failure, not a landing"
        );
        // The clip start itself is writable when unslipped.
        let notes: Vec<Note> = vec![];
        assert_eq!(
            chain_back_step(&notes, 60, 480, 480, 0),
            Some(0),
            "material zero is a valid landing exactly"
        );
        // The slipped edge is the floor: the candidate exactly at the
        // bound is writable, anything below never is.
        assert_eq!(
            chain_back_step(&notes, 60, 960, 480, 480),
            Some(480),
            "the slipped edge itself is writable exactly"
        );
        assert_eq!(
            chain_back_step(&notes, 60, 480, 480, 480),
            None,
            "nothing below the slipped edge is a landing"
        );
    }

    /// WI-ROLLBACK-98: "b" retreats the cursor to the previous empty step
    /// for the configured pitch - no writes, no undo, settings untouched.
    #[test]
    fn chain_back_retreats_past_sustained_overlaps_without_writes() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let clip = current(&rt.state).expect("clip").clone();
        let probe = 11u8;
        rt.state.song.ctl.insert_note(&clip, 480, probe, 960, 90)?;
        rt.frame(0.016);
        let clip = current(&rt.state).expect("clip").clone();
        rt.state.song.ctl.insert_note(&clip, 2400, probe, 480, 90)?;
        rt.frame(0.016);
        let id = clip.id();
        rt.update(move |s, _| {
            s.notes.step_key = Some(probe);
            s.notes.step_cursor = Some((id, 4320));
        });
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        let notes_before = step_grid(&rt.state).notes.len();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Text("b".into()));
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(3840),
            "the first retreat is exact"
        );
        key(&mut rt, rune::Key::Text("b".into()));
        key(&mut rt, rune::Key::Text("b".into()));
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(2880),
            "the scan passes the empty step right after the attack"
        );
        key(&mut rt, rune::Key::Text("b".into()));
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(1920),
            "the attack's own step is skipped exactly"
        );
        key(&mut rt, rune::Key::Text("b".into()));
        key(&mut rt, rune::Key::Text("b".into()));
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(0),
            "the sustained wall ends exactly at material zero"
        );
        // One more: no earlier gap fits - the cursor stays and explains.
        key(&mut rt, rune::Key::Text("b".into()));
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(0),
            "failure retains the last valid position exactly"
        );
        assert!(
            rt.state.notice.contains("clip start"),
            "the unslipped wall is named exactly: {}",
            rt.state.notice
        );
        assert_eq!(
            step_grid(&rt.state).notes.len(),
            notes_before,
            "rollback never writes"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "rollback is not an edit: undo depth unchanged"
        );
        assert_eq!(
            rt.state.notes.step_key,
            Some(probe),
            "the configured pitch is untouched"
        );
        Ok(())
    }

    /// WI-ROLLBACK-98: a slipped clip's audible edge is the floor - the
    /// scan never lands where a written note would never sound, and the
    /// refusal names the real wall.
    #[test]
    fn chain_back_stops_at_the_slipped_audible_edge() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let id = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].id();
        rt.state
            .song
            .ctl
            .trim_clip(id, rizz_core::edit::TrimEdge::End, -1920)?;
        rt.state.song.ctl.slip_clip(id, 960)?;
        rt.frame(0.016);
        let probe = 11u8;
        rt.update(move |s, _| {
            s.notes.step_key = Some(probe);
            s.notes.step_cursor = Some((id, 2400));
        });
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("b".into()));
        key(&mut rt, rune::Key::Text("b".into()));
        key(&mut rt, rune::Key::Text("b".into()));
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(960),
            "the scan descends exactly onto the audible edge"
        );
        key(&mut rt, rune::Key::Text("b".into()));
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(960),
            "the edge holds: nothing below it is a landing"
        );
        assert!(
            rt.state.notice.contains("audible edge"),
            "the slipped wall is named exactly: {}",
            rt.state.notice
        );
        Ok(())
    }

    /// WI-POINTERGATE-94 pure math: durations decompose into exact
    /// advance/gate combinations, the gate preference is deterministic,
    /// and unrepresentable lengths are unsupported.
    #[test]
    fn duration_pickup_matches_known_combinations_exactly() {
        // Full gate: the duration is itself a preset advance.
        assert_eq!(
            duration_pickup(480),
            Some((480, StepGate::Full)),
            "a plain eighth is the eighth at full gate"
        );
        // Three-quarter gate: 540 is exactly 720 x 3/4 and nothing else.
        assert_eq!(
            duration_pickup(540),
            Some((720, StepGate::ThreeQuarter)),
            "540 decomposes into the dotted-eighth advance at 3/4"
        );
        // Half gate: 80 is exactly 160 x 1/2 and nothing else.
        assert_eq!(
            duration_pickup(80),
            Some((160, StepGate::Half)),
            "80 decomposes into the sixteenth-triplet advance at 1/2"
        );
        // Preference is exact and deterministic: 720 is full x 720 even
        // though 960 x 3/4 and 1440 x 1/2 reach it too.
        assert_eq!(
            duration_pickup(720),
            Some((720, StepGate::Full)),
            "full gate wins over the larger advances exactly"
        );
        assert_eq!(
            duration_pickup(270),
            Some((360, StepGate::ThreeQuarter)),
            "270 is 360 x 3/4 - three-quarter wins over nothing smaller"
        );
        // 90 is both 180 x 1/2 and 120 x 3/4: three-quarter wins.
        assert_eq!(
            duration_pickup(90),
            Some((120, StepGate::ThreeQuarter)),
            "three-quarter wins over half exactly"
        );
        // Unsupported: nothing in the table reaches 500 or 1920 exactly.
        assert_eq!(duration_pickup(500), None, "500 is no combination");
        assert_eq!(
            duration_pickup(1920),
            None,
            "a half note is longer than any advance - unsupported"
        );
        assert_eq!(duration_pickup(0), None, "zero is no combination");
    }

    /// WI-POINTERGATE-94: "d" adopts the primary note's duration as an
    /// exact advance/gate pair - pure view state, inserts write exactly.
    #[test]
    fn duration_pickup_adopts_advance_and_gate_without_writes() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let clip = current(&rt.state).expect("clip").clone();
        let grid = step_grid(&rt.state);
        let onset = (480..4800)
            .step_by(240)
            .find(|&t| grid.notes.iter().all(|n| n.start != t))
            .expect("a free onset");
        rt.state.song.ctl.insert_note(&clip, onset, 60, 540, 90)?;
        rt.frame(0.016);
        rt.click(&cell_key(&rt.state, 60, onset));
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Text("d".into()));
        assert_eq!(
            rt.state.notes.step_duration,
            Some(720),
            "the advance is the decomposition's exactly"
        );
        assert_eq!(
            rt.state.notes.step_gate,
            Some(StepGate::ThreeQuarter),
            "the gate is the decomposition's exactly"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "the pickup is not an edit: undo depth unchanged"
        );
        // The adopted pair reproduces the source length exactly: inserting
        // writes a 540-tick note and advances the cursor by 720 exactly.
        let len = step_grid(&rt.state).bars * BAR;
        let free = (4800..len - 720)
            .step_by(240)
            .find(|&t| {
                step_grid(&rt.state)
                    .notes
                    .iter()
                    .all(|n| n.key != 60 || n.start + n.duration <= t || n.start >= t + 540)
            })
            .expect("a collision-free insert position");
        let id = clip.id();
        rt.update(move |s, _| {
            s.notes.step_cursor = Some((id, free));
        });
        rt.frame(0.016);
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        assert!(
            grid.notes
                .iter()
                .any(|n| n.start == free && n.duration == 540),
            "the written note reproduces the picked-up length exactly"
        );
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(free + 720),
            "the cursor advances the decomposition's advance exactly"
        );
        Ok(())
    }

    /// WI-POINTERGATE-94: unsupported durations preserve the settings
    /// exactly and the notice explains why.
    #[test]
    fn duration_pickup_explains_unsupported_durations_without_touching_settings()
    -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let clip = current(&rt.state).expect("clip").clone();
        let grid = step_grid(&rt.state);
        let onset = (480..4800)
            .step_by(240)
            .find(|&t| grid.notes.iter().all(|n| n.start != t))
            .expect("a free onset");
        rt.state.song.ctl.insert_note(&clip, onset, 60, 500, 90)?;
        rt.frame(0.016);
        rt.click(&cell_key(&rt.state, 60, onset));
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        rt.update(|s, _| {
            s.notes.step_duration = Some(960);
            s.notes.step_gate = Some(StepGate::Half);
        });
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("d".into()));
        assert_eq!(
            rt.state.notes.step_duration,
            Some(960),
            "the advance is preserved exactly"
        );
        assert_eq!(
            rt.state.notes.step_gate,
            Some(StepGate::Half),
            "the gate is preserved exactly"
        );
        assert!(
            rt.state.notice.contains("500") || rt.state.notice.contains("unsupported"),
            "the refusal names the duration: {}",
            rt.state.notice
        );
        Ok(())
    }

    /// WI-GATENAME-83 pure math: slip, partial releases and inaudible notes.
    #[test]
    fn release_readout_math_handles_slip_partial_and_inaudible() {
        // Unslipped: grid and timeline differ exactly by the clip start.
        let r = release_readout(240, 360, 15360, 15360, 0, 120.);
        assert_eq!(r.grid_end, 600);
        assert_eq!(r.timeline_end, 15960);
        assert_eq!((r.played_start, r.played_end), (15600, 15960));
        assert_eq!(r.audible_ms_x10, 1875, "360 ticks at 120 bpm is 187.5 ms");
        assert!(!r.partial && !r.inaudible);

        // Slipped 240 ticks with the note still inside the window: the
        // timeline release moves earlier by exactly the slip while the
        // audible length is unchanged - the two coordinate systems differ.
        let r = release_readout(240, 360, 15360, 15360, 240, 120.);
        assert_eq!(
            r.timeline_end,
            15960 - 240,
            "slip moves the release earlier"
        );
        assert_eq!(
            (r.played_start, r.played_end),
            (15360, 15720),
            "fully inside: the played edges shift exactly with the slip"
        );
        assert_eq!(r.audible_ms_x10, 1875, "fully inside the slipped window");
        assert!(!r.partial && !r.inaudible);

        // A note starting before the slipped window loses its front: only
        // the portion inside the window sounds, and the release is partial.
        let r = release_readout(0, 360, 15360, 15360, 240, 120.);
        assert_eq!(
            r.audible_ms_x10, 625,
            "only 120 ticks remain audible: 62.5 ms"
        );
        assert!(r.partial, "a front-cut release is partial");
        assert!(!r.inaudible);
        assert_eq!(
            (r.played_start, r.played_end),
            (15360, 15480),
            "front-cut: playing starts at the window edge, not the written onset"
        );

        // A note crossing the clip end is partial: the written release is
        // beyond the window, only the inside portion sounds.
        let r = release_readout(15000, 720, 0, 15360, 0, 120.);
        assert!(r.partial, "release cut by the clip end");
        assert!(!r.inaudible);
        assert_eq!(r.audible_ms_x10, 1875, "360 of 720 ticks sound");
        assert_eq!(
            (r.played_start, r.played_end),
            (15000, 15360),
            "end-cut: playing stops at the clip end before the written release"
        );

        // A note starting beyond the clip end never sounds at all.
        let r = release_readout(15360, 240, 0, 15360, 0, 120.);
        assert!(r.inaudible, "nothing of the note is inside the window");
        assert_eq!(
            r.played_end - r.played_start,
            0,
            "an inaudible note spans no played time"
        );
        assert!(!r.partial, "inaudible is not partial");
        assert_eq!(r.audible_ms_x10, 0);

        // Slip can also push a note entirely before the window: it is
        // inaudible even though its written length is nonzero.
        let r = release_readout(0, 240, 0, 15360, 240, 120.);
        assert!(r.inaudible, "slipped entirely before the window");

        // Rounding is half away from zero over the whole length: 12 ticks at
        // 120 bpm is exactly 62.5 tenths of a millisecond, rounding up to 63
        // rather than banker's-down to 62.
        let r = release_readout(0, 12, 0, 15360, 0, 120.);
        assert_eq!(r.audible_ms_x10, 63, "exact .5 rounds half away from zero");
    }

    /// WI-KEYLABEL-80 pure spelling: every pitch class's degree is exact in
    /// every contract scale, accidentals spell as the nearest alteration,
    /// and all twelve spellings in a scale are distinct.
    #[test]
    fn degree_labels_spell_every_pitch_class_exactly() {
        // F-sharp minor, the fixture key: scale members are plain degrees.
        assert_eq!(
            degree_label(6, KeyScale::Minor, 66).as_deref(),
            Some("1"),
            "F# is the tonic"
        );
        assert_eq!(
            degree_label(6, KeyScale::Minor, 64).as_deref(),
            Some("7"),
            "E is the minor seventh"
        );
        assert_eq!(
            degree_label(6, KeyScale::Minor, 69).as_deref(),
            Some("3"),
            "A is the minor third"
        );
        // G is one semitone below degree 2 and one above degree 1: the tie
        // flattens upward, the conventional reading.
        assert_eq!(
            degree_label(6, KeyScale::Minor, 67).as_deref(),
            Some("♭2"),
            "G spells as flat two"
        );
        // The tritone exactly between degrees 4 and 5 flattens upward.
        assert_eq!(
            degree_label(6, KeyScale::Minor, 60).as_deref(),
            Some("♭5"),
            "C spells as flat five"
        );
        // A# in F# minor sits exactly between the third and the fourth:
        // the tie flattens upward, the consistent reading.
        assert_eq!(
            degree_label(6, KeyScale::Minor, 70).as_deref(),
            Some("♭4"),
            "A# spells as flat four"
        );
        // One semitone below the wrapped tonic reads as a lowered tonic -
        // enharmonically exact, and the only spelling the tie rule admits.
        assert_eq!(
            degree_label(6, KeyScale::Minor, 65).as_deref(),
            Some("♭1"),
            "F natural in F# minor is the lowered tonic"
        );
        // Every scale: all twelve pitch classes spell distinctly.
        for scale in [
            KeyScale::Major,
            KeyScale::Minor,
            KeyScale::Dorian,
            KeyScale::Pentatonic,
        ] {
            let spellings: Vec<String> = (0..12u8)
                .map(|pc| {
                    degree_label(0, scale, pc).expect("non-chromatic scales spell every class")
                })
                .collect();
            let mut unique = spellings.clone();
            unique.sort();
            unique.dedup();
            assert_eq!(
                unique.len(),
                12,
                "{scale:?} spells every pitch class distinctly: {spellings:?}"
            );
        }
        // Chromatic carries no key: nothing is labeled at all.
        assert_eq!(degree_label(0, KeyScale::Chromatic, 60), None);
    }

    /// WI-KEYLABEL-80 integration: row labels carry the degree beside the
    /// pitch at full height, the tonic reads accented, pitch is never
    /// hidden, and the geometry never overlaps.
    #[test]
    fn row_labels_carry_degrees_beside_pitch_without_overlap() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let text = |needle: &str| {
            rt.elements()
                .into_iter()
                .find(|e| e.text.as_deref().is_some_and(|t| t == needle))
        };
        // The fixture clip is F# minor; the viewport opens on the first
        // note's octave (E4 at key 64), so F#4, E4 and the accidental rows
        // are all visible.
        let tonic = text("F#4 1").expect("tonic row reads its degree");
        assert!(text("E4 7").is_some(), "scale members read plain degrees");
        assert!(
            text("G4 ♭2").is_some(),
            "accidentals spell beside the pitch"
        );
        // The pitch is never hidden: every degree label starts with the
        // complete pitch name, octave included.
        assert!(
            tonic.text.as_deref().is_some_and(|t| t.starts_with("F#4")),
            "the pitch leads the label intact"
        );
        // No row label overlaps another text element or escapes left of
        // the grid: the gutter holds pitch and degree together.
        let elements = rt.elements();
        let row_labels: Vec<_> = elements
            .iter()
            .filter(|e| {
                e.text.as_deref().is_some_and(|t| {
                    t.len() <= 8 && t.chars().next().is_some_and(|c| "ABCDEFG".contains(c))
                })
            })
            .collect();
        for label in &row_labels {
            for other in &elements {
                if other.text.is_some() && !std::ptr::eq(*label, other) {
                    let overlap = label.rect[0] < other.rect[0] + other.rect[2]
                        && other.rect[0] < label.rect[0] + label.rect[2]
                        && label.rect[1] < other.rect[1] + other.rect[3]
                        && other.rect[1] < label.rect[1] + label.rect[3];
                    assert!(
                        !overlap,
                        "row label {:?} overlaps {:?}",
                        (label.rect, label.text.as_deref()),
                        (other.rect, other.text.as_deref())
                    );
                }
            }
        }
        Ok(())
    }

    /// WI-KEYLABEL-80: degree labels render at compact heights exactly as
    /// at full height - the gutter width is height-independent - and no
    /// label ever overlaps the rows or escapes the panel.
    #[test]
    fn row_labels_carry_degrees_at_compact_heights() -> anyhow::Result<()> {
        for (w, h) in [(910., 209.), (640., 133.), (1920., 1080.)] {
            let mut rt = studio_runtime_sized(w, h)?;
            rt.frame(0.0);
            let elements = rt.elements();
            let degrees: Vec<_> = elements
                .iter()
                .filter(|e| {
                    e.text.as_deref().is_some_and(|t| {
                        t.len() <= 8
                            && t.contains(' ')
                            && !t.contains('.')
                            && t.chars().next().is_some_and(|c| "ABCDEFG".contains(c))
                            && t.chars()
                                .nth(1)
                                .is_some_and(|c| c.is_ascii_digit() || c == '#')
                            && t.chars().last().is_some_and(|c| c.is_ascii_digit())
                    })
                })
                .collect();
            assert!(!degrees.is_empty(), "degree labels render at {w}x{h}");
            for label in &degrees {
                assert!(
                    label.rect[0] >= 0.0 && label.rect[0] + label.rect[2] <= w,
                    "row label inside the panel at {w}x{h}: {:?}",
                    label.rect
                );
            }
        }
        Ok(())
    }

    /// WI-INVERT-78 pure voicing math: each inversion rotates the lowest
    /// tone up an octave, exactly, for every shape.
    #[test]
    fn inversion_intervals_voice_every_shape_exactly() {
        assert_eq!(inversion_intervals(ChordShape::Major, 0), vec![0, 4, 7]);
        assert_eq!(inversion_intervals(ChordShape::Major, 1), vec![4, 7, 12]);
        assert_eq!(inversion_intervals(ChordShape::Major, 2), vec![7, 12, 16]);
        assert_eq!(inversion_intervals(ChordShape::Minor, 1), vec![3, 7, 12]);
        assert_eq!(inversion_intervals(ChordShape::Minor, 2), vec![7, 12, 15]);
        assert_eq!(
            inversion_intervals(ChordShape::Seventh, 0),
            vec![0, 4, 7, 10]
        );
        assert_eq!(
            inversion_intervals(ChordShape::Seventh, 1),
            vec![4, 7, 10, 12]
        );
        assert_eq!(
            inversion_intervals(ChordShape::Seventh, 2),
            vec![7, 10, 12, 16]
        );
    }

    /// WI-INVERT-78 integration: the inversion control stamps the exact
    /// voiced tones as one undo entry, keyboard operation intact, and the
    /// accessible label names the exact voicing.
    #[test]
    fn inversion_stamps_exact_voicing_as_one_undo() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        assert!(
            rt.find("notes-inversion").is_none(),
            "no inversion control without an armed chord"
        );
        rt.click("notes-chord");
        rt.frame(0.016);
        let control = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("notes-inversion"))
            .expect("inversion control mounts with the chord armed");
        assert!(
            control
                .label
                .as_deref()
                .is_some_and(|l| l.contains("root position")),
            "root position is the default inversion"
        );
        assert!(
            control
                .label
                .as_deref()
                .is_some_and(|l| l.contains("C4 E4 G4")),
            "the accessible label names the exact voicing: {:?}",
            control.label
        );
        // First inversion: C major voices E4 G4 C5.
        rt.click("notes-inversion");
        rt.frame(0.016);
        let control = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("notes-inversion"))
            .expect("inversion control");
        assert!(
            control
                .label
                .as_deref()
                .is_some_and(|l| l.contains("inversion first")),
            "first inversion activates"
        );
        assert!(
            control
                .label
                .as_deref()
                .is_some_and(|l| l.contains("E4 G4 C5")),
            "first inversion voices exactly: {:?}",
            control.label
        );
        let before = step_grid(&rt.state).notes.len();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        assert_eq!(grid.notes.len(), before + 3, "the triad stamps three tones");
        let mut keys: Vec<u8> = grid.notes[before..].iter().map(|n| n.key).collect();
        keys.sort();
        assert_eq!(keys, vec![64, 67, 72], "E4 G4 C5 exactly");
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before + 1,
            "the whole inverted chord is one undo entry"
        );
        // Second inversion voices G4 C5 E5.
        rt.click("notes-inversion");
        rt.frame(0.016);
        let control = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("notes-inversion"))
            .expect("inversion control");
        assert!(
            control
                .label
                .as_deref()
                .is_some_and(|l| l.contains("G4 C5 E5")),
            "second inversion voices exactly: {:?}",
            control.label
        );
        // A third activation returns to root position.
        rt.click("notes-inversion");
        rt.frame(0.016);
        let control = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("notes-inversion"))
            .expect("inversion control");
        assert!(
            control
                .label
                .as_deref()
                .is_some_and(|l| l.contains("root position")),
            "the cycle returns to root"
        );
        Ok(())
    }

    /// WI-INVERT-78: an inversion pushing the top note past 127 rejects the
    /// whole shape - nothing writes, nothing partial.
    #[test]
    fn inversion_rejects_out_of_range_top_notes() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        rt.click("notes-chord");
        rt.frame(0.016);
        rt.click("notes-inversion");
        rt.frame(0.016);
        // Raise the step key near the ceiling: first inversion of a major
        // triad tops out at key+12 - at key 120 the octave passes 127.
        rt.update(|s, _| s.notes.step_key = Some(120));
        rt.frame(0.016);
        let before = step_grid(&rt.state).notes.len();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        let insert = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("notes-step-insert"))
            .expect("insert control");
        assert!(
            insert.disabled,
            "an out-of-range voicing disables the insert"
        );
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        assert_eq!(
            step_grid(&rt.state).notes.len(),
            before,
            "nothing writes when the top note passes the ceiling"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "a rejected voicing is not an edit"
        );
        Ok(())
    }

    #[test]
    fn note_count_readout_shows_total_and_selection() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let total = step_grid(&rt.state).notes.len();
        let readout = |rt: &Runtime<Studio>| {
            rt.elements()
                .into_iter()
                .filter_map(|e| e.text)
                .find(|t| t.contains("notes") && t.contains("ticks / step"))
        };
        let rest = readout(&rt).expect("count readout");
        assert!(
            rest.contains(&format!("{total} notes")),
            "the readout carries the actual total: {rest}"
        );
        assert!(
            !rest.contains("selected"),
            "nothing selected reads as nothing selected: {rest}"
        );
        // Select a note through its cell: the count gains the selection.
        rt.click(&cell_key(&rt.state, 64, 240));
        rt.frame(0.016);
        let with = readout(&rt).expect("count readout with selection");
        assert!(
            with.contains("1 selected"),
            "the selection count is visible: {with}"
        );
        assert!(
            with.contains(&format!("{total} notes")),
            "the total survives selection: {with}"
        );
        // Deleting the selected note drops both the total and the selection.
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Delete);
        let after = readout(&rt).expect("count readout after delete");
        assert!(
            after.contains(&format!("{} notes", total - 1)),
            "the total tracks the delete: {after}"
        );
        assert!(
            !after.contains("selected"),
            "the selection count clears with its note: {after}"
        );
        Ok(())
    }

    #[test]
    fn dead_zone_draws_explain_instead_of_silently_skipping() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        // 'Lights out' is three bars while the default viewport zooms four:
        // the final bar of columns is a dead zone outside the clip.
        rt.update(|s, _| s.select_clip(0, 6));
        rt.frame(0.016);
        let before = grid_len(&rt.state);
        assert_eq!(
            Controller::midi_grid(&rt.state.song.doc().tracks()[0].clips()[6])
                .expect("midi")
                .bars,
            3,
            "the fixture clip is three bars"
        );
        // A draw entirely inside the dead zone writes nothing and says why.
        let start = rt
            .find(&cell_key(&rt.state, 60, 11520))
            .expect("dead-zone start cell");
        let end = rt
            .find(&cell_key(&rt.state, 60, 12480))
            .expect("dead-zone end cell");
        rt.pointer_down(start.0, start.1);
        rt.frame(0.016);
        rt.pointer_move(end.0, end.1);
        rt.frame(0.016);
        rt.pointer_up(end.0, end.1);
        rt.frame(0.016);
        assert_eq!(grid_len(&rt.state), before, "a dead-zone draw never writes");
        assert!(
            !rt.state.notice.is_empty(),
            "the refused draw explains itself instead of skipping silently"
        );
        assert!(
            rt.state.notice.contains("clip"),
            "the explanation names the clip boundary: {}",
            rt.state.notice
        );
        // A draw starting inside the clip and ending in the dead zone lands
        // trimmed at the clip end - and says so.
        rt.update(|s, _| s.notice.clear());
        let inside = rt
            .find(&cell_key(&rt.state, 61, 11280))
            .expect("in-clip start cell");
        rt.pointer_down(inside.0, inside.1);
        rt.frame(0.016);
        rt.pointer_move(end.0, inside.1);
        rt.frame(0.016);
        rt.pointer_up(end.0, inside.1);
        rt.frame(0.016);
        let (duration, _) = note_shape(&rt.state, 61, 11280).expect("trimmed note");
        assert_eq!(
            duration, 240,
            "the note trims exactly at the clip end (11520 - 11280)"
        );
        assert!(
            rt.state.notice.contains("trim"),
            "the trimmed write explains itself: {}",
            rt.state.notice
        );
        Ok(())
    }

    #[test]
    fn dead_zone_click_rejection_names_the_clip_end() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        rt.update(|s, _| s.select_clip(0, 6));
        rt.frame(0.016);
        let before = grid_len(&rt.state);
        rt.click(&cell_key(&rt.state, 60, 11520));
        rt.frame(0.016);
        assert_eq!(grid_len(&rt.state), before, "the click never writes");
        assert!(
            rt.state.notice.contains("clip"),
            "the rejection names the clip boundary, not a generic invalid: {}",
            rt.state.notice
        );
        assert!(
            !rt.state.notice.contains("pattern full"),
            "a boundary rejection never blames fullness: {}",
            rt.state.notice
        );
        Ok(())
    }
    /// WI-STEPGRID-82 pure exactness: every preset is exactly its musical
    /// value at the project PPQ, strictly descending, and every duration
    /// combined with every gate lands on a whole tick.
    #[test]
    fn grid_steps_are_exact_musical_presets() {
        let expected: [(i64, &str); 10] = [
            (1440, "1/4D"),
            (960, "1/4"),
            (720, "1/8D"),
            (480, "1/8"),
            (360, "1/16D"),
            (320, "1/8T"),
            (240, "1/16"),
            (180, "1/32D"),
            (160, "1/16T"),
            (120, "1/32"),
        ];
        assert_eq!(GRID_STEPS.len(), expected.len(), "the full preset table");
        for (i, (ticks, musical)) in expected.iter().enumerate() {
            assert_eq!(
                grid_step_label(*ticks).expect("a label"),
                *musical,
                "preset {ticks} carries its short musical label"
            );
            assert_eq!(GRID_STEPS[i], *ticks, "descending table order holds");
            // The spec numbers, independently: a quarter is exactly PPQ,
            // dotted is three halves of the base, triplet two thirds.
            let base = match musical.trim_end_matches(['D', 'T']) {
                "1/4" => rizz_core::PPQ,
                "1/8" => rizz_core::PPQ / 2,
                "1/16" => rizz_core::PPQ / 4,
                "1/32" => rizz_core::PPQ / 8,
                other => panic!("unexpected preset {other}"),
            };
            let exact = if musical.ends_with('D') {
                base * 3 / 2
            } else if musical.ends_with('T') {
                base * 2 / 3
            } else {
                base
            };
            assert_eq!(*ticks, exact, "{musical} is exactly its musical value");
            if i + 1 < GRID_STEPS.len() {
                assert!(
                    *ticks > GRID_STEPS[i + 1],
                    "strictly descending so cycling is monotonic"
                );
            }
            for gate in [StepGate::Half, StepGate::ThreeQuarter, StepGate::Full] {
                assert!(
                    gate_ticks(*ticks, gate).is_some(),
                    "{musical} at {gate:?} lands on whole ticks"
                );
            }
        }
    }

    /// WI-STEPGRID-82: fractional combinations refuse rather than round.
    #[test]
    fn gate_ticks_refuses_fractions_exactly() {
        assert_eq!(gate_ticks(480, StepGate::Half), Some(240));
        assert_eq!(gate_ticks(720, StepGate::ThreeQuarter), Some(540));
        assert_eq!(
            gate_ticks(7, StepGate::Half),
            None,
            "3.5 ticks never rounds"
        );
        assert_eq!(
            gate_ticks(9, StepGate::ThreeQuarter),
            None,
            "6.75 never rounds"
        );
        assert_eq!(gate_ticks(1, StepGate::Half), None);
    }

    /// WI-STEPGRID-82: the readout carries the short musical label and the
    /// exact sounding ticks of the next note; dotted and triplet presets
    /// stamp exactly their musical lengths.
    #[test]
    fn stepgrid_presets_stamp_exact_lengths_with_musical_readout() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let readout = |rt: &Runtime<Studio>| {
            rt.elements()
                .into_iter()
                .filter_map(|e| e.text)
                .find(|t| t.contains('\u{b7}') && t.contains("1/"))
        };
        let first = readout(&rt).expect("a duration readout");
        assert!(
            first.contains("1/8"),
            "the default eighth reads as its musical label: {first}"
        );
        assert!(
            first.contains("480"),
            "the exact sounding ticks are visible: {first}"
        );
        assert!(
            !first.contains("ticks"),
            "raw tick units give way to the musical label: {first}"
        );
        // Lengthen once: 1/8 -> 1/8D. The dotted eighth stamps exactly 720.
        rt.click("notes-step-dur-up");
        rt.frame(0.016);
        let dotted = readout(&rt).expect("dotted readout");
        assert!(
            dotted.contains("1/8D") && dotted.contains("720"),
            "the dotted eighth reads exactly: {dotted}"
        );
        let before = step_grid(&rt.state).notes.len();
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        assert_eq!(grid.notes.len(), before + 1, "one note written");
        let written = grid
            .notes
            .iter()
            .filter(|n| n.start == 0)
            .last()
            .expect("the stamped note");
        assert_eq!(
            written.duration, 720,
            "a dotted eighth is exactly 720 ticks"
        );
        // Shorten three steps: 1/8D -> 1/8 -> 1/16D -> 1/8T.
        for _ in 0..3 {
            rt.click("notes-step-dur-down");
            rt.frame(0.016);
        }
        let triplet = readout(&rt).expect("triplet readout");
        assert!(
            triplet.contains("1/8T"),
            "the eighth triplet reads musically: {triplet}"
        );
        // Cycle the gate once from full to three quarters.
        rt.click("notes-step-gate");
        rt.frame(0.016);
        let gated = readout(&rt).expect("gated readout");
        assert!(
            gated.contains("240"),
            "the exact gate indication shows the sounding ticks: {gated}"
        );
        let cursor_before = rt.state.notes.step_cursor.expect("cursor").1;
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        let written = grid
            .notes
            .iter()
            .filter(|n| n.start == cursor_before)
            .last()
            .expect("the triplet note");
        assert_eq!(
            written.duration, 240,
            "three quarters of 320 is exactly 240"
        );
        assert_eq!(
            rt.state.notes.step_cursor.expect("cursor").1,
            cursor_before + 320,
            "the advance is the full triplet even gated"
        );
        Ok(())
    }

    /// WI-STEPGRID-82: a gate that cannot land on whole ticks disables the
    /// write up front - never a rounded write, never a dead press.
    #[test]
    fn fractional_gate_disables_insert_and_writes_nothing() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        // Canonical presets never reach this state, so set it directly:
        // seven ticks at half gate would sound 3.5 ticks.
        rt.update(|s, _| {
            s.notes.step_duration = Some(7);
            s.notes.step_gate = Some(StepGate::Half);
        });
        rt.frame(0.016);
        let insert = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("notes-step-insert"))
            .expect("insert control");
        assert!(insert.disabled, "the fractional write is disabled up front");
        let before = step_grid(&rt.state).notes.len();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        rt.click("notes-step-insert");
        rt.frame(0.016);
        assert_eq!(step_grid(&rt.state).notes.len(), before, "nothing writes");
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "no undo entry appears"
        );
        Ok(())
    }

    /// WI-STEPGRID-82: pickup and Back stay exact on a slipped roll - the
    /// cursor lives in material time, which the slip never disturbs, and
    /// dotted and triplet retreats land exactly with clamping at zero.
    #[test]
    fn pickup_and_back_stay_exact_on_a_slipped_roll() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        // Slip the edited clip later into its material: the roll keeps
        // material time either way.
        let id = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].id();
        // Trim the end in first so material slack exists past the window.
        rt.state
            .song
            .ctl
            .trim_clip(id, rizz_core::edit::TrimEdge::End, -1920)?;
        rt.state.song.ctl.slip_clip(id, 960)?;
        rt.frame(0.016);
        // Pickup at the first note's onset - material time, slip-free.
        rt.click(&cell_key(&rt.state, 64, 240));
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        let onset = {
            let grid = step_grid(&rt.state);
            let i = rt
                .state
                .notes
                .selected
                .as_ref()
                .map(|(_, i)| *i)
                .expect("selected");
            grid.notes[i].start
        };
        key(&mut rt, rune::Key::Text("p".into()));
        assert_eq!(
            rt.state.notes.step_cursor.expect("cursor"),
            (id, onset),
            "pickup lands exactly at the material onset"
        );
        // Retreat by the dotted eighth: exactly 720 back, no writes.
        rt.click("notes-step-dur-up");
        rt.frame(0.016);
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        let notes_before = step_grid(&rt.state).notes.len();
        rt.click("notes-step-back");
        rt.frame(0.016);
        assert_eq!(
            rt.state.notes.step_cursor.expect("cursor").1,
            (onset - 720).max(0),
            "the dotted retreat is exact or clamped at zero"
        );
        // Down to the eighth triplet: 320 exactly per press.
        for _ in 0..3 {
            rt.click("notes-step-dur-down");
            rt.frame(0.016);
        }
        let at = rt.state.notes.step_cursor.expect("cursor").1;
        rt.click("notes-step-back");
        rt.frame(0.016);
        assert_eq!(
            rt.state.notes.step_cursor.expect("cursor").1,
            (at - 320).max(0),
            "the triplet retreat is exact or clamped"
        );
        // Lean on Back until the origin: clamped exactly, never negative.
        for _ in 0..40 {
            rt.click("notes-step-back");
            rt.frame(0.016);
        }
        assert_eq!(
            rt.state.notes.step_cursor.expect("cursor").1,
            0,
            "clamped home"
        );
        assert_eq!(
            step_grid(&rt.state).notes.len(),
            notes_before,
            "back never writes"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "no undo entries from cursor motion"
        );
        Ok(())
    }
    /// WI-RATCHET-79 pure math: the subdivision fills the span exactly, the
    /// residual ticks distribute one each to the first strikes, and every
    /// strike is contiguous with the next.
    #[test]
    fn ratchet_spacing_distributes_residual_exactly() {
        // Even division: 360 into 3 is exactly 120 each.
        let even = ratchet_strikes(240, 360, 3).expect("even subdivision");
        assert_eq!(
            even,
            vec![(240, 120), (360, 120), (480, 120)],
            "even strikes exact"
        );
        // Residual: 100 into 3 is 34, 33, 33 - first strikes longer by one.
        let residual = ratchet_strikes(0, 100, 3).expect("residual subdivision");
        assert_eq!(
            residual,
            vec![(0, 34), (34, 33), (67, 33)],
            "residual distributes to the first strikes exactly"
        );
        // The general contract: contiguous, inside the span, summing exactly.
        for (duration, count) in [(361, 7), (5, 5), (240, 16), (1000, 3)] {
            let strikes = ratchet_strikes(100, duration, count).expect("subdivides");
            assert_eq!(strikes.len(), count, "exactly count strikes");
            assert_eq!(
                strikes.iter().map(|(_, len)| len).sum::<i64>(),
                duration,
                "the lengths sum to the span exactly"
            );
            for pair in strikes.windows(2) {
                assert_eq!(pair[0].0 + pair[0].1, pair[1].0, "strikes are contiguous");
            }
            assert_eq!(strikes[0].0, 100, "the first attack is the note onset");
            assert_eq!(
                strikes.last().expect("nonempty").0 + strikes.last().expect("nonempty").1,
                100 + duration,
                "the last strike ends exactly at the note end"
            );
            assert!(
                strikes.iter().all(|(_, len)| *len >= 1),
                "no zero-length strike"
            );
        }
        // Refusals: a count past the span means zero-length strikes.
        assert_eq!(ratchet_strikes(0, 4, 5), None, "zero-length strikes refuse");
        assert_eq!(
            ratchet_strikes(0, 100, 1),
            None,
            "a single strike is no ratchet"
        );
        assert_eq!(ratchet_strikes(0, 100, 0), None, "zero count refuses");
    }

    /// WI-RATCHET-79: t opens the ratchet entry; the typed count subdivides
    /// the selected note into exact strikes as one undoable commit, with
    /// the ghost preview showing the attacks before anything writes.
    #[test]
    fn ratchet_entry_subdivides_exactly_as_one_commit() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let cells: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|k| k.starts_with("notes-cell-"))
            .collect();
        rt.click(cells.first().expect("imported notes"));
        rt.frame(0.016);
        let (start, key0, duration, velocity) = {
            let grid = step_grid(&rt.state);
            let i = rt
                .state
                .notes
                .selected
                .as_ref()
                .map(|(_, i)| *i)
                .expect("a selected note");
            let n = grid.notes[i];
            (n.start, n.key, n.duration, n.velocity)
        };
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("t".into()));
        rt.frame(0.016);
        assert!(
            rt.find("notes-ratchet-entry").is_some(),
            "the ratchet entry opens"
        );
        rt.paste("7");
        rt.frame(0.016);
        // The ghost preview shows the subdivision before committing: seven
        // strikes with the residual distributed to the first attacks.
        let strikes = ratchet_strikes(start, duration, 7).expect("preview subdivision");
        assert!(
            rt.find("notes-ratchet-ghost-1").is_some(),
            "the preview shows the first strike"
        );
        let before = step_grid(&rt.state).notes.len();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        assert_eq!(
            grid.notes.len(),
            before + 7 - 1,
            "the original becomes seven strikes"
        );
        // The exact subdivision oracle, computed independently of the
        // implementation: base plus one residual tick for the first strikes.
        let base_len = duration / 7;
        let residual = duration % 7;
        let mut attack = start;
        let mut expected = Vec::new();
        for i in 0..7i64 {
            let len = base_len + if i < residual { 1 } else { 0 };
            expected.push((attack, len));
            attack += len;
        }
        assert_eq!(strikes, expected, "the preview math is the spec math");
        assert_eq!(
            expected.iter().map(|(_, len)| len).sum::<i64>(),
            duration,
            "the strikes fill the span exactly"
        );
        for (attack, len) in &expected {
            assert!(
                grid.notes.iter().any(|n| {
                    n.start == *attack
                        && n.duration == *len
                        && n.key == key0
                        && n.velocity == velocity
                }),
                "strike at {attack} length {len} with the original key and velocity"
            );
        }
        assert!(
            !grid
                .notes
                .iter()
                .any(|n| n.start == start && n.duration == duration),
            "the original undivided note is gone"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before + 1,
            "the whole ratchet is exactly one undo entry"
        );
        assert!(
            rt.find("notes-ratchet-ghost-1").is_none(),
            "the preview clears after the commit"
        );
        assert!(rt.state.song.ctl.undo()?, "undo applies");
        let grid = step_grid(&rt.state);
        assert_eq!(grid.notes.len(), before, "one undo restores the original");
        assert!(
            grid.notes
                .iter()
                .any(|n| n.start == start && n.duration == duration && n.key == key0),
            "the original note returns exactly"
        );
        Ok(())
    }

    /// WI-RATCHET-79: zero-length subdivisions and attacks colliding with
    /// stationary notes refuse whole with an explanation - nothing partial,
    /// no undo entry - and malformed input explains the format.
    #[test]
    fn ratchet_refuses_zero_length_collisions_and_bad_input() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let cells: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|k| k.starts_with("notes-cell-"))
            .collect();
        rt.click(cells.first().expect("imported notes"));
        rt.frame(0.016);
        let (start, key0, duration) = {
            let grid = step_grid(&rt.state);
            let i = rt
                .state
                .notes
                .selected
                .as_ref()
                .map(|(_, i)| *i)
                .expect("a selected note");
            let n = grid.notes[i];
            (n.start, n.key, n.duration)
        };
        let attempt = |rt: &mut Runtime<Studio>, input: &str| {
            rt.update(|_, tx| tx.focus("notes-grid", true));
            rt.frame(0.016);
            key(rt, rune::Key::Text("t".into()));
            rt.frame(0.016);
            rt.paste(input);
            rt.frame(0.016);
            key(rt, rune::Key::Enter);
            rt.frame(0.016);
        };
        let counts = |rt: &Runtime<Studio>| {
            (
                step_grid(&rt.state).notes.len(),
                rt.state.song.ctl.undo_stack().undo_len(),
            )
        };
        // Zero-length: a count past the span can never gate audibly.
        let (notes_before, undo_before) = counts(&rt);
        attempt(&mut rt, "400");
        assert_eq!(
            counts(&rt),
            (notes_before, undo_before),
            "a zero-length subdivision writes nothing"
        );
        assert!(
            rt.state.notice.contains("zero-length")
                || rt.state.notice.contains("too many")
                || rt.state.notice.contains("strikes"),
            "the refusal names the strikes: {}",
            rt.state.notice
        );
        // Malformed input explains the format.
        for input in ["x", "0", "1"] {
            attempt(&mut rt, input);
            assert_eq!(
                counts(&rt),
                (notes_before, undo_before),
                "malformed {input} writes nothing"
            );
        }
        // Collision: a stationary same-pitch note covering a middle attack.
        let clip = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].clone();
        let second_attack = start + duration / 3;
        rt.state
            .song
            .ctl
            .insert_note(&clip, second_attack - 10, key0, 20, 90)?;
        rt.frame(0.016);
        // The direct controller write replaced the clip Arc: re-select the
        // note through its cell so the selection is live again.
        rt.click(cells.first().expect("imported notes"));
        rt.frame(0.016);
        let (notes_blocking, undo_blocking) = counts(&rt);
        // While the colliding draft parses the preview stays empty: the
        // ghost never promises a write the controller would refuse.
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("t".into()));
        rt.frame(0.016);
        rt.paste("3");
        rt.frame(0.016);
        assert!(
            rt.find("notes-ratchet-ghost-1").is_none(),
            "a colliding draft previews nothing"
        );
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        assert_eq!(
            counts(&rt),
            (notes_blocking, undo_blocking),
            "a colliding attack refuses the whole ratchet"
        );
        assert!(
            rt.state.notice.contains("collid") || rt.state.notice.contains("attack"),
            "the refusal names the collision: {}",
            rt.state.notice
        );
        // Escape the rejection state before the control case.
        key(&mut rt, rune::Key::Escape);
        rt.frame(0.016);
        // Control: a stationary note on a different pitch never blocks.
        let clip = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].clone();
        rt.state.song.ctl.remove_note(
            &clip,
            step_grid(&rt.state)
                .notes
                .iter()
                .position(|n| n.start == second_attack - 10 && n.key == key0)
                .expect("the blocking note"),
        )?;
        let clip = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].clone();
        rt.state
            .song
            .ctl
            .insert_note(&clip, second_attack - 10, key0 + 1, 20, 90)?;
        rt.frame(0.016);
        rt.click(cells.first().expect("imported notes"));
        rt.frame(0.016);
        attempt(&mut rt, "3");
        assert!(
            step_grid(&rt.state).notes.len() > notes_blocking,
            "a different pitch never blocks the ratchet"
        );
        Ok(())
    }
    /// WI-REST-70: n rests the cursor forward by the exact chosen duration
    /// without writing - no undo entry, pitch and velocity untouched - and
    /// clamps exactly at the clip end instead of overshooting it.
    #[test]
    fn step_rest_advances_without_writes_and_stops_at_clip_end() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        let len = step_grid(&rt.state).bars * BAR;
        let notes_before = step_grid(&rt.state).notes.len();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        // Default eighth rests: exact multiples of 480.
        key(&mut rt, rune::Key::Text("n".into()));
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(480),
            "the first rest lands exactly one duration forward"
        );
        key(&mut rt, rune::Key::Text("n".into()));
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(960),
            "rests accumulate exactly"
        );
        // The explicit rest length follows the chosen duration: lengthen to
        // the quarter and the next rest advances exactly 960.
        rt.click("notes-step-dur-up");
        rt.frame(0.016);
        rt.click("notes-step-dur-up");
        rt.frame(0.016);
        assert_eq!(rt.state.notes.step_duration, Some(960));
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("n".into()));
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(1920),
            "the rest length is the chosen duration exactly"
        );
        // Nothing written, nothing undoable, pitch and velocity retained.
        assert_eq!(
            step_grid(&rt.state).notes.len(),
            notes_before,
            "a rest never writes"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "a rest is not an edit: undo depth unchanged"
        );
        assert_eq!(
            rt.state.notes.step_key, None,
            "the configured pitch is untouched"
        );
        // Lean on the rest: the cursor clamps exactly at the clip end and
        // never passes it, however often the key repeats.
        for _ in 0..200 {
            key(&mut rt, rune::Key::Text("n".into()));
        }
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(len),
            "rests clamp exactly at the clip end"
        );
        key(&mut rt, rune::Key::Text("n".into()));
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(len),
            "the clip-end stop holds"
        );
        assert_eq!(
            step_grid(&rt.state).notes.len(),
            notes_before,
            "still nothing written after the stop"
        );
        // A rest positions the next insert: writing there lands exactly at
        // the rested cursor, which is the whole point of resting.
        rt.click("notes-step-dur-down");
        rt.frame(0.016);
        let id = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].id();
        rt.update(move |s, _| {
            s.notes.step_cursor = Some((id, 480));
        });
        rt.frame(0.016);
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        assert!(
            grid.notes.iter().any(|n| n.start == 480),
            "the insert writes exactly at the rested cursor"
        );
        Ok(())
    }

    /// WI-REST-70: pickup and rest compose - pick up a figure's onset, rest
    /// over a beat, continue writing - all in material time, all exact.
    #[test]
    fn rest_composes_with_pickup_exactly() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        rt.click(&cell_key(&rt.state, 64, 240));
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        let onset = {
            let grid = step_grid(&rt.state);
            let i = rt
                .state
                .notes
                .selected
                .as_ref()
                .map(|(_, i)| *i)
                .expect("a selected note");
            grid.notes[i].start
        };
        key(&mut rt, rune::Key::Text("p".into()));
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(onset),
            "pickup lands at the onset"
        );
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Text("n".into()));
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(onset + 480),
            "the rest advances exactly from the picked-up onset"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "the rest after pickup is still no edit"
        );
        // Back and rest are symmetric: retreating exactly undoes the rest.
        rt.click("notes-step-back");
        rt.frame(0.016);
        assert_eq!(
            rt.state.notes.step_cursor.map(|(_, tick)| tick),
            Some(onset),
            "back exactly undoes the rest motion"
        );
        Ok(())
    }
    /// WI-STRIKEGATE-88 parse: a bare count is the full gate, a fraction
    /// token sets the gate exactly, and zero or over-full gates are their
    /// own rejections.
    #[test]
    fn ratchet_gate_parse_is_exact_about_counts_fractions_and_zero() {
        assert_eq!(parse_ratchet("3"), Ok((3, 1, 1)), "a bare count is legato");
        assert_eq!(parse_ratchet("4 1/2"), Ok((4, 1, 2)));
        assert_eq!(parse_ratchet("16 3/4"), Ok((16, 3, 4)));
        assert_eq!(parse_ratchet("4 1/1"), Ok((4, 1, 1)));
        assert_eq!(
            parse_ratchet("4 0/2"),
            Err(RatchetRejection::ZeroGate),
            "a zero numerator is the zero-gate rejection"
        );
        assert_eq!(
            parse_ratchet("4 0"),
            Err(RatchetRejection::ZeroGate),
            "a bare zero gate is the zero-gate rejection"
        );
        for bad in [
            "4 1/0", "4 5/4", "4 x", "4 1/2/3", "1", "0", "x", "", "4 2 1/2",
        ] {
            assert_eq!(
                parse_ratchet(bad),
                Err(RatchetRejection::Malformed),
                "{bad:?} is malformed, not a write"
            );
        }
    }

    /// WI-STRIKEGATE-88 pure math: the attack lattice subdivides the span
    /// exactly as the legato ratchet, and every strike sounds for exactly
    /// the gate fraction of its own spacing or the batch refuses.
    #[test]
    fn ratchet_gated_strikes_preserve_the_lattice_exactly() {
        // Even subdivision: 960 into 4 slots of 240, half gate sounds 120.
        let strikes = ratchet_strikes_gated(0, 960, 4, 1, 2).expect("even half-gate");
        assert_eq!(
            strikes,
            vec![(0, 120), (240, 120), (480, 120), (720, 120)],
            "attacks keep the exact lattice, lengths are the gate"
        );
        // The residual still distributes to the first attacks: 961 into 4
        // slots of 241, 240, 240, 240 - and half of 241 is fractional, so
        // the whole batch refuses rather than rounding one strike.
        assert!(
            ratchet_strikes_gated(0, 961, 4, 1, 2).is_none(),
            "one fractional strike refuses the batch"
        );
        // 963 into 3 slots of 321 each: half of 321 is fractional, but
        // quarters of 964 divide evenly into 241 slots at three-quarters...
        assert!(
            ratchet_strikes_gated(0, 963, 3, 1, 2).is_none(),
            "odd spacing at half gate is fractional"
        );
        // 960 into 4 at three-quarters: 180 exactly, releases inside slots.
        let strikes = ratchet_strikes_gated(100, 960, 4, 3, 4).expect("three-quarter gate");
        assert_eq!(
            strikes,
            vec![(100, 180), (340, 180), (580, 180), (820, 180)],
            "the onset offset carries through exactly"
        );
        // The full gate is exactly the legato ratchet.
        assert_eq!(
            ratchet_strikes_gated(0, 961, 4, 1, 1),
            ratchet_strikes(0, 961, 4),
            "full gate is the legato lattice"
        );
        // Attack positions are gate-independent: the lattice is the span's.
        for (num, den) in [(1, 2), (3, 4), (1, 1)] {
            let gated = ratchet_strikes_gated(0, 960, 4, num, den).expect("valid gate");
            let legato = ratchet_strikes(0, 960, 4).expect("lattice");
            assert_eq!(
                gated.iter().map(|(a, _)| *a).collect::<Vec<_>>(),
                legato.iter().map(|(a, _)| *a).collect::<Vec<_>>(),
                "the attack lattice is preserved exactly at every gate"
            );
        }
        // Invalid gate shapes refuse outright.
        assert!(
            ratchet_strikes_gated(0, 960, 4, 0, 2).is_none(),
            "zero gate"
        );
        assert!(
            ratchet_strikes_gated(0, 960, 4, 5, 4).is_none(),
            "over-full gate"
        );
        assert!(
            ratchet_strikes_gated(0, 960, 4, 1, 0).is_none(),
            "zero denominator"
        );
    }

    /// WI-STRIKEGATE-88 integration: the typed gate writes gated strikes as
    /// one undo entry, the draft previews exact sounding lengths, and the
    /// readout shows the exact first and last release while drafting.
    #[test]
    fn ratchet_gate_entry_writes_gated_strikes_with_exact_releases() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let cells: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|k| k.starts_with("notes-cell-"))
            .collect();
        rt.click(cells.first().expect("imported notes"));
        rt.frame(0.016);
        let (start, key0, duration) = {
            let grid = step_grid(&rt.state);
            let i = rt
                .state
                .notes
                .selected
                .as_ref()
                .map(|(_, i)| *i)
                .expect("a selected note");
            let n = grid.notes[i];
            (n.start, n.key, n.duration)
        };
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("t".into()));
        rt.frame(0.016);
        rt.paste("4 1/2");
        rt.frame(0.016);
        let count = 4i64;
        let spacing = duration / count;
        assert_eq!(
            duration % count,
            0,
            "the fixture note divides evenly for this oracle"
        );
        let sounding = spacing / 2;
        // The readout shows the exact first and last release while drafting.
        let first_release = start + sounding;
        let last_release = start + (count - 1) * spacing + sounding;
        // The readout never overlaps another text or control (structural
        // containers enclose it legitimately).
        {
            let elements = rt.elements();
            let mine = elements
                .iter()
                .find(|e| e.key.as_deref() == Some("notes-ratchet-release"))
                .expect("readout element");
            for other in &elements {
                let structural = matches!(
                    other.key.as_deref(),
                    Some("notes-toolbar") | Some("notes-editor") | Some("notes-panel")
                );
                if (other.text.is_some() || other.key.is_some())
                    && !structural
                    && !std::ptr::eq(other, mine)
                {
                    let overlap = mine.rect[0] < other.rect[0] + other.rect[2]
                        && other.rect[0] < mine.rect[0] + mine.rect[2]
                        && mine.rect[1] < other.rect[1] + other.rect[3]
                        && other.rect[1] < mine.rect[1] + mine.rect[3];
                    assert!(
                        !overlap,
                        "the release readout overlaps {:?}/{:?}",
                        other.key.as_deref(),
                        other.text.as_deref()
                    );
                }
            }
        }
        let line = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .find(|t| t.contains("first rel") && t.contains("last rel"))
            .expect("the draft shows the exact releases");
        assert!(
            line.contains(&format!("first rel {first_release}")),
            "first release exact in ticks: {line}"
        );
        assert!(
            line.contains(&format!("last rel {last_release}")),
            "last release exact in ticks: {line}"
        );
        let before = step_grid(&rt.state).notes.len();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        assert_eq!(
            grid.notes.len(),
            before + 3,
            "the original becomes four strikes"
        );
        for k in 0..count {
            let attack = start + k * spacing;
            assert!(
                grid.notes
                    .iter()
                    .any(|n| n.start == attack && n.duration == sounding && n.key == key0),
                "strike {k} attacks at {attack} sounding exactly {sounding}"
            );
        }
        // No strike is legato-length: the gate is real, not a relabel.
        assert!(
            !grid
                .notes
                .iter()
                .any(|n| n.start == start && n.duration == spacing),
            "no strike sounds for the whole spacing"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before + 1,
            "the gated ratchet is exactly one undo entry"
        );
        Ok(())
    }

    /// WI-STRIKEGATE-88 refusals: the zero gate and the fractional
    /// subdivision write nothing, keep the undo depth, and explain.
    #[test]
    fn ratchet_gate_refuses_zero_and_fractional_without_writes() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let cells: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|k| k.starts_with("notes-cell-"))
            .collect();
        rt.click(cells.first().expect("imported notes"));
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        // Zero gate: the rejection says so, nothing writes.
        key(&mut rt, rune::Key::Text("t".into()));
        rt.frame(0.016);
        rt.paste("4 0/2");
        rt.frame(0.016);
        let before = step_grid(&rt.state).notes.clone();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        assert_eq!(
            step_grid(&rt.state).notes,
            before,
            "the zero gate writes nothing"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "the zero gate adds no undo entry"
        );
        assert!(
            rt.state.notice.contains('0') || rt.state.notice.to_lowercase().contains("zero"),
            "the rejection names the zero gate: {}",
            rt.state.notice
        );
        key(&mut rt, rune::Key::Escape);
        rt.frame(0.016);
        // Fractional: a count whose spacing cannot halve into whole ticks.
        // The oracle reads the selected note's own duration and picks the
        // smallest count leaving at least one odd spacing at the half gate.
        rt.click(cells.first().expect("imported notes"));
        rt.frame(0.016);
        let duration = {
            let grid = step_grid(&rt.state);
            let i = rt
                .state
                .notes
                .selected
                .as_ref()
                .map(|(_, i)| *i)
                .expect("the note is selected again");
            grid.notes[i].duration
        };
        let count = (2..=9i64)
            .find(|c| {
                let base = duration / c;
                let extra = duration % c;
                base >= 2 && (0..*c).any(|i| (base + i64::from(i < extra)) % 2 == 1)
            })
            .expect("some small count subdivides the fixture oddly");
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("t".into()));
        rt.frame(0.016);
        rt.paste(&format!("{count} 1/2"));
        rt.frame(0.016);
        // The ghost hides: the preview never promises a fractional write.
        assert!(
            rt.find("notes-ratchet-ghost-1").is_none(),
            "the preview hides when the gate cannot write exactly"
        );
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        assert_eq!(
            step_grid(&rt.state).notes.len(),
            before.len(),
            "the fractional gate writes nothing"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "the fractional gate adds no undo entry"
        );
        assert!(
            !rt.state.notice.is_empty(),
            "the fractional refusal explains itself"
        );
        Ok(())
    }
    /// WI-REPEATVEL-86 parse: the optional third token is the signed
    /// velocity increment per strike; everything else about the syntax is
    /// unchanged.
    #[test]
    fn repeat_parse_accepts_signed_increments_exactly() {
        let beat = BAR / 4;
        assert_eq!(
            parse_repeat("3 0.5", beat),
            Ok((3, beat / 2, 0)),
            "no increment is zero"
        );
        assert_eq!(parse_repeat("3 0.5 -5", beat), Ok((3, beat / 2, -5)));
        assert_eq!(parse_repeat("3 0.5 +8", beat), Ok((3, beat / 2, 8)));
        assert_eq!(
            parse_repeat("3 0.5 8", beat),
            Ok((3, beat / 2, 8)),
            "bare is positive"
        );
        assert_eq!(parse_repeat("3 0.5 0", beat), Ok((3, beat / 2, 0)));
        for bad in [
            "3 0.5 x",
            "3 0.5 1.5",
            "3 0.5 -",
            "3 0.5 2 3",
            "3 0.5 +",
            "x 0.5 2",
        ] {
            assert_eq!(
                parse_repeat(bad, beat),
                Err(RepeatRejection::Malformed),
                "{bad:?}"
            );
        }
    }

    /// WI-REPEATVEL-86 pure math: copy k sounds at base + k*increment
    /// exactly, and the first out-of-range result refuses the whole list.
    #[test]
    fn repeat_velocities_are_cumulative_and_range_checked() {
        assert_eq!(
            repeat_velocities(100, 3, -5),
            Some(vec![95, 90, 85]),
            "cumulative per strike, first copy one step down"
        );
        assert_eq!(repeat_velocities(90, 2, 8), Some(vec![98, 106]));
        assert_eq!(repeat_velocities(100, 2, 0), Some(vec![100, 100]));
        assert_eq!(
            repeat_velocities(100, 4, -30),
            None,
            "copy three would fall below 1 - the whole batch refuses"
        );
        assert_eq!(repeat_velocities(120, 2, 8), None, "copy one passes 127");
        assert_eq!(repeat_velocities(1, 1, -1), None, "zero is not a velocity");
        assert_eq!(
            repeat_velocities(127, 1, 0),
            Some(vec![127]),
            "the boundary holds"
        );
    }

    /// WI-REPEATVEL-86 integration: the typed increment writes cumulative
    /// velocities as one atomic commit, and the draft readout names the
    /// exact first and last velocity.
    #[test]
    fn repeat_velocity_increment_writes_cumulative_as_one_commit() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let cells: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|k| k.starts_with("notes-cell-"))
            .collect();
        rt.click(cells.first().expect("imported notes"));
        rt.frame(0.016);
        let (start, key0, duration, velocity) = {
            let grid = step_grid(&rt.state);
            let i = rt
                .state
                .notes
                .selected
                .as_ref()
                .map(|(_, i)| *i)
                .expect("a selected note");
            let n = grid.notes[i];
            (n.start, n.key, n.duration, n.velocity)
        };
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("r".into()));
        rt.frame(0.016);
        rt.paste("3 0.5 -5");
        rt.frame(0.016);
        // The readout names the exact first and last velocity while drafting.
        let line = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .find(|t| t.contains("first vel") && t.contains("last vel"))
            .expect("the draft shows the exact velocities");
        assert!(
            line.contains(&format!("first vel {}", velocity - 5)),
            "first copy velocity exact: {line}"
        );
        assert!(
            line.contains(&format!("last vel {}", velocity - 15)),
            "last copy velocity exact: {line}"
        );
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        let notes_before = step_grid(&rt.state).notes.len();
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        assert_eq!(grid.notes.len(), notes_before + 3, "three copies");
        let beat = BAR / 4;
        for k in 1..=3i64 {
            let expect_start = start + k * (beat / 2);
            let expect_vel = (velocity as i64 - 5 * k) as u8;
            assert!(
                grid.notes.iter().any(|n| {
                    n.start == expect_start
                        && n.duration == duration
                        && n.key == key0
                        && n.velocity == expect_vel
                }),
                "copy {k} at {expect_start} velocity {expect_vel}"
            );
        }
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before + 1,
            "the whole batch is exactly one undo entry"
        );
        Ok(())
    }

    /// WI-REPEATVEL-86 refusal: an increment driving any copy out of range
    /// writes nothing, keeps the undo depth, hides the preview promise,
    /// and explains itself.
    #[test]
    fn repeat_velocity_out_of_range_refuses_atomically() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        let cells: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|k| k.starts_with("notes-cell-"))
            .collect();
        rt.click(cells.first().expect("imported notes"));
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("notes-grid", true));
        rt.frame(0.016);
        key(&mut rt, rune::Key::Text("r".into()));
        rt.frame(0.016);
        // -99 twice drives every fixture velocity below 1 by copy two.
        rt.paste("2 0.5 -99");
        rt.frame(0.016);
        assert!(
            rt.find("notes-repeat-ghost-1").is_none(),
            "the preview hides when the batch cannot write as a whole"
        );
        let before = step_grid(&rt.state).notes.clone();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        assert_eq!(step_grid(&rt.state).notes, before, "nothing writes");
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "no undo entry"
        );
        assert!(
            rt.state.notice.to_lowercase().contains("velocity"),
            "the refusal names the velocity: {}",
            rt.state.notice
        );
        Ok(())
    }
    /// WI-OCTAVE-84 pure math: the shift applies to every tone of the
    /// inversion-voiced shape, and the move is exactly the boundary - the
    /// highest tone landing on 127 or the lowest on 0 still writes.
    #[test]
    fn octave_shift_fits_exactly_at_the_pitch_boundaries() {
        // Root-position major at key 60: tones 60, 64, 67 - both moves fit.
        assert!(octave_shift_fits(60, ChordShape::Major, 0, 0, 12));
        assert!(octave_shift_fits(60, ChordShape::Major, 0, 0, -12));
        // The exact ceiling: a root-position major triad tops at key+7, so
        // key 108 shifted up lands its fifth exactly on 127 and writes.
        assert!(
            octave_shift_fits(108, ChordShape::Major, 0, 0, 12),
            "fifth lands on 127 exactly"
        );
        assert!(
            !octave_shift_fits(109, ChordShape::Major, 0, 0, 12),
            "fifth passes 127"
        );
        // The exact floor: lowest tone 12 - 12 = 0 still writes.
        assert!(
            octave_shift_fits(12, ChordShape::Major, 0, 0, -12),
            "tone 0 is valid"
        );
        assert!(
            !octave_shift_fits(11, ChordShape::Major, 0, 0, -12),
            "tone -1 is not"
        );
        // Inversions rotate tones up: first-inversion major at key 4 voices
        // 8, 11, 16 - the lowest inverted tone governs the down move.
        assert!(
            !octave_shift_fits(4, ChordShape::Major, 1, 0, -12),
            "inverted tone underflows"
        );
        assert!(
            octave_shift_fits(8, ChordShape::Major, 1, 0, -12),
            "8-12+4=0 exactly"
        );
        // The key itself may pass 127 in inversion arithmetic without a
        // sounding tone there: what matters is the voiced tones only.
        assert!(
            octave_shift_fits(120, ChordShape::Major, 2, 0, -12),
            "down from a high key fits regardless of inversion"
        );
    }

    /// WI-OCTAVE-84 integration: the octave actions shift the stamped
    /// voicing exactly one octave, the labels reveal every exact tone, and
    /// duration and velocity write exactly as configured.
    #[test]
    fn octave_actions_shift_the_stamped_voicing_exactly() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        rt.click("notes-chord");
        rt.frame(0.016);
        for (key, up) in [("notes-octave-down", false), ("notes-octave-up", true)] {
            assert!(
                rt.find(key).is_some(),
                "the octave {up} control mounts with the chord armed"
            );
        }
        // The up control's label reveals every exact tone of the shifted
        // voicing: C major at key 60 shifted up voices C5 E5 G5.
        let control = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("notes-octave-up"))
            .expect("octave up control");
        assert!(
            control
                .label
                .as_deref()
                .is_some_and(|l| l.contains("C5 E5 G5")),
            "the label reveals every shifted tone: {:?}",
            control.label
        );
        // Configure a non-default duration and velocity, then shift up and
        // stamp: the tones move exactly twelve semitones, nothing else.
        rt.update(|s, _| {
            s.notes.step_duration = Some(240);
            s.notes.new_velocity = Some(77);
        });
        rt.frame(0.016);
        rt.click("notes-octave-up");
        rt.frame(0.016);
        // The inversion control's voicing label follows the shift exactly -
        // control, ghost and write never disagree.
        let inversion_control = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("notes-inversion"))
            .expect("inversion control");
        assert!(
            inversion_control
                .label
                .as_deref()
                .is_some_and(|l| l.contains("C5 E5 G5")),
            "the inversion voicing follows the octave: {:?}",
            inversion_control.label
        );
        let before = step_grid(&rt.state).notes.len();
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        assert_eq!(grid.notes.len(), before + 3, "the triad stamps three tones");
        let mut keys: Vec<u8> = grid.notes[before..].iter().map(|n| n.key).collect();
        keys.sort();
        assert_eq!(keys, vec![72, 76, 79], "C5 E5 G5 exactly - one octave up");
        for note in &grid.notes[before..] {
            assert_eq!(note.duration, 240, "the duration is preserved exactly");
            assert_eq!(note.velocity, 77, "the dynamics are preserved exactly");
        }
        // Down past the root returns exactly to the unshifted voicing.
        rt.click("notes-octave-down");
        rt.frame(0.016);
        let before = step_grid(&rt.state).notes.len();
        rt.click("notes-step-insert");
        rt.frame(0.016);
        let grid = step_grid(&rt.state);
        let mut keys: Vec<u8> = grid.notes[before..].iter().map(|n| n.key).collect();
        keys.sort();
        assert_eq!(keys, vec![60, 64, 67], "back to C4 E4 G4 exactly");
        Ok(())
    }

    /// WI-OCTAVE-84 boundaries: the entire move disables when any inverted
    /// tone would overflow, and the disabled control says why.
    #[test]
    fn octave_moves_disable_when_any_tone_would_overflow() -> anyhow::Result<()> {
        let mut rt = step_runtime()?;
        rt.frame(0.);
        rt.click("notes-chord");
        rt.frame(0.016);
        // A high key: C major at 120 voices 120, 124, 127 - octave up would
        // push every tone over, so the move disables entirely.
        rt.update(|s, _| s.notes.step_key = Some(120));
        rt.frame(0.016);
        let up = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("notes-octave-up"))
            .expect("octave up control");
        assert!(up.disabled, "octave up disables at the ceiling");
        assert!(
            !up.disabled || up.label.as_deref().is_some_and(|l| !l.is_empty()),
            "the disabled control still explains itself"
        );
        // The down move still fits and writes exactly.
        let down = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("notes-octave-down"))
            .expect("octave down control");
        assert!(!down.disabled, "octave down still fits from 120");
        // A low key with an inversion: first inversion at key 2 voices
        // 6, 9, 14 - octave down underflows the lowest inverted tone.
        rt.update(|s, _| {
            s.notes.step_key = Some(2);
            s.notes.inversion = Some(1);
        });
        rt.frame(0.016);
        let down = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("notes-octave-down"))
            .expect("octave down control");
        assert!(
            down.disabled,
            "octave down disables on the inverted underflow"
        );
        let up = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("notes-octave-up"))
            .expect("octave up control");
        assert!(!up.disabled, "octave up still fits from the floor");
        Ok(())
    }

    /// WI-OCTAVE-84 geometry: the pair mounts exactly at its verified
    /// width boundary and yields below it rather than printing under the
    /// velocity label.
    #[test]
    fn octave_pair_yields_below_its_verified_width() -> anyhow::Result<()> {
        for (w, expect) in [(1400., false), (1419., false), (1420., true), (1920., true)] {
            let mut rt = studio_runtime_sized(w, 1080.)?;
            rt.frame(0.);
            rt.click("notes-chord");
            rt.frame(0.016);
            assert_eq!(
                rt.find("notes-octave-up").is_some(),
                expect,
                "octave pair at w={w}"
            );
            // Inversion has its own wider band and stays mounted
            // throughout - the pair alone yields.
            assert!(
                rt.find("notes-inversion").is_some(),
                "inversion stays at w={w}"
            );
        }
        // At the exact boundary the pair clears every text and control in
        // its row (structural containers enclose it legitimately).
        let mut rt = studio_runtime_sized(1420., 1080.)?;
        rt.frame(0.);
        rt.click("notes-chord");
        rt.frame(0.016);
        let elements = rt.elements();
        for key in ["notes-octave-down", "notes-octave-up"] {
            let mine = elements
                .iter()
                .find(|e| e.key.as_deref() == Some(key))
                .expect("octave control");
            for other in &elements {
                let structural = matches!(
                    other.key.as_deref(),
                    Some("notes-toolbar") | Some("notes-editor") | Some("notes-panel")
                ) || other.key.as_deref() == Some(key);
                // The control's own face text renders inside it - child
                // content, not a collision.
                let contained = other.rect[0] >= mine.rect[0]
                    && other.rect[1] >= mine.rect[1]
                    && other.rect[0] + other.rect[2] <= mine.rect[0] + mine.rect[2]
                    && other.rect[1] + other.rect[3] <= mine.rect[1] + mine.rect[3];
                if (other.text.is_some() || other.key.is_some())
                    && !structural
                    && !contained
                    && !std::ptr::eq(other, mine)
                {
                    let overlap = mine.rect[0] < other.rect[0] + other.rect[2]
                        && other.rect[0] < mine.rect[0] + mine.rect[2]
                        && mine.rect[1] < other.rect[1] + other.rect[3]
                        && other.rect[1] < mine.rect[1] + mine.rect[3];
                    assert!(
                        !overlap,
                        "{key} overlaps {:?}/{:?} at the boundary",
                        other.key.as_deref(),
                        other.text.as_deref()
                    );
                }
            }
        }
        Ok(())
    }
}
