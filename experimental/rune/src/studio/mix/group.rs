//! Explicit relative edits. Marks have no effect on the bank's single active
//! descendant or on the ordinary per-strip controls.
use super::*;

const GAIN: &str = "mix-group-db";
const PAN: &str = "mix-group-pan";

#[derive(Default)]
pub(super) struct State {
    selection: Option<Selection>,
    generation: u64,
    editing: bool,
    drafts: [TextEdit; 2],
    retired: TextEdit,
    error: Option<String>,
    #[cfg(feature = "workspace-experimental")]
    summary: rune::RetainedRegion,
}

struct Selection {
    session: rizz_core::ProjectId,
    snapshot: Arc<rizz_core::Document>,
    revision: u64,
    folded: HashSet<TrackId>,
    tracks: HashSet<TrackId>,
}

impl Selection {
    fn current(&self, s: &Studio) -> bool {
        self.session == s.session_id
            && self.revision == s.song.ctl.document_revision()
            && Arc::ptr_eq(&self.snapshot, s.song.doc())
            && self.folded == s.mix.folded_groups
    }
}

fn selection(s: &Studio) -> Option<&Selection> {
    s.mix
        .group
        .selection
        .as_ref()
        .filter(|group| group.current(s))
}

pub(super) fn count(s: &Studio) -> usize {
    selection(s).map_or(0, |group| group.tracks.len())
}

fn marked(s: &Studio, id: TrackId) -> bool {
    selection(s).is_some_and(|group| group.tracks.contains(&id))
}

pub(super) fn select_label(s: &Studio, track: &Track) -> String {
    let status = if marked(s, track.id()) {
        "marked"
    } else {
        "unmarked"
    };
    format!(
        "Select {}, {status} for group mix. X toggles mark",
        track.name()
    )
}

fn close(s: &mut Studio, tx: &mut Tx, clear: bool) {
    let state = &mut s.mix.group;
    if clear {
        state.selection = None;
    }
    state.generation = state.generation.wrapping_add(1);
    state.editing = false;
    if state.error.take().as_deref() == Some(s.notice.as_str()) {
        s.notice.clear();
    }
    tx.focus("mix-bank", false);
    tx.instant();
}

pub(super) fn discard_stale(s: &mut Studio, tx: &mut Tx) -> bool {
    if s.mix.group.selection.is_none() || selection(s).is_some() {
        return false;
    }
    if s.mix.group.editing {
        close(s, tx, true);
        s.notice = "Mixer changed · mark the strips again".into();
    } else {
        s.mix.group.selection = None;
        tx.instant();
    }
    true
}

fn busy(s: &Studio) -> bool {
    #[cfg(feature = "workspace-experimental")]
    if s.mix.navigator.is_open() {
        return true;
    }
    s.mix.entry.is_some()
        || s.mix.routing_entry.is_some()
        || s.mix.popup.is_some()
        || !s.mix.sends.gestures.is_empty()
        || s.mix.controls.borrow().values().any(Control::active)
        || s.mix
            .routing_controls
            .borrow()
            .values()
            .any(Control::active)
}

fn toggle(s: &mut Studio, id: TrackId, tx: &mut Tx) {
    if s.mix.group.editing
        || busy(s)
        || !bank::Projection::for_view(s)
            .order
            .contains(&MixerStrip::Track(id))
    {
        return;
    }
    if selection(s).is_none() {
        s.mix.group.selection = Some(Selection {
            session: s.session_id,
            snapshot: s.song.doc().clone(),
            revision: s.song.ctl.document_revision(),
            folded: s.mix.folded_groups.clone(),
            tracks: HashSet::new(),
        });
    }
    let state = &mut s.mix.group;
    let group = state.selection.as_mut().unwrap();
    if !group.tracks.insert(id) {
        group.tracks.remove(&id);
        if group.tracks.is_empty() {
            state.selection = None;
        }
    }
    state.generation = state.generation.wrapping_add(1);
    tx.focus("mix-bank", false);
    tx.instant();
}

pub(super) fn mark(s: &Studio, track: &Track, index: usize, t: Tokens) -> El {
    let id = track.id();
    let checked = marked(s, id);
    let generation = s.mix.group.generation;
    let revision = s.song.ctl.document_revision();
    let session = s.session_id;
    // A held pointer press must not follow a new document or changed marks.
    el().key(format!(
        "mix-mark-owner-{session}-{revision}-{generation}-{id}"
    ))
    .size(32., 20.)
    .child(
        route_text_button(
            format!("mix-mark-{id}"),
            format!("Mark {} for group mix (X)", track.name()),
            format!("{}{:02}", if checked { "✓" } else { "+" }, index + 1),
            checked,
            [32., 20.],
            "X marks or unmarks this strip · G adjusts marked strips together · Esc clears".into(),
            t,
        )
        .focusable(false)
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            if s.session_id == session
                && s.song.ctl.document_revision() == revision
                && s.mix.group.generation == generation
                && !s.mix.group.editing
                && !busy(s)
            {
                s.mix.control_row = MixerControlRow::Select;
                s.mix.control_column = 0;
                move_mixer_cursor(s, MixerStrip::Track(id), tx);
                toggle(s, id, tx);
            }
        }),
    )
}

fn open(s: &mut Studio, tx: &mut Tx) {
    if s.mix.group.editing || busy(s) || discard_stale(s, tx) {
        return;
    }
    if count(s) == 0 {
        s.notice = "Mark strips with X or their numbered buttons first".into();
        return;
    }
    let state = &mut s.mix.group;
    state.generation = state.generation.wrapping_add(1);
    state.editing = true;
    state.drafts = Default::default();
    tx.focus(GAIN, false);
    tx.instant();
}

pub(super) fn shortcut(s: &mut Studio, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
    match &event.key {
        Key::Text(k) if k.eq_ignore_ascii_case("x") => {
            if let Some(MixerStrip::Track(id)) =
                resolve_mixer_cursor(s, &bank::Projection::for_view(s).order)
            {
                toggle(s, id, tx);
            }
        }
        Key::Text(k) if k.eq_ignore_ascii_case("g") => open(s, tx),
        Key::Escape if count(s) > 0 => close(s, tx, true),
        _ => return false,
    }
    true
}

pub(super) fn trigger(s: &Studio, count: usize, t: Tokens) -> El {
    let generation = s.mix.group.generation;
    let session = s.session_id;
    el().key(format!("mix-marked-{session}-{generation}"))
        .size(82., 24.)
        .child(
            route_text_button(
                "mix-group-edit".into(),
                format!("Adjust gain and pan for {count} marked strips (G)"),
                format!("Group {count} · G"),
                true,
                [82., 24.],
                "Edit relative gain and pan · X toggles membership · Escape clears marks".into(),
                t,
            )
            .focusable(false)
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                if s.session_id == session && s.mix.group.generation == generation {
                    open(s, tx);
                }
            }),
        )
}

// These are signed offsets, not absolute Parameter values. A 120-point pan
// move or +10 dB can be valid. The controller checks each resulting value.
fn offset(edit: &TextEdit, unit: &str) -> Option<f32> {
    let value = edit.text.trim().to_ascii_lowercase().replace('−', "-");
    if value.is_empty() {
        return Some(0.);
    }
    value
        .strip_suffix(unit)
        .unwrap_or(&value)
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|n| n.is_finite())
}

fn submit(s: &mut Studio, generation: u64, tx: &mut Tx) {
    if !s.mix.group.editing || generation != s.mix.group.generation || discard_stale(s, tx) {
        return;
    }
    let Some(group) = selection(s) else {
        return;
    };
    let [db, pan] = &s.mix.group.drafts;
    let (message, focus) = match (offset(db, "db"), offset(pan, "%")) {
        (None, _) => ("Enter a finite gain offset in dB".to_owned(), GAIN),
        (_, None) => ("Enter a finite pan offset in %".to_owned(), PAN),
        _ if busy(s) => ("Finish the active edit first".to_owned(), GAIN),
        (Some(db), Some(pan)) => {
            let snapshot = group.snapshot.clone();
            let revision = group.revision;
            let ids: Vec<_> = group.tracks.iter().copied().collect();
            s.run(|ctl| ctl.adjust_group_mix(&snapshot, revision, &ids, db, pan / 100.));
            if s.notice.is_empty() {
                close(s, tx, true);
                return;
            }
            (s.notice.clone(), GAIN)
        }
    };
    s.mix.group.error = Some(message);
    tx.focus(focus, false);
    tx.instant();
}

#[cfg(feature = "workspace-experimental")]
fn summary(s: &Studio, t: Tokens, width: f32) -> El {
    use crate::workspace_ui::strip_meter::{GroupValue, NarrowGroupModel, group_view};
    fn spread(values: impl Iterator<Item = f32>) -> GroupValue {
        let Some((min, max)) = values
            .map(|v| (v, v))
            .reduce(|(lo, hi), (v, _)| (lo.min(v), hi.max(v)))
        else {
            return GroupValue::None;
        };
        if min == max {
            GroupValue::Uniform(min)
        } else {
            GroupValue::Mixed { min, max }
        }
    }
    s.mix
        .group
        .summary
        .view("mix-group-summary", move |s: &Studio, cx| {
            let Some(group) = selection(s) else {
                return el();
            };
            let tracks = group
                .snapshot
                .tracks()
                .iter()
                .filter(|track| group.tracks.contains(&track.id()));
            let gains = tracks.clone().map(|track| track.volume_db().get());
            // Silent members stay silent and impose no finite dB constraint.
            let finite = gains.clone().filter(|db| db.is_finite());
            let Some(loudest) = finite.clone().reduce(f32::max) else {
                return text("All selected faders are silent · only pan can change")
                    .font(CAPTION)
                    .color(t.text);
            };
            let quietest = finite.reduce(f32::min).unwrap_or(loudest);
            let model = NarrowGroupModel {
                key: "mix".into(),
                count: group.tracks.len(),
                gain: spread(gains),
                pan: spread(tracks.map(|track| track.pan() * 100.)),
                min_db: rizz_engine::VOLUME_FLOOR_DB - quietest,
                max_db: Parameter::Volume.bounds().1 - loudest,
                revision: group.revision,
            };
            group_view(s, cx, t, &model, width)
        })
        .size(width, 36.)
}

pub(super) fn editor(s: &Studio, w: f32, h: f32, t: Tokens) -> Option<El> {
    let state = &s.mix.group;
    if !state.editing {
        return None;
    }
    let generation = state.generation;
    let session = s.session_id;
    let n = state.selection.as_ref()?.tracks.len();
    let width = (w - 8.).clamp(1., 552.);
    let inner = (width - 20.).max(1.);
    let extra = if WORKSPACE && width >= 520. && h >= 188. {
        40.
    } else {
        0.
    };
    let height = 136. + extra;
    let title = format!("Relative mix · {n} marked");
    let mut dialog = el()
        .key(format!("mix-group-dialog-{session}-{generation}"))
        .role("dialog")
        .label(title.clone())
        .modal_tx(true, move |s: &mut Studio, tx| {
            if s.session_id == session && s.mix.group.generation == generation {
                close(s, tx, false);
            }
        })
        .focus_return("mix-bank")
        .size(width, height)
        .fill(t.raised)
        .border(1., t.stroke)
        .radius(6.)
        .child(text(title).font(LABEL).color(t.text).absolute(10., 6.));
    #[cfg(feature = "workspace-experimental")]
    if extra > 0. {
        dialog = dialog.child(summary(s, t, inner).absolute(10., 26.));
    }
    let field_w = (inner - 10.).max(2.) / 2.;
    for (i, (key, label)) in [(GAIN, "Gain offset (dB)"), (PAN, "Pan offset (%)")]
        .into_iter()
        .enumerate()
    {
        let x = 10. + i as f32 * (field_w + 10.);
        let field = rune::text_input(&state.drafts[i], NUMBER)
            .key(key)
            .label(label)
            .single_line()
            .size(field_w, 26.)
            .padding(3.)
            .color(t.text)
            .fill(t.background)
            .radius(3.)
            .border(1., t.stroke)
            .focus_ring(2., 1., t.accent)
            .help("Signed offset · blank leaves this axis unchanged · Enter applies both offsets")
            .on_edit(move |s: &mut Studio| {
                let state = &mut s.mix.group;
                if s.session_id == session && state.editing && generation == state.generation {
                    &mut state.drafts[i]
                } else {
                    &mut state.retired
                }
            })
            .on_input_change(move |s: &mut Studio, _| {
                if s.session_id == session
                    && s.mix.group.generation == generation
                    && s.mix.group.error.take().as_deref() == Some(s.notice.as_str())
                {
                    s.notice.clear();
                }
            })
            .on_submit(move |s: &mut Studio, tx| {
                if s.session_id == session {
                    submit(s, generation, tx);
                }
            });
        let field = if i == 0 { field.autofocus() } else { field };
        dialog = dialog
            .child(
                text(label)
                    .font(CAPTION)
                    .color(t.text)
                    .absolute(x, 26. + extra),
            )
            .child(field.absolute(x, 44. + extra));
    }
    let hint = if let Some(error) = &state.error {
        text(error.clone())
            .key("mix-group-error")
            .role("alert")
            .color(t.danger)
            .help(error.clone())
    } else {
        text("Blank = no change · − left / + right").color(t.secondary)
    };
    dialog = dialog.child(
        hint.font(CAPTION)
            .w(inner)
            .truncate_fade()
            .absolute(10., 76. + extra),
    );
    let button_w = ((inner - 12.) / 3.).clamp(1., 84.);
    for (i, (key, label)) in [
        ("clear", "Clear marks"),
        ("cancel", "Cancel"),
        ("apply", "Apply"),
    ]
    .into_iter()
    .enumerate()
    {
        let button = route_text_button(
            format!("mix-group-{key}"),
            label.into(),
            label,
            false,
            [button_w, 26.],
            label.into(),
            t,
        )
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            if s.session_id != session || s.mix.group.generation != generation {
                return;
            }
            if key == "apply" {
                submit(s, generation, tx);
            } else {
                close(s, tx, key == "clear");
            }
        });
        let x = if i == 0 {
            10.
        } else {
            width - 10. - button_w - (2 - i) as f32 * (button_w + 6.)
        };
        dialog = dialog.child(button.absolute(x, 100. + extra));
    }
    Some(dialog.absolute((w - width) / 2., ((h - height) / 2.).max(0.)))
}
