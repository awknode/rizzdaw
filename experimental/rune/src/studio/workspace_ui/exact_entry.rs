//! Shared exact-entry control (UIW89/90): reusable typed-value input seam
//! for any host — automation lanes, AWK inspector fields, routing values.
//! Parsing is HOST truth: the module never parses. The draft text and any
//! host-reported parse error render exactly; submit carries the generation
//! captured at render time so a delayed submit can never land on a
//! replaced instance. Cancel restores the draft to the pre-entry truth —
//! byte-exact, because the draft buffer is permanent interaction state the
//! host never writes through.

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
    /// Generation captured when the current entry session began — submit
    /// and cancel validate against it, so a session predating a replacement
    /// can neither write nor clear newer state.
    pub session_generation: u64,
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
            ui.session_generation = session_rev;
            vec![]
        }
        ExactEntryAction::Submit { entry, generation } => {
            let valid = {
                let Some(model) = s.exact_entry_model(&entry) else { return vec![] };
                let Some(ui) = s.exact_entry_ui(&entry) else { return vec![] };
                // Generation-safe: a session predating a replacement writes
                // nothing — the host's replacement moved the revision.
                ui.active && ui.session_generation == generation && model.revision == generation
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
                ui.active && ui.session_generation == generation && model.revision == generation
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
