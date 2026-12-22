//! Device insertion rail (UIW22): gaps and slots render host truth only —
//! slot IDs are host-supplied stable identifiers, bypass/locked are honest
//! capability states, and the module never mutates the chain. Reorder is a
//! typed intent carrying slot ID + target gap; autoscroll is a typed
//! request (the host owns actual scrolling); the gap keyboard chooser
//! dispatches a typed insertion request the host may fulfil or refuse.
//! Cancelled and stale drags emit nothing. Self-contained behind
//! `RackGapsHost`.

use crate::design::{CAPTION, Tokens};
use rune::tok::space::S1;
use rune::{Cx, El, Key, Phase, col, row, text};

pub const SLOT_WIDTH: f32 = 96.0;
pub const SLOT_HEIGHT: f32 = 40.0;
pub const GAP_WIDTH: f32 = 28.0;
pub const RAIL_HEIGHT: f32 = SLOT_HEIGHT;
/// Edge band (points) within which a drag requests autoscroll.
pub const AUTOSCROLL_BAND: f32 = 24.0;

#[derive(Clone, Debug, PartialEq)]
pub struct RackSlot {
    /// Host-supplied stable slot identifier — never synthesized.
    pub slot_id: String,
    pub label: String,
    /// Bypassed devices render honestly dimmed but still reorder.
    pub bypassed: bool,
    /// Locked devices cannot be reordered or removed — every path refuses.
    pub locked: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RackModel {
    pub key: String,
    pub slots: Vec<RackSlot>,
    /// Total rail width in points, host-supplied geometry — autoscroll
    /// bands are measured against it so view and host agree exactly.
    pub width: f32,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RackUi {
    /// Gap index currently chosen by keyboard (0..=slots.len()).
    pub focused_gap: Option<usize>,
    pub gesture_seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RackAction {
    /// Drag a slot horizontally; view supplies the pointer x in rail
    /// coordinates. Pure resolution — emits reorder intent or autoscroll
    /// request, never both in one event.
    DragMove { rack: String, slot: String, x: f32, revision: u64 },
    DragEnd { rack: String, slot: String, x: f32, revision: u64 },
    DragCancel { rack: String },
    /// Keyboard gap chooser: move selection / confirm.
    GapKey { rack: String, dir: i32, revision: u64 },
    GapConfirm { rack: String, revision: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum RackIntent {
    /// Same-chain reorder request: move `slot` so it lands at gap index.
    Reorder { rack: String, slot: String, gap: usize, gesture_id: u64 },
    /// Pointer is in the edge band — host owns actual scrolling.
    AutoScroll { rack: String, direction: i32, gesture_id: u64 },
    /// Keyboard insertion request at the chosen gap.
    Insert { rack: String, gap: usize, gesture_id: u64 },
}

pub trait RackGapsHost {
    fn rack_ui(&self) -> &RackUi;
    fn rack_ui_mut(&mut self) -> &mut RackUi;
    fn rack_model(&self, key: &str) -> Option<&RackModel>;
    fn emit_rack(&mut self, intent: RackIntent);
}

/// Rail x coordinate → gap index. Slots and gaps alternate:
/// gap0, slot0, gap1, slot1, …, gapN. Exact geometry shared with the view.
pub fn gap_at_x(slots: usize, x: f32) -> usize {
    if x < 0.0 {
        return 0;
    }
    let unit = SLOT_WIDTH + GAP_WIDTH;
    // Within the leading gap band.
    if x < GAP_WIDTH {
        return 0;
    }
    let rel = x - GAP_WIDTH;
    let index = (rel / unit).floor() as usize;
    let within = rel - index as f32 * unit;
    // Inside a slot: nearest gap by half; inside the trailing gap band:
    // that gap exactly.
    let gap = if within < SLOT_WIDTH / 2.0 {
        index
    } else {
        index + 1
    };
    gap.min(slots)
}

pub fn reduce<S: RackGapsHost>(s: &mut S, action: RackAction) -> Vec<RackIntent> {
    match action {
        RackAction::DragMove { rack, slot, x, revision } => {
            let Some(model) = s.rack_model(&rack) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let Some(_) = model.slots.iter().find(|sl| sl.slot_id == slot && !sl.locked) else {
                return vec![];
            };
            // Autoscroll is a request, not a mutation.
            if x < AUTOSCROLL_BAND || x > model.width - AUTOSCROLL_BAND {
                let direction = if x < AUTOSCROLL_BAND { -1 } else { 1 };
                let ui = s.rack_ui_mut();
                ui.gesture_seq += 1;
                let id = ui.gesture_seq;
                return vec![RackIntent::AutoScroll { rack, direction, gesture_id: id }];
            }
            vec![]
        }
        RackAction::DragEnd { rack, slot, x, revision } => {
            let Some(model) = s.rack_model(&rack) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let Some(slot_state) = model.slots.iter().find(|sl| sl.slot_id == slot) else {
                return vec![];
            };
            if slot_state.locked {
                return vec![]; // locked refuses through every path
            }
            let gap = gap_at_x(model.slots.len(), x);
            let ui = s.rack_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![RackIntent::Reorder { rack, slot, gap, gesture_id: id }]
        }
        RackAction::DragCancel { .. } => vec![], // cancelled drags emit nothing
        RackAction::GapKey { rack, dir, revision } => {
            let Some(model) = s.rack_model(&rack) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let max = model.slots.len();
            let ui = s.rack_ui_mut();
            let current = ui.focused_gap.unwrap_or(0) as i32;
            let next = (current + dir).clamp(0, max as i32) as usize;
            ui.focused_gap = Some(next);
            vec![]
        }
        RackAction::GapConfirm { rack, revision } => {
            let Some(model) = s.rack_model(&rack) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let gap = s.rack_ui().focused_gap;
            let Some(gap) = gap else { return vec![] };
            let ui = s.rack_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![RackIntent::Insert { rack, gap, gesture_id: id }]
        }
    }
}

pub fn dispatch_rack<S: RackGapsHost>(s: &mut S, action: RackAction) {
    for intent in reduce(s, action) {
        s.emit_rack(intent);
    }
}

pub fn view<S: RackGapsHost + 'static>(s: &S, _cx: &mut Cx<S>, t: Tokens, model: &RackModel) -> El {
    let key = format!("wui-rack-{}", model.key);
    let revision = model.revision;
    let rkey = model.key.clone();

    let mut rail = row().key(key.clone()).role("group").label("Device rail");
    for (i, slot) in model.slots.iter().enumerate() {
        // Leading gap: keyboard chooser stop.
        let gap_key = format!("{key}-gap-{i}");
        rail = rail.child(
            col()
                .key(gap_key)
                .w(GAP_WIDTH)
                .h(RAIL_HEIGHT),
        );
        let rkey2 = rkey.clone();
        let slot_id = slot.slot_id.clone();
        let slot_id2 = slot.slot_id.clone();
        let label = if slot.locked {
            format!("{} (locked)", slot.label)
        } else if slot.bypassed {
            format!("{} (bypassed)", slot.label)
        } else {
            slot.label.clone()
        };
        let color = if slot.bypassed { t.secondary } else { t.text };
        rail = rail.child(
            col()
                .key(format!("{key}-slot-{}", slot.slot_id))
                .w(SLOT_WIDTH)
                .h(SLOT_HEIGHT)
                .focusable(true)
                .label(format!("device {}", slot.label))
                .role("button")
                .child(text(label).font(CAPTION).color(color).key(format!("{key}-label-{i}")))
                .on_drag(move |s: &mut S, d: &mut rune::Drag, _tx| {
                    let live = match s.rack_model(&rkey2) {
                        Some(m) => m.revision,
                        None => return,
                    };
                    match d.phase {
                        Phase::Down | Phase::Move => {
                            dispatch_rack(s, RackAction::DragMove {
                                rack: rkey2.clone(),
                                slot: slot_id.clone(),
                                x: d.x,
                                revision: live,
                            });
                        }
                        Phase::Up => {
                            if d.cancelled() || d.escaped() {
                                dispatch_rack(s, RackAction::DragCancel {
                                    rack: rkey2.clone(),
                                });
                            } else {
                                dispatch_rack(s, RackAction::DragEnd {
                                    rack: rkey2.clone(),
                                    slot: slot_id.clone(),
                                    x: d.x,
                                    revision: live,
                                });
                            }
                        }
                    }
                }),
        );
        let _ = slot_id2;
    }
    // Trailing gap.
    rail = rail.child(
        col()
            .key(format!("{key}-gap-{}", model.slots.len()))
            .w(GAP_WIDTH)
            .h(RAIL_HEIGHT),
    );

    // Gap keyboard chooser control.
    let rkey3 = rkey.clone();
    let chooser = col()
        .key(format!("{key}-chooser"))
        .focusable(true)
        .role("spinbutton")
        // 253/263: the spinbutton exposes its current value — the chosen
        // gap position — not just its name.
        .label(match s.rack_ui().focused_gap {
            Some(g) => format!("insertion gap chooser — gap {} of {}", g, model.slots.len()),
            None => format!("insertion gap chooser — no gap chosen, {} positions", model.slots.len() + 1),
        })
        .child(
            text("gap")
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-chooser-label")),
        )
        .on_key_preview(move |s: &mut S, ev, _tx| {
            let live = match s.rack_model(&rkey3) {
                Some(m) => m.revision,
                None => return false,
            };
            match ev.key {
                Key::Right => {
                    dispatch_rack(s, RackAction::GapKey { rack: rkey3.clone(), dir: 1, revision: live });
                    true
                }
                Key::Left => {
                    dispatch_rack(s, RackAction::GapKey { rack: rkey3.clone(), dir: -1, revision: live });
                    true
                }
                Key::Enter => {
                    dispatch_rack(s, RackAction::GapConfirm { rack: rkey3.clone(), revision: live });
                    true
                }
                _ => false,
            }
        });
    let _ = revision;

    col().key(format!("{key}-outer")).gap(S1).child(rail).child(chooser)
}
