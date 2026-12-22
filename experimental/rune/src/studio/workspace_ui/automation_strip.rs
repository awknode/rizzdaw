//! Musician-readable compact automation point strip (UIW205–216) for Matrix
//! and installed insert controls. Host owns history, transport, points and
//! every actual mutation — the strip renders supplied truth and emits typed
//! intents only. Value truth is three-valued at the playhead: exactly on a
//! point vs interpolated between points vs manual (no automation) — never
//! conflated. Typed entry composes exact_entry (UIW199 pattern).

use crate::design::{CAPTION, Tokens};
use rune::{col, row, text, Cx, El, Key};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointValueKind {
    Plain,
    Percent,
    Hz,
    Db,
    Seconds,
}

/// Physical formatting — sign never truncated, units always present (UIW214).
pub fn format_value(kind: PointValueKind, v: f32) -> String {
    if !v.is_finite() {
        return "—".to_owned();
    }
    match kind {
        PointValueKind::Plain => format!("{v:+.2}"),
        PointValueKind::Percent => format!("{v:+.1}%"),
        PointValueKind::Hz => {
            if v.abs() >= 1000.0 {
                format!("{:+.2} kHz", v / 1000.0)
            } else {
                format!("{v:+.1} Hz")
            }
        }
        PointValueKind::Db => format!("{v:+.1} dB"),
        PointValueKind::Seconds => {
            if v.abs() < 1.0 {
                format!("{:+.0} ms", v * 1000.0)
            } else {
                format!("{v:+.2} s")
            }
        }
    }
}

/// Signed plain vs percent parsing — exact roundtrip with format (UIW205).
pub fn parse_value(kind: PointValueKind, text: &str) -> Option<f32> {
    let trimmed = text.trim();
    // Unit-aware scaling (UIW337 finding): format_value emits kHz/ms for
    // large/small magnitudes, so the suffix carries the scale — stripping
    // without scaling corrupts the roundtrip ("+2.40 kHz" must parse to
    // 2400 Hz, "500 ms" to 0.5 s). Exact inverse of format_value.
    let (body, scale) = match kind {
        PointValueKind::Percent => (trimmed.strip_suffix('%').unwrap_or(trimmed), 1.0),
        PointValueKind::Hz => {
            if let Some(b) = trimmed.strip_suffix("kHz") {
                (b, 1000.0)
            } else {
                (trimmed.strip_suffix("Hz").unwrap_or(trimmed), 1.0)
            }
        }
        PointValueKind::Db => (trimmed.strip_suffix("dB").unwrap_or(trimmed), 1.0),
        PointValueKind::Seconds => {
            if let Some(b) = trimmed.strip_suffix("ms") {
                (b, 0.001)
            } else {
                (trimmed.strip_suffix('s').unwrap_or(trimmed), 1.0)
            }
        }
        PointValueKind::Plain => (trimmed, 1.0),
    };
    let body = body.trim();
    // Malformed unit paste: any residual non-numeric junk refuses (fallback).
    let v: f32 = body.parse().ok()?;
    let v = v * scale;
    if v.is_finite() { Some(v) } else { None }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlayheadValue {
    /// Playhead sits exactly on an automation point.
    OnPoint { tick: u64, value: f32 },
    /// Between points — the value is interpolated, NOT a point.
    Interpolated { value: f32 },
    /// No automation on this parameter — the value is the manual control.
    Manual { value: f32 },
    /// Lane exists but has no points yet.
    Empty,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AutomationStripModel {
    pub key: String,
    /// Route/parameter identity — turnover mid-entry retires the entry.
    pub param_id: String,
    pub label: String,
    pub kind: PointValueKind,
    pub playhead: PlayheadValue,
    pub playhead_tick: u64,
    /// Supplied points near the playhead (bounded by the host).
    pub points: Vec<(u64, f32)>,
    /// Currently focused point tick, host-supplied.
    pub focused_tick: Option<u64>,
    pub min: f32,
    pub max: f32,
    pub enabled: bool,
    pub read_only: bool,
    pub stale: bool,
    /// Document generation — a newer document for the same target retires
    /// every in-flight interaction (fallback).
    pub doc_revision: u64,
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AutomationStripAction {
    /// Fine or coarse step of the playhead value — bounds enforced host-side.
    StepValue { key: String, param_id: String, delta: f32, doc_revision: u64 },
    /// Insert a new point or replace the existing one at the tick,
    /// preserving the lane shape — the host decides insert vs replace.
    InsertOrReplace { key: String, param_id: String, tick: u64, value: f32, doc_revision: u64 },
    /// Delete exactly the focused point — never the lane.
    DeletePoint { key: String, param_id: String, tick: u64, doc_revision: u64 },
    /// Clear the whole lane — distinct intent, never conflated with delete.
    ClearLane { key: String, param_id: String, doc_revision: u64 },
    /// Keyboard previous/next point tick navigation.
    Navigate { key: String, param_id: String, next: bool },
}

pub trait AutomationStripHost {
    fn automation_strip_intent(&mut self, _action: AutomationStripAction) {}
}

pub fn view<S: AutomationStripHost + 'static>(
    s: &S,
    _cx: &mut Cx<S>,
    t: Tokens,
    model: &AutomationStripModel,
    width: f32,
) -> El {
    let _ = s;
    let key = format!("wui-atm-{}", model.key);
    let interactive = model.enabled && !model.read_only && !model.stale;
    let doc = model.doc_revision;

    // 258: the lane's accessible identity carries the value truth —
    // point vs interpolated vs manual — so assistive navigation never
    // has to enter the lane to know what it's looking at.
    let (value_text, value_kind) = match &model.playhead {
        PlayheadValue::OnPoint { value, .. } => (format_value(model.kind, *value), "point"),
        PlayheadValue::Interpolated { value } => (format_value(model.kind, *value), "interpolated"),
        PlayheadValue::Manual { value } => (format_value(model.kind, *value), "manual"),
        PlayheadValue::Empty => ("no points".to_owned(), "empty"),
    };
    let mut root = col()
        .key(key.clone())
        .role("group")
        .w(width)
        .focusable(true)
        .label(format!("{} lane — playhead on {value_kind} value {value_text}", model.label));

    // Identity + state line — stale/disabled/read-only explicit (UIW211).
    let state_bits: Vec<&str> = [
        if model.stale { Some("stale") } else { None },
        if !model.enabled { Some("disabled") } else { None },
        if model.read_only { Some("read-only") } else { None },
    ]
    .into_iter()
    .flatten()
    .collect();
    let state_suffix = if state_bits.is_empty() { String::new() } else { format!(" — {}", state_bits.join(", ")) };
    root = root.child(
        text(format!("{}{}", model.label, state_suffix))
            .font(CAPTION)
            .color(t.text)
            .key(format!("{key}-label")),
    );

    // Playhead value — unambiguous point vs interpolated vs manual (UIW206).
    root = root.child(
        text(format!("{value_text} · {value_kind}"))
            .font(CAPTION)
            .color(if model.stale { t.secondary } else { t.text })
            .label(format!("playhead value {value_text}, {value_kind}"))
            .key(format!("{key}-value")),
    );

    if !interactive {
        // Read-only presentation: no controls at all (UIW211).
        return root;
    }

    let pid = model.param_id.clone();
    let mk = model.key.clone();

    // Fine / coarse step intents with host-side bounds (UIW207).
    let mut steps = row().key(format!("{key}-steps")).gap(4.0);
    for (tag, delta, lbl) in [
        ("ff", -0.01f32, "fine down"),
        ("f", -0.1, "fine up"),
    ] {
        let _ = (tag, delta, lbl);
    }
    for (name, delta, label, fine) in [
        ("fd", -0.1f32, "step down fine", true),
        ("fu", 0.1f32, "step up fine", true),
        ("cd", -1.0f32, "step down coarse", false),
        ("cu", 1.0f32, "step up coarse", false),
    ] {
        let pid2 = pid.clone();
        let pid2k = pid.clone();
        let mk2 = mk.clone();
        let mk2k = mk.clone();
        let scale = match model.kind {
            PointValueKind::Percent => 1.0,
            PointValueKind::Hz => 10.0,
            PointValueKind::Db => 1.0,
            PointValueKind::Seconds => 0.01,
            PointValueKind::Plain => 1.0,
        };
        let step = delta * scale * if fine { 1.0 } else { 10.0 };
        steps = steps.child(
            row()
                .key(format!("{key}-step-{name}"))
                .role("button")
                .focusable(true)
                .label(label)
                .child(text(if delta > 0.0 { "+" } else { "-" }.to_owned()).font(CAPTION))
                .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                    s.automation_strip_intent(AutomationStripAction::StepValue {
                        key: mk2.clone(), param_id: pid2.clone(), delta: step, doc_revision: doc,
                    });
                })
                .on_key(move |s: &mut S, ev, _tx| {
                    if ev.key == Key::Enter {
                        s.automation_strip_intent(AutomationStripAction::StepValue {
                            key: mk2k.clone(), param_id: pid2k.clone(), delta: step, doc_revision: doc,
                        });
                        true
                    } else {
                        false
                    }
                }),
        );
    }
    root = root.child(steps);

    // Insert/replace at playhead (UIW208) + delete point vs clear lane (209).
    let pid3 = pid.clone();
    let mk3 = mk.clone();
    let cur_value = match &model.playhead {
        PlayheadValue::OnPoint { value, .. } | PlayheadValue::Interpolated { value } | PlayheadValue::Manual { value } => *value,
        PlayheadValue::Empty => 0.0,
    };
    let tick = model.playhead_tick;
    let mut ops = row().key(format!("{key}-ops")).gap(4.0);
    ops = ops.child(
        row()
            .key(format!("{key}-insert"))
            .role("button")
            .focusable(true)
            .label("insert or replace point at playhead, preserving shape")
            .child(text("write point".to_owned()).font(CAPTION))
            .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                s.automation_strip_intent(AutomationStripAction::InsertOrReplace {
                    key: mk3.clone(), param_id: pid3.clone(), tick, value: cur_value, doc_revision: doc,
                });
            }),
    );
    if let PlayheadValue::OnPoint { tick: ptick, .. } = &model.playhead {
        let pid4 = pid.clone();
        let mk4 = mk.clone();
        let ptick2 = *ptick;
        ops = ops.child(
            row()
                .key(format!("{key}-delete-point"))
                .role("button")
                .focusable(true)
                .label("delete just this point")
                .child(text("delete point".to_owned()).font(CAPTION))
                .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                    s.automation_strip_intent(AutomationStripAction::DeletePoint {
                        key: mk4.clone(), param_id: pid4.clone(), tick: ptick2, doc_revision: doc,
                    });
                }),
        );
    }
    {
        let pid5 = pid.clone();
        let mk5 = mk.clone();
        ops = ops.child(
            row()
                .key(format!("{key}-clear-lane"))
                .role("button")
                .focusable(true)
                .label("clear whole lane")
                .child(text("clear lane".to_owned()).font(CAPTION).color(t.danger))
                .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                    s.automation_strip_intent(AutomationStripAction::ClearLane {
                        key: mk5.clone(), param_id: pid5.clone(), doc_revision: doc,
                    });
                }),
        );
    }
    root = root.child(ops);

    // Keyboard previous/next tick navigation (UIW210) — focus-scoped on_key,
    // never preview (global-interception hazard documented in UIW204).
    let pid6 = pid.clone();
    let mk6 = mk.clone();
    root = root.on_key(move |s: &mut S, ev, _tx| {
        let nav = match ev.key {
            Key::Left => Some(false),
            Key::Right => Some(true),
            _ => None,
        };
        if let Some(next) = nav {
            s.automation_strip_intent(AutomationStripAction::Navigate {
                key: mk6.clone(), param_id: pid6.clone(), next,
            });
            true
        } else {
            false
        }
    });

    // Nearby points listing (bounded by host supply).
    if !model.points.is_empty() {
        let pts: Vec<String> = model.points.iter().take(8).map(|(tick, v)| {
            format!("{}@{tick}", format_value(model.kind, *v))
        }).collect();
        root = root.child(
            text(pts.join("  "))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-points")),
        );
    }
    root
}

// Consumer adapter example (UIW216) — Studio Matrix / insert automation:
//
//   let model = AutomationStripModel {
//       key: format!("atm-{lane_id}"), param_id: lane.param.clone(),
//       label: lane.display_name.clone(), kind: PointValueKind::Percent,
//       playhead: classify_playhead(lane, transport.tick()),
//       playhead_tick: transport.tick(),
//       points: lane.points_near(transport.tick(), 8),
//       focused_tick: lane.focused, min: lane.min, max: lane.max,
//       enabled: lane.armed, read_only: lane.locked,
//       stale: lane.doc_stale, doc_revision: doc.revision, revision: lane.revision,
//   };
//   automation_strip::view(s, cx, tokens, &model, 480.0)
//
// Typed value entry: compose exact_entry with key format "atm-val-{lane}"
// and host parse via parse_value(kind, text) — the same session/generation
// guarantees as send gain (UIW199). History: the host folds accepted
// intents into its own undo — the strip emits, never mutates.
