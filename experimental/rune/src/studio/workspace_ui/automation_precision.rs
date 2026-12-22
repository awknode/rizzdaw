//! UIW337–348: Studio automation precision consumer. Additive composition
//! over `automation_strip` — existing strip model callers are untouched;
//! this module reuses its `PointValueKind`/`format_value`/`parse_value`
//! contract. Passive per refresh — host-supplied state only; every action
//! is a typed intent carrying session+revision for stale retirement.
//!
//! 348 small adapter example — suppressing unsupported capabilities:
//!
//!   automation_precision::view(s, cx, t, &AutomationPrecisionModel {
//!       kind: lane.kind, current_value: host.value(),
//!       pending_text: host.draft(), min: lane.min, max: lane.max,
//!       supports_reset: caps.has_default, supports_recording: caps.can_record,
//!       session: host.session_id(), revision: host.revision(), ..
//!   }, width)
//! Unsupported capabilities never mount controls; captions explain honestly
//! instead of rendering empty rows.

use crate::design::{Tokens, CAPTION};
use super::automation_strip::{format_value, parse_value, PointValueKind};
use rune::{col, row, text, Cx, El, Key};

/// 342: segment shape truth — interpolation kind is never implied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SegmentShape {
    Linear,
    Stepped,
    Curve { curve: f32 },
}

/// 344: recording availability is three-valued — never a silent dead button.
#[derive(Clone, Debug, PartialEq)]
pub enum RecordingState {
    Available,
    Active,
    Unavailable { reason: String },
}

#[derive(Clone, Debug)]
pub struct AutomationPrecisionModel {
    pub key: String,
    pub param_id: String,
    pub label: String,
    pub kind: PointValueKind,
    /// 340: committed value — distinct from any pending draft text.
    pub current_value: Option<f32>,
    /// 340: pending typed text — NOT yet committed.
    pub pending_text: Option<String>,
    /// 338: exact bounds — displayed, enforced host-side.
    pub min: f32,
    pub max: f32,
    /// 339: reset target — only when the host has a real default.
    pub default_value: Option<f32>,
    /// 341: target missing — the explanation is exact.
    pub missing_target: Option<String>,
    /// 342: shape of the segment under the playhead + interpolation label.
    pub shape: Option<SegmentShape>,
    /// 343: overlapping time selections — each exact, never silently merged.
    pub overlapping_selections: Vec<(u64, u64)>,
    /// 344: automation recording availability.
    pub recording: RecordingState,
    /// 345: frozen track — the reason is exact; editing is refused.
    pub frozen: Option<String>,
    /// 346: host truth is stale — interaction retires.
    pub stale_host: bool,
    /// Fallback: slow-drag precision modifier active (host-supplied).
    pub slow_drag: bool,
    /// 348: capability suppression.
    pub supports_reset: bool,
    pub supports_recording: bool,
    pub session: u64,
    pub revision: u64,
}

#[derive(Clone, Debug)]
pub enum AutomationPrecisionAction {
    /// 337: typed text submitted verbatim — the HOST parses signed/plain
    /// unit input and enforces exact bounds; the control never pre-judges.
    SubmitText { key: String, param_id: String, text: String, session: u64, revision: u64 },
    /// 339: reset to the host default.
    Reset { key: String, param_id: String, session: u64, revision: u64 },
}

pub trait AutomationPrecisionHost {
    fn automation_precision_intent(&mut self, _action: AutomationPrecisionAction) {}
}

fn shape_text(shape: SegmentShape) -> String {
    match shape {
        SegmentShape::Linear => "linear interpolation".to_string(),
        SegmentShape::Stepped => "stepped — no interpolation".to_string(),
        SegmentShape::Curve { curve } => format!("curve interpolation ({curve:+.2})"),
    }
}

#[allow(clippy::too_many_lines)]
pub fn view<S: AutomationPrecisionHost + 'static>(
    s: &S,
    _cx: &mut Cx<S>,
    t: Tokens,
    model: &AutomationPrecisionModel,
    width: f32,
) -> El {
    let _ = s;
    let key = format!("wui-apr-{}", model.key);
    let (session, revision) = (model.session, model.revision);
    let mkey = model.key.clone();
    let pid = model.param_id.clone();
    let editable = model.frozen.is_none() && model.missing_target.is_none() && !model.stale_host;

    let value_str = model.current_value.map(|v| format_value(model.kind, v)).unwrap_or_else(|| "—".into());
    let mut root = col()
        .key(key.clone())
        .w(width)
        .role("group")
        .focusable(true)
        .label(format!(
            "{} precision — current {value_str}, bounds {} to {}{}",
            model.label,
            format_value(model.kind, model.min),
            format_value(model.kind, model.max),
            if model.frozen.is_some() { ", track frozen" } else { "" },
        ))
        .gap(2.0);

    // 340: current vs pending — distinct lines, never conflated.
    root = root.child(
        text(format!("current: {value_str}"))
            .font(CAPTION)
            .color(t.text)
            .key(format!("{key}-current")),
    );
    if let Some(p) = &model.pending_text {
        root = root.child(
            text(format!("pending entry: \"{p}\" — not yet applied"))
                .font(CAPTION)
                .color(t.accent)
                .key(format!("{key}-pending")),
        );
    }

    // 338: exact bounds, unit-bearing.
    root = root.child(
        text(format!(
            "bounds {} … {}",
            format_value(model.kind, model.min),
            format_value(model.kind, model.max)
        ))
        .font(CAPTION)
        .color(t.secondary)
        .key(format!("{key}-bounds")),
    );

    // 341: missing target explanation exact.
    if let Some(reason) = &model.missing_target {
        root = root.child(
            text(format!("target missing — {reason}"))
                .font(CAPTION)
                .color(t.warning)
                .key(format!("{key}-missing")),
        );
    }

    // 342: shape + interpolation truth.
    if let Some(shape) = model.shape {
        root = root.child(
            text(format!("segment shape: {}", shape_text(shape)))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-shape")),
        );
    }

    // 343: overlapping selections — each exact, explicit non-merge.
    if model.overlapping_selections.len() > 1 {
        root = root.child(
            text(format!(
                "overlapping selections — {} ranges, edited independently, never merged:",
                model.overlapping_selections.len()
            ))
            .font(CAPTION)
            .color(t.warning)
            .key(format!("{key}-overlap")),
        );
        for (i, (a, b)) in model.overlapping_selections.iter().enumerate() {
            root = root.child(
                text(format!("selection {}: ticks {a}–{b}", i + 1))
                    .font(CAPTION)
                    .color(t.secondary)
                    .key(format!("{key}-sel-{i}")),
            );
        }
    }

    // 344: recording availability exact.
    let rec_text = match &model.recording {
        RecordingState::Available => "automation recording available".to_string(),
        RecordingState::Active => "automation recording ACTIVE".to_string(),
        RecordingState::Unavailable { reason } => format!("automation recording unavailable — {reason}"),
    };
    if model.supports_recording {
        root = root.child(
            text(rec_text)
                .font(CAPTION)
                .color(match model.recording {
                    RecordingState::Active => t.danger,
                    RecordingState::Unavailable { .. } => t.warning,
                    RecordingState::Available => t.secondary,
                })
                .key(format!("{key}-recording")),
        );
    }

    // 345: frozen track — exact reason, editing refused visibly.
    if let Some(reason) = &model.frozen {
        root = root.child(
            text(format!("track frozen — {reason}; automation read-only until unfrozen"))
                .font(CAPTION)
                .color(t.warning)
                .key(format!("{key}-frozen")),
        );
    }

    // 346: stale host — interaction retired.
    if model.stale_host {
        root = root.child(
            text("host state stale — re-read before editing; inputs retired")
                .font(CAPTION)
                .color(t.danger)
                .key(format!("{key}-stale")),
        );
    }

    // slow-drag fallback: precision modifier visible, host-supplied.
    if model.slow_drag {
        root = root.child(
            text("slow drag — precision modifier active (fine movement)")
                .font(CAPTION)
                .color(t.accent)
                .key(format!("{key}-slowdrag")),
        );
    }

    // 337/347: entry submit + reset — named keyboard actions, only when editable.
    if editable {
        let pid2 = pid.clone();
        let pid2k = pid.clone();
        let mk2 = mkey.clone();
        let mk2k = mkey.clone();
        let pending = model.pending_text.clone().unwrap_or_default();
        let pk = pending.clone();
        root = root.child(
            row()
                .key(format!("{key}-submit"))
                .role("button")
                .focusable(true)
                .label(format!("apply typed value for {} — accepts signed or plain values with units", model.label))
                .child(text("apply typed value".to_owned()).font(CAPTION).color(t.accent))
                .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                    s.automation_precision_intent(AutomationPrecisionAction::SubmitText {
                        key: mk2.clone(), param_id: pid2.clone(), text: pk.clone(), session, revision,
                    });
                })
                .on_key(move |s: &mut S, ev, _tx| {
                    if ev.key == Key::Enter {
                        s.automation_precision_intent(AutomationPrecisionAction::SubmitText {
                            key: mk2k.clone(), param_id: pid2k.clone(), text: pending.clone(), session, revision,
                        });
                        true
                    } else {
                        false
                    }
                }),
        );
        if model.supports_reset { if let Some(default) = model.default_value {
            let pid3 = pid.clone();
            let pid3k = pid.clone();
            let mk3 = mkey.clone();
            let mk3k = mkey.clone();
            let dv = format_value(model.kind, default);
            root = root.child(
                row()
                    .key(format!("{key}-reset"))
                    .role("button")
                    .focusable(true)
                    .label(format!("reset {} to default {dv}", model.label))
                    .child(text(format!("reset to {dv}")).font(CAPTION).color(t.secondary))
                    .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                        s.automation_precision_intent(AutomationPrecisionAction::Reset {
                            key: mk3.clone(), param_id: pid3.clone(), session, revision,
                        });
                    })
                    .on_key(move |s: &mut S, ev, _tx| {
                        if ev.key == Key::Enter {
                            s.automation_precision_intent(AutomationPrecisionAction::Reset {
                                key: mk3k.clone(), param_id: pid3k.clone(), session, revision,
                            });
                            true
                        } else {
                            false
                        }
                    }),
            );
        }
    }
    }

    // 348: suppression honesty.
    if !model.supports_reset {
        root = root.child(
            text("this host provides no default — reset unavailable")
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-noreset")),
        );
    }

    root
}

// 337 helpers — signed and plain unit parsing reuse the shared contract:
// `parse_value` accepts signed input ("+3.5 dB", "-2") and plain values with
// units ("80%", "1.2 kHz"); callers enforce exact bounds host-side.
/// Parse + bounds-check convenience used by hosts (and pinned in tests).
pub fn parse_within_bounds(kind: PointValueKind, text: &str, min: f32, max: f32) -> Result<f32, &'static str> {
    match parse_value(kind, text) {
        None => Err("unparseable — use signed or plain values with units"),
        Some(v) if v < min || v > max => Err("outside exact bounds — refused, never clamped"),
        Some(v) => Ok(v),
    }
}
