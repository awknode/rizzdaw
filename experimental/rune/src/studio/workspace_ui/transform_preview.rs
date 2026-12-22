//! UIW301–312: Notes transform preview and Matrix signed curve preview.
//! Passive per refresh — the host computes the result; the view renders
//! original vs result exactly and emits revision-carrying apply/cancel
//! intents. No DSP, no mutation inside the view.

use crate::design::{CAPTION, Tokens};
use rune::{col, row, text, Cx, El, Key};

// ---- Notes transform (301–307) ----

#[derive(Clone, Debug, PartialEq)]
pub enum TransformKind {
    Transpose { semitones: i32 },
    Quantize { grid: String },
    Groove { template: String, amount_percent: u32 },
    VelocityScale { percent: u32 },
}

/// Exact pitch-range and duration facts for one note set — host-computed.
#[derive(Clone, Debug, PartialEq)]
pub struct NoteSetFacts {
    pub count: usize,
    pub lowest: String,
    pub highest: String,
    /// Duration in beats, host units.
    pub duration_beats: f64,
    /// Mean velocity when known — None never fabricated.
    pub mean_velocity: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NotesTransformModel {
    pub key: String,
    pub label: String,
    pub kind: TransformKind,
    pub original: NoteSetFacts,
    pub result: NoteSetFacts,
    /// 304: collisions the transform would create — exact count and the
    /// first few positions, host-supplied.
    pub collisions: usize,
    /// Ticks at which collisions would land (bounded display).
    pub collision_ticks: Vec<u64>,
    pub enabled: bool,
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TransformAction {
    Apply { key: String, revision: u64 },
    Cancel { key: String, revision: u64 },
}

pub trait TransformPreviewHost {
    fn transform_intent(&mut self, _action: TransformAction) {}
}

fn kind_text(kind: &TransformKind) -> String {
    match kind {
        TransformKind::Transpose { semitones } => format!("transpose {semitones:+} semitones"),
        TransformKind::Quantize { grid } => format!("quantize to {grid}"),
        TransformKind::Groove { template, amount_percent } => format!("groove {template} at {amount_percent}%"),
        TransformKind::VelocityScale { percent } => format!("velocity scale {percent}%"),
    }
}

pub fn notes_view<S: TransformPreviewHost + 'static>(
    s: &S,
    _cx: &mut Cx<S>,
    t: Tokens,
    model: &NotesTransformModel,
    width: f32,
) -> El {
    let _ = s;
    let key = format!("wui-ntr-{}", model.key);
    let revision = model.revision;
    let pkey = model.key.clone();

    // 301: original vs result, side by side in text — exact both sides.
    let dur_delta = model.result.duration_beats - model.original.duration_beats;
    let vel = |v: Option<f32>| v.map(|x| format!("mean velocity {x:.0}")).unwrap_or_else(|| "velocity unknown".to_owned());
    let mut root = col()
        .key(key.clone())
        .w(width)
        .role("group")
        .focusable(true)
        .label(format!(
            "{} — {}: {} notes {}–{}, {:.1} beats → {} notes {}–{}, {:.1} beats{}{}",
            model.label, kind_text(&model.kind),
            model.original.count, model.original.lowest, model.original.highest, model.original.duration_beats,
            model.result.count, model.result.lowest, model.result.highest, model.result.duration_beats,
            if model.collisions > 0 { format!(", {} collisions", model.collisions) } else { String::new() },
            if dur_delta.abs() > 1e-9 { format!(", duration {:+.1} beats", dur_delta) } else { ", duration unchanged".to_owned() },
        ))
        .gap(2.0);

    root = root.child(
        text(kind_text(&model.kind))
            .font(CAPTION)
            .color(t.accent)
            .key(format!("{key}-kind")),
    );
    // 302/303: duration + pitch range original → result.
    root = root.child(
        text(format!(
            "original: {} notes · {}–{} · {:.1} beats · {}",
            model.original.count, model.original.lowest, model.original.highest, model.original.duration_beats, vel(model.original.mean_velocity),
        ))
        .font(CAPTION)
        .color(t.text)
        .key(format!("{key}-original")),
    );
    root = root.child(
        text(format!(
            "result:   {} notes · {}–{} · {:.1} beats · {}",
            model.result.count, model.result.lowest, model.result.highest, model.result.duration_beats, vel(model.result.mean_velocity),
        ))
        .font(CAPTION)
        .color(t.accent)
        .key(format!("{key}-result")),
    );
    if dur_delta.abs() > 1e-9 {
        root = root.child(
            text(format!("duration {:+.1} beats", dur_delta))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-durdelta")),
        );
    }

    // 304: collisions exact — count and bounded exact ticks.
    if model.collisions > 0 {
        let ticks: Vec<String> = model.collision_ticks.iter().take(4).map(|x| format!("tick {x}")).collect();
        let more = if model.collision_ticks.len() > 4 { format!(" +{} more", model.collision_ticks.len() - 4) } else { String::new() };
        root = root.child(
            text(format!("{} collisions — {}{}", model.collisions, ticks.join(", "), more))
                .font(CAPTION)
                .color(t.danger)
                .key(format!("{key}-collisions")),
        );
    }

    // 307: apply/cancel — revision-carrying, both keyboard and pointer.
    if model.enabled {
        for (tag, label, is_apply) in [("apply", "apply transform", true), ("cancel", "cancel preview", false)] {
            let k = pkey.clone();
            let k2 = pkey.clone();
            root = root.child(
                row()
                    .key(format!("{key}-{tag}"))
                    .role("button")
                    .focusable(true)
                    .label(format!("{label} — {}", kind_text(&model.kind)))
                    .child(text(label.to_owned()).font(CAPTION).color(if is_apply { t.accent } else { t.secondary }))
                    .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                        let act = if is_apply {
                            TransformAction::Apply { key: k.clone(), revision }
                        } else {
                            TransformAction::Cancel { key: k.clone(), revision }
                        };
                        s.transform_intent(act);
                    })
                    .on_key(move |s: &mut S, ev, _tx| {
                        if ev.key == Key::Enter {
                            let act = if is_apply {
                                TransformAction::Apply { key: k2.clone(), revision }
                            } else {
                                TransformAction::Cancel { key: k2.clone(), revision }
                            };
                            s.transform_intent(act);
                            true
                        } else { false }
                    }),
            );
        }
    }
    root
}

// ---- Matrix signed curve preview (308–311) ----

#[derive(Clone, Debug, PartialEq)]
pub enum CurveShape {
    Linear,
    Exponential,
    Logarithmic,
    SCurve,
    Step,
}

/// Signed bipolar curve preview — endpoints exact with signs, never
/// collapsed to magnitudes.
#[derive(Clone, Debug, PartialEq)]
pub struct MatrixCurveModel {
    pub key: String,
    pub label: String,
    pub shape: CurveShape,
    /// Signed endpoints in host units (e.g. modulation depth percent).
    pub start: f32,
    pub end: f32,
    /// Scale factor — exact, signed where meaningful.
    pub scale: f32,
    pub unit: String,
    pub revision: u64,
}

pub fn curve_view<S>(_s: &S, _cx: &mut Cx<S>, t: Tokens, model: &MatrixCurveModel, width: f32) -> El {
    let key = format!("wui-mcr-{}", model.key);
    let shape_text = match model.shape {
        CurveShape::Linear => "linear",
        CurveShape::Exponential => "exponential",
        CurveShape::Logarithmic => "logarithmic",
        CurveShape::SCurve => "s-curve",
        CurveShape::Step => "step",
    };
    col()
        .key(key.clone())
        .w(width)
        .role("img")
        .focusable(true)
        .label(format!(
            "{} — {shape_text} curve from {:+.1} to {:+.1} {} at scale {:+.2}",
            model.label, model.start, model.end, model.unit, model.scale,
        ))
        .child(
            text(format!(
                "{shape_text} · {:+.1} → {:+.1} {} · ×{:+.2}",
                model.start, model.end, model.unit, model.scale,
            ))
            .font(CAPTION)
            .color(t.text)
            .key(format!("{key}-summary")),
        )
        .child(
            // Endpoints exact — signed, unit-bearing, start/end distinct.
            text(format!("start {:+.1} {} · end {:+.1} {}", model.start, model.unit, model.end, model.unit))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-endpoints")),
        )
}
