//! Automation lane navigator (UIW29): searchable track/device/parameter
//! lanes, all host truth. Write/read/bypass availability are honest
//! capabilities rendered exactly — a non-writable lane says so rather
//! than inviting edits, a bypassed lane shows its true state. Selected
//! range is host-supplied beats rendered exactly. Selection emits the
//! typed reveal intent; the host owns scrolling. No lane appears without
//! host data. Self-contained behind `AutomationListHost`.

use crate::design::{CAPTION, Tokens};
use rune::tok::space::S1;
use rune::{Cx, El, col, row, text};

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
    pub query: String,
    pub cursor: Option<usize>,
    pub gesture_seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AutomationListAction {
    EditQuery { list: String, text: String },
    CursorKey { list: String, dir: i32, revision: u64 },
    Confirm { list: String, revision: u64 },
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
        AutomationListAction::EditQuery { list, text } => {
            if s.automation_list_model(&list).is_none() {
                return vec![];
            }
            let ui = s.automation_list_ui_mut();
            ui.query = text;
            ui.cursor = None;
            vec![]
        }
        AutomationListAction::CursorKey { list, dir, revision } => {
            let Some(model) = s.automation_list_model(&list) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let query = s.automation_list_ui().query.clone();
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
            let query = s.automation_list_ui().query.clone();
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
    }
}

pub fn dispatch_automation_list<S: AutomationListHost>(s: &mut S, action: AutomationListAction) {
    for intent in reduce(s, action) {
        s.emit_automation_list(intent);
    }
}

pub fn view<S: AutomationListHost + 'static>(s: &S, _cx: &mut Cx<S>, t: Tokens, model: &AutomationListModel) -> El {
    let key = format!("wui-al-{}", model.key);
    let query = s.automation_list_ui().query.clone();
    let cursor = s.automation_list_ui().cursor;
    let rows = matches(model, &query);

    let mut panel = col()
        .key(key.clone())
        .role("group")
        .label("Automation lanes")
        .gap(S1);

    if rows.is_empty() {
        panel = panel.child(
            text("No automation lanes match.")
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-empty")),
        );
    }

    for (i, lane) in rows.iter().enumerate() {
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
        panel = panel.child(
            row()
                .key(format!("{key}-row-{}", lane.lane_id))
                .child(
                    text(label)
                        .font(CAPTION)
                        .color(if lane.writable { t.text } else { t.secondary })
                        .key(format!("{key}-label-{i}")),
                ),
        );
    }
    panel
}
