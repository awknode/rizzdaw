//! Selected-channel meter detail (UIW24): peak/hold/RMS readings are
//! host-supplied DSP truth rendered exactly — `None` means no reading
//! exists and the module says so instead of inventing one. Silence
//! (a valid reading of −∞) and device loss (no data path at all) are
//! distinct honest states. Gain reduction is channel-specific signed dB
//! as supplied. Resetting peak/hold is a typed intent the host owns.
//! Self-contained behind `MeterDetailHost`.

use crate::design::{CAPTION, Tokens};
use rune::tok::space::S1;
use rune::{Cx, El, Key, col, row, text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeterStatus {
    /// Data path live; readings (including silence) are real.
    Live,
    /// Audio device lost: there is no data path — readings are absent,
    /// NOT zero, and the module says exactly that.
    DeviceLoss,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SideMeters {
    /// Per-side dBFS readings. `None` = unavailable for THIS side (mono
    /// source, missing tap) — never presented as silence. Negative
    /// infinity is a VALID reading (digital silence) distinct from both.
    pub peak_db: Option<f32>,
    pub hold_db: Option<f32>,
    pub rms_db: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MeterDetailModel {
    pub key: String,
    /// Host-supplied channel identifier this detail belongs to.
    pub channel: String,
    pub status: MeterStatus,
    /// Per-side readings: left/right independently truthful — one side
    /// can be unavailable while the other reads real signal.
    pub left: SideMeters,
    pub right: SideMeters,
    /// Host mute truth: a muted channel is INTENTIONALLY silent by user
    /// action — distinct from both signal silence and unavailability,
    /// and disclosed as mute rather than implying the source is quiet.
    pub muted: bool,
    /// Channel-specific signed gain reduction in dB, as supplied. `None`
    /// when the channel has no dynamics section or no reading.
    pub gain_reduction_db: Option<f32>,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeterDetailUi {
    pub gesture_seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MeterDetailAction {
    Reset { meter: String, revision: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum MeterDetailIntent {
    /// Typed peak/hold reset — the host owns the meter state.
    PeakHoldReset { meter: String, gesture_id: u64 },
}

pub trait MeterDetailHost {
    fn meter_detail_ui(&self) -> &MeterDetailUi;
    fn meter_detail_ui_mut(&mut self) -> &mut MeterDetailUi;
    fn meter_detail_model(&self, key: &str) -> Option<&MeterDetailModel>;
    fn emit_meter_detail(&mut self, intent: MeterDetailIntent);
}

pub fn reduce<S: MeterDetailHost>(s: &mut S, action: MeterDetailAction) -> Vec<MeterDetailIntent> {
    let MeterDetailAction::Reset { meter, revision } = action;
    let Some(model) = s.meter_detail_model(&meter) else { return vec![] };
    if model.revision != revision {
        return vec![];
    }
    // Device loss: nothing to reset — the readings don't exist.
    if model.status == MeterStatus::DeviceLoss {
        return vec![];
    }
    let ui = s.meter_detail_ui_mut();
    ui.gesture_seq += 1;
    let id = ui.gesture_seq;
    vec![MeterDetailIntent::PeakHoldReset { meter, gesture_id: id }]
}

pub fn dispatch_meter_detail<S: MeterDetailHost>(s: &mut S, action: MeterDetailAction) {
    for intent in reduce(s, action) {
        s.emit_meter_detail(intent);
    }
}

/// Exact dB text: finite values with sign and one decimal, negative
/// infinity as the honest silence marker, positive infinity rejected as
/// invalid rather than rendered.
pub fn db_text(value: Option<f32>) -> String {
    // Truthful units: these are digital full-scale readings — "dBFS",
    // never the bare "dB" that could be misread as an analog reference.
    match value {
        None => "unavailable".to_owned(),
        Some(v) if v == f32::NEG_INFINITY => "-inf dBFS (silence)".to_owned(),
        Some(v) if v.is_finite() => format!("{:+.1} dBFS", v),
        Some(_) => "invalid reading".to_owned(),
    }
}

pub fn view<S: MeterDetailHost + 'static>(_s: &S, _cx: &mut Cx<S>, t: Tokens, model: &MeterDetailModel) -> El {
    let key = format!("wui-meter-{}", model.key);
    let revision = model.revision;
    let mkey = model.key.clone();
    let mkey2 = model.key.clone();

    let mut panel = col()
        .key(key.clone())
        .role("group")
        .label(format!("Meter detail {}", model.channel))
        .gap(S1);

    if model.status == MeterStatus::DeviceLoss {
        // Accessibility: the loss state is a labelled status region, not
        // bare text — assistive tech announces exactly that readings are
        // absent, never confusing stale hold values with live signal.
        return panel.child(
            col()
                .key(format!("{key}-devloss-region"))
                .role("status")
                .label(format!("Meter detail {}: audio device lost — peak, hold and RMS readings are unavailable, not zero", model.channel))
                .child(
                    text("Audio device lost — no readings available.")
                        .font(CAPTION)
                        .color(t.secondary)
                        .key(format!("{key}-devloss")),
                ),
        );
    }

    // Mute disclosure FIRST: a muted channel's readings may be real, but
    // the audible truth is intentional silence — distinct from -inf.
    if model.muted {
        panel = panel.child(
            text("channel muted — output intentionally silent")
                .font(CAPTION)
                .color(t.warning)
                .key(format!("{key}-muted")),
        );
    }

    // Per-side rows: each side states its own truth — unavailable, real
    // silence, or a reading. Compact fit: bounded at 40 chars so narrow
    // detail panes never overflow.
    for (side_name, side) in [("L", &model.left), ("R", &model.right)] {
        for (name, value) in [
            ("peak", side.peak_db),
            ("hold", side.hold_db),
            ("rms", side.rms_db),
        ] {
            let full = format!("{side_name} {name} {}", db_text(value));
            let fitted = super::label_fit::fit(&full, 40);
            panel = panel.child(
                row()
                    .key(format!("{key}-{side_name}-{name}"))
                    .child(
                        text(fitted)
                            .font(CAPTION)
                            .color(if value.is_some() { t.text } else { t.secondary })
                            .key(format!("{key}-{side_name}-{name}-label")),
                    ),
            );
        }
    }
    // Gain reduction: channel-specific signed dB, honest absence.
    panel = panel.child(
        row()
            .key(format!("{key}-gr"))
            .child(
                text(format!("gain reduction {}", db_text(model.gain_reduction_db)))
                    .font(CAPTION)
                    .color(if model.gain_reduction_db.is_some() { t.text } else { t.secondary })
                    .key(format!("{key}-gr-label")),
            ),
    );
    panel.child(
        row()
            .key(format!("{key}-reset"))
            .focusable(true)
            .role("button")
            .label("reset peak hold")
            .child(text("reset").font(CAPTION).color(t.accent).key(format!("{key}-reset-label")))
            .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                let live = match s.meter_detail_model(&mkey) {
                    Some(m) => m.revision,
                    None => return,
                };
                dispatch_meter_detail(s, MeterDetailAction::Reset {
                    meter: mkey.clone(),
                    revision: live,
                });
            })
            .on_key_preview(move |s: &mut S, ev, _tx| {
                if ev.key != Key::Enter {
                    return false;
                }
                dispatch_meter_detail(s, MeterDetailAction::Reset {
                    meter: mkey2.clone(),
                    revision,
                });
                true
            }),
    )
}
