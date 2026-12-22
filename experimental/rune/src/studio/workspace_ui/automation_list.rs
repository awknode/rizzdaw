//! Automation lane navigator (UIW29): searchable track/device/parameter
//! lanes, all host truth. Write/read/bypass availability are honest
//! capabilities rendered exactly — a non-writable lane says so rather
//! than inviting edits, a bypassed lane shows its true state. Selected
//! range is host-supplied beats rendered exactly. Selection emits the
//! typed reveal intent; the host owns scrolling. No lane appears without
//! host data. Self-contained behind `AutomationListHost`.

use crate::design::{CAPTION, Tokens};
use rune::tok::space::S1;
use rune::{Cx, El, Key, col, row, text, text_input};

#[derive(Clone, Debug, PartialEq)]
pub struct AutomationLane {
    /// Host-supplied stable lane identifier.
    pub lane_id: String,
    pub track: String,
    /// Device within the track, or None for track-level lanes.
    pub device: Option<String>,
    pub parameter: String,
    pub writable: bool,
    pub readable: bool,
    pub bypassable: bool,
    pub bypassed: bool,
    /// Host truth: the lane actually carries automation data.
    pub has_data: bool,
    /// Selected range in beats, host-supplied if any.
    pub selected_range: Option<(f32, f32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AutomationListModel {
    pub key: String,
    pub lanes: Vec<AutomationLane>,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AutomationListUi {
    pub search_edit: rune::TextEdit,
    pub cursor: Option<usize>,
    pub gesture_seq: u64,
}

/// Bounded rendering: at most this many rows mount, however long the
/// filtered list — the remainder is an honest count, never phantom rows.
pub const MAX_ROWS: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub enum AutomationListAction {
    SearchChanged { list: String },
    /// Escape clears the search — the keyboard way back to the full list.
    ClearSearch { list: String },
    CursorKey { list: String, dir: i32, revision: u64 },
    Confirm { list: String, revision: u64 },
    /// Pointer selection of a specific visible row.
    SelectRow { list: String, lane: String, revision: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum AutomationListIntent {
    /// Host scrolls the lane into view and focuses it.
    Reveal { list: String, lane: String, gesture_id: u64 },
}

pub trait AutomationListHost {
    fn automation_list_ui(&self) -> &AutomationListUi;
    fn automation_list_ui_mut(&mut self) -> &mut AutomationListUi;
    fn automation_list_model(&self, key: &str) -> Option<&AutomationListModel>;
    fn emit_automation_list(&mut self, intent: AutomationListIntent);
}

/// Exact match: case-insensitive substring across track, device and
/// parameter — shared by render and keyboard.
pub fn matches<'a>(model: &'a AutomationListModel, query: &str) -> Vec<&'a AutomationLane> {
    let q = query.trim().to_lowercase();
    model.lanes.iter().filter(|l| {
        q.is_empty()
            || l.track.to_lowercase().contains(&q)
            || l.device.as_deref().unwrap_or("").to_lowercase().contains(&q)
            || l.parameter.to_lowercase().contains(&q)
    }).collect()
}

pub fn reduce<S: AutomationListHost>(s: &mut S, action: AutomationListAction) -> Vec<AutomationListIntent> {
    match action {
        AutomationListAction::SearchChanged { list } => {
            if s.automation_list_model(&list).is_none() {
                return vec![];
            }
            let ui = s.automation_list_ui_mut();
            ui.cursor = None;
            vec![]
        }
        AutomationListAction::ClearSearch { list } => {
            if s.automation_list_model(&list).is_none() {
                return vec![];
            }
            let ui = s.automation_list_ui_mut();
            ui.search_edit.replace_text("");
            ui.cursor = None;
            vec![]
        }
        AutomationListAction::CursorKey { list, dir, revision } => {
            let Some(model) = s.automation_list_model(&list) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let query = s.automation_list_ui().search_edit.text.clone();
            let n = matches(model, &query).len();
            if n == 0 {
                return vec![];
            }
            let ui = s.automation_list_ui_mut();
            let next = match ui.cursor {
                None => 0usize,
                Some(c) => (c as i32 + dir).clamp(0, n as i32 - 1) as usize,
            };
            ui.cursor = Some(next);
            vec![]
        }
        AutomationListAction::Confirm { list, revision } => {
            let Some(model) = s.automation_list_model(&list) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let query = s.automation_list_ui().search_edit.text.clone();
            let cursor = s.automation_list_ui().cursor;
            let Some(c) = cursor else { return vec![] };
            let rows = matches(model, &query);
            let Some(lane) = rows.get(c) else { return vec![] };
            // A lane with no data and no read capability doesn't exist
            // musically — nothing to reveal.
            if !lane.has_data && !lane.readable {
                return vec![];
            }
            let lane = lane.lane_id.clone();
            let ui = s.automation_list_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![AutomationListIntent::Reveal { list, lane, gesture_id: id }]
        }
        AutomationListAction::SelectRow { list, lane, revision } => {
            let Some(model) = s.automation_list_model(&list) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let query = s.automation_list_ui().search_edit.text.clone();
            // Pointer truth: the clicked lane must be in the visible rows.
            let rows = matches(model, &query);
            let Some(lane_ref) = rows.iter().find(|l| l.lane_id == lane) else { return vec![] };
            if !lane_ref.has_data && !lane_ref.readable {
                return vec![];
            }
            let index = rows.iter().position(|l| l.lane_id == lane).unwrap_or(0);
            let lane_id = lane.clone();
            {
                let ui = s.automation_list_ui_mut();
                ui.cursor = Some(index);
                ui.gesture_seq += 1;
            }
            let id = s.automation_list_ui().gesture_seq;
            vec![AutomationListIntent::Reveal { list, lane: lane_id, gesture_id: id }]
        }
    }
}

pub fn dispatch_automation_list<S: AutomationListHost>(s: &mut S, action: AutomationListAction) {
    for intent in reduce(s, action) {
        s.emit_automation_list(intent);
    }
}

pub fn view<S: AutomationListHost + 'static>(s: &S, _cx: &mut Cx<S>, t: Tokens, model: &AutomationListModel) -> El {
    let key = format!("wui-al-{}", model.key);
    let query = s.automation_list_ui().search_edit.text.clone();
    let cursor = s.automation_list_ui().cursor;
    let rows = matches(model, &query);
    let alkey = model.key.clone();
    let alkey2 = model.key.clone();

    let mut panel = col()
        .key(key.clone())
        .role("group")
        .label("Automation lanes")
        .gap(S1)
        .child(
            text_input(&s.automation_list_ui().search_edit, CAPTION)
                .key(format!("{key}-search"))
                .label("search automation lanes")
                .single_line()
                .h(26.0)
                .on_edit(|s: &mut S| &mut s.automation_list_ui_mut().search_edit)
                .on_input_change(move |s: &mut S, _tx| {
                    dispatch_automation_list(s, AutomationListAction::SearchChanged { list: alkey.clone() });
                })
                .on_input_key(move |s: &mut S, ev, _tx| {
                    let live = match s.automation_list_model(&alkey2) {
                        Some(m) => m.revision,
                        None => return false,
                    };
                    match ev.key {
                        Key::Down => {
                            dispatch_automation_list(s, AutomationListAction::CursorKey { list: alkey2.clone(), dir: 1, revision: live });
                            true
                        }
                        Key::Up => {
                            dispatch_automation_list(s, AutomationListAction::CursorKey { list: alkey2.clone(), dir: -1, revision: live });
                            true
                        }
                        Key::Enter => {
                            dispatch_automation_list(s, AutomationListAction::Confirm { list: alkey2.clone(), revision: live });
                            true
                        }
                        Key::Escape => {
                            dispatch_automation_list(s, AutomationListAction::ClearSearch { list: alkey2.clone() });
                            true
                        }
                        _ => false,
                    }
                }),
        );

    if rows.is_empty() {
        panel = panel.child(
            text("No automation lanes match.")
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-empty")),
        );
    }

    // Bounded: at most MAX_ROWS mount; the remainder is an honest count.
    let bounded: Vec<_> = rows.iter().take(MAX_ROWS).collect();
    let overflow = rows.len().saturating_sub(MAX_ROWS);

    for (i, lane) in bounded.iter().enumerate() {
        let device = lane.device.as_deref().map(|d| format!(" · {d}")).unwrap_or_default();
        let caps = format!(
            "{}{}{}",
            if lane.writable { "write" } else { "read-only" },
            if lane.bypassed { " · bypassed" } else { "" },
            if !lane.readable { " · unreadable" } else { "" },
        );
        let range = lane.selected_range
            .map(|(a, b)| format!(" · sel {a:.2}–{b:.2}"))
            .unwrap_or_default();
        let empty = if lane.has_data { "" } else { " · empty" };
        let mut label = format!("{}{device} · {} — {caps}{range}{empty}", lane.track, lane.parameter);
        if cursor == Some(i) {
            label = format!("› {label}");
        }
        let lane_id = lane.lane_id.clone();
        let alkey_row = model.key.clone();
        panel = panel.child(
            row()
                .key(format!("{key}-row-{}", lane.lane_id))
                .focusable(true)
                .role("button")
                .label(format!("reveal {} {}", lane.track, lane.parameter))
                .child(
                    text(label)
                        .font(CAPTION)
                        .color(if lane.writable { t.text } else { t.secondary })
                        .key(format!("{key}-label-{i}")),
                )
                .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                    let live = match s.automation_list_model(&alkey_row) {
                        Some(m) => m.revision,
                        None => return,
                    };
                    dispatch_automation_list(s, AutomationListAction::SelectRow {
                        list: alkey_row.clone(),
                        lane: lane_id.clone(),
                        revision: live,
                    });
                }),
        );
    }
    if overflow > 0 {
        panel = panel.child(
            text(format!("{overflow} more lanes not shown — narrow the search"))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-overflow")),
        );
    }
    panel
}
