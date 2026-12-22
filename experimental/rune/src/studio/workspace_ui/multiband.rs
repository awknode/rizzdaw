//! Draggable multiband crossovers (UIW12): two crossover frequencies on a
//! log axis dividing three bands, each band carrying exactly the host's
//! supplied signed gain-reduction reading in dB. No reading is ever
//! fabricated — bands without supplied data render the honest no-data
//! state. Crossovers drag in log frequency with strict ordering (low
//! never crosses high), keyboard octave/semitone steps exact.
//! Self-contained behind `MultibandHost`.

use crate::design::{CAPTION, Tokens};
use rune::tok::space::{S1, S2};
use rune::{Cx, El, Key, Phase, Shape, canvas, col, row, text};

pub const MB_MIN_HZ: f32 = 20.0;
pub const MB_MAX_HZ: f32 = 20000.0;
pub const MB_WIDTH: f32 = 480.0;
pub const MB_HEIGHT: f32 = 120.0;

#[derive(Clone, Debug, PartialEq)]
pub struct MultibandModel {
    pub key: String,
    /// Two crossover frequencies, low < high enforced by the reducer.
    pub crossover_low: f32,
    pub crossover_high: f32,
    /// Exactly three signed gain-reduction readings in dB — `None` is the
    /// honest no-data state, never zero-filled.
    pub gain_reduction: [Option<f32>; 3],
    pub sample_rate: f32,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MultibandUi {
    pub gesture_seq: u64,
    /// Crossover captured at drag Down. The hit window must NOT re-evaluate
    /// per move — the line moves with the commit, so re-testing the press
    /// position against it would eject the gesture mid-drag.
    pub active_crossover: Option<Crossover>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crossover {
    Low,
    High,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MultibandAction {
    /// Absolute set in Hz — the view converts pixels; ordering enforced.
    SetCrossover {
        multiband: String,
        crossover: Crossover,
        hz: f32,
        revision: u64,
    },
    /// Ratio move for keyboard (octave ×2, semitone 2^(1/12)).
    MoveCrossover {
        multiband: String,
        crossover: Crossover,
        ratio: f32,
        revision: u64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum MultibandIntent {
    SetCrossover {
        multiband: String,
        crossover: Crossover,
        hz: f32,
        gesture_id: u64,
    },
}

pub trait MultibandHost {
    fn multiband_ui(&self) -> &MultibandUi;
    fn multiband_ui_mut(&mut self) -> &mut MultibandUi;
    fn multiband_model(&self, key: &str) -> Option<&MultibandModel>;
    fn emit_multiband(&mut self, intent: MultibandIntent);
}

fn nyquist(model: &MultibandModel) -> f32 {
    (model.sample_rate / 2.0).min(MB_MAX_HZ)
}

/// Strict ordering with a one-semitone minimum gap: crossovers never
/// cross, and never merge into a zero-width band.
pub fn clamp_crossover(model: &MultibandModel, which: Crossover, hz: f32) -> f32 {
    let nyq = nyquist(model);
    let hz = if hz.is_finite() { hz } else { MB_MIN_HZ };
    let gap = 2.0_f32.powf(1.0 / 12.0);
    match which {
        Crossover::Low => hz.clamp(MB_MIN_HZ, (model.crossover_high / gap).min(nyq)),
        Crossover::High => hz.clamp((model.crossover_low * gap).max(MB_MIN_HZ), nyq),
    }
}

pub fn reduce<S: MultibandHost>(s: &mut S, action: MultibandAction) -> Vec<MultibandIntent> {
    let (which, hz, multiband) = match action {
        MultibandAction::SetCrossover {
            multiband,
            crossover,
            hz,
            revision,
        } => {
            let Some(model) = s.multiband_model(&multiband) else {
                return vec![];
            };
            if model.revision != revision {
                return vec![];
            }
            (crossover, clamp_crossover(model, crossover, hz), multiband)
        }
        MultibandAction::MoveCrossover {
            multiband,
            crossover,
            ratio,
            revision,
        } => {
            let Some(model) = s.multiband_model(&multiband) else {
                return vec![];
            };
            if model.revision != revision {
                return vec![];
            }
            let current = match crossover {
                Crossover::Low => model.crossover_low,
                Crossover::High => model.crossover_high,
            };
            (crossover, clamp_crossover(model, crossover, current * ratio), multiband)
        }
    };
    let ui = s.multiband_ui_mut();
    ui.gesture_seq += 1;
    let id = ui.gesture_seq;
    vec![MultibandIntent::SetCrossover {
        multiband,
        crossover: which,
        hz,
        gesture_id: id,
    }]
}

pub fn dispatch_multiband<S: MultibandHost>(s: &mut S, action: MultibandAction) {
    for intent in reduce(s, action) {
        s.emit_multiband(intent);
    }
}

/// Log axis shared with the EQ contract.
pub fn freq_to_x(model: &MultibandModel, hz: f32) -> f32 {
    let lo = MB_MIN_HZ.ln();
    let hi = nyquist(model).max(MB_MIN_HZ * 2.0).ln();
    ((hz.max(MB_MIN_HZ).ln() - lo) / (hi - lo)).clamp(0.0, 1.0)
}

pub fn x_to_freq(model: &MultibandModel, x: f32) -> f32 {
    let lo = MB_MIN_HZ.ln();
    let hi = nyquist(model).max(MB_MIN_HZ * 2.0).ln();
    (lo + x.clamp(0.0, 1.0) * (hi - lo)).exp()
}

fn mb_shape(model: &MultibandModel, t: Tokens) -> Shape {
    let mut shape = Shape::new();
    let lx = freq_to_x(model, model.crossover_low) * MB_WIDTH;
    let hx = freq_to_x(model, model.crossover_high) * MB_WIDTH;
    // Three band regions, tinted distinctly but neutrally.
    shape = shape.rect([0.0, 0.0, lx, MB_HEIGHT], t.accent.alpha(0.06));
    shape = shape.rect([lx, 0.0, hx - lx, MB_HEIGHT], t.accent.alpha(0.10));
    shape = shape.rect([hx, 0.0, MB_WIDTH - hx, MB_HEIGHT], t.accent.alpha(0.14));
    // Crossover lines.
    shape = shape.rect([lx - 1.0, 0.0, 2.0, MB_HEIGHT], t.accent);
    shape = shape.rect([hx - 1.0, 0.0, 2.0, MB_HEIGHT], t.accent);
    // GR bars: exactly the supplied signed readings, downward for negative
    // (compression). No reading draws nothing — never zero-filled.
    let regions = [(0.0, lx), (lx, hx), (hx, MB_WIDTH)];
    for (band, reading) in model.gain_reduction.iter().enumerate() {
        if let Some(gr) = reading {
            let (rx0, rx1) = regions[band];
            let cx = (rx0 + rx1) / 2.0;
            let mid = MB_HEIGHT / 2.0;
            // ±24 dB display range.
            let h = (gr / 24.0).clamp(-1.0, 1.0) * mid;
            let (y, hh) = if h >= 0.0 { (mid - h, h) } else { (mid, -h) };
            let color = if *gr < 0.0 { t.accent } else { t.secondary };
            shape = shape.rect([cx - 8.0, y, 16.0, hh.max(1.0)], color);
        }
    }
    shape
}

pub fn view<S: MultibandHost + 'static>(_s: &S, _cx: &mut Cx<S>, t: Tokens, model: &MultibandModel) -> El {
    let key = format!("wui-mb-{}", model.key);
    if model.sample_rate <= 0.0 || !model.sample_rate.is_finite() {
        return col()
            .key(format!("{key}-invalid"))
            .role("alert")
            .label("Invalid sample rate")
            .child(
                text("Invalid sample rate supplied — crossover editing is unavailable.")
                    .font(CAPTION)
                    .color(t.danger),
            );
    }
    let revision = model.revision;
    let mkey = model.key.clone();
    let mkey2 = model.key.clone();

    let surface = canvas(mb_shape(model, t).view_box(MB_WIDTH, MB_HEIGHT))
        .key(format!("{key}-surface"))
        .w(MB_WIDTH)
        .h(MB_HEIGHT)
        .focusable(true)
        .label("multiband crossovers")
        .on_drag(move |s: &mut S, d: &mut rune::Drag, _tx| {
            match d.phase {
                Phase::Down => {
                    let Some(model) = s.multiband_model(&mkey) else { return };
                    let lx = freq_to_x(model, model.crossover_low) * MB_WIDTH;
                    let hx = freq_to_x(model, model.crossover_high) * MB_WIDTH;
                    if (d.start_x - lx).abs().min((d.start_x - hx).abs()) > 12.0 {
                        return; // press too far from either line: inert
                    }
                    let which = if (d.start_x - lx).abs() <= (d.start_x - hx).abs() {
                        Crossover::Low
                    } else {
                        Crossover::High
                    };
                    s.multiband_ui_mut().active_crossover = Some(which);
                }
                Phase::Up => {
                    s.multiband_ui_mut().active_crossover = None;
                    return;
                }
                _ => {}
            }
            let Some(which) = s.multiband_ui().active_crossover else {
                return;
            };
            if !matches!(d.phase, Phase::Down | Phase::Move) {
                return;
            }
            let fx = (d.x / MB_WIDTH).clamp(0.0, 1.0);
            let Some(model) = s.multiband_model(&mkey) else { return };
            let hz = x_to_freq(model, fx);
            // Live revision, not the render-time capture: each drag move
            // is an intentional immediate commit that bumps the revision,
            // and the NEXT move must not be dropped as its own stale echo.
            let live_revision = model.revision;
            dispatch_multiband(
                s,
                MultibandAction::SetCrossover {
                    multiband: mkey.clone(),
                    crossover: which,
                    hz,
                    revision: live_revision,
                },
            );
        })
        .on_key_preview(move |s: &mut S, ev, _tx| {
            let semitone = ev.mods.shift;
            let ratio_up = if semitone { 2.0_f32.powf(1.0 / 12.0) } else { 2.0 };
            let (which, up) = match ev.key {
                Key::Left => (Crossover::Low, false),
                Key::Right => (Crossover::Low, true),
                Key::Text(ref ch) if ch == "[" => (Crossover::High, false),
                Key::Text(ref ch) if ch == "]" => (Crossover::High, true),
                _ => return false,
            };
            dispatch_multiband(
                s,
                MultibandAction::MoveCrossover {
                    multiband: mkey2.clone(),
                    crossover: which,
                    ratio: if up { ratio_up } else { 1.0 / ratio_up },
                    revision,
                },
            );
            true
        });

    let mut root = col()
        .key(key.clone())
        .role("group")
        .label("Multiband crossover editor")
        .gap(S1)
        .child(surface);

    // Reading row: exactly the three supplied signed readings, with the
    // honest no-data state where unsupplied.
    let mut readings = row().key(format!("{key}-readings")).gap(S2);
    for (band, name) in ["low", "mid", "high"].iter().enumerate() {
        let (text_content, color) = match model.gain_reduction[band] {
            Some(gr) => (format!("{name} {gr:+.1} dB"), t.text),
            None => (format!("{name} no data"), t.secondary),
        };
        readings = readings.child(
            text(text_content)
                .font(CAPTION)
                .color(color)
                .key(format!("{key}-gr-{band}")),
        );
    }
    root = root.child(readings);
    root = root.child(
        text(format!(
            "crossovers {:.1} Hz · {:.1} Hz",
            model.crossover_low, model.crossover_high
        ))
        .font(CAPTION)
        .color(t.secondary)
        .key(format!("{key}-readout")),
    );
    let _ = S1;
    root
}
