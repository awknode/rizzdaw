//! Dockable panel catalogue (UIW27): searchable list of host-supplied
//! surfaces with honest status — open/focused are facts, disabled carries
//! the exact reason and cannot be opened through any path. Destination
//! choices (existing group, split sides, float) are host-supplied per
//! surface; the open request is a typed intent carrying the stable typed
//! surface ID plus the chosen destination — the host owns the dock
//! transaction. Search narrows the visible list exactly; keyboard picks
//! the first exact match. Self-contained behind `SurfacePickerHost`.

use crate::design::{CAPTION, Tokens};
use rune::tok::space::S1;
use rune::{Cx, El, col, row, text};

#[derive(Clone, Debug, PartialEq)]
pub enum SurfaceStatus {
    /// Not currently open — can be opened.
    Closed,
    /// Open but not focused — activating focuses it rather than
    /// duplicating it.
    OpenUnfocused,
    /// Open and focused — already in front.
    OpenFocused,
    /// Cannot be opened, exact host-supplied reason.
    Disabled(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    /// Into an existing group as a tab (host-supplied group id).
    ExistingGroup,
    SplitLeft,
    SplitRight,
    SplitTop,
    SplitBottom,
    Float,
}

impl Destination {
    pub fn label(self) -> &'static str {
        match self {
            Destination::ExistingGroup => "existing group",
            Destination::SplitLeft => "split left",
            Destination::SplitRight => "split right",
            Destination::SplitTop => "split top",
            Destination::SplitBottom => "split bottom",
            Destination::Float => "float",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceEntry {
    /// Stable typed host identifier — never synthesized.
    pub surface_id: String,
    pub title: String,
    pub status: SurfaceStatus,
    /// Destinations the host genuinely supports for this surface.
    pub destinations: Vec<Destination>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SurfacePickerModel {
    pub key: String,
    pub surfaces: Vec<SurfaceEntry>,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurfacePickerUi {
    pub query: String,
    pub cursor: Option<usize>,
    pub gesture_seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SurfacePickerAction {
    /// Search text edited (view-local truth, reducer-owned).
    EditQuery { picker: String, text: String },
    CursorKey { picker: String, dir: i32, revision: u64 },
    /// Confirm the cursor entry with a specific destination.
    Confirm { picker: String, destination: Destination, revision: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum SurfacePickerIntent {
    OpenPanel { picker: String, surface: String, destination: Destination, gesture_id: u64 },
    /// Surface already open: typed focus request instead of a duplicate.
    FocusPanel { picker: String, surface: String, gesture_id: u64 },
}

pub trait SurfacePickerHost {
    fn surface_picker_ui(&self) -> &SurfacePickerUi;
    fn surface_picker_ui_mut(&mut self) -> &mut SurfacePickerUi;
    fn surface_picker_model(&self, key: &str) -> Option<&SurfacePickerModel>;
    fn emit_surface_picker(&mut self, intent: SurfacePickerIntent);
}

/// Exact match rule: case-insensitive substring on the title. Shared by
/// render and keyboard so they cannot disagree.
pub fn matches<'a>(model: &'a SurfacePickerModel, query: &str) -> Vec<&'a SurfaceEntry> {
    let q = query.trim().to_lowercase();
    model.surfaces.iter().filter(|s| {
        q.is_empty() || s.title.to_lowercase().contains(&q)
    }).collect()
}

pub fn reduce<S: SurfacePickerHost>(s: &mut S, action: SurfacePickerAction) -> Vec<SurfacePickerIntent> {
    match action {
        SurfacePickerAction::EditQuery { picker, text } => {
            if s.surface_picker_model(&picker).is_none() {
                return vec![];
            }
            let ui = s.surface_picker_ui_mut();
            ui.query = text;
            ui.cursor = None; // narrowing invalidates the cursor honestly
            vec![]
        }
        SurfacePickerAction::CursorKey { picker, dir, revision } => {
            let Some(model) = s.surface_picker_model(&picker) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let query = s.surface_picker_ui().query.clone();
            let n = matches(model, &query).len();
            if n == 0 {
                return vec![];
            }
            let ui = s.surface_picker_ui_mut();
            let next = match ui.cursor {
                None => 0usize,
                Some(c) => (c as i32 + dir).clamp(0, n as i32 - 1) as usize,
            };
            ui.cursor = Some(next);
            vec![]
        }
        SurfacePickerAction::Confirm { picker, destination, revision } => {
            let Some(model) = s.surface_picker_model(&picker) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let query = s.surface_picker_ui().query.clone();
            let cursor = s.surface_picker_ui().cursor;
            let Some(c) = cursor else { return vec![] };
            let rows = matches(model, &query);
            let Some(entry) = rows.get(c) else { return vec![] };
            if !entry.destinations.contains(&destination) {
                return vec![]; // unsupported destination refuses
            }
            let (surface, intent_kind) = match &entry.status {
                SurfaceStatus::Disabled(_) => return vec![],
                SurfaceStatus::Closed | SurfaceStatus::OpenUnfocused => (entry.surface_id.clone(), 0),
                SurfaceStatus::OpenFocused => return vec![], // already in front: nothing to do
            };
            let is_open = matches!(rows[c].status, SurfaceStatus::OpenUnfocused);
            let ui = s.surface_picker_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            let _ = intent_kind;
            vec![if is_open {
                SurfacePickerIntent::FocusPanel { picker, surface, gesture_id: id }
            } else {
                SurfacePickerIntent::OpenPanel { picker, surface, destination, gesture_id: id }
            }]
        }
    }
}

pub fn dispatch_surface_picker<S: SurfacePickerHost>(s: &mut S, action: SurfacePickerAction) {
    for intent in reduce(s, action) {
        s.emit_surface_picker(intent);
    }
}

pub fn view<S: SurfacePickerHost + 'static>(s: &S, _cx: &mut Cx<S>, t: Tokens, model: &SurfacePickerModel) -> El {
    let key = format!("wui-sp-{}", model.key);
    let query = s.surface_picker_ui().query.clone();
    let cursor = s.surface_picker_ui().cursor;
    let rows = matches(model, &query);

    let mut panel = col()
        .key(key.clone())
        .role("group")
        .label("Surface picker")
        .gap(S1)
        .child(
            text(if query.is_empty() { "all surfaces".to_owned() } else { format!("search: {query}") })
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-query")),
        );

    if rows.is_empty() {
        panel = panel.child(
            text("No surfaces match.")
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-empty")),
        );
    }

    for (i, entry) in rows.iter().enumerate() {
        let status = match &entry.status {
            SurfaceStatus::Closed => "closed",
            SurfaceStatus::OpenUnfocused => "open",
            SurfaceStatus::OpenFocused => "focused",
            SurfaceStatus::Disabled(_) => "unavailable",
        };
        let dests = entry.destinations.iter().map(|d| d.label()).collect::<Vec<_>>().join("/");
        let mut label = if dests.is_empty() {
            format!("{} — {status}", entry.title)
        } else {
            format!("{} — {status} · {dests}", entry.title)
        };
        if let SurfaceStatus::Disabled(reason) = &entry.status {
            label = format!("{label}: {reason}");
        }
        if cursor == Some(i) {
            label = format!("› {label}");
        }
        let enabled = !matches!(entry.status, SurfaceStatus::Disabled(_));
        panel = panel.child(
            row()
                .key(format!("{key}-row-{}", entry.surface_id))
                .child(
                    text(label)
                        .font(CAPTION)
                        .color(if enabled { t.text } else { t.secondary })
                        .key(format!("{key}-label-{i}")),
                ),
        );
    }
    panel
}
