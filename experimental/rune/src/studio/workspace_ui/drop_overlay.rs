//! File-drop overlay (UIW21): visible only while the host says a drop is
//! genuinely active — never a decorative "drop files here" billboard.
//! Targets are host-supplied with honest accepts flags; hover feedback is
//! visual only, release over an accepting target emits the typed delivery
//! intent, release anywhere else emits nothing, and non-accepting targets
//! are visibly incapable and never dispatch. Self-contained behind
//! `DropOverlayHost`.

use crate::design::{CAPTION, Tokens};
use rune::tok::space::S1;
use rune::{Cx, El, Key, Phase, col, row, text};

pub const ROW_HEIGHT: f32 = 44.0;
pub const OVERLAY_WIDTH: f32 = 480.0;

#[derive(Clone, Debug, PartialEq)]
pub struct DropTarget {
    pub key: String,
    pub label: String,
    /// Honest capability: a target that cannot accept the current payload
    /// is visibly incapable and never dispatches.
    pub accepts: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DropOverlayModel {
    pub key: String,
    /// Host truth: a drop is genuinely in progress. When false the
    /// overlay renders nothing at all.
    pub active: bool,
    /// What is being dragged, host-supplied exact label (e.g. the file
    /// name). `None` when the host cannot know — the row simply omits it
    /// rather than inventing one.
    pub payload_label: Option<String>,
    pub targets: Vec<DropTarget>,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DropOverlayUi {
    /// Pointer position while active — hover is visual only.
    pub pointer: Option<(f32, f32)>,
    pub gesture_seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DropOverlayAction {
    /// Pointer moved within the overlay (overlay-local coordinates).
    Hover { overlay: String, x: f32, y: f32 },
    /// Pointer released — resolution happens here.
    Release { overlay: String, x: f32, y: f32, revision: u64 },
    /// Escape pressed — typed cancel request; the host owns ending the
    /// actual OS drag.
    CancelRequest { overlay: String, revision: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum DropOverlayIntent {
    DropDelivered { overlay: String, target: String, gesture_id: u64 },
    CancelRequested { overlay: String, gesture_id: u64 },
}

pub trait DropOverlayHost {
    fn drop_overlay_ui(&self) -> &DropOverlayUi;
    fn drop_overlay_ui_mut(&mut self) -> &mut DropOverlayUi;
    fn drop_overlay_model(&self, key: &str) -> Option<&DropOverlayModel>;
    fn emit_drop_overlay(&mut self, intent: DropOverlayIntent);
}

/// Which target row (if any) a y position falls in. Geometry is the
/// view's exact row layout — computed once, shared by render and hit
/// resolution so they cannot disagree.
pub fn target_at(model: &DropOverlayModel, x: f32, y: f32) -> Option<usize> {
    if x < 0.0 || x > OVERLAY_WIDTH || y < 0.0 {
        return None;
    }
    let index = (y / ROW_HEIGHT).floor() as usize;
    (index < model.targets.len()).then_some(index)
}

pub fn reduce<S: DropOverlayHost>(s: &mut S, action: DropOverlayAction) -> Vec<DropOverlayIntent> {
    match action {
        DropOverlayAction::Hover { overlay, x, y } => {
            if s.drop_overlay_model(&overlay).is_none() {
                return vec![];
            }
            let ui = s.drop_overlay_ui_mut();
            ui.pointer = Some((x, y));
            vec![]
        }
        DropOverlayAction::Release { overlay, x, y, revision } => {
            let Some(model) = s.drop_overlay_model(&overlay) else { return vec![] };
            if model.revision != revision || !model.active {
                return vec![];
            }
            let target = target_at(model, x, y);
            let accepts = target.map(|i| model.targets[i].accepts).unwrap_or(false);
            let target_key = target.map(|i| model.targets[i].key.clone());
            {
                let ui = s.drop_overlay_ui_mut();
                ui.pointer = None;
                if !accepts {
                    return vec![];
                }
                ui.gesture_seq += 1;
            }
            let id = s.drop_overlay_ui().gesture_seq;
            vec![DropOverlayIntent::DropDelivered {
                overlay,
                target: target_key.expect("accepting target has a key"),
                gesture_id: id,
            }]
        }
        DropOverlayAction::CancelRequest { overlay, revision } => {
            let Some(model) = s.drop_overlay_model(&overlay) else { return vec![] };
            if model.revision != revision || !model.active {
                return vec![];
            }
            let ui = s.drop_overlay_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            ui.pointer = None;
            vec![DropOverlayIntent::CancelRequested { overlay, gesture_id: id }]
        }
    }
}

pub fn dispatch_drop_overlay<S: DropOverlayHost>(s: &mut S, action: DropOverlayAction) {
    for intent in reduce(s, action) {
        s.emit_drop_overlay(intent);
    }
}

pub fn view<S: DropOverlayHost + 'static>(_s: &S, _cx: &mut Cx<S>, t: Tokens, model: &DropOverlayModel) -> El {
    let key = format!("wui-drop-{}", model.key);
    if !model.active {
        // Inactive: the overlay does not exist — no billboard, no hint.
        return col().key(format!("{key}-inactive")).w(0.0).h(0.0);
    }
    let revision = model.revision;
    let okey = model.key.clone();
    let okey2 = model.key.clone();
    let okey3 = model.key.clone();

    // Geometry contract: the interactive column starts exactly at target
    // row 0 — the payload label lives OUTSIDE it so local y/ROW_HEIGHT
    // resolution always matches what is on screen.
    let mut rows = col().key(key.clone()).role("group").label("Drop targets");
    for (i, target) in model.targets.iter().enumerate() {
        let label = if target.accepts {
            target.label.clone()
        } else {
            format!("{} — cannot accept", target.label)
        };
        rows = rows.child(
            row()
                .key(format!("{key}-target-{}", target.key))
                .h(ROW_HEIGHT)
                .w(OVERLAY_WIDTH)
                .child(
                    text(label)
                        .font(CAPTION)
                        .color(if target.accepts { t.text } else { t.secondary })
                        .key(format!("{key}-target-label-{i}")),
                ),
        );
    }


    let interactive = rows
        .focusable(true)
        .label("drop overlay")
        .role("group")
        .on_drag(move |s: &mut S, d: &mut rune::Drag, _tx| {
            match d.phase {
                Phase::Down | Phase::Move => {
                    dispatch_drop_overlay(s, DropOverlayAction::Hover {
                        overlay: okey.clone(),
                        x: d.x,
                        y: d.y,
                    });
                }
                Phase::Up => {
                    let live = match s.drop_overlay_model(&okey2) {
                        Some(m) => m.revision,
                        None => return,
                    };
                    if d.cancelled() || d.escaped() {
                        dispatch_drop_overlay(s, DropOverlayAction::CancelRequest {
                            overlay: okey2.clone(),
                            revision: live,
                        });
                    } else {
                        dispatch_drop_overlay(s, DropOverlayAction::Release {
                            overlay: okey2.clone(),
                            x: d.x,
                            y: d.y,
                            revision: live,
                        });
                    }
                }
            }
        })
        .on_key_preview(move |s: &mut S, ev, _tx| {
            if ev.key != Key::Escape {
                return false;
            }
            dispatch_drop_overlay(s, DropOverlayAction::CancelRequest {
                overlay: okey3.clone(),
                revision,
            });
            true
        });
    let mut outer = col().key(format!("{key}-outer")).gap(S1);
    if let Some(payload) = &model.payload_label {
        outer = outer.child(
            text(payload.clone())
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-payload")),
        );
    }
    outer.child(interactive)
}
