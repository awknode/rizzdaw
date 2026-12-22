//! UIW19 projects the same ENV1 draft as the numeric controls. Intermediate
//! samples are display-only. The VM writes both axes of a junction together.
use super::{Draft, PrecisionControl, Studio, sync, ui};
use crate::workspace_ui::envelope::{
    self as env, AxisLock, EnvelopeHost, EnvelopeIntent, EnvelopeModel, EnvelopeStage, EnvelopeUi,
};
use rizz_vm::forge::{
    analysis::EnvelopeShape,
    envelope::{EnvelopeDrag, EnvelopeHandle, reset_envelope},
};
use rizzdaw_rune::design::{CAPTION, LABEL, Tokens};
use rune::{Cx, El, Key, el, text};

const KEY: &str = "env1";
const HOLD_MS: f32 = EnvelopeShape::PREVIEW_HOLD_S * 1000.;

#[derive(Default)]
pub(super) struct State {
    pub(super) ui: EnvelopeUi,
    model: Option<EnvelopeModel>,
    pending: Option<Change>,
}

struct Change {
    stage: usize,
    id: u64,
    ms: Option<f32>,
    level: Option<f32>,
}

impl Change {
    fn write(self, draft: &mut Draft) -> Result<(), String> {
        let handle = match self.stage {
            0 => EnvelopeHandle::AttackEnd,
            1 | 2 => EnvelopeHandle::DecayEnd,
            3 => EnvelopeHandle::ReleaseStart,
            _ => return Err("Unknown envelope junction".into()),
        };
        let keys = handle.keys(1).ok_or("Missing ENV1 keys")?;
        // Unchanged axes must be exact zero deltas: in particular don't
        // reconstruct an untouched logarithmic time from its f32 readout.
        let seconds = match self.ms {
            Some(ms) => {
                f64::from(ms) / 1000. - draft.plain(keys.time).ok_or("Missing stage time")?
            }
            None => 0.,
        };
        let amplitude = match (self.level, keys.level) {
            (Some(level), Some(key)) => {
                f64::from(level) - draft.plain(key).ok_or("Missing sustain")?
            }
            _ => 0.,
        };
        let mut edit = EnvelopeDrag::begin(draft, handle, 1).ok_or("Missing ENV1 control")?;
        edit.change(draft, seconds, amplitude)?;
        edit.commit(draft).map(|_| ())
    }
}

impl State {
    pub(super) fn interrupt(&mut self) {
        self.ui.drag = None;
        self.ui.gesture_seq = self.ui.gesture_seq.wrapping_add(1);
        self.model = None;
        self.pending = None;
    }

    pub(super) fn bind(&mut self, draft: &Draft, controls: &[PrecisionControl], revision: u64) {
        if let [attack, decay, _, release] = controls {
            self.model = Some(project(
                EnvelopeShape::read(draft, 1),
                attack,
                decay,
                release,
                revision,
            ));
        }
    }
}

fn project(
    shape: EnvelopeShape,
    attack: &PrecisionControl,
    decay: &PrecisionControl,
    release: &PrecisionControl,
    revision: u64,
) -> EnvelopeModel {
    let timed = |key, label, control: &PrecisionControl, seconds: f32, level| EnvelopeStage {
        key,
        label,
        time_ms: seconds * 1000.,
        level,
        min_ms: control.min,
        max_ms: control.max,
        time_capable: true,
    };
    // EnvelopeShape samples the real Forge processor with draft curves,
    // restart from zero, and a fixed illustrative gate hold after decay.
    let samples = shape.samples(241);
    let last = (samples.len() - 1) as f32;
    EnvelopeModel {
        key: KEY.into(),
        revision,
        stages: vec![
            timed("attack", "Attack", attack, shape.attack_s, 1.),
            timed("decay", "Decay", decay, shape.decay_s, shape.sustain),
            EnvelopeStage {
                key: "sustain",
                label: "Sustain",
                time_ms: HOLD_MS,
                level: shape.sustain,
                min_ms: HOLD_MS,
                max_ms: HOLD_MS,
                time_capable: false,
            },
            timed("release", "Release", release, shape.release_s, 0.),
        ],
        curve: samples
            .into_iter()
            .enumerate()
            .map(|(i, y)| (i as f32 / last, y))
            .collect(),
    }
}

impl EnvelopeHost for Studio {
    fn envelope_ui(&self) -> &EnvelopeUi {
        &self.forge.precision.graph.ui
    }
    fn envelope_ui_mut(&mut self) -> &mut EnvelopeUi {
        &mut self.forge.precision.graph.ui
    }
    fn envelope_model(&self, key: &str) -> Option<&EnvelopeModel> {
        let shelf = &self.forge.precision;
        if key != KEY || !shelf.current(self) || shelf.ui.entry.is_some() || shelf.ui.drag.is_some()
        {
            return None;
        }
        shelf.graph.model.as_ref()
    }

    fn emit_envelope(&mut self, intent: EnvelopeIntent) {
        use EnvelopeIntent::*;
        let (key, id) = match &intent {
            BeginGesture {
                envelope,
                gesture_id,
                ..
            }
            | SetTime {
                envelope,
                gesture_id,
                ..
            }
            | SetLevel {
                envelope,
                gesture_id,
                ..
            }
            | EndGesture {
                envelope,
                gesture_id,
                ..
            }
            | ResetRequested {
                envelope,
                gesture_id,
            } => (envelope, *gesture_id),
        };
        if self.envelope_model(key).is_none() || self.envelope_ui().gesture_seq != id {
            return;
        }
        let shelf = &mut self.forge.precision;
        let Some(bound) = shelf.bound else {
            return;
        };
        let graph = &mut shelf.graph;
        match intent {
            BeginGesture { stage, .. } => {
                if graph.ui.drag.as_ref().is_some_and(|drag| {
                    matches!(stage, 0 | 3) && drag.axis_lock == AxisLock::Vertical
                        || stage == 2 && drag.axis_lock == AxisLock::Horizontal
                }) {
                    graph.ui.drag = None;
                    graph.pending = None;
                    return;
                }
                if let Some(drag) = &mut graph.ui.drag
                    && matches!(stage, 0 | 3)
                {
                    // Attack peak and release endpoint are fixed levels.
                    drag.axis_lock = AxisLock::Horizontal;
                }
                graph.pending = Some(Change {
                    stage,
                    id,
                    ms: None,
                    level: None,
                });
            }
            SetTime { stage, ms, .. } => {
                if let Some(change) = &mut graph.pending
                    && change.id == id
                    && change.stage == stage
                    && let Some(st) = graph.model.as_ref().and_then(|m| m.stages.get(stage))
                    && st.time_capable
                    && ms != st.time_ms
                    && (st.min_ms..=st.max_ms).contains(&ms)
                {
                    change.ms = Some(ms);
                }
            }
            SetLevel { stage, level, .. } => {
                if let Some(change) = &mut graph.pending
                    && change.id == id
                    && change.stage == stage
                    && matches!(stage, 1 | 2)
                    && (0.0..=1.0).contains(&level)
                    && graph
                        .model
                        .as_ref()
                        .is_some_and(|m| m.stages[stage].level != level)
                {
                    change.level = Some(level);
                }
            }
            EndGesture { stage, .. } => {
                let Some(change) = graph.pending.take() else {
                    return;
                };
                if change.id != id
                    || change.stage != stage
                    || graph.ui.drag.is_some()
                    || (change.ms.is_none() && change.level.is_none())
                {
                    return;
                }
                super::super::edit(self, bound.target, |draft| change.write(draft));
                sync(self);
            }
            ResetRequested { .. } if graph.ui.drag.is_none() => {
                super::super::edit(self, bound.target, |draft| {
                    reset_envelope(draft, 1).map(|_| ())
                });
                sync(self);
            }
            ResetRequested { .. } => {}
        }
    }
}

fn preview(s: &Studio) -> Option<EnvelopeModel> {
    let shelf = &s.forge.precision;
    if shelf.graph.ui.drag.is_none() && shelf.ui.drag.is_none() {
        return None;
    }
    let [attack, decay, _, release] = shelf.models.as_slice() else {
        return None;
    };
    let mut shape = EnvelopeShape::read(&s.forge.editor.as_ref()?.draft, 1);
    if let Some(d) = &shelf.graph.ui.drag {
        match d.stage {
            0 => shape.attack_s = d.ms / 1000.,
            1 => {
                shape.decay_s = d.ms / 1000.;
                shape.sustain = d.level;
            }
            2 => shape.sustain = d.level,
            3 => shape.release_s = d.ms / 1000.,
            _ => return None,
        }
    } else if let Some(d) = &shelf.ui.drag {
        // UIW08 keeps raw rotary travel until release. Bound the analysis
        // window to the same physical range its commit will actually use.
        let scalar = shelf.models.iter().find(|m| m.key == d.control)?;
        let value = if d.current.is_finite() {
            d.current.clamp(scalar.min, scalar.max)
        } else {
            scalar.default
        };
        match d.control.as_str() {
            "env1.attack" => shape.attack_s = value / 1000.,
            "env1.decay" => shape.decay_s = value / 1000.,
            "env1.sustain" => shape.sustain = value / 100.,
            "env1.release" => shape.release_s = value / 1000.,
            _ => return None,
        }
    } else {
        return None;
    }
    Some(project(shape, attack, decay, release, shelf.revision))
}

pub(super) fn view(s: &Studio, cx: &mut Cx<Studio>, mut root: El, w: f32, h: f32, t: Tokens) -> El {
    let shelf = &s.forge.precision;
    let projected = preview(s);
    let Some(model) = projected.as_ref().or(shelf.graph.model.as_ref()) else {
        return root;
    };
    // UIW19's 480 x 200 plot, four physical readout rows and reset occupy
    // exactly 300 points. Put instructions beside the rows, never on handles.
    let top = ((h - 300.) * 0.5).min(28.);
    let left = ((w - 760.) * 0.25).min(24.);
    let x = left + env::ENV_WIDTH + 4.;
    root = root
        .child(
            el().size(env::ENV_WIDTH, env::ENV_HEIGHT)
                .fill(t.background)
                .absolute(left, top),
        )
        .child(env::view(s, cx, t, model).absolute(left, top));
    let info = [
        "ENV1 · 250 ms preview hold",
        "Attack & release: time only",
        "Decay: time + sustain level",
        "Shift: level · Alt: time · Esc: cancel",
        "Enter: type · Shift + arrows: fine",
    ];
    for (i, line) in info.into_iter().enumerate() {
        root = root.child(
            text(line)
                .font(if i == 0 { LABEL } else { CAPTION })
                .color(if i == 0 { t.accent } else { t.secondary })
                .absolute(left + 258., top + 204. + i as f32 * 19.),
        );
    }
    root = root.child(
        text("all ENV1 incl. curves & retrigger")
            .font(CAPTION)
            .color(t.secondary)
            .absolute(left + 42., top + 284.),
    );
    let stride = ((h - top) / 4.).min(84.);
    for (i, m) in shelf.models.iter().enumerate() {
        let mut display = m.clone();
        if shelf.graph.ui.drag.is_some() {
            display.value = if i == 2 {
                model.stages[i].level * 100.
            } else {
                model.stages[i].time_ms
            };
        }
        root = root.child(
            ui::view(s, cx, t, &display)
                .size(w - x - 2., stride - 1.)
                .focus_ring(2., 1., t.accent)
                .disabled(shelf.graph.ui.drag.is_some())
                .absolute(x, top + i as f32 * stride),
        );
    }
    root.on_key_preview(|s: &mut Studio, ev, tx| ev.key == Key::Escape && super::escape(s, tx))
}
