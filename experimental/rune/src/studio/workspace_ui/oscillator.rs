//! Oscillator morph stack + position scrub (UIW20): every waveform slice
//! is externally supplied PCM — the module never builds or evaluates
//! wavetables in the view. The current slice draws as supplied, the morph
//! stack draws exactly the supplied neighbor slices at their supplied
//! positions, and the position scrubs in exact 0..=1 parameter units.
//! No supplied slice is the honest no-data state. Self-contained behind
//! `OscillatorHost`.

use crate::design::{CAPTION, Tokens};
use rune::tok::space::S1;
use rune::{Cx, El, Key, Phase, Shape, canvas, col, text};

pub const OSC_WIDTH: f32 = 480.0;
pub const OSC_HEIGHT: f32 = 160.0;

#[derive(Clone, Debug, PartialEq)]
pub struct OscillatorModel {
    pub key: String,
    /// Wavetable position 0..=1 — host truth.
    pub position: f32,
    /// The current frame's samples, externally supplied. Empty is the
    /// honest no-data state — nothing is synthesized.
    pub slice: Vec<f32>,
    /// Morph stack context: (position, samples) pairs at host-chosen
    /// positions, externally supplied. May be empty — the stack simply
    /// doesn't render; the current slice still does.
    pub stack: Vec<(f32, Vec<f32>)>,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OscillatorUi {
    pub drag: bool,
    pub gesture_seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum OscillatorAction {
    /// Absolute position set — the view converts pixels.
    SetPosition { oscillator: String, position: f32, revision: u64 },
    /// Ratio-free keyboard nudge in exact parameter steps.
    Nudge { oscillator: String, delta: f32, revision: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum OscillatorIntent {
    SetPosition { oscillator: String, position: f32, gesture_id: u64 },
}

pub trait OscillatorHost {
    fn oscillator_ui(&self) -> &OscillatorUi;
    fn oscillator_ui_mut(&mut self) -> &mut OscillatorUi;
    fn oscillator_model(&self, key: &str) -> Option<&OscillatorModel>;
    fn emit_oscillator(&mut self, intent: OscillatorIntent);
}

pub fn reduce<S: OscillatorHost>(s: &mut S, action: OscillatorAction) -> Vec<OscillatorIntent> {
    let (oscillator, position, revision) = match action {
        OscillatorAction::SetPosition { oscillator, position, revision } => (oscillator, position, revision),
        OscillatorAction::Nudge { oscillator, delta, revision } => {
            let Some(model) = s.oscillator_model(&oscillator) else { return vec![] };
            (oscillator, model.position + delta, revision)
        }
    };
    let Some(model) = s.oscillator_model(&oscillator) else { return vec![] };
    if model.revision != revision {
        return vec![];
    }
    // No-data honesty: without a supplied slice there is nothing to scrub
    // — the position cannot dispatch.
    if model.slice.is_empty() {
        return vec![];
    }
    let position = if position.is_finite() { position.clamp(0.0, 1.0) } else { model.position };
    let ui = s.oscillator_ui_mut();
    ui.gesture_seq += 1;
    let id = ui.gesture_seq;
    vec![OscillatorIntent::SetPosition { oscillator, position, gesture_id: id }]
}

pub fn dispatch_oscillator<S: OscillatorHost>(s: &mut S, action: OscillatorAction) {
    for intent in reduce(s, action) {
        s.emit_oscillator(intent);
    }
}

fn wave_shape(mut shape: Shape, samples: &[f32], x0: f32, y0: f32, w: f32, h: f32, color: rune::Color) -> Shape {
    if samples.len() < 2 {
        return shape;
    }
    let n = samples.len();
    for i in 0..n - 1 {
        let xa = x0 + i as f32 / (n - 1) as f32 * w;
        let xb = x0 + (i + 1) as f32 / (n - 1) as f32 * w;
        let ya = y0 + (1.0 - (samples[i] * 0.5 + 0.5)) * h;
        let yb = y0 + (1.0 - (samples[i + 1] * 0.5 + 0.5)) * h;
        shape = shape.line([xa, ya], [xb, yb], 1.0, rune::LineCap::Round, color);
    }
    shape
}

fn osc_shape(model: &OscillatorModel, t: Tokens) -> Shape {
    let mut shape = Shape::new();
    // Morph stack: exactly the supplied neighbor slices, dimmed, at their
    // vertical stack positions (earliest at top).
    let stack_h = OSC_HEIGHT * 0.55;
    let count = model.stack.len();
    for (i, (_pos, samples)) in model.stack.iter().enumerate() {
        let y0 = 4.0 + i as f32 * (stack_h / count.max(1) as f32);
        let h = (stack_h / count.max(1) as f32) - 4.0;
        shape = wave_shape(shape, samples, 0.0, y0, OSC_WIDTH, h.max(4.0), t.secondary.alpha(0.4));
    }
    // Current slice, full intensity, in the lower region.
    let y0 = stack_h + 8.0;
    let h = OSC_HEIGHT - y0 - 4.0;
    shape = wave_shape(shape, &model.slice, 0.0, y0, OSC_WIDTH, h, t.accent);
    // Position marker across the morph dimension.
    let mx = model.position.clamp(0.0, 1.0) * OSC_WIDTH;
    shape = shape.rect([mx - 0.5, 0.0, 1.0, stack_h], t.accent.alpha(0.7));
    shape
}

pub fn view<S: OscillatorHost + 'static>(_s: &S, _cx: &mut Cx<S>, t: Tokens, model: &OscillatorModel) -> El {
    let key = format!("wui-osc-{}", model.key);
    if model.slice.is_empty() {
        return col()
            .key(format!("{key}-nodata"))
            .role("alert")
            .label("No oscillator data")
            .child(
                text("No waveform data supplied — position editing is unavailable.")
                    .font(CAPTION)
                    .color(t.secondary),
            );
    }
    let revision = model.revision;
    let okey = model.key.clone();
    let okey2 = model.key.clone();

    let surface = canvas(osc_shape(model, t).view_box(OSC_WIDTH, OSC_HEIGHT))
        .key(format!("{key}-surface"))
        .w(OSC_WIDTH)
        .h(OSC_HEIGHT)
        .focusable(true)
        .label("oscillator morph position")
        .a11y_value(format!("{:.3}", model.position))
        .range_value(model.position as f64, 0.0, 1.0)
        .role("slider")
        .on_drag(move |s: &mut S, d: &mut rune::Drag, _tx| {
            if !matches!(d.phase, Phase::Down | Phase::Move) {
                return;
            }
            let position = (d.x / OSC_WIDTH).clamp(0.0, 1.0);
            let live = match s.oscillator_model(&okey) {
                Some(m) => m.revision,
                None => return,
            };
            dispatch_oscillator(s, OscillatorAction::SetPosition {
                oscillator: okey.clone(),
                position,
                revision: live,
            });
        })
        .on_key_preview(move |s: &mut S, ev, _tx| {
            let fine = ev.mods.shift;
            let step = if fine { 1.0 / 1024.0 } else { 1.0 / 64.0 };
            let delta = match ev.key {
                Key::Right => step,
                Key::Left => -step,
                _ => return false,
            };
            dispatch_oscillator(s, OscillatorAction::Nudge {
                oscillator: okey2.clone(),
                delta,
                revision,
            });
            true
        });

    col()
        .key(key.clone())
        .role("group")
        .label("Oscillator morph")
        .gap(S1)
        .child(surface)
        .child(
            text(format!("position {:.3}", model.position))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-readout")),
        )
}
