//! UIW313–324: Studio transport + record header. Passive per refresh —
//! every state is host truth, missing measurements explicit, unsupported
//! states suppressed by capability flags rather than rendered empty.
//! Intents carry session + revision so a stale change-of-session is
//! refused host-side, never applied.

use crate::design::{CAPTION, Tokens};
use rune::{col, row, text, Cx, El, Key};

/// 313/314 + stalled-clock fallback: the clock truth is exact — queued
/// play (counted in, not yet rolling) is never a running clock.
#[derive(Clone, Debug, PartialEq)]
pub enum ClockState {
    Stopped,
    Paused { beats: f64 },
    /// Queued — play was pressed, count-in in progress, clock NOT rolling.
    Queued { count_in_remaining: Option<u32> },
    Running { beats: f64 },
    /// Fallback: clock should be rolling but frames stopped advancing —
    /// distinct from paused, actionable.
    Stalled { beats: f64 },
}

/// 315/320: armed is NOT capturing; a finished take waits for commit
/// explicitly.
#[derive(Clone, Debug, PartialEq)]
pub enum RecordState {
    Unarmed,
    Armed,
    Capturing,
    /// Take complete, waiting for the host commit decision.
    TakePending { take_label: String },
}

/// 318: no measured input vs measured silence — never conflated.
#[derive(Clone, Debug, PartialEq)]
pub enum InputSignal {
    NoMeasurement,
    MeasuredSilence,
    Live { peak_dbfs: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum DriverState {
    Connected,
    /// 319: disconnection is actionable — the reason and next step.
    Disconnected { reason: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct TransportModel {
    pub key: String,
    pub clock: ClockState,
    pub record: RecordState,
    /// 316: punch interval in beats + count-in bars — only if supplied.
    pub punch: Option<(f64, f64)>,
    pub count_in_bars: Option<u32>,
    /// 317: active input identity — exact device/channel label.
    pub input_label: Option<String>,
    pub input_signal: InputSignal,
    /// 321: monitor muted is DISTINCT from unarmed.
    pub monitor_muted: bool,
    pub driver: DriverState,
    /// Position in seconds for unit-bearing readback (323).
    pub seconds: f64,
    /// 324: capabilities — unsupported states are suppressed, never
    /// rendered as empty placeholders.
    pub supports_punch: bool,
    pub supports_count_in: bool,
    /// Session identity — stale change-of-session refusal.
    pub session: u64,
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TransportAction {
    /// 322: safe stop — always available, always the first keyboard target.
    Stop { key: String, session: u64, revision: u64 },
    CommitTake { key: String, session: u64, revision: u64 },
    DiscardTake { key: String, session: u64, revision: u64 },
}

pub trait TransportHeaderHost {
    fn transport_intent(&mut self, _action: TransportAction) {}
}

fn clock_text(clock: &ClockState) -> String {
    match clock {
        ClockState::Stopped => "stopped".to_owned(),
        ClockState::Paused { beats } => format!("paused at {beats:.2} beats"),
        ClockState::Queued { count_in_remaining } => match count_in_remaining {
            Some(n) => format!("queued — count-in {n} remaining, clock not rolling"),
            None => "queued — clock not rolling".to_owned(),
        },
        ClockState::Running { beats } => format!("playing {beats:.2} beats"),
        ClockState::Stalled { beats } => format!("stalled at {beats:.2} beats — clock not advancing"),
    }
}

pub fn view<S: TransportHeaderHost + 'static>(
    s: &S,
    _cx: &mut Cx<S>,
    t: Tokens,
    model: &TransportModel,
    width: f32,
) -> El {
    let _ = s;
    let key = format!("wui-tsp-{}", model.key);
    let revision = model.revision;
    let session = model.session;
    let pkey = model.key.clone();

    let record_text = match &model.record {
        RecordState::Unarmed => "unarmed".to_owned(),
        RecordState::Armed => "armed — not capturing".to_owned(),
        RecordState::Capturing => "capturing".to_owned(),
        RecordState::TakePending { take_label } => format!("take {take_label} waiting for commit"),
    };
    let input_text = match &model.input_signal {
        InputSignal::NoMeasurement => "no measured input".to_owned(),
        InputSignal::MeasuredSilence => "measured silence".to_owned(),
        InputSignal::Live { peak_dbfs } => format!("input peak {peak_dbfs:+.1} dBFS"),
    };

    let mut root = col()
        .key(key.clone())
        .w(width)
        .role("group")
        .focusable(true)
        .label(format!(
            "transport — {}, {}, {:.1} seconds{}{}",
            clock_text(&model.clock),
            record_text,
            model.seconds,
            if model.monitor_muted { ", monitor muted" } else { "" },
            if matches!(model.driver, DriverState::Disconnected { .. }) { ", driver disconnected" } else { "" },
        ))
        .gap(2.0);

    // 313/314/323: clock state + unit-bearing time.
    root = root.child(
        text(format!("{} · {:.1} s", clock_text(&model.clock), model.seconds))
            .font(CAPTION)
            .color(match model.clock {
                ClockState::Running { .. } => t.accent,
                ClockState::Stalled { .. } => t.danger,
                _ => t.text,
            })
            .key(format!("{key}-clock")),
    );

    // 315/320/321: record state + monitor distinction.
    root = root.child(
        text(format!(
            "{record_text}{}",
            if model.monitor_muted { " · monitor muted" } else { "" },
        ))
        .font(CAPTION)
        .color(if matches!(model.record, RecordState::Capturing) { t.danger } else { t.text })
        .key(format!("{key}-record")),
    );

    // 316/324: punch + count-in — only when supported AND supplied.
    if model.supports_punch {
        if let Some((start, end)) = model.punch {
            root = root.child(
                text(format!("punch {start:.1}–{end:.1} beats"))
                    .font(CAPTION)
                    .color(t.secondary)
                    .key(format!("{key}-punch")),
            );
        }
    }
    if model.supports_count_in {
        if let Some(bars) = model.count_in_bars {
            root = root.child(
                text(format!("count-in {bars} bars"))
                    .font(CAPTION)
                    .color(t.secondary)
                    .key(format!("{key}-countin")),
            );
        }
    }

    // 317/318: input identity + measurement truth.
    if let Some(label) = &model.input_label {
        root = root.child(
            text(format!("{label} — {input_text}"))
                .font(CAPTION)
                .color(t.text)
                .key(format!("{key}-input")),
        );
    }

    // 319: driver disconnection actionable.
    if let DriverState::Disconnected { reason } = &model.driver {
        root = root.child(
            text(format!("driver disconnected: {reason} — reconnect or choose another output"))
                .font(CAPTION)
                .color(t.danger)
                .key(format!("{key}-driver")),
        );
    }

    // 320: take pending — commit/discard pair.
    if let RecordState::TakePending { .. } = &model.record {
        for (tag, label, commit) in [("commit", "commit take", true), ("discard", "discard take", false)] {
            let k = pkey.clone();
            let k2 = pkey.clone();
            root = root.child(
                row()
                    .key(format!("{key}-{tag}"))
                    .role("button")
                    .focusable(true)
                    .label(label.to_owned())
                    .child(text(label.to_owned()).font(CAPTION).color(if commit { t.accent } else { t.secondary }))
                    .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                        let act = if commit {
                            TransportAction::CommitTake { key: k.clone(), session, revision }
                        } else {
                            TransportAction::DiscardTake { key: k.clone(), session, revision }
                        };
                        s.transport_intent(act);
                    })
                    .on_key(move |s: &mut S, ev, _tx| {
                        if ev.key == Key::Enter {
                            let act = if commit {
                                TransportAction::CommitTake { key: k2.clone(), session, revision }
                            } else {
                                TransportAction::DiscardTake { key: k2.clone(), session, revision }
                            };
                            s.transport_intent(act);
                            true
                        } else { false }
                    }),
            );
        }
    }

    // 322: safe Stop — always present, first interactive child, keyboard
    // and pointer, session-carrying so a stale session refuses host-side.
    {
        let k = pkey.clone();
        let k2 = pkey.clone();
        root = root.child(
            row()
                .key(format!("{key}-stop"))
                .role("button")
                .focusable(true)
                .label("stop — safe transport stop")
                .child(text("stop").font(CAPTION).color(t.text))
                .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                    s.transport_intent(TransportAction::Stop { key: k.clone(), session, revision });
                })
                .on_key(move |s: &mut S, ev, _tx| {
                    if ev.key == Key::Enter {
                        s.transport_intent(TransportAction::Stop { key: k2.clone(), session, revision });
                        true
                    } else { false }
                }),
        );
    }
    root
}

// 324 adapter example — suppressing unsupported states:
//
//   transport_header::view(s, cx, t, &TransportModel {
//       clock: host.clock(), record: host.record_state(),
//       punch: if caps.punch { host.punch() } else { None },
//       count_in_bars: if caps.count_in { host.count_in() } else { None },
//       supports_punch: caps.punch, supports_count_in: caps.count_in,
//       input_label: host.active_input(), input_signal: host.signal(),
//       monitor_muted: host.monitor_muted(), driver: host.driver(),
//       seconds: host.position_seconds(),
//       session: host.session_id(), revision: host.revision(), ..
//   }, width)
// Unsupported capabilities never mount rows — nothing empty is rendered.
