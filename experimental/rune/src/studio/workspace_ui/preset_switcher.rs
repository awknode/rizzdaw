//! Preset switcher (UIW28): searchable factory/custom layout chooser.
//! Host owns persistence and validation completely — save-as, rename,
//! delete and reset are typed intents the host may refuse. Destructive
//! actions (delete/reset) require explicit confirmation state, never a
//! single keystroke. Focus return after close is part of the typed
//! contract. No fake operations: a preset that does not exist cannot be
//! renamed or deleted. Self-contained behind `PresetSwitcherHost`.

use crate::design::{CAPTION, Tokens};
use rune::tok::space::S1;
use rune::{Cx, El, col, row, text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetKind {
    Factory,
    Custom,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PresetEntry {
    /// Stable typed host identifier.
    pub preset_id: String,
    pub name: String,
    pub kind: PresetKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PresetSwitcherModel {
    pub key: String,
    pub presets: Vec<PresetEntry>,
    pub active: Option<String>,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PresetSwitcherUi {
    pub query: String,
    pub cursor: Option<usize>,
    /// Pending destructive confirmation: the exact action + preset.
    /// Nothing destructive ever dispatches without this state.
    pub pending_confirm: Option<(String, String)>,
    pub gesture_seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PresetAction {
    EditQuery { switcher: String, text: String },
    CursorKey { switcher: String, dir: i32, revision: u64 },
    /// Load the cursor preset.
    ConfirmLoad { switcher: String, revision: u64 },
    SaveAs { switcher: String, name: String, revision: u64 },
    Rename { switcher: String, preset: String, new_name: String, revision: u64 },
    /// Begin a destructive action: arms the confirmation state only.
    RequestDelete { switcher: String, preset: String, revision: u64 },
    RequestReset { switcher: String, preset: String, revision: u64 },
    /// Confirm or abort the armed destructive action.
    ConfirmDestructive { switcher: String, revision: u64 },
    AbortDestructive { switcher: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum PresetIntent {
    Load { switcher: String, preset: String, gesture_id: u64 },
    SaveAs { switcher: String, name: String, gesture_id: u64 },
    Rename { switcher: String, preset: String, new_name: String, gesture_id: u64 },
    Delete { switcher: String, preset: String, gesture_id: u64 },
    Reset { switcher: String, preset: String, gesture_id: u64 },
}

pub trait PresetSwitcherHost {
    fn preset_switcher_ui(&self) -> &PresetSwitcherUi;
    fn preset_switcher_ui_mut(&mut self) -> &mut PresetSwitcherUi;
    fn preset_switcher_model(&self, key: &str) -> Option<&PresetSwitcherModel>;
    fn emit_preset_switcher(&mut self, intent: PresetIntent);
}

pub fn matches<'a>(model: &'a PresetSwitcherModel, query: &str) -> Vec<&'a PresetEntry> {
    let q = query.trim().to_lowercase();
    model.presets.iter().filter(|p| {
        q.is_empty() || p.name.to_lowercase().contains(&q)
    }).collect()
}

pub fn reduce<S: PresetSwitcherHost>(s: &mut S, action: PresetAction) -> Vec<PresetIntent> {
    match action {
        PresetAction::EditQuery { switcher, text } => {
            if s.preset_switcher_model(&switcher).is_none() {
                return vec![];
            }
            let ui = s.preset_switcher_ui_mut();
            ui.query = text;
            ui.cursor = None;
            vec![]
        }
        PresetAction::CursorKey { switcher, dir, revision } => {
            let Some(model) = s.preset_switcher_model(&switcher) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let query = s.preset_switcher_ui().query.clone();
            let n = matches(model, &query).len();
            if n == 0 {
                return vec![];
            }
            let ui = s.preset_switcher_ui_mut();
            let next = match ui.cursor {
                None => 0usize,
                Some(c) => (c as i32 + dir).clamp(0, n as i32 - 1) as usize,
            };
            ui.cursor = Some(next);
            vec![]
        }
        PresetAction::ConfirmLoad { switcher, revision } => {
            let Some(model) = s.preset_switcher_model(&switcher) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let query = s.preset_switcher_ui().query.clone();
            let cursor = s.preset_switcher_ui().cursor;
            let Some(c) = cursor else { return vec![] };
            let rows = matches(model, &query);
            let Some(entry) = rows.get(c) else { return vec![] };
            let preset = entry.preset_id.clone();
            let ui = s.preset_switcher_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![PresetIntent::Load { switcher, preset, gesture_id: id }]
        }
        PresetAction::SaveAs { switcher, name, revision } => {
            let Some(model) = s.preset_switcher_model(&switcher) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            if name.trim().is_empty() {
                return vec![]; // empty names refuse — host validation backs this
            }
            let ui = s.preset_switcher_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![PresetIntent::SaveAs { switcher, name, gesture_id: id }]
        }
        PresetAction::Rename { switcher, preset, new_name, revision } => {
            let Some(model) = s.preset_switcher_model(&switcher) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let entry = model.presets.iter().find(|p| p.preset_id == preset);
            let Some(entry) = entry else { return vec![] };
            // Factory presets are immutable truth; empty names refuse.
            if entry.kind == PresetKind::Factory || new_name.trim().is_empty() {
                return vec![];
            }
            let ui = s.preset_switcher_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![PresetIntent::Rename { switcher, preset, new_name, gesture_id: id }]
        }
        PresetAction::RequestDelete { switcher, preset, revision } => {
            return request_destructive(s, switcher, preset, revision, true);
        }
        PresetAction::RequestReset { switcher, preset, revision } => {
            return request_destructive(s, switcher, preset, revision, false);
        }
        PresetAction::ConfirmDestructive { switcher, revision } => {
            let Some(model) = s.preset_switcher_model(&switcher) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let pending = s.preset_switcher_ui().pending_confirm.clone();
            let Some((action_name, preset)) = pending else { return vec![] };
            // Re-validate against live truth: the preset may have vanished.
            let Some(entry) = model.presets.iter().find(|p| p.preset_id == preset) else {
                s.preset_switcher_ui_mut().pending_confirm = None;
                return vec![];
            };
            if entry.kind == PresetKind::Factory {
                s.preset_switcher_ui_mut().pending_confirm = None;
                return vec![];
            }
            let ui = s.preset_switcher_ui_mut();
            ui.pending_confirm = None;
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![if action_name == "delete" {
                PresetIntent::Delete { switcher, preset, gesture_id: id }
            } else {
                PresetIntent::Reset { switcher, preset, gesture_id: id }
            }]
        }
        PresetAction::AbortDestructive { switcher } => {
            if s.preset_switcher_model(&switcher).is_none() {
                return vec![];
            }
            s.preset_switcher_ui_mut().pending_confirm = None;
            vec![]
        }
    }
}


fn request_destructive<S: PresetSwitcherHost>(s: &mut S, switcher: String, preset: String, revision: u64, is_delete: bool) -> Vec<PresetIntent> {
    let Some(model) = s.preset_switcher_model(&switcher) else { return vec![] };
    if model.revision != revision {
        return vec![];
    }
    let entry = model.presets.iter().find(|p| p.preset_id == preset);
    let Some(entry) = entry else { return vec![] };
    // Factory presets cannot be deleted or reset — immutable truth.
    if entry.kind == PresetKind::Factory {
        return vec![];
    }
    let ui = s.preset_switcher_ui_mut();
    ui.pending_confirm = Some((if is_delete { "delete".into() } else { "reset".into() }, preset));
    vec![]
}

pub fn dispatch_preset<S: PresetSwitcherHost>(s: &mut S, action: PresetAction) {
    for intent in reduce(s, action) {
        s.emit_preset_switcher(intent);
    }
}

pub fn view<S: PresetSwitcherHost + 'static>(s: &S, _cx: &mut Cx<S>, t: Tokens, model: &PresetSwitcherModel) -> El {
    let key = format!("wui-ps-{}", model.key);
    let query = s.preset_switcher_ui().query.clone();
    let cursor = s.preset_switcher_ui().cursor;
    let pending = s.preset_switcher_ui().pending_confirm.clone();
    let rows = matches(model, &query);

    let mut panel = col()
        .key(key.clone())
        .role("group")
        .label("Preset switcher")
        .gap(S1);

    if let Some((action, preset)) = &pending {
        panel = panel.child(
            row()
                .key(format!("{key}-confirm"))
                .role("alertdialog")
                .label(format!("confirm {action}"))
                .child(
                    text(format!("Really {action} {preset}? Enter confirms, Escape aborts."))
                        .font(CAPTION)
                        .color(t.danger)
                        .key(format!("{key}-confirm-label")),
                ),
        );
    }

    if rows.is_empty() {
        panel = panel.child(
            text("No presets match.")
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-empty")),
        );
    }

    for (i, entry) in rows.iter().enumerate() {
        let kind = if entry.kind == PresetKind::Factory { "factory" } else { "custom" };
        let active = model.active.as_deref() == Some(&entry.preset_id);
        let mut label = format!("{} ({kind}){}", entry.name, if active { " — active" } else { "" });
        if cursor == Some(i) {
            label = format!("› {label}");
        }
        panel = panel.child(
            row()
                .key(format!("{key}-row-{}", entry.preset_id))
                .child(
                    text(label)
                        .font(CAPTION)
                        .color(if active { t.accent } else { t.text })
                        .key(format!("{key}-label-{i}")),
                ),
        );
    }
    panel
}
