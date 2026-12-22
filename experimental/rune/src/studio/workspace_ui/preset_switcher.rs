//! Preset switcher (UIW28b/28c): native Rune searchable picker with real
//! pointer and keyboard paths — typed search, pointer load, per-row
//! delete arming, confirmed destructive dialog with Enter/Escape actually
//! wired, save-as with typed name, focus return after close.
//!
//! Destructive confirmation is bound to the exact action, preset id AND
//! the model revision at arm time: confirming after the model changed
//! (including a host replacing a preset with a reused id) refuses and
//! drops the pending state. The pending state invalidates on query edit,
//! cursor movement, model change and abort. The action is a closed enum —
//! there is no stringly fallthrough from delete to reset.
//!
//! Host hooks (Astra): the host owns persistence, validation and the
//! library/sidecar. Intents are requests — the host may refuse them; when
//! a host operation fails it reports through `last_error` on the model,
//! which this module renders verbatim (error retention is host truth,
//! never cleared locally). Factory layout generation is host-owned;
//! factory presets are immutable here by construction.

use crate::design::{CAPTION, Tokens};
use rune::tok::space::S1;
use rune::{Cx, El, Key, col, row, text, text_input};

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
    /// Host-reported error from the last refused/failed operation —
    /// rendered verbatim, owned and cleared by the host alone.
    pub last_error: Option<String>,
    pub revision: u64,
}

/// Closed destructive-action enum: delete and reset are distinct types,
/// never a stringly fallthrough.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DestructiveAction {
    Delete,
    Reset,
}

impl DestructiveAction {
    pub fn label(self) -> &'static str {
        match self {
            DestructiveAction::Delete => "delete",
            DestructiveAction::Reset => "reset",
        }
    }
}

/// Armed destructive confirmation: bound to the exact action, exact
/// preset id AND the model revision at arm time.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingConfirm {
    pub action: DestructiveAction,
    pub preset: String,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PresetSwitcherUi {
    pub search_edit: rune::TextEdit,
    pub save_edit: rune::TextEdit,
    pub cursor: Option<usize>,
    pub pending_confirm: Option<PendingConfirm>,
    pub gesture_seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PresetAction {
    /// Search text changed — reducer-owned truth synced from the edit.
    SearchChanged { switcher: String },
    CursorKey { switcher: String, dir: i32, revision: u64 },
    /// Load the cursor or a directly-clicked preset.
    Load { switcher: String, preset: String, revision: u64 },
    LoadCursor { switcher: String, revision: u64 },
    SaveAs { switcher: String, revision: u64 },
    Rename { switcher: String, preset: String, new_name: String, revision: u64 },
    RequestDelete { switcher: String, preset: String, revision: u64 },
    RequestReset { switcher: String, preset: String, revision: u64 },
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

fn bump<S: PresetSwitcherHost>(s: &mut S) -> u64 {
    let ui = s.preset_switcher_ui_mut();
    ui.gesture_seq += 1;
    ui.gesture_seq
}

pub fn reduce<S: PresetSwitcherHost>(s: &mut S, action: PresetAction) -> Vec<PresetIntent> {
    match action {
        PresetAction::SearchChanged { switcher } => {
            if s.preset_switcher_model(&switcher).is_none() {
                return vec![];
            }
            let ui = s.preset_switcher_ui_mut();
            ui.cursor = None;
            ui.pending_confirm = None; // query edit invalidates pending
            vec![]
        }
        PresetAction::CursorKey { switcher, dir, revision } => {
            let Some(model) = s.preset_switcher_model(&switcher) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let query = s.preset_switcher_ui().search_edit.text.clone();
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
            ui.pending_confirm = None; // cursor movement invalidates pending
            vec![]
        }
        PresetAction::Load { switcher, preset, revision } => {
            let Some(model) = s.preset_switcher_model(&switcher) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            if !model.presets.iter().any(|p| p.preset_id == preset) {
                return vec![]; // no fake loads
            }
            let id = bump(s);
            vec![PresetIntent::Load { switcher, preset, gesture_id: id }]
        }
        PresetAction::LoadCursor { switcher, revision } => {
            let Some(model) = s.preset_switcher_model(&switcher) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let query = s.preset_switcher_ui().search_edit.text.clone();
            let cursor = s.preset_switcher_ui().cursor;
            let Some(c) = cursor else { return vec![] };
            let rows = matches(model, &query);
            let Some(entry) = rows.get(c) else { return vec![] };
            let preset = entry.preset_id.clone();
            let id = bump(s);
            vec![PresetIntent::Load { switcher, preset, gesture_id: id }]
        }
        PresetAction::SaveAs { switcher, revision } => {
            let Some(model) = s.preset_switcher_model(&switcher) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let name = s.preset_switcher_ui().save_edit.text.trim().to_owned();
            if name.is_empty() {
                return vec![]; // empty names refuse
            }
            let id = bump(s);
            vec![PresetIntent::SaveAs { switcher, name, gesture_id: id }]
        }
        PresetAction::Rename { switcher, preset, new_name, revision } => {
            let Some(model) = s.preset_switcher_model(&switcher) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let entry = model.presets.iter().find(|p| p.preset_id == preset);
            let Some(entry) = entry else { return vec![] };
            if entry.kind == PresetKind::Factory || new_name.trim().is_empty() {
                return vec![];
            }
            let id = bump(s);
            vec![PresetIntent::Rename { switcher, preset, new_name, gesture_id: id }]
        }
        PresetAction::RequestDelete { switcher, preset, revision } => {
            request_destructive(s, switcher, preset, revision, DestructiveAction::Delete)
        }
        PresetAction::RequestReset { switcher, preset, revision } => {
            request_destructive(s, switcher, preset, revision, DestructiveAction::Reset)
        }
        PresetAction::ConfirmDestructive { switcher, revision } => {
            let Some(model) = s.preset_switcher_model(&switcher) else { return vec![] };
            let pending = s.preset_switcher_ui().pending_confirm.clone();
            let Some(p) = pending else { return vec![] };
            // Revision binding: the model must not have changed since the
            // arm — including replacement with a reused id. A stale arm is
            // dropped, never confirmed.
            if model.revision != revision || p.revision != revision {
                s.preset_switcher_ui_mut().pending_confirm = None;
                return vec![];
            }
            // Re-validate live truth: still exists, still custom.
            let valid = model.presets.iter().any(|e| e.preset_id == p.preset && e.kind == PresetKind::Custom);
            if !valid {
                s.preset_switcher_ui_mut().pending_confirm = None;
                return vec![];
            }
            s.preset_switcher_ui_mut().pending_confirm = None;
            let id = bump(s);
            let preset = p.preset;
            vec![match p.action {
                DestructiveAction::Delete => PresetIntent::Delete { switcher, preset, gesture_id: id },
                DestructiveAction::Reset => PresetIntent::Reset { switcher, preset, gesture_id: id },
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

fn request_destructive<S: PresetSwitcherHost>(
    s: &mut S,
    switcher: String,
    preset: String,
    revision: u64,
    action: DestructiveAction,
) -> Vec<PresetIntent> {
    let Some(model) = s.preset_switcher_model(&switcher) else { return vec![] };
    if model.revision != revision {
        return vec![];
    }
    let entry = model.presets.iter().find(|p| p.preset_id == preset);
    let Some(entry) = entry else { return vec![] };
    if entry.kind == PresetKind::Factory {
        return vec![]; // factory immutable
    }
    let ui = s.preset_switcher_ui_mut();
    ui.pending_confirm = Some(PendingConfirm { action, preset, revision });
    vec![]
}

pub fn dispatch_preset<S: PresetSwitcherHost>(s: &mut S, action: PresetAction) {
    for intent in reduce(s, action) {
        s.emit_preset_switcher(intent);
    }
}

pub fn view<S: PresetSwitcherHost + 'static>(s: &S, _cx: &mut Cx<S>, t: Tokens, model: &PresetSwitcherModel) -> El {
    let key = format!("wui-ps-{}", model.key);
    let query = s.preset_switcher_ui().search_edit.text.clone();
    let cursor = s.preset_switcher_ui().cursor;
    let pending = s.preset_switcher_ui().pending_confirm.clone();
    let rows = matches(model, &query);
    let revision = model.revision;
    let pkey = model.key.clone();
    let pkey2 = model.key.clone();
    let _pkey3 = model.key.clone();

    let mut panel = col()
        .key(key.clone())
        .role("group")
        .label("Preset switcher")
        .gap(S1);

    // Host error retention: rendered verbatim while the host holds it.
    if let Some(error) = &model.last_error {
        panel = panel.child(
            text(error.clone())
                .font(CAPTION)
                .color(t.danger)
                .role("alert")
                .key(format!("{key}-error")),
        );
    }

    // Native searchable field: typing filters live.
    panel = panel.child(
        text_input(&s.preset_switcher_ui().search_edit, CAPTION)
            .key(format!("{key}-search"))
            .label("search presets")
            .single_line()
            .h(26.0)
            .on_edit(|s: &mut S| &mut s.preset_switcher_ui_mut().search_edit)
            .on_input_change(move |s: &mut S, _tx| {
                dispatch_preset(s, PresetAction::SearchChanged { switcher: pkey.clone() });
            })
            .on_input_key(move |s: &mut S, ev, _tx| {
                let live = match s.preset_switcher_model(&pkey2) {
                    Some(m) => m.revision,
                    None => return false,
                };
                match ev.key {
                    Key::Down => {
                        dispatch_preset(s, PresetAction::CursorKey { switcher: pkey2.clone(), dir: 1, revision: live });
                        true
                    }
                    Key::Up => {
                        dispatch_preset(s, PresetAction::CursorKey { switcher: pkey2.clone(), dir: -1, revision: live });
                        true
                    }
                    Key::Enter => {
                        dispatch_preset(s, PresetAction::LoadCursor { switcher: pkey2.clone(), revision: live });
                        true
                    }
                    _ => false,
                }
            }),
    );

    // Save-as row: typed name + real button.
    let pkey_save = model.key.clone();
    let pkey_save2 = model.key.clone();
    panel = panel.child(
        row()
            .key(format!("{key}-saveas-row"))
            .gap(S1)
            .child(
                text_input(&s.preset_switcher_ui().save_edit, CAPTION)
                    .key(format!("{key}-saveas"))
                    .label("save as name")
                    .single_line()
                    .h(26.0)
                    .on_edit(|s: &mut S| &mut s.preset_switcher_ui_mut().save_edit),
            )
            .child(
                row()
                    .key(format!("{key}-saveas-btn"))
                    .focusable(true)
                    .role("button")
                    .label("save as")
                    .child(text("save as").font(CAPTION).color(t.accent).key(format!("{key}-saveas-label")))
                    .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                        let live = match s.preset_switcher_model(&pkey_save) {
                            Some(m) => m.revision,
                            None => return,
                        };
                        dispatch_preset(s, PresetAction::SaveAs { switcher: pkey_save.clone(), revision: live });
                    })
                    .on_key_preview(move |s: &mut S, ev, _tx| {
                        if ev.key != Key::Enter {
                            return false;
                        }
                        let live = match s.preset_switcher_model(&pkey_save2) {
                            Some(m) => m.revision,
                            None => return false,
                        };
                        dispatch_preset(s, PresetAction::SaveAs { switcher: pkey_save2.clone(), revision: live });
                        true
                    }),
            ),
    );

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
        let preset_id = entry.preset_id.clone();
        let preset_id2 = entry.preset_id.clone();
        let preset_id3 = entry.preset_id.clone();
        let pkey_row = model.key.clone();
        let pkey_row2 = model.key.clone();
        let pkey_del = model.key.clone();
        let is_custom = entry.kind == PresetKind::Custom;

        let mut rowel = row()
            .key(format!("{key}-row-{}", entry.preset_id))
            .gap(S1)
            .child(
                row()
                    .key(format!("{key}-load-{}", entry.preset_id))
                    .focusable(true)
                    .role("button")
                    .label(format!("load {}", entry.name))
                    .child(
                        text(label)
                            .font(CAPTION)
                            .color(if active { t.accent } else { t.text })
                            .key(format!("{key}-label-{i}")),
                    )
                    .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                        let live = match s.preset_switcher_model(&pkey_row) {
                            Some(m) => m.revision,
                            None => return,
                        };
                        dispatch_preset(s, PresetAction::Load {
                            switcher: pkey_row.clone(),
                            preset: preset_id.clone(),
                            revision: live,
                        });
                    })
                    .on_key_preview(move |s: &mut S, ev, _tx| {
                        if ev.key != Key::Enter {
                            return false;
                        }
                        let live = match s.preset_switcher_model(&pkey_row2) {
                            Some(m) => m.revision,
                            None => return false,
                        };
                        dispatch_preset(s, PresetAction::Load {
                            switcher: pkey_row2.clone(),
                            preset: preset_id2.clone(),
                            revision: live,
                        });
                        true
                    }),
            );
        // Per-row delete button: custom only, honest absence for factory.
        if is_custom {
            rowel = rowel.child(
                row()
                    .key(format!("{key}-del-{}", preset_id3))
                    .focusable(true)
                    .role("button")
                    .label(format!("delete {}", entry.name))
                    .child(text("delete").font(CAPTION).color(t.danger).key(format!("{key}-del-label-{i}")))
                    .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                        let live = match s.preset_switcher_model(&pkey_del) {
                            Some(m) => m.revision,
                            None => return,
                        };
                        dispatch_preset(s, PresetAction::RequestDelete {
                            switcher: pkey_del.clone(),
                            preset: preset_id3.clone(),
                            revision: live,
                        });
                    }),
            );
        }
        panel = panel.child(rowel);
    }

    // Confirmation dialog: Enter/Escape ACTUALLY wired, clickable buttons,
    // focus return to the search field after close.
    if let Some(p) = &pending {
        let action = p.action;
        let action_label = action.label();
        let pkey_c = model.key.clone();
        let pkey_c2 = model.key.clone();
        let pkey_c3 = model.key.clone();
        let search_key = format!("{key}-search");
        let search_key2 = format!("{key}-search");
        let search_key3 = format!("{key}-search");
        let search_key4 = format!("{key}-search");
        let dialog = col()
            .key(format!("{key}-confirm"))
            .role("alertdialog")
            .label(format!("confirm {action_label}"))
            .focusable(true)
            .autofocus()
            .gap(S1)
            .child(
                text(format!("Really {action_label} {}?", p.preset))
                    .font(CAPTION)
                    .color(t.danger)
                    .key(format!("{key}-confirm-label")),
            )
            .child(
                row()
                    .key(format!("{key}-confirm-yes"))
                    .focusable(true)
                    .role("button")
                    .label(format!("confirm {action_label}"))
                    .child(text(action_label).font(CAPTION).color(t.danger).key(format!("{key}-confirm-yes-label")))
                    .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                        let live = match s.preset_switcher_model(&pkey_c) {
                            Some(m) => m.revision,
                            None => return,
                        };
                        dispatch_preset(s, PresetAction::ConfirmDestructive {
                            switcher: pkey_c.clone(),
                            revision: live,
                        });
                        // Focus return after close.
                        tx.focus(&search_key, true);
                    }),
            )
            .child(
                row()
                    .key(format!("{key}-confirm-no"))
                    .focusable(true)
                    .role("button")
                    .label("cancel")
                    .child(text("cancel").font(CAPTION).color(t.text).key(format!("{key}-confirm-no-label")))
                    .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                        dispatch_preset(s, PresetAction::AbortDestructive {
                            switcher: pkey_c2.clone(),
                        });
                        tx.focus(&search_key2, true);
                    }),
            )
            .on_key_preview(move |s: &mut S, ev, tx| {
                match ev.key {
                    Key::Enter => {
                        let live = match s.preset_switcher_model(&pkey_c3) {
                            Some(m) => m.revision,
                            None => return false,
                        };
                        dispatch_preset(s, PresetAction::ConfirmDestructive {
                            switcher: pkey_c3.clone(),
                            revision: live,
                        });
                        tx.focus(&search_key3, true);
                        true
                    }
                    Key::Escape => {
                        dispatch_preset(s, PresetAction::AbortDestructive {
                            switcher: pkey_c3.clone(),
                        });
                        tx.focus(&search_key4, true);
                        true
                    }
                    _ => false,
                }
            });
        let _ = dialog;
        panel = panel.child(dialog);
    }
    let _ = revision;
    panel
}
