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
    /// Switcher identity the arm belongs to — cross-instance confusion
    /// is impossible by construction.
    pub switcher: String,
    pub action: DestructiveAction,
    pub preset: String,
    pub revision: u64,
    /// Unique arm token: monotonic per switcher. Confirm handlers capture
    /// the rendered token; a re-arm produces a new token, so a delayed
    /// click on a stale dialog cannot confirm a newer arm — exact match
    /// required before consume.
    pub token: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PresetSwitcherUi {
    pub search_edit: rune::TextEdit,
    pub save_edit: rune::TextEdit,
    /// In-flight validation truth for the save-as entry: exact reason the
    /// last submit refused, cleared on the next edit. Never a host write —
    /// pure interaction state.
    pub save_validation: Option<String>,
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
    /// Carries the arm token + target the handler was rendered with:
    /// exact match required before consume.
    ConfirmDestructive { switcher: String, revision: u64, token: u64, preset: String },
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

/// Bounded names: no preset name exceeds this length through any path.
pub const MAX_NAME_CHARS: usize = 64;

/// Bounded layout (UIW38): at most this many rows mount however long the
/// filtered list — the window follows the keyboard cursor so the revealed
/// row is always visible, and the remainder is an honest count. The
/// confirmation dialog renders BEFORE the list so low viewports never
/// push destructive confirmation out of view.
pub const MAX_VISIBLE_ROWS: usize = 10;

/// Pure window math shared by render and tests: contiguous window of at
/// most MAX_VISIBLE_ROWS containing `cursor` (or the top when no cursor).
pub fn rows_window(count: usize, cursor: Option<usize>) -> (usize, usize) {
    if count <= MAX_VISIBLE_ROWS {
        return (0, count);
    }
    let focus = cursor.unwrap_or(0).min(count - 1);
    let mut start = focus.saturating_sub(MAX_VISIBLE_ROWS / 2);
    if start + MAX_VISIBLE_ROWS > count {
        start = count - MAX_VISIBLE_ROWS;
    }
    (start, (start + MAX_VISIBLE_ROWS).min(count))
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
                // UIW49: validation refusal is exact and visible, never
                // silent — focus stays in the entry for correction.
                s.preset_switcher_ui_mut().save_validation = Some("name is empty".into());
                return vec![];
            }
            if name.chars().count() > MAX_NAME_CHARS {
                s.preset_switcher_ui_mut().save_validation = Some(format!("name too long — {} of {MAX_NAME_CHARS} characters", name.chars().count()));
                return vec![];
            }
            // UIW69: accessible conflict resolution — a name collision
            // never silently overwrites. The refusal names the exact
            // existing entry; retry with a distinct name works. Unicode
            // names compare exactly (no case folding, no normalization
            // guessing — the host owns canonicalization truth).
            if let Some(existing) = model.presets.iter().find(|p| p.name == name) {
                s.preset_switcher_ui_mut().save_validation = Some(format!(
                    "name conflicts with existing preset \"{}\" — choose a distinct name",
                    existing.name
                ));
                return vec![];
            }
            s.preset_switcher_ui_mut().save_validation = None;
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
            if entry.kind == PresetKind::Factory || new_name.trim().is_empty()
                || new_name.chars().count() > MAX_NAME_CHARS
            {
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
        PresetAction::ConfirmDestructive { switcher, revision, token, preset } => {
            let Some(model) = s.preset_switcher_model(&switcher) else { return vec![] };
            let pending = s.preset_switcher_ui().pending_confirm.clone();
            let Some(p) = pending else { return vec![] };
            // Exact binding: switcher, token, target AND revision must all
            // match the arm — a delayed handler captured at render time
            // can never consume a different (re-armed) confirmation.
            if p.switcher != switcher || p.token != token || p.preset != preset {
                return vec![];
            }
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
    ui.gesture_seq += 1;
    let token = ui.gesture_seq;
    ui.pending_confirm = Some(PendingConfirm { switcher, action, preset, revision, token });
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
                    .on_edit(|s: &mut S| &mut s.preset_switcher_ui_mut().save_edit)
                    .on_input_change(move |s: &mut S, _tx| {
                        // Editing clears the last validation refusal —
                        // the user is addressing it.
                        s.preset_switcher_ui_mut().save_validation = None;
                    }),
            )
            .child(
                row()
                    .key(format!("{key}-saveas-btn"))
                    .focusable(true)
                    .role("button")
                    .label("save as")
                    .child(text("save as").font(CAPTION).color(t.accent).key(format!("{key}-saveas-label")))
                    .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                        let live = match s.preset_switcher_model(&pkey_save) {
                            Some(m) => m.revision,
                            None => return,
                        };
                        dispatch_preset(s, PresetAction::SaveAs { switcher: pkey_save.clone(), revision: live });
                        if s.preset_switcher_ui().save_validation.is_some() {
                            // Validation refused: focus lands in the entry
                            // for correction — never leaves the user hunting.
                            tx.focus(format!("wui-ps-{}-saveas", pkey_save), true);
                        }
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
    if let Some(validation) = &s.preset_switcher_ui().save_validation {
        panel = panel.child(
            text(format!("save-as refused: {validation}"))
                .font(CAPTION)
                .color(t.danger)
                .key(format!("{key}-saveas-validation")),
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

    // Confirmation dialog: each button activates ITSELF — Enter on the
    // focused cancel button cancels, never deletes. Handlers capture the
    // rendered arm token + target; the reducer requires exact match.
    if let Some(p) = &pending {
        let action = p.action;
        let action_label = action.label();
        let arm_token = p.token;
        let arm_preset = p.preset.clone();
        let arm_preset2 = p.preset.clone();
        let pkey_c = model.key.clone();
        let pkey_c2 = model.key.clone();
        let pkey_c3 = model.key.clone();
        let pkey_c4 = model.key.clone();
        let pkey_c5 = model.key.clone();
        let search_key = format!("{key}-search");
        let search_key2 = format!("{key}-search");
        let search_key3 = format!("{key}-search");
        let search_key4 = format!("{key}-search");
        let search_key5 = format!("{key}-search");
        let dialog = col()
            .key(format!("{key}-confirm"))
            .role("alertdialog")
            .label(format!("confirm {action_label}"))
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
                            token: arm_token,
                            preset: arm_preset.clone(),
                        });
                        tx.focus(&search_key, true);
                    })
                    .on_key_preview(move |s: &mut S, ev, tx| {
                        if ev.key != Key::Enter {
                            return false;
                        }
                        let live = match s.preset_switcher_model(&pkey_c4) {
                            Some(m) => m.revision,
                            None => return false,
                        };
                        dispatch_preset(s, PresetAction::ConfirmDestructive {
                            switcher: pkey_c4.clone(),
                            revision: live,
                            token: arm_token,
                            preset: arm_preset2.clone(),
                        });
                        tx.focus(&search_key3, true);
                        true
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
                    })
                    .on_key_preview(move |s: &mut S, ev, tx| {
                        // Enter on the focused CANCEL button cancels — never deletes.
                        if ev.key != Key::Enter {
                            return false;
                        }
                        dispatch_preset(s, PresetAction::AbortDestructive {
                            switcher: pkey_c5.clone(),
                        });
                        tx.focus(&search_key4, true);
                        true
                    }),
            )
            .on_key_preview(move |s: &mut S, ev, tx| {
                // Dialog-level keys: Escape aborts. NO dialog-level Enter —
                // activation belongs to whichever button is focused.
                if ev.key != Key::Escape {
                    return false;
                }
                dispatch_preset(s, PresetAction::AbortDestructive {
                    switcher: pkey_c3.clone(),
                });
                tx.focus(&search_key5, true);
                true
            });
        panel = panel.child(dialog);
    }

    let (win_start, win_end) = rows_window(rows.len(), cursor);
    let hidden_below = rows.len().saturating_sub(win_end);
    for (i, entry) in rows.iter().enumerate().take(win_end).skip(win_start) {
        let kind = if entry.kind == PresetKind::Factory { "factory" } else { "custom" };
        let active = model.active.as_deref() == Some(&entry.preset_id);
        let mut label = super::label_fit::fit(&format!("{} ({kind}){}", entry.name, if active { " — active" } else { "" }), 48);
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
        // Per-row rename + delete: custom only, honest absence for factory.
        if is_custom {
            let pkey_ren = model.key.clone();
            let pkey_ren2 = model.key.clone();
            let preset_ren = entry.preset_id.clone();
            let preset_ren2 = entry.preset_id.clone();
            rowel = rowel.child(
                row()
                    .key(format!("{key}-ren-{}", entry.preset_id))
                    .focusable(true)
                    .role("button")
                    .label(format!("rename {}", entry.name))
                    .child(text("rename").font(CAPTION).color(t.text).key(format!("{key}-ren-label-{i}")))
                    .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                        let live = match s.preset_switcher_model(&pkey_ren) {
                            Some(m) => m.revision,
                            None => return,
                        };
                        let new_name = s.preset_switcher_ui().save_edit.text.trim().to_owned();
                        dispatch_preset(s, PresetAction::Rename {
                            switcher: pkey_ren.clone(),
                            preset: preset_ren.clone(),
                            new_name,
                            revision: live,
                        });
                    })
                    .on_key_preview(move |s: &mut S, ev, _tx| {
                        if ev.key != Key::Enter {
                            return false;
                        }
                        let live = match s.preset_switcher_model(&pkey_ren2) {
                            Some(m) => m.revision,
                            None => return false,
                        };
                        let new_name = s.preset_switcher_ui().save_edit.text.trim().to_owned();
                        dispatch_preset(s, PresetAction::Rename {
                            switcher: pkey_ren2.clone(),
                            preset: preset_ren2.clone(),
                            new_name,
                            revision: live,
                        });
                        true
                    }),
            );
            // keyboard delete access: the button is focusable, Enter arms.
            let pkey_delk = model.key.clone();
            let preset_delk = entry.preset_id.clone();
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
                    })
                    .on_key_preview(move |s: &mut S, ev, _tx| {
                        if ev.key != Key::Enter {
                            return false;
                        }
                        let live = match s.preset_switcher_model(&pkey_delk) {
                            Some(m) => m.revision,
                            None => return false,
                        };
                        dispatch_preset(s, PresetAction::RequestDelete {
                            switcher: pkey_delk.clone(),
                            preset: preset_delk.clone(),
                            revision: live,
                        });
                        true
                    }),
            );
        }
        panel = panel.child(rowel);
    }

    if hidden_below > 0 {
        panel = panel.child(
            text(format!("{hidden_below} more — narrow the search or move the cursor"))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-overflow")),
        );
    }
    let _ = revision;
    panel
}
