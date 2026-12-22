//! ENV1 precision shelf. UIW08 owns the transient pointer/text state. A
//! completed gesture makes one scalar edit to the open Forge draft; ordinary
//! Forge polling publishes the revision to audition, and Apply owns history.
use super::{Studio, Style};
use crate::workspace_ui::precision::{
    self as ui, PrecisionControl, PrecisionHost, PrecisionIntent, PrecisionUi,
};
use rizz_vm::forge::{
    Draft, Target,
    control::{Gesture, ScalarControl},
};
use rizzdaw_rune::design::{CAPTION, Direction, LABEL};
use rune::{Cx, El, el, row, text};

const LANES: [(&str, &str); 4] = [
    ("env1.attack", "Attack"),
    ("env1.decay", "Decay"),
    ("env1.sustain", "Sustain"),
    ("env1.release", "Release"),
];

/// Resolve the selected track, never the first Forge in the song. Entering
/// the tab may create a clean editor but cannot swap out an existing draft.
pub(crate) fn reveal(s: &mut Studio) {
    if s.forge.editor.is_none()
        && !s.lost
        && !s.song.ctl.forge_edit_active()
        && let Some(track) = s.song.doc().tracks().get(s.track)
        && !rizz_engine::freeze::is_frozen(track)
        && let Ok(Some(slot)) = super::model::read_forge_slot(track)
        && slot.enabled
        && !slot.opaque
    {
        let target = Target {
            track: track.id(),
            slot: slot.id,
            revision: s.song.ctl.document_revision(),
        };
        super::editor::open(s, target, None);
        if s.forge.editor.is_some() {
            s.forge.controls.group = 5;
        }
    }
    sync(s);
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Binding {
    target: Target,
    edit: u64,
    compare: u64,
}

fn binding(s: &Studio) -> Option<Binding> {
    let editor = s.forge.editor.as_ref()?;
    let target = editor.draft.target();
    let other = &s.forge.controls;
    if !editor.writable(s, target)
        || editor.compare.comparing()
        || s.forge.picker.is_some()
        || other.entry.is_some()
        || other.transaction.is_some()
        || other.env_drag.is_some()
        || other.filter_drag.is_some()
    {
        return None;
    }
    Some(Binding {
        target,
        edit: editor.draft.edit_revision(),
        compare: editor.compare.compare_revision(),
    })
}

#[derive(Default)]
pub(crate) struct State {
    ui: PrecisionUi,
    bound: Option<Binding>,
    revision: u64,
    models: Vec<PrecisionControl>,
    begun: Option<(String, u64)>,
}

impl State {
    /// Include in the host's unfinished-control guard, alongside deep entry.
    pub(crate) fn active(&self) -> bool {
        self.ui.drag.is_some() || self.ui.entry.is_some()
    }
}

// UIW08 displays two decimal places. Milliseconds preserve the 1 ms lower
// endpoint and 5 ms default attack. Sustain is a linear ratio, not dB.
fn units(control: &ScalarControl) -> Option<(&'static str, f64)> {
    match control.descriptor().unit {
        "s" => Some(("ms", 1000.0)),
        "r" => Some(("%", 100.0)),
        _ => None,
    }
}

fn model(draft: &Draft, key: &str, label: &str, revision: u64) -> Option<PrecisionControl> {
    let control = ScalarControl::bind(draft, key)?;
    let d = control.descriptor();
    let (unit, factor) = units(&control)?;
    let display = |v: f32| (f64::from(v) * factor) as f32;
    Some(PrecisionControl {
        key: key.into(),
        label: label.into(),
        unit: Some(unit.into()),
        min: display(d.min),
        max: display(d.max),
        default: display(d.default),
        step: 1.0,
        value: (control.plain()? * factor) as f32,
        bipolar: false,
        rotary: true,
        revision,
    })
}

/// Called on hide/focus loss. Never rewind the counters: a release or key
/// event from the unmounted surface cannot belong to its successor.
pub(crate) fn interrupt(s: &mut Studio) {
    let state = &mut s.forge.precision;
    state.ui = PrecisionUi {
        gesture_seq: state.ui.gesture_seq,
        ..Default::default()
    };
    state.begun = None;
    state.bound = None;
    state.models.clear();
}

/// Poll before displaying the shelf. Exact entry in UIW08 has no revision
/// field of its own, so invalidate it together with the entire projection.
pub(crate) fn sync(s: &mut Studio) -> bool {
    let current = binding(s);
    let state = &s.forge.precision;
    if state.bound == current && (current.is_some() || !state.active()) {
        return false;
    }
    interrupt(s);
    if let (Some(bound), Some(editor)) = (current, &s.forge.editor) {
        let state = &mut s.forge.precision;
        state.revision = state.revision.wrapping_add(1);
        state.bound = Some(bound);
        for (key, label) in LANES {
            if let Some(control) = model(&editor.draft, key, label, state.revision) {
                state.models.push(control);
            }
        }
    }
    true
}

impl PrecisionHost for Studio {
    fn precision_ui(&self) -> &PrecisionUi {
        &self.forge.precision.ui
    }

    fn precision_ui_mut(&mut self) -> &mut PrecisionUi {
        &mut self.forge.precision.ui
    }

    fn precision_model(&self, key: &str) -> Option<&PrecisionControl> {
        // Re-check at event time too. A print, comparison or another draft
        // edit can arrive between pointer-down and the next host poll.
        let state = &self.forge.precision;
        if state.bound? != binding(self)? {
            return None;
        }
        state.models.iter().find(|m| m.key == key)
    }

    fn emit_precision(&mut self, intent: PrecisionIntent) {
        match intent {
            PrecisionIntent::BeginGesture {
                control,
                gesture_id,
            } => {
                if self.precision_model(&control).is_some()
                    && self.precision_ui().gesture_seq == gesture_id
                {
                    self.forge.precision.begun = Some((control, gesture_id));
                }
            }
            PrecisionIntent::SetValue {
                control,
                value,
                gesture_id,
            } => {
                let state = &mut self.forge.precision;
                if !state
                    .begun
                    .take()
                    .is_some_and(|(key, id)| key == control && id == gesture_id)
                    || state.ui.drag.is_some()
                    || state.ui.gesture_seq != gesture_id
                {
                    return;
                }
                let Some(bound) = state.bound else { return };
                let Some(m) = self.precision_model(&control) else {
                    return;
                };
                if !(m.min..=m.max).contains(&value) || value == m.value {
                    return;
                }
                let reset = value == m.default;
                super::edit(self, bound.target, |draft| {
                    let scalar =
                        ScalarControl::bind(draft, &control).ok_or("Missing ENV1 control")?;
                    let (_, factor) = units(&scalar).ok_or("Unsupported ENV1 unit")?;
                    // Delegate conversion back to wire space, including the
                    // logarithmic decay and release tapers, to the descriptor.
                    let gesture = if reset {
                        Gesture::Reset
                    } else {
                        Gesture::SetPlain(f64::from(value) / factor)
                    };
                    scalar.apply(draft, gesture).map(|_| ())
                });
                sync(self);
            }
            PrecisionIntent::EndGesture { .. } => {} // SetValue consumed the single write.
        }
    }
}

pub(crate) fn view(s: &Studio, cx: &mut Cx<Studio>, w: f32, h: f32) -> El {
    let t = match s.style {
        Style::Precision => Direction::Precision,
        Style::Instrument => Direction::Instrument,
        Style::Minimal => Direction::Technical,
    }
    .tokens();
    let mut root = el()
        .key("forge-env1-precision")
        .role("group")
        .label("ENV1 precision controls")
        .size(w, h)
        .fill(t.panel);
    let state = &s.forge.precision;
    if state.bound.is_none() || state.bound != binding(s) || state.models.len() != LANES.len() {
        let message = match &s.forge.editor {
            None => "Open a Forge patch to edit ENV1.",
            Some(e) if e.compare.comparing() => "Restore the draft to edit ENV1.",
            _ => "ENV1 unavailable while the patch is busy or out of date.",
        };
        return root.child(
            text(message)
                .font(CAPTION)
                .color(t.secondary)
                .w(w)
                .truncate_fade(),
        );
    }
    // UIW08's rotary row is fixed width. Wrap at two or four controls when
    // there is vertical room; a short shelf scrolls horizontally instead.
    const CELL: f32 = 288.0;
    const ROW: f32 = 80.0;
    let heading = if h >= ROW + 24.0 { 24.0 } else { 0.0 };
    let rows = if w < 2.0 * CELL && h >= 4.0 * ROW + heading {
        4
    } else if w < 4.0 * CELL && h >= 2.0 * ROW + heading {
        2
    } else {
        1
    };
    let columns = LANES.len() / rows;
    let cell = (w / columns as f32).max(CELL);
    if heading > 0.0 {
        root = root.child(
            text("ENV1  ·  Precision")
                .font(LABEL)
                .color(t.accent)
                .absolute(6.0, 3.0),
        );
        if w > 480.0 {
            root = root.child(
                text("Enter to type  ·  Shift + arrows for fine steps  ·  Delete to reset")
                    .font(CAPTION)
                    .color(t.secondary)
                    .w(w - 148.0)
                    .truncate_fade()
                    .absolute(140.0, 3.0),
            );
        }
    }
    let mut grid = el()
        .size(cell * columns as f32, ROW * rows as f32)
        .min_w(cell * columns as f32);
    for (i, m) in state.models.iter().enumerate() {
        grid = grid.child(
            ui::view(s, cx, t, m)
                .size(cell - 6.0, ROW - 4.0)
                .focus_ring(2.0, 1.0, t.accent)
                .absolute(
                    (i % columns) as f32 * cell + 3.0,
                    (i / columns) as f32 * ROW + 2.0,
                ),
        );
    }
    root.child(
        row()
            .key("forge-env1-precision-scroll")
            .size(w, (h - heading).max(1.0))
            .scroll_x()
            .scroll_x_wheel(true)
            .child(grid)
            .absolute(0.0, heading),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Score, forge::editor};
    use rune::{Env, Runtime};
    use std::{path::Path, sync::Arc};
    use ui::{PrecisionAction as Action, dispatch_precision as send};

    fn fixture() -> anyhow::Result<(Studio, Target)> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let mut song = Score::load(&path, true)?;
        let tracks = [
            song.ctl.add_forge_track("Lip Slide")?,
            song.ctl.add_forge_track("Lip Slide")?,
        ];
        song.reindex();
        let [first, second] = tracks.map(|track| Target {
            track,
            slot: song
                .doc()
                .track(track)
                .unwrap()
                .native_instrument()
                .unwrap()
                .id,
            revision: song.ctl.document_revision(),
        });
        let mut s = Studio::new(song);
        editor::open(&mut s, first, None);
        assert!(sync(&mut s));
        Ok((s, second))
    }

    fn draft(s: &Studio) -> &Draft {
        &s.forge.editor.as_ref().unwrap().draft
    }

    fn enter(s: &mut Studio, key: &str, value: &str) {
        send(
            s,
            Action::BeginEntry {
                control: key.into(),
                seed: value.into(),
            },
        );
        send(s, Action::CommitEntry);
    }

    #[test]
    fn shelf_commits_physical_units_and_resets_through_the_bound_draft() -> anyhow::Result<()> {
        let (s, _) = fixture()?;
        let doc = s.song.doc().clone();
        let mut rt = Runtime::new(
            s,
            |s, cx| view(s, cx, 1200., 104.),
            (1200., 104.),
            Env::new(true, 1.),
        );
        rt.frame(0.0);
        for (key, _) in LANES {
            assert!(rt.find(&format!("wui-prec-{key}")).is_some());
        }
        let s = &mut rt.state;
        let before = draft(s).edit_revision();
        enter(s, "env1.decay", "0 ms");
        assert!(s.precision_ui().entry_error.is_some());
        assert_eq!(draft(s).edit_revision(), before);
        s.precision_ui_mut().entry_edit.replace_text("125.5 ms");
        send(s, Action::CommitEntry);
        assert!((draft(s).plain("env1.decay").unwrap() - 0.1255).abs() < 1e-8);
        enter(s, "env1.sustain", "37.5 %");
        assert_eq!(draft(s).plain("env1.sustain"), Some(0.375));
        enter(s, "env1.attack", "500 ms");
        assert_eq!(draft(s).patch()["set"]["env1.attack"], 0.05);
        let revision = s.precision_model("env1.attack").unwrap().revision;
        send(
            s,
            Action::Reset {
                control: "env1.attack".into(),
                revision,
            },
        );
        assert!((draft(s).plain("env1.attack").unwrap() - 0.005).abs() < 1e-8);
        assert!(Arc::ptr_eq(&doc, s.song.doc()));
        assert!(crate::forge::pending(s));
        Ok(())
    }

    #[test]
    fn late_release_and_text_cannot_cross_edit_compare_or_target_boundaries() -> anyhow::Result<()>
    {
        let (mut s, second) = fixture()?;
        let key = "env1.release";
        let revision = s.precision_model(key).unwrap().revision;
        send(
            &mut s,
            Action::Begin {
                control: key.into(),
                revision,
            },
        );
        send(
            &mut s,
            Action::Update {
                control: key.into(),
                value: 2500.0,
            },
        );
        let editor = s.forge.editor.as_mut().unwrap();
        editor.draft.set_plain(key, 0.75).unwrap();
        let changed = editor.draft.edit_revision();
        // No intervening sync: even an event delivered before poll is stale.
        send(
            &mut s,
            Action::End {
                control: key.into(),
            },
        );
        assert_eq!(draft(&s).edit_revision(), changed);
        assert!(sync(&mut s));
        send(
            &mut s,
            Action::BeginEntry {
                control: key.into(),
                seed: "400 ms".into(),
            },
        );
        let editor = s.forge.editor.as_mut().unwrap();
        assert!(editor.compare.begin(&editor.draft).unwrap());
        send(&mut s, Action::CommitEntry);
        assert_eq!(draft(&s).edit_revision(), changed);
        assert!(sync(&mut s));
        assert!(!s.forge.precision.active());
        let editor = s.forge.editor.as_mut().unwrap();
        editor.compare.restore(&editor.draft).unwrap();
        assert!(sync(&mut s));
        send(
            &mut s,
            Action::BeginEntry {
                control: key.into(),
                seed: "300 ms".into(),
            },
        );
        s.forge.editor = None;
        editor::open(&mut s, second, None);
        let initial = draft(&s).edit_revision();
        send(&mut s, Action::CommitEntry);
        assert!(sync(&mut s));
        assert!(!s.forge.precision.active());
        send(
            &mut s,
            Action::Reset {
                control: key.into(),
                revision,
            },
        );
        assert_eq!(draft(&s).edit_revision(), initial);
        Ok(())
    }
}
