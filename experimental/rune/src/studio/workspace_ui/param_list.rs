//! Compact native parameter paging primitives (UIW75/76): a passive
//! host-provided parameter list built on the shared `row_focus` contract.
//! Cursor anchors at the selected stable ID across deletion and resize;
//! disabled/unavailable rows stay focusable with their accessible reason
//! but reject activation. No invented values — every row is host truth.

use super::row_focus::{RowFocus, accept_row, focus_move, focus_retain};
use crate::design::{CAPTION, Tokens};
use rune::tok::space::{S1, S2};
use rune::{Cx, El, Key, col, row, text};

#[derive(Clone, Debug, PartialEq)]
pub struct ParamRow {
    /// Stable identity — anchoring key, never the display label.
    pub param_id: String,
    pub label: String,
    /// Host-supplied value text exactly as it should read (units included).
    pub value_text: String,
    /// Host truth: why this parameter is unavailable, if it is. Focusable
    /// for discoverability either way; activation rejects while Some.
    pub unavailable_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParamListModel {
    pub key: String,
    pub rows: Vec<ParamRow>,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParamListUi {
    pub focus: RowFocus,
    pub gesture_seq: u64,
    /// Held pointer gesture binding (UIW105/106): the param id and model
    /// revision captured at pointer-DOWN. A release after a same-ID
    /// replacement validates against this — never against the re-rendered
    /// closure's newer captured revision, which Rune may have rebound.
    pub held: Option<(String, u64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ParamListAction {
    Move { list: String, dir: i32, revision: u64 },
    Page { list: String, dir: i32, revision: u64 },
    Activate { list: String, revision: u64 },
    /// Pointer activation by stable id.
    Choose { list: String, param: String, revision: u64 },
    /// Pointer/cursor selection without activation — keys the cursor.
    SelectOnly { list: String, param: String, revision: u64 },
    /// Host-truth changed — re-anchor the cursor by identity.
    Reanchor { list: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ParamListIntent {
    Adjust { list: String, param: String, gesture_id: u64 },
}

pub trait ParamListHost {
    fn param_list_ui(&self) -> &ParamListUi;
    fn param_list_ui_mut(&mut self) -> &mut ParamListUi;
    fn param_list_model(&self, key: &str) -> Option<&ParamListModel>;
    fn emit_param_list(&mut self, intent: ParamListIntent);
}

fn ids(model: &ParamListModel) -> Vec<String> {
    model.rows.iter().map(|r| r.param_id.clone()).collect()
}

/// Rows per page — compact panes page by the visible window, not a fixed
/// guess. 8 matches the bounded-list contract used across the chrome.
pub const PAGE_ROWS: i32 = 8;

pub fn reduce<S: ParamListHost>(s: &mut S, action: ParamListAction) -> Vec<ParamListIntent> {
    match action {
        ParamListAction::Move { list, dir, revision } | ParamListAction::Page { list, dir, revision } => {
            let Some(model) = s.param_list_model(&list) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let ids = ids(model);
            if ids.is_empty() {
                // UIW85: empty list — focus retires honestly, no clamp math
                // against a negative bound, movement is a no-op.
                let ui = s.param_list_ui_mut();
                ui.focus.cursor = None;
                ui.focus.row_id = None;
                return vec![];
            }
            let ui = s.param_list_ui_mut();
            // UIW85: retire invalid focus before moving — a cursor/index
            // pair that no longer resolves to its identity re-anchors or
            // drops rather than drifting.
            if let (Some(c), Some(id)) = (ui.focus.cursor, ui.focus.row_id.clone()) {
                if ids.get(c) != Some(&id) {
                    ui.focus.cursor = ids.iter().position(|r| r == &id);
                    if ui.focus.cursor.is_none() {
                        ui.focus.row_id = None;
                    }
                }
            }
            if ui.focus.cursor.is_none() && dir.abs() > 1 {
                // First engagement with a page: land a page in, not row 0.
                let target = (dir - dir.signum()).clamp(0, ids.len() as i32 - 1).max(0);
                ui.focus.cursor = Some(target as usize);
                ui.focus.row_id = ids.get(target as usize).cloned();
                ui.focus.last_dir = Some(dir.signum());
            } else {
                focus_move(&ids, &mut ui.focus, dir);
            }
            vec![]
        }
        ParamListAction::SelectOnly { list, param, revision } => {
            let Some(model) = s.param_list_model(&list) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let ids = ids(model);
            let idx = ids.iter().position(|r| r == &param);
            let ui = s.param_list_ui_mut();
            ui.focus.cursor = idx;
            ui.focus.row_id = idx.map(|i| ids[i].clone());
            ui.focus.last_dir = None;
            vec![]
        }
        ParamListAction::Reanchor { list } => {
            let Some(model) = s.param_list_model(&list) else { return vec![] };
            let ids = ids(model);
            focus_retain(&ids, &mut s.param_list_ui_mut().focus);
            vec![]
        }
        ParamListAction::Activate { list, revision } => {
            let Some(model) = s.param_list_model(&list) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let ui = s.param_list_ui();
            let Some(id) = ui.focus.row_id.clone() else { return vec![] };
            // Hidden-row acceptance: a filtered-out row never activates.
            if accept_row(&ids(model), &id).is_none() {
                return vec![];
            }
            emit_if_available(s, &list, &id)
        }
        ParamListAction::Choose { list, param, revision } => {
            let Some(model) = s.param_list_model(&list) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            emit_if_available(s, &list, &param)
        }
    }
}

fn emit_if_available<S: ParamListHost>(s: &mut S, list: &str, param: &str) -> Vec<ParamListIntent> {
    let available = {
        let Some(model) = s.param_list_model(list) else { return vec![] };
        // UIW91: duplicate identities are invalid supply — activation is
        // ambiguous and refuses outright rather than hitting the first match.
        if model.rows.iter().filter(|r| r.param_id == param).count() > 1 {
            return vec![];
        }
        match model.rows.iter().find(|r| r.param_id == param) {
            Some(row) => row.unavailable_reason.is_none(),
            None => return vec![],
        }
    };
    if !available {
        return vec![]; // focusable for discoverability, never activatable
    }
    let ui = s.param_list_ui_mut();
    ui.gesture_seq += 1;
    let id = ui.gesture_seq;
    vec![ParamListIntent::Adjust { list: list.into(), param: param.into(), gesture_id: id }]
}

pub fn dispatch_param_list<S: ParamListHost>(s: &mut S, action: ParamListAction) {
    for intent in reduce(s, action) {
        s.emit_param_list(intent);
    }
}

/// Compact rows — one line each, label + REAL value text, disabled rows
/// dimmed with their exact reason inline. Windowed to MAX_VISIBLE_ROWS so
/// mounted elements stay bounded in the viewport (UIW88); keyboard moves
/// the actual Rune focus with the cursor (UIW86).
pub const MAX_VISIBLE_ROWS: usize = 10;

pub fn view<S: ParamListHost + 'static>(_s: &S, _cx: &mut Cx<S>, t: Tokens, model: &ParamListModel) -> El {
    let key = format!("wui-pl-{}", model.key);
    let ui = _s.param_list_ui();
    let revision = model.revision;
    // Window around the cursor — bounded mounting regardless of list size.
    let total = model.rows.len();
    let cursor_idx = ui.focus.cursor.unwrap_or(0).min(total.saturating_sub(1));
    let (wstart, wlen) = if total <= MAX_VISIBLE_ROWS {
        (0, total)
    } else {
        let half = MAX_VISIBLE_ROWS / 2;
        let start = cursor_idx.saturating_sub(half).min(total - MAX_VISIBLE_ROWS);
        (start, MAX_VISIBLE_ROWS)
    };
    let mut panel = col()
        .key(key.clone())
        .role("listbox")
        .label("parameters")
        .gap(S1)
        .padding(S2);
    if wstart > 0 {
        panel = panel.child(
            text(format!("{wstart} more above"))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-above")),
        );
    }
    for rowdef in model.rows.iter().skip(wstart).take(wlen) {
        let hot = ui.focus.row_id.as_deref() == Some(rowdef.param_id.as_str());
        let disabled = rowdef.unavailable_reason.is_some();
        let lkey = model.key.clone();
        let lkey2 = model.key.clone();
        let pid = rowdef.param_id.clone();
        // UIW87: value text renders for real — unit-preserving fit for
        // narrow rows, full exact value in the accessible name always.
        let fitted_value = super::label_fit::fit(&rowdef.value_text, 24);
        let full_accessible = match &rowdef.unavailable_reason {
            Some(reason) => format!("{} {} — unavailable: {reason}", rowdef.label, rowdef.value_text),
            None => format!("{} {}", rowdef.label, rowdef.value_text),
        };
        let row_key = format!("{key}-row-{}", rowdef.param_id);
        let mut r = row()
            .key(row_key.clone())
            .focusable(true)
            .role("option")
            .label(full_accessible)
            .center_y()
            .gap(S1)
            .padding(S1)
            .radius(4.0)
            .border(1.0, if hot { t.accent } else { t.stroke })
            .fill(if hot { t.raised } else { t.panel });
        // Keyboard handling at row level but cursor-centric: movement keys
        // move the cursor AND transfer real Rune focus to the row that
        // becomes hot — Enter activates exactly the focused identity.
        r = r
            .on_drag(move |s: &mut S, d: &mut rune::Drag, _tx| match d.phase {
                rune::Phase::Down => {
                    // Bind the hold to the CURRENT generation at down-time —
                    // down on this device means this generation.
                    if let Some(m) = s.param_list_model(&lkey) {
                        let rev = m.revision;
                        s.param_list_ui_mut().held = Some((pid.clone(), rev));
                        // Selection keys the cursor at down — visible feedback.
                        dispatch_param_list(s, ParamListAction::SelectOnly { list: lkey.clone(), param: pid.clone(), revision: rev });
                    }
                }
                rune::Phase::Up => {
                    // UIW105/106: validate the HELD binding, not the closure's
                    // revision — Rune re-renders on input, so a captured
                    // revision alone can be silently rebound to the replaced
                    // same-ID device. The held generation is immune.
                    let held = s.param_list_ui().held.clone();
                    s.param_list_ui_mut().held = None;
                    if let Some((hparam, hrev)) = held {
                        let current = s.param_list_model(&lkey).map(|m| m.revision);
                        if hparam == pid && Some(hrev) == current {
                            dispatch_param_list(s, ParamListAction::Choose { list: lkey.clone(), param: pid.clone(), revision: hrev });
                        }
                        // else: stale release retires silently — never activates replacement
                    }
                }
                _ => {}
            })
            .on_key_preview(move |s: &mut S, ev, tx| {
                if s.param_list_model(&lkey2).is_none() {
                    return false;
                }
                // Same captured-target rule as the pointer path: keys bind
                // to the rendered generation.
                let live = revision;
                let list = lkey2.clone();
                let focus_hot = |s: &mut S, tx: &mut rune::Tx| {
                    // Transfer real focus to the cursor's row element.
                    if let Some(id) = s.param_list_ui().focus.row_id.clone() {
                        tx.focus(format!("wui-pl-{}-row-{}", list_key(s, &list), id), true);
                    }
                };
                match ev.key {
                    Key::Enter => {
                        // Activate exactly the cursor identity — which IS
                        // this row, since focus follows the cursor.
                        dispatch_param_list(s, ParamListAction::Activate { list: list.clone(), revision: live });
                        true
                    }
                    Key::Down => {
                        dispatch_param_list(s, ParamListAction::Move { list: list.clone(), dir: 1, revision: live });
                        focus_hot(s, tx);
                        true
                    }
                    Key::Up => {
                        dispatch_param_list(s, ParamListAction::Move { list: list.clone(), dir: -1, revision: live });
                        focus_hot(s, tx);
                        true
                    }
                    Key::PageDown => {
                        dispatch_param_list(s, ParamListAction::Page { list: list.clone(), dir: PAGE_ROWS, revision: live });
                        focus_hot(s, tx);
                        true
                    }
                    Key::PageUp => {
                        dispatch_param_list(s, ParamListAction::Page { list: list.clone(), dir: -PAGE_ROWS, revision: live });
                        focus_hot(s, tx);
                        true
                    }
                    _ => false,
                }
            });
        let _ = revision;
        r = r.child(
            text(rowdef.label.clone())
                .font(CAPTION)
                .color(if disabled { t.secondary } else { t.text })
                .key(format!("{key}-label-{}", rowdef.param_id)),
        );
        // Real value text — never omitted (UIW87).
        r = r.child(
            text(fitted_value)
                .font(CAPTION)
                .color(if disabled { t.secondary } else { t.accent })
                .key(format!("{key}-value-{}", rowdef.param_id)),
        );
        if let Some(reason) = &rowdef.unavailable_reason {
            r = r.child(
                text(format!("unavailable: {reason}"))
                    .font(CAPTION)
                    .color(t.secondary)
                    .key(format!("{key}-reason-{}", rowdef.param_id)),
            );
        }
        panel = panel.child(r);
    }
    let below = total.saturating_sub(wstart + wlen);
    if below > 0 {
        panel = panel.child(
            text(format!("{below} more below"))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-below")),
        );
    }
    panel
}

fn list_key<S: ParamListHost>(s: &S, _list: &str) -> String {
    // The element prefix derives from the model key, which equals the list
    // key in this contract.
    let _ = s;
    _list.to_owned()
}
