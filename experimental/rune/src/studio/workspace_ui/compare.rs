//! Reusable latency-aware comparison controls (UIW83/84): A/B compare
//! primitive for host rendering pipelines. Eligibility is host truth with
//! exact unavailable explanations — the module never decides whether a
//! comparison is meaningful, never fakes a DSP path or a listening result.
//! Activation latency is host-owned: the intent carries the generation so
//! the host can align the switch to a latency-compensated boundary.
//! Cancel/restore on target change: a stale activation against a replaced
//! target refuses, and Restore returns to the pre-compare state.

use crate::design::Tokens;
use rune::{Cx, El};
#[derive(Clone, Debug, PartialEq)]
pub struct CompareModel {
    pub key: String,
    /// Host truth: whether comparison is currently eligible, and if not,
    /// the exact reason (e.g. "target clip changed underneath"). Anything
    /// ineligible renders the explanation — never a dead toggle.
    pub unavailable_reason: Option<String>,
    /// Whether comparison is currently active — host truth.
    pub active: bool,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompareUi {
    pub gesture_seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CompareAction {
    Begin { compare: String, revision: u64 },
    Restore { compare: String, revision: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum CompareIntent {
    /// Begin comparing — the host aligns activation to its latency-
    /// compensated boundary using the generation as the sync token.
    BeginCompare { compare: String, generation: u64, gesture_id: u64 },
    /// Restore the pre-compare state exactly.
    RestoreOriginal { compare: String, generation: u64, gesture_id: u64 },
}

pub trait CompareHost {
    fn compare_ui(&self) -> &CompareUi;
    fn compare_ui_mut(&mut self) -> &mut CompareUi;
    fn compare_model(&self, key: &str) -> Option<&CompareModel>;
    fn emit_compare(&mut self, intent: CompareIntent);
}

pub fn reduce<S: CompareHost>(s: &mut S, action: CompareAction) -> Vec<CompareIntent> {
    let (compare, revision, begin) = match action {
        CompareAction::Begin { compare, revision } => (compare, revision, true),
        CompareAction::Restore { compare, revision } => (compare, revision, false),
    };
    let generation = {
        let Some(model) = s.compare_model(&compare) else { return vec![] };
        if model.revision != revision {
            return vec![]; // cancel on target change — stale activation refuses
        }
        if begin && model.unavailable_reason.is_some() {
            return vec![]; // ineligible never begins — explanation in view
        }
        if begin && model.active {
            return vec![]; // already comparing — no double-begin
        }
        if !begin && !model.active {
            return vec![]; // nothing to restore — no fake restoration
        }
        model.revision
    };
    let ui = s.compare_ui_mut();
    ui.gesture_seq += 1;
    let id = ui.gesture_seq;
    vec![if begin {
        CompareIntent::BeginCompare { compare, generation, gesture_id: id }
    } else {
        CompareIntent::RestoreOriginal { compare, generation, gesture_id: id }
    }]
}

pub fn dispatch_compare<S: CompareHost>(s: &mut S, action: CompareAction) {
    for intent in reduce(s, action) {
        s.emit_compare(intent);
    }
}

/// Actual Compare control rendering (UIW94): the reducer gates the write;
/// this view wires real input — unavailable reason disclosed, active state
/// host-confirmed, pending bounded by revision.
pub fn view<S: CompareHost + 'static>(s: &S, _cx: &mut Cx<S>, t: Tokens, model: &CompareModel) -> El {
    use rune::*;
    let revision = model.revision;
    let keyc = model.key.clone();
    let keyc2 = model.key.clone();
    let rendered_rev = revision;
    let mut face = col().key(format!("wui-cmp-{}", model.key));
    let active = model.active;
    if let Some(reason) = &model.unavailable_reason {
        // Unavailable: reason disclosed, no fake control.
        face = face.child(text(format!("Compare — unavailable: {reason}")));
    }
    let label = if active { "Restore original" } else { "Compare with original" };
    let key2 = format!("wui-cmp-{}-toggle", model.key);
    let mut btn = col()
        .key(key2)
        .role("button")
        .focusable(model.unavailable_reason.is_none())
        .label(format!("{label} — {}", if active { "on" } else { "off" }))
        .child(text(label));
    if model.unavailable_reason.is_none() {
        btn = btn
            .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                let action = if s.compare_model(&keyc).map(|m| m.active).unwrap_or(false) {
                    CompareAction::Restore { compare: keyc.clone(), revision: rendered_rev }
                } else {
                    CompareAction::Begin { compare: keyc.clone(), revision: rendered_rev }
                };
                dispatch_compare(s, action);
            })
            .on_key_preview(move |s: &mut S, ev, _tx| {
                if ev.key == Key::Enter {
                    let action = if s.compare_model(&keyc2).map(|m| m.active).unwrap_or(false) {
                        CompareAction::Restore { compare: keyc2.clone(), revision: rendered_rev }
                    } else {
                        CompareAction::Begin { compare: keyc2.clone(), revision: rendered_rev }
                    };
                    dispatch_compare(s, action);
                    true
                } else {
                    false
                }
            });
    }
    let _ = (s, t); face.child(btn)
}
