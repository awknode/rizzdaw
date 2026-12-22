//! Arp pitch/gate lane (UIW30): steps are host-supplied truth — pitch
//! offsets in exact semitones, gate as exact fractions. Pitch offsets are
//! clamped to ±24 ONLY when the host says offsets are supported at all;
//! an engine without offset support renders steps without offsets and
//! refuses every pitch edit rather than implying transposition that will
//! never sound. Playback position renders ONLY when the host supplies it
//! — the lane never invents a playhead. Keyboard editing is exact.
//! Self-contained behind `ArpLaneHost`.

use crate::design::{CAPTION, Tokens};
use rune::tok::space::S1;
use rune::{Cx, El, Key, LineCap, Shape, canvas, col, text};

pub const LANE_WIDTH: f32 = 480.0;
pub const LANE_HEIGHT: f32 = 120.0;
pub const MAX_OFFSET: i32 = 24;

#[derive(Clone, Debug, PartialEq)]
pub struct ArpStep {
    /// Pitch offset in semitones — meaningful only when the host engine
    /// supports offsets. `None` is a rest (no note).
    pub offset: Option<i32>,
    /// Gate length as an exact fraction 0..=1 of the step.
    pub gate: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArpLaneModel {
    pub key: String,
    pub steps: Vec<ArpStep>,
    /// Host capability truth: pitch offsets supported at all.
    pub offsets_supported: bool,
    /// Playback position, host-supplied — `None` means no playback is
    /// happening or the host does not report it; either way NO playhead
    /// is drawn.
    pub playback_step: Option<usize>,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArpLaneUi {
    /// Keyboard-focused step.
    pub cursor: Option<usize>,
    pub gesture_seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ArpLaneAction {
    CursorKey { lane: String, dir: i32, revision: u64 },
    /// Pitch edit in exact semitone steps.
    NudgePitch { lane: String, delta: i32, revision: u64 },
    /// Gate edit in exact fractions.
    NudgeGate { lane: String, delta: f32, revision: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ArpLaneIntent {
    PitchSet { lane: String, step: usize, offset: i32, gesture_id: u64 },
    GateSet { lane: String, step: usize, gate: f32, gesture_id: u64 },
}

pub trait ArpLaneHost {
    fn arp_lane_ui(&self) -> &ArpLaneUi;
    fn arp_lane_ui_mut(&mut self) -> &mut ArpLaneUi;
    fn arp_lane_model(&self, key: &str) -> Option<&ArpLaneModel>;
    fn emit_arp_lane(&mut self, intent: ArpLaneIntent);
}

/// Exact offset clamp: ±24 when supported, otherwise offsets do not
/// exist — callers must refuse before this.
pub fn clamp_offset(offset: i32) -> i32 {
    offset.clamp(-MAX_OFFSET, MAX_OFFSET)
}

pub fn reduce<S: ArpLaneHost>(s: &mut S, action: ArpLaneAction) -> Vec<ArpLaneIntent> {
    match action {
        ArpLaneAction::CursorKey { lane, dir, revision } => {
            let Some(model) = s.arp_lane_model(&lane) else { return vec![] };
            if model.revision != revision || model.steps.is_empty() {
                return vec![];
            }
            let n = model.steps.len();
            let ui = s.arp_lane_ui_mut();
            let next = match ui.cursor {
                None => 0usize,
                Some(c) => (c as i32 + dir).clamp(0, n as i32 - 1) as usize,
            };
            ui.cursor = Some(next);
            vec![]
        }
        ArpLaneAction::NudgePitch { lane, delta, revision } => {
            let Some(model) = s.arp_lane_model(&lane) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            // Capability honesty: no offset support, no pitch edits — ever.
            if !model.offsets_supported {
                return vec![];
            }
            let cursor = s.arp_lane_ui().cursor;
            let Some(c) = cursor else { return vec![] };
            let Some(step) = model.steps.get(c) else { return vec![] };
            // Rests have no pitch to nudge.
            let Some(current) = step.offset else { return vec![] };
            let offset = clamp_offset(current + delta);
            let ui = s.arp_lane_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![ArpLaneIntent::PitchSet { lane, step: c, offset, gesture_id: id }]
        }
        ArpLaneAction::NudgeGate { lane, delta, revision } => {
            let Some(model) = s.arp_lane_model(&lane) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let cursor = s.arp_lane_ui().cursor;
            let Some(c) = cursor else { return vec![] };
            let Some(step) = model.steps.get(c) else { return vec![] };
            if step.offset.is_none() {
                return vec![]; // rests have no gate
            }
            let gate = (step.gate + delta).clamp(0.0, 1.0);
            let ui = s.arp_lane_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![ArpLaneIntent::GateSet { lane, step: c, gate, gesture_id: id }]
        }
    }
}

pub fn dispatch_arp_lane<S: ArpLaneHost>(s: &mut S, action: ArpLaneAction) {
    for intent in reduce(s, action) {
        s.emit_arp_lane(intent);
    }
}

fn lane_shape(model: &ArpLaneModel, cursor: Option<usize>, t: Tokens) -> Shape {
    let mut shape = Shape::new();
    let n = model.steps.len().max(1) as f32;
    let step_w = LANE_WIDTH / n;
    let center_y = LANE_HEIGHT / 2.0;
    let semitone_h = LANE_HEIGHT / 2.0 / MAX_OFFSET as f32;
    for (i, step) in model.steps.iter().enumerate() {
        let x0 = i as f32 * step_w;
        if let Some(offset) = step.offset {
            let yc = center_y - offset as f32 * semitone_h;
            let gate_w = step_w * step.gate.clamp(0.0, 1.0);
            let color = if cursor == Some(i) { t.accent } else { t.text };
            shape = shape.rect([x0 + 1.0, yc - 3.0, gate_w.max(1.0), 6.0], color);
        }
        // Rest steps render nothing — a rest is the absence of a note.
    }
    // Playback position: ONLY when host-supplied.
    if let Some(p) = model.playback_step {
        if (p as f32) < n {
            let x = p as f32 * step_w;
            shape = shape.line([x, 0.0], [x, LANE_HEIGHT], 1.0, LineCap::Round, t.accent.alpha(0.6));
        }
    }
    shape
}

pub fn view<S: ArpLaneHost + 'static>(_s: &S, _cx: &mut Cx<S>, t: Tokens, model: &ArpLaneModel) -> El {
    let key = format!("wui-arp-{}", model.key);
    let lkey = model.key.clone();
    let cursor = _s.arp_lane_ui().cursor;

    let mut panel = col()
        .key(key.clone())
        .role("group")
        .label("Arp lane")
        .gap(S1);

    if model.steps.is_empty() {
        return panel.child(
            text("No arp steps supplied.")
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-empty")),
        );
    }

    panel = panel.child(
        canvas(lane_shape(model, cursor, t).view_box(LANE_WIDTH, LANE_HEIGHT))
            .key(format!("{key}-canvas"))
            .w(LANE_WIDTH)
            .h(LANE_HEIGHT)
            .focusable(true)
            .label("arp lane steps")
            .on_key_preview(move |s: &mut S, ev, _tx| {
                let live = match s.arp_lane_model(&lkey) {
                    Some(m) => m.revision,
                    None => return false,
                };
                let fine = ev.mods.shift;
                match ev.key {
                    Key::Left => {
                        dispatch_arp_lane(s, ArpLaneAction::CursorKey { lane: lkey.clone(), dir: -1, revision: live });
                        true
                    }
                    Key::Right => {
                        dispatch_arp_lane(s, ArpLaneAction::CursorKey { lane: lkey.clone(), dir: 1, revision: live });
                        true
                    }
                    Key::Up => {
                        let delta = if fine { 12 } else { 1 };
                        dispatch_arp_lane(s, ArpLaneAction::NudgePitch { lane: lkey.clone(), delta, revision: live });
                        true
                    }
                    Key::Down => {
                        let delta = if fine { -12 } else { -1 };
                        dispatch_arp_lane(s, ArpLaneAction::NudgePitch { lane: lkey.clone(), delta, revision: live });
                        true
                    }
                    _ => false,
                }
            }),
    );

    // Exact readout of the cursor step.
    if let Some(c) = cursor {
        if let Some(step) = model.steps.get(c) {
            let readout = match step.offset {
                Some(o) => format!("step {} · offset {:+} st · gate {:.2}", c + 1, o, step.gate),
                None => format!("step {} · rest", c + 1),
            };
            panel = panel.child(
                text(readout)
                    .font(CAPTION)
                    .color(t.secondary)
                    .key(format!("{key}-readout")),
            );
        }
    }
    if !model.offsets_supported {
        panel = panel.child(
            text("pitch offsets not supported by this engine")
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-nooffset")),
        );
    }
    panel
}
