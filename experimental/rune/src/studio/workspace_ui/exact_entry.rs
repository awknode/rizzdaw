//! Shared exact-entry control (UIW89/90): reusable typed-value input seam
//! for any host — automation lanes, AWK inspector fields, routing values.
//! Parsing is HOST truth: the module never parses. The draft text and any
//! host-reported parse error render exactly; submit carries the generation
//! captured at render time so a delayed submit can never land on a
//! replaced instance. Cancel restores the draft to the pre-entry truth —
//! byte-exact, because the draft buffer is permanent interaction state the
//! host never writes through.

use crate::design::{CAPTION, Tokens};
use rune::{Cx, El};
#[derive(Clone, Debug, PartialEq)]
pub struct ExactEntryModel {
    pub key: String,
    /// What the entry is for — accessible name.
    pub label: String,
    /// Current host truth text (the pre-entry value, exactly as displayed).
    pub current_text: String,
    /// Host-reported parse rejection of the last submit, if any — exact
    /// reason rendered in place. Cleared by the host on success or edit.
    pub parse_error: Option<String>,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExactEntryUi {
    /// The draft — permanent buffer, never inside an Option cancellation
    /// could destroy (framework writes through focus-off transitions).
    pub draft: rune::TextEdit,
    /// Whether the entry overlay is active.
    pub active: bool,
    /// Monotonic session counter — increments on EVERY Begin, so a second
    /// session opened on the same model revision invalidates the first
    /// session's delayed submit (UIW97/98).
    pub session_seq: u64,
    /// Model revision captured when the current session began.
    pub begin_revision: u64,
    pub gesture_seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExactEntryAction {
    /// Begin an entry session — seeds the draft from current truth.
    Begin { entry: String, revision: u64 },
    /// Submit the draft for host parsing. Carries the session generation;
    /// the reducer revalidates against the live model before emitting.
    Submit { entry: String, generation: u64 },
    /// Cancel — restores the draft to pre-entry truth, never writes.
    Cancel { entry: String, generation: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExactEntryIntent {
    /// Draft submitted for host parsing — the host MUST reply with either
    /// a model write (success) or `parse_error` on the model (rejection).
    /// Explicit both directions: silence is a host bug.
    SubmitText { entry: String, text: String, generation: u64, gesture_id: u64 },
    /// Session ended without a write — host may clear transient state.
    Cancelled { entry: String, generation: u64, gesture_id: u64 },
}

pub trait ExactEntryHost {
    fn exact_entry_ui(&self, key: &str) -> Option<&ExactEntryUi>;
    fn exact_entry_ui_mut(&mut self, key: &str) -> Option<&mut ExactEntryUi>;
    fn exact_entry_model(&self, key: &str) -> Option<&ExactEntryModel>;
    fn emit_exact_entry(&mut self, intent: ExactEntryIntent);
}

pub fn reduce<S: ExactEntryHost>(s: &mut S, action: ExactEntryAction) -> Vec<ExactEntryIntent> {
    match action {
        ExactEntryAction::Begin { entry, revision } => {
            let Some(model) = s.exact_entry_model(&entry) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let seed = model.current_text.clone();
            let session_rev = model.revision;
            let Some(ui) = s.exact_entry_ui_mut(&entry) else { return vec![] };
            ui.draft.replace_text(&seed);
            ui.active = true;
            ui.session_seq += 1;
            ui.begin_revision = session_rev;
            vec![]
        }
        ExactEntryAction::Submit { entry, generation } => {
            let valid = {
                let Some(model) = s.exact_entry_model(&entry) else { return vec![] };
                let Some(ui) = s.exact_entry_ui(&entry) else { return vec![] };
                // Generation-safe: the generation token is the session
                // counter captured at render — a second session on the same
                // revision invalidates the first's delayed submit; a model
                // replacement invalidates both via begin_revision.
                ui.active && ui.session_seq == generation && model.revision == ui.begin_revision
            };
            if !valid {
                return vec![];
            }
            let ui = s.exact_entry_ui_mut(&entry).unwrap();
            let text = ui.draft.text.clone();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            // The session STAYS open — the host's parse reply decides:
            // success writes truth (host closes or the user cancels),
            // rejection reports parse_error and the draft persists for
            // correction. Never auto-close on submit.
            vec![ExactEntryIntent::SubmitText { entry, text, generation, gesture_id: id }]
        }
        ExactEntryAction::Cancel { entry, generation } => {
            let valid = {
                let Some(model) = s.exact_entry_model(&entry) else { return vec![] };
                let Some(ui) = s.exact_entry_ui(&entry) else { return vec![] };
                ui.active && ui.session_seq == generation && model.revision == ui.begin_revision
            };
            if !valid {
                return vec![];
            }
            let seed = s.exact_entry_model(&entry).map(|m| m.current_text.clone()).unwrap_or_default();
            let ui = s.exact_entry_ui_mut(&entry).unwrap();
            // Restore byte-exact: draft returns to pre-entry truth.
            ui.draft.replace_text(&seed);
            ui.active = false;
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![ExactEntryIntent::Cancelled { entry, generation, gesture_id: id }]
        }
    }
}

pub fn dispatch_exact_entry<S: ExactEntryHost>(s: &mut S, action: ExactEntryAction) {
    for intent in reduce(s, action) {
        s.emit_exact_entry(intent);
    }
}

/// Real mounted exact-entry control (UIW97/98): draft editing bound to the
/// permanent buffer, host validation error rendered exactly, submit/cancel
/// wired through real input. Enter submits, Escape cancels.
pub fn view<S: ExactEntryHost + 'static>(s: &S, _cx: &mut Cx<S>, t: Tokens, model: &ExactEntryModel) -> El {
    use rune::*;
    let _ = s;
    let key = format!("wui-ee-{}", model.key);
    let keyc = model.key.clone();
    let keyc2 = model.key.clone();
    let keyc3 = model.key.clone();
    let keyc4 = model.key.clone();
    let keyc5 = model.key.clone();
    // The generation token is the session counter — captured at render.
    let gen_token = s.exact_entry_ui(&model.key).map(|u| u.session_seq).unwrap_or(0);
    let active = s.exact_entry_ui(&model.key).map(|u| u.active).unwrap_or(false);
    let mut face = col()
        .key(key.clone())
        .role("group")
        .label(format!("exact entry — {}", model.label));
    // Current truth display.
    face = face.child(text(format!("{}: {}", model.label, model.current_text)).key(format!("{key}-current")));
    if active {
        // UIW115/116: compact before/after readout — applied truth vs draft,
        // physical units intact, residue (unapplied difference) explicit.
        let draft_now2 = s.exact_entry_ui(&model.key).map(|u| u.draft.text.clone()).unwrap_or_default();
        let same = draft_now2.trim() == model.current_text.trim();
        let readout = if same {
            format!("applied: {} — no unapplied changes", model.current_text)
        } else {
            format!("unapplied: {} → {} — draft differs", model.current_text, draft_now2)
        };
        face = face.child(
            text(readout)
                .font(CAPTION)
                .key(format!("{key}-readout")),
        );
        // Draft editing — real text_input widget on the permanent buffer.
        let input = text_input(&s.exact_entry_ui(&model.key).map(|u| u.draft.clone()).unwrap_or_default(), CAPTION)
            .key(format!("{key}-draft"))
            .label(format!("{} draft", model.label))
            .on_edit(move |s: &mut S| &mut s.exact_entry_ui_mut(&keyc5).expect("mounted entry").draft)
            .on_key_preview(move |s: &mut S, ev, _tx| {
                if ev.key == Key::Enter {
                    dispatch_exact_entry(s, ExactEntryAction::Submit { entry: keyc.clone(), generation: gen_token });
                    true
                } else if ev.key == Key::Escape {
                    dispatch_exact_entry(s, ExactEntryAction::Cancel { entry: keyc.clone(), generation: gen_token });
                    true
                } else {
                    false
                }
            });
        face = face.child(input);
    }
    // Host validation error — exact, rendered in place.
    if let Some(err) = &model.parse_error {
        face = face.child(text(format!("invalid: {err}")).key(format!("{key}-error")));
    }
    // Submit control.
    let mut submit = col()
        .key(format!("{key}-submit"))
        .role("button")
        .focusable(active)
        .label("submit exact value")
        .child(text("Submit"));
    if active {
        submit = submit.on_press(move |s: &mut S, _tx: &mut rune::Tx| {
            dispatch_exact_entry(s, ExactEntryAction::Submit { entry: keyc2.clone(), generation: gen_token });
        });
    }
    face = face.child(submit);
    // Cancel control.
    let mut cancel = col()
        .key(format!("{key}-cancel"))
        .role("button")
        .focusable(active)
        .label("cancel exact entry")
        .child(text("Cancel"));
    if active {
        cancel = cancel.on_press(move |s: &mut S, _tx: &mut rune::Tx| {
            dispatch_exact_entry(s, ExactEntryAction::Cancel { entry: keyc3.clone(), generation: gen_token });
        });
    }
    face = face.child(cancel);
    // Begin control — opens the entry session.
    let revision = model.revision;
    let begin = col()
        .key(format!("{key}-begin"))
        .role("button")
        .focusable(true)
        .label("begin exact entry")
        .child(text("Edit exactly"))
        .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
            if s.exact_entry_model(&keyc4).is_none() {
                return;
            }
            dispatch_exact_entry(s, ExactEntryAction::Begin { entry: keyc4.clone(), revision });
        });
    let _ = t;
    face.child(begin)
}
