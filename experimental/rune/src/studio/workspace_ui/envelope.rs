//! Graphical time/level envelope editor (UIW19): stage times and levels
//! are host truth, the drawn curve is externally supplied samples — the
//! module never synthesizes the envelope itself. Handles drag in physical
//! units (milliseconds, level 0..=1) with fine mode, axis lock, exact
//! keyboard alternatives, physical readouts, reset and Escape cancel —
//! the same reducer contract as cloud/eq/precision. Self-contained
//! behind `EnvelopeHost`.

use crate::design::{CAPTION, Tokens};
use rune::tok::space::{S1, S2};
use rune::{Cx, El, Key, Phase, Shape, canvas, col, row, text};

pub const ENV_WIDTH: f32 = 480.0;
pub const ENV_HEIGHT: f32 = 200.0;

/// One envelope stage boundary as host truth. `time_ms` is the segment
/// duration leading INTO this point (0 for the initial point); `level`
/// 0..=1. The envelope's total duration is the sum of stage times — the
/// module never invents stages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnvelopeStage {
    pub key: &'static str,
    pub label: &'static str,
    pub time_ms: f32,
    pub level: f32,
    pub min_ms: f32,
    pub max_ms: f32,
    /// Sustain-style stages are level-only: their time is not a duration
    /// and the handle honestly locks the horizontal axis.
    pub time_capable: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnvelopeModel {
    pub key: String,
    pub stages: Vec<EnvelopeStage>,
    /// Externally computed curve samples as (fraction, level) pairs in
    /// ascending fraction order — drawn exactly as supplied.
    pub curve: Vec<(f32, f32)>,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EnvelopeUi {
    pub drag: Option<EnvDrag>,
    pub gesture_seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnvDrag {
    pub stage: usize,
    pub revision: u64,
    pub gesture_id: u64,
    pub start_ms: f32,
    pub start_level: f32,
    pub ms: f32,
    pub level: f32,
    /// Axis lock: horizontal-only or vertical-only movement.
    pub axis_lock: AxisLock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisLock {
    Free,
    Horizontal,
    Vertical,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EnvelopeAction {
    Begin {
        envelope: String,
        stage: usize,
        revision: u64,
        axis_lock: AxisLock,
    },
    Update {
        envelope: String,
        ms: f32,
        level: f32,
    },
    End {
        envelope: String,
    },
    Cancel {
        envelope: String,
    },
    /// Absolute keyboard set for one stage parameter.
    Set {
        envelope: String,
        stage: usize,
        param: EnvParam,
        value: f32,
        revision: u64,
    },
    /// Reset all stages to the host-supplied defaults — a request; the
    /// host owns what defaults are.
    ResetRequest {
        envelope: String,
        revision: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvParam {
    Time,
    Level,
}

#[allow(clippy::enum_variant_names)]
#[derive(Clone, Debug, PartialEq)]
pub enum EnvelopeIntent {
    BeginGesture { envelope: String, stage: usize, gesture_id: u64 },
    SetTime { envelope: String, stage: usize, ms: f32, gesture_id: u64 },
    SetLevel { envelope: String, stage: usize, level: f32, gesture_id: u64 },
    EndGesture { envelope: String, stage: usize, gesture_id: u64 },
    /// Reset request — the host decides the defaults; the module carries
    /// no opinion about what a default envelope is.
    ResetRequested { envelope: String, gesture_id: u64 },
}

pub trait EnvelopeHost {
    fn envelope_ui(&self) -> &EnvelopeUi;
    fn envelope_ui_mut(&mut self) -> &mut EnvelopeUi;
    fn envelope_model(&self, key: &str) -> Option<&EnvelopeModel>;
    fn emit_envelope(&mut self, intent: EnvelopeIntent);
}

fn clampf(v: f32, lo: f32, hi: f32) -> f32 {
    if v.is_finite() { v.clamp(lo, hi) } else { lo }
}

fn seq(envelope: &str, stage: usize, id: u64, values: Vec<EnvelopeIntent>) -> Vec<EnvelopeIntent> {
    let mut out = vec![EnvelopeIntent::BeginGesture {
        envelope: envelope.to_owned(),
        stage,
        gesture_id: id,
    }];
    out.extend(values);
    out.push(EnvelopeIntent::EndGesture {
        envelope: envelope.to_owned(),
        stage,
        gesture_id: id,
    });
    out
}

pub fn reduce<S: EnvelopeHost>(s: &mut S, action: EnvelopeAction) -> Vec<EnvelopeIntent> {
    match action {
        EnvelopeAction::Begin { envelope, stage, revision, axis_lock } => {
            let (start_ms, start_level) = {
                let Some(model) = s.envelope_model(&envelope) else { return vec![] };
                if model.revision != revision { return vec![] }
                let Some(st) = model.stages.get(stage) else { return vec![] };
                (st.time_ms, st.level)
            };
            let ui = s.envelope_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            ui.drag = Some(EnvDrag {
                stage,
                revision,
                gesture_id: id,
                start_ms,
                start_level,
                ms: start_ms,
                level: start_level,
                axis_lock,
            });
            vec![EnvelopeIntent::BeginGesture { envelope, stage, gesture_id: id }]
        }
        EnvelopeAction::Update { envelope, ms, level } => {
            let (model_rev, stage_info) = {
                let Some(model) = s.envelope_model(&envelope) else { return vec![] };
                let info = s.envelope_ui().drag.as_ref().and_then(|d| {
                    model.stages.get(d.stage).map(|st| (st.time_capable, st.min_ms, st.max_ms, st.time_ms, d.stage))
                });
                (model.revision, info)
            };
            let ui = s.envelope_ui_mut();
            let Some(drag) = ui.drag.as_mut() else { return vec![] };
            if model_rev != drag.revision {
                ui.drag = None;
                return vec![];
            }
            let Some((time_capable, min_ms, max_ms, fixed_ms, _)) = stage_info else {
                ui.drag = None;
                return vec![];
            };
            let axis = drag.axis_lock;
            drag.ms = if !time_capable {
                fixed_ms
            } else if axis == AxisLock::Vertical {
                drag.start_ms
            } else {
                clampf(ms, min_ms, max_ms)
            };
            drag.level = if axis == AxisLock::Horizontal {
                drag.start_level
            } else {
                clampf(level, 0.0, 1.0)
            };
            vec![]
        }
        EnvelopeAction::End { envelope } => {
            let extracted = {
                let Some(model) = s.envelope_model(&envelope) else {
                    s.envelope_ui_mut().drag = None;
                    return vec![];
                };
                let truth = s.envelope_ui().drag.as_ref().and_then(|d| {
                    model.stages.get(d.stage).map(|st| (st.time_ms, st.level))
                });
                Some((model.revision, truth))
            };
            let Some((model_rev, stage_truth)) = extracted else {
                s.envelope_ui_mut().drag = None;
                return vec![];
            };
            let drag = s.envelope_ui_mut().drag.take();
            let Some(drag) = drag else { return vec![] };
            if model_rev != drag.revision { return vec![] }
            let Some((truth_ms, truth_level)) = stage_truth else { return vec![] };
            let st = (truth_ms, truth_level);
            let id = drag.gesture_id;
            let mut values = vec![];
            if (drag.ms - st.0).abs() > f32::EPSILON {
                values.push(EnvelopeIntent::SetTime {
                    envelope: envelope.clone(),
                    stage: drag.stage,
                    ms: drag.ms,
                    gesture_id: id,
                });
            }
            if (drag.level - st.1).abs() > f32::EPSILON {
                values.push(EnvelopeIntent::SetLevel {
                    envelope: envelope.clone(),
                    stage: drag.stage,
                    level: drag.level,
                    gesture_id: id,
                });
            }
            if values.is_empty() {
                return vec![EnvelopeIntent::EndGesture { envelope, stage: drag.stage, gesture_id: id }];
            }
            let mut out = values;
            out.push(EnvelopeIntent::EndGesture { envelope, stage: drag.stage, gesture_id: id });
            out
        }
        EnvelopeAction::Cancel { .. } => {
            s.envelope_ui_mut().drag = None;
            vec![]
        }
        EnvelopeAction::Set { envelope, stage, param, value, revision } => {
            let (time_capable, min_ms, max_ms) = {
                let Some(model) = s.envelope_model(&envelope) else { return vec![] };
                if model.revision != revision { return vec![] }
                let Some(st) = model.stages.get(stage) else { return vec![] };
                (st.time_capable, st.min_ms, st.max_ms)
            };
            // Level-only stages honestly refuse time writes.
            if param == EnvParam::Time && !time_capable {
                return vec![];
            }
            let ui = s.envelope_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            let intent = match param {
                EnvParam::Time => EnvelopeIntent::SetTime {
                    envelope: envelope.clone(),
                    stage,
                    ms: clampf(value, min_ms, max_ms),
                    gesture_id: id,
                },
                EnvParam::Level => EnvelopeIntent::SetLevel {
                    envelope: envelope.clone(),
                    stage,
                    level: clampf(value, 0.0, 1.0),
                    gesture_id: id,
                },
            };
            seq(&envelope, stage, id, vec![intent])
        }
        EnvelopeAction::ResetRequest { envelope, revision } => {
            let Some(model) = s.envelope_model(&envelope) else { return vec![] };
            if model.revision != revision { return vec![] }
            let ui = s.envelope_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![EnvelopeIntent::ResetRequested { envelope, gesture_id: id }]
        }
    }
}

pub fn dispatch_envelope<S: EnvelopeHost>(s: &mut S, action: EnvelopeAction) {
    for intent in reduce(s, action) {
        s.emit_envelope(intent);
    }
}

/// Total duration in ms — the x axis end. Zero-duration envelopes have no
/// time axis; handle positions collapse honestly to the left edge.
pub fn total_ms(model: &EnvelopeModel) -> f32 {
    model.stages.iter().map(|s| s.time_ms).sum()
}

/// Handle x positions as cumulative time fractions 0..=1.
pub fn stage_positions(model: &EnvelopeModel) -> Vec<(f32, f32)> {
    let total = total_ms(model);
    let mut x = 0.0f32;
    let mut out = vec![];
    for st in &model.stages {
        x += st.time_ms;
        let fx = if total > 0.0 { (x / total).clamp(0.0, 1.0) } else { 0.0 };
        out.push((fx, st.level));
    }
    out
}

fn env_shape(model: &EnvelopeModel, drag: Option<&EnvDrag>, t: Tokens) -> Shape {
    let mut shape = Shape::new();
    // The supplied curve exactly as given.
    if model.curve.len() >= 2 {
        for w in model.curve.windows(2) {
            let (x0, y0) = w[0];
            let (x1, y1) = w[1];
            shape = shape.line(
                [x0 * ENV_WIDTH, (1.0 - y0) * ENV_HEIGHT],
                [x1 * ENV_WIDTH, (1.0 - y1) * ENV_HEIGHT],
                1.5,
                rune::LineCap::Round,
                t.accent,
            );
        }
    }
    // Handles — dragged positions preview exactly.
    let positions = stage_positions(model);
    let total = total_ms(model);
    for (i, (fx, level)) in positions.iter().enumerate() {
        let mut x = *fx * ENV_WIDTH;
        let mut y = (1.0 - level) * ENV_HEIGHT;
        if let Some(d) = drag.filter(|d| d.stage == i) {
            if total > 0.0 && model.stages[i].time_capable {
                let mut cx = 0.0f32;
                for (j, st) in model.stages.iter().enumerate() {
                    cx += if j == i { d.ms } else { st.time_ms };
                    if j == i {
                        break;
                    }
                }
                x = (cx / total).clamp(0.0, 1.0) * ENV_WIDTH;
            }
            y = (1.0 - d.level) * ENV_HEIGHT;
        }
        let locked = !model.stages[i].time_capable;
        let color = if locked { t.secondary } else { t.accent };
        shape = shape.rect([x - 3.5, y - 3.5, 7.0, 7.0], color);
    }
    shape
}

pub fn view<S: EnvelopeHost + 'static>(s: &S, _cx: &mut Cx<S>, t: Tokens, model: &EnvelopeModel) -> El {
    let key = format!("wui-env-{}", model.key);
    if model.stages.is_empty() {
        return col()
            .key(format!("{key}-empty"))
            .role("alert")
            .label("No envelope supplied")
            .child(
                text("No envelope stages supplied — editing is unavailable.")
                    .font(CAPTION)
                    .color(t.secondary),
            );
    }
    let revision = model.revision;
    let ekey = model.key.clone();
    let ekey2 = model.key.clone();
    let state = s.envelope_ui();

    let surface = canvas(env_shape(model, state.drag.as_ref(), t).view_box(ENV_WIDTH, ENV_HEIGHT))
        .key(format!("{key}-surface"))
        .w(ENV_WIDTH)
        .h(ENV_HEIGHT)
        .focusable(true)
        .label("envelope editor")
        .on_drag(move |s: &mut S, d: &mut rune::Drag, _tx| match d.phase {
            Phase::Down => {
                // Hit-test handles within 10pt; nearest wins.
                let Some(model) = s.envelope_model(&ekey) else { return };
                let positions = stage_positions(model);
                let mut best: Option<(usize, f32)> = None;
                for (i, (fx, level)) in positions.iter().enumerate() {
                    let hx = fx * ENV_WIDTH;
                    let hy = (1.0 - level) * ENV_HEIGHT;
                    let dist = ((hx - d.x).powi(2) + (hy - d.y).powi(2)).sqrt();
                    if dist <= 10.0 && best.as_ref().is_none_or(|(_, bd)| dist < *bd) {
                        best = Some((i, dist));
                    }
                }
                if let Some((stage, _)) = best {
                    // Grab-offset contract: pin press position, no jump.
                    d.set_data_xy([d.x / ENV_WIDTH, d.y / ENV_HEIGHT]);
                    // Axis lock: Shift vertical-only (level), Alt horizontal.
                    let axis_lock = if d.press_mods().shift {
                        AxisLock::Vertical
                    } else if d.press_mods().alt {
                        AxisLock::Horizontal
                    } else {
                        AxisLock::Free
                    };
                    dispatch_envelope(s, EnvelopeAction::Begin {
                        envelope: ekey.clone(),
                        stage,
                        revision,
                        axis_lock,
                    });
                }
            }
            Phase::Move => {
                let [press_fx, press_fy] = d.data_xy();
                let fx = (d.x / ENV_WIDTH).clamp(0.0, 1.0);
                let fy = (d.y / ENV_HEIGHT).clamp(0.0, 1.0);
                let Some(model) = s.envelope_model(&ekey) else { return };
                let total = total_ms(model);
                let Some(drag) = s.envelope_ui().drag.clone() else { return };
                // Time: linear delta in ms from the grab point.
                let d_ms = if total > 0.0 { (fx - press_fx) * total } else { 0.0 };
                let d_level = -(fy - press_fy); // up is more
                let ms = match drag.axis_lock {
                    AxisLock::Vertical => drag.start_ms,
                    _ => drag.start_ms + d_ms,
                };
                let level = match drag.axis_lock {
                    AxisLock::Horizontal => drag.start_level,
                    _ => drag.start_level + d_level,
                };
                dispatch_envelope(s, EnvelopeAction::Update {
                    envelope: ekey.clone(),
                    ms,
                    level,
                });
            }
            Phase::Up => {
                if s.envelope_ui().drag.is_some() {
                    if d.cancelled() {
                        dispatch_envelope(s, EnvelopeAction::Cancel { envelope: ekey.clone() });
                    } else {
                        dispatch_envelope(s, EnvelopeAction::End { envelope: ekey.clone() });
                    }
                }
            }
        })
        .on_key_preview(move |s: &mut S, ev, _tx| {
            if ev.key == Key::Escape {
                dispatch_envelope(s, EnvelopeAction::Cancel { envelope: ekey2.clone() });
                return true;
            }
            false
        });

    let mut root = col()
        .key(key.clone())
        .role("group")
        .label("Envelope editor")
        .gap(S1)
        .child(surface);

    // Per-stage rows: exact keyboard nudges + physical readouts.
    let mut stages_row = col().key(format!("{key}-stages")).gap(S1);
    for (i, st) in model.stages.iter().enumerate() {
        let ekey3 = model.key.clone();
        let time_capable = st.time_capable;
        let row_label = if time_capable {
            format!("{} {:.1} ms · level {:.2}", st.label, st.time_ms, st.level)
        } else {
            format!("{} level {:.2} (time locked)", st.label, st.level)
        };
        let stage_row = row()
            .key(format!("{key}-stage-{i}"))
            .role("slider")
            .label(format!("{} stage", st.label))
            .a11y_value(row_label.clone())
            .focusable(true)
            .gap(S2)
            .child(text(row_label).font(CAPTION).color(t.text))
            .on_key_preview(move |s: &mut S, ev, _tx| {
                let fine = ev.mods.shift;
                let ms_step = if fine { 1.0 } else { 10.0 };
                let lv_step = if fine { 0.01 } else { 0.05 };
                let (param, delta) = match ev.key {
                    Key::Right => (EnvParam::Time, ms_step),
                    Key::Left => (EnvParam::Time, -ms_step),
                    Key::Up => (EnvParam::Level, lv_step),
                    Key::Down => (EnvParam::Level, -lv_step),
                    _ => return false,
                };
                let Some(model) = s.envelope_model(&ekey3) else { return false };
                let Some(st) = model.stages.get(i) else { return false };
                let current = match param {
                    EnvParam::Time => st.time_ms,
                    EnvParam::Level => st.level,
                };
                dispatch_envelope(s, EnvelopeAction::Set {
                    envelope: ekey3.clone(),
                    stage: i,
                    param,
                    value: current + delta,
                    revision,
                });
                true
            });
        stages_row = stages_row.child(stage_row);
    }
    root = root.child(stages_row);

    // Reset — a typed request; host owns defaults.
    let ekey4 = model.key.clone();
    root = root.child(
        row()
            .key(format!("{key}-reset"))
            .role("button")
            .label("Reset envelope")
            .focusable(true)
            .child(text("Reset").font(CAPTION).color(t.accent))
            .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                dispatch_envelope(s, EnvelopeAction::ResetRequest {
                    envelope: ekey4.clone(),
                    revision,
                });
            }),
    );
    let _ = S2;
    root
}
