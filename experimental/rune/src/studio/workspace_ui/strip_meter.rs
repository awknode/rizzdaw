//! Compact mixer strip meter primitives (UIW193–204): extends the cue_meter
//! level truth into a full strip — horizontal/vertical stereo bars, held
//! peak marks (supplied data only), overload latch with explicit reset
//! intent, gain numeric entry composing exact_entry, pan center reset, and
//! routing/source visibility in narrow widths. No signal processing, no
//! history, no required host state: the host supplies complete model truth
//! per refresh and receives typed intents; interaction state is confined
//! to in-flight entry sessions owned by exact_entry.

use crate::design::{CAPTION, Tokens};
use super::cue_meter::CueLevels;
use rune::{col, row, text, Cx, El, Key};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StripOrientation {
    Horizontal,
    Vertical,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StripMeterModel {
    pub key: String,
    pub label: String,
    pub levels: CueLevels,
    /// Host-supplied held peaks — rendered only when supplied, never
    /// fabricated or animated by the widget.
    pub held_peaks: Option<[f32; 2]>,
    /// Host-latched overload per channel — persists until the host clears
    /// it after the reset intent.
    pub overload_latched: [bool; 2],
    pub gain_db: f32,
    /// -1.0 (left) .. 0.0 (center) .. 1.0 (right).
    pub pan: f32,
    /// Routing/source visibility — e.g. "← Drum Rack" — when supplied.
    pub source_label: Option<String>,
    /// Disabled strips refuse all intents.
    pub enabled: bool,
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StripMeterAction {
    ResetOverload { key: String },
    NudgeGain { key: String, delta_db: f32 },
    CenterPan { key: String },
}

/// Host receiver for strip intents. State mutation is host-owned; the
/// widget never writes the model directly.
pub trait StripMeterHost {
    fn strip_meter_intent(&mut self, _action: StripMeterAction) {}
}

fn bar_frac(v: f32) -> f32 {
    if !v.is_finite() || v <= 0.0 {
        0.0
    } else {
        v.min(1.0)
    }
}

fn dbfs(v: f32) -> String {
    if !v.is_finite() {
        return "—".to_owned();
    }
    if v <= 0.0 {
        return "-inf dBFS".to_owned();
    }
    format!("{:+.1} dBFS", 20.0 * v.log10())
}

pub fn view<S: StripMeterHost + 'static>(
    s: &S,
    _cx: &mut Cx<S>,
    t: Tokens,
    model: &StripMeterModel,
    orientation: StripOrientation,
    width: f32,
) -> El {
    let _ = s;
    let key = format!("wui-stm-{}", model.key);
    let (state_text, levels, live) = match &model.levels {
        CueLevels::Live(lv) => ("live", Some(*lv), true),
        CueLevels::MeasuredSilence => ("silence", Some([0.0, 0.0]), true),
        CueLevels::Unavailable => ("unavailable", None, false),
        CueLevels::Stale(lv) => ("stale", Some(*lv), false),
    };
    let keyc = model.key.clone();
    let enabled = model.enabled;

    let mut root = col()
        .key(key.clone())
        .role("group")
        .w(width)
        .focusable(true)
        .label(format!("{} strip — {state_text}", model.label));

    // Escape returns focus to the strip root: the root itself is the focus
    // target, so any child cancel lands here (UIW203).
    let keyesc = key.clone();
    root = root.on_key(move |_s: &mut S, ev, tx| {
        if ev.key == Key::Escape {
            tx.focus(keyesc.clone(), false);
            true
        } else {
            false
        }
    });

    // Channel bars with channel-specific labels (UIW193/194).
    if let Some([l, r]) = levels {
        let lanes: El = match orientation {
            StripOrientation::Horizontal => {
                let mut c = col().key(format!("{key}-lanes")).gap(2.0);
                for (ch, v, held, latched) in [
                    ("l", l, model.held_peaks.map(|h| h[0]), model.overload_latched[0]),
                    ("r", r, model.held_peaks.map(|h| h[1]), model.overload_latched[1]),
                ] {
                    let frac = bar_frac(v);
                    let bar_w = width - 24.0;
                    let mut lane = row()
                        .key(format!("{key}-{ch}-lane"))
                        .w(bar_w)
                        .h(8.0)
                        .label(format!("{} channel", ch.to_uppercase()))
                        .child(
                            row()
                                .key(format!("{key}-{ch}-fill"))
                                .fill(if live { t.accent } else { t.secondary })
                                .w(frac * bar_w)
                                .h(8.0),
                        );
                    // Held peak mark — supplied data only, thin marker at
                    // the exact held position. Absent when not supplied.
                    if let Some(hp) = held {
                        let hx = bar_frac(hp) * bar_w;
                        lane = lane.child(
                            row()
                                .key(format!("{key}-{ch}-held"))
                                .fill(t.text)
                                .w(1.5)
                                .h(8.0)
                                .label(format!("held peak {:.1}%", bar_frac(hp) * 100.0))
                                .absolute_frac((hx / bar_w).clamp(0.0, 1.0), 0.0),
                        );
                    }
                    // Overload latch: non-color indicator (text mark + fill)
                    // so high-contrast users need no hue discrimination.
                    if latched {
                        lane = lane.child(
                            text("CLIP".to_owned())
                                .font(CAPTION)
                                .color(t.danger)
                                .key(format!("{key}-{ch}-clip")),
                        );
                    }
                    c = c.child(
                        row()
                            .key(format!("{key}-{ch}-row"))
                            .gap(4.0)
                            .child(
                                text(ch.to_uppercase())
                                    .font(CAPTION)
                                    .color(t.secondary)
                                    .w(16.0)
                                    .key(format!("{key}-{ch}-tag")),
                            )
                            .child(lane),
                    );
                }
                c
            }
            StripOrientation::Vertical => {
                let mut lanes_row = row().key(format!("{key}-lanes")).gap(4.0).h(64.0);
                for (ch, v, held) in [
                    ("l", l, model.held_peaks.map(|h| h[0])),
                    ("r", r, model.held_peaks.map(|h| h[1])),
                ] {
                    let frac = bar_frac(v);
                    let lane_h = 56.0;
                    let fill_h = frac * lane_h;
                    let mut lane = col()
                        .key(format!("{key}-{ch}-vlane"))
                        .w(12.0)
                        .h(lane_h)
                        .label(format!("{} channel", ch.to_uppercase()));
                    if fill_h > 0.0 {
                        lane = lane.child(
                            col()
                                .key(format!("{key}-{ch}-fill"))
                                .fill(if live { t.accent } else { t.secondary })
                                .w(12.0)
                                .h(fill_h)
                                .absolute_frac(0.0, ((lane_h - fill_h) / lane_h).clamp(0.0, 1.0)),
                        );
                    } else {
                        lane = lane.child(
                            col().key(format!("{key}-{ch}-fill")).w(0.0).h(0.0),
                        );
                    }
                    if let Some(hp) = held {
                        let hy = lane_h - bar_frac(hp) * lane_h;
                        lane = lane.child(
                            col()
                                .key(format!("{key}-{ch}-held"))
                                .fill(t.text)
                                .w(12.0)
                                .h(1.5)
                                .absolute_frac(0.0, (hy / lane_h).clamp(0.0, 1.0)),
                        );
                    }
                    lanes_row = lanes_row.child(
                        col()
                            .key(format!("{key}-{ch}-vrow"))
                            .child(lane)
                            .child(
                                text(ch.to_uppercase())
                                    .font(CAPTION)
                                    .color(t.secondary)
                                    .key(format!("{key}-{ch}-tag")),
                            ),
                    );
                }
                lanes_row
            }
        };
        root = root.child(lanes);

        // Long numeric dBFS — exact per channel, never rounded away (UIW198).
        root = root.child(
            text(format!("L {} R {}", dbfs(l), dbfs(r)))
                .font(CAPTION)
                .color(if live { t.text } else { t.secondary })
                .key(format!("{key}-db")),
        );
    } else {
        root = root.child(
            text("unavailable".to_owned())
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-unavail")),
        );
    }

    // Overload reset intent — keyboard (R) and pointer, refused when disabled.
    if model.overload_latched.iter().any(|x| *x) {
        let keyr = model.key.clone();
        let keyr2 = model.key.clone();
        root = root.child(
            row()
                .key(format!("{key}-clip-reset"))
                .role("button")
                .focusable(true)
                .label("reset overload indicators")
                .child(text("reset clip".to_owned()).font(CAPTION).color(t.danger))
                .on_key(move |s: &mut S, ev, _tx| {
                    if enabled && (ev.key == Key::Enter || ev.key == Key::Text("r".into())) {
                        s.strip_meter_intent(StripMeterAction::ResetOverload { key: keyr.clone() });
                        true
                    } else {
                        false
                    }
                })
                .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                    if enabled {
                        s.strip_meter_intent(StripMeterAction::ResetOverload { key: keyr2.clone() });
                    }
                }),
        );
    }

    // Gain readout + fine adjustment intents (numeric entry is composed by
    // the host through exact_entry — see the adapter sketch below).
    let keyn = model.key.clone();
    let keyn2 = model.key.clone();
    root = root.child(
        row()
            .key(format!("{key}-gain-row"))
            .gap(4.0)
            .child(
                text(format!("gain {:+.1} dB", model.gain_db))
                    .font(CAPTION)
                    .color(t.text)
                    .key(format!("{key}-gain")),
            )
            .child(
                row()
                    .key(format!("{key}-gain-down"))
                    .role("button")
                    .focusable(true)
                    .label("gain down 0.1 dB")
                    .child(text("-".to_owned()).font(CAPTION))
                    .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                        if enabled {
                            s.strip_meter_intent(StripMeterAction::NudgeGain { key: keyn.clone(), delta_db: -0.1 });
                        }
                    }),
            )
            .child(
                row()
                    .key(format!("{key}-gain-up"))
                    .role("button")
                    .focusable(true)
                    .label("gain up 0.1 dB")
                    .child(text("+".to_owned()).font(CAPTION))
                    .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                        if enabled {
                            s.strip_meter_intent(StripMeterAction::NudgeGain { key: keyn2.clone(), delta_db: 0.1 });
                        }
                    }),
            ),
    );

    // Pan readout + explicit center reset intent (UIW201).
    let pan_text = if model.pan.abs() < 0.005 {
        "pan center".to_owned()
    } else if model.pan < 0.0 {
        format!("pan L{:.0}", -model.pan * 100.0)
    } else {
        format!("pan R{:.0}", model.pan * 100.0)
    };
    let keyp = model.key.clone();
    root = root.child(
        row()
            .key(format!("{key}-pan-row"))
            .gap(4.0)
            .child(
                text(pan_text)
                    .font(CAPTION)
                    .color(t.secondary)
                    .key(format!("{key}-pan")),
            )
            .child(
                row()
                    .key(format!("{key}-pan-center"))
                    .role("button")
                    .focusable(true)
                    .label("center pan")
                    .child(text("center".to_owned()).font(CAPTION))
                    .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                        if enabled {
                            s.strip_meter_intent(StripMeterAction::CenterPan { key: keyp.clone() });
                        }
                    }),
            ),
    );

    // Routing/source visibility — critical in narrow strips (UIW202).
    if let Some(src) = &model.source_label {
        root = root.child(
            text(format!("← {src}"))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-source")),
        );
    }

    let _ = keyc;
    root
}

// Consumer adapter sketch (UIW204) — Studio Mixer strip integration:
//
//   let model = StripMeterModel {
//       key: format!("strip-{track_id}"),
//       label: track.name.clone(),
//       levels: match strip_meter_levels(track) {
//           Some(lv) if fresh => CueLevels::Live(lv),
//           Some(lv) => CueLevels::Stale(lv),   // host-owned 120ms expiry
//           None if metered_zero => CueLevels::MeasuredSilence,
//           None => CueLevels::Unavailable,
//       },
//       held_peaks: track.held_peaks,          // host-computed, optional
//       overload_latched: track.clip_latched,  // cleared on ResetOverload
//       gain_db: track.gain_db, pan: track.pan,
//       source_label: track.input_source_name(),
//       enabled: track.armed, revision: track.revision,
//   };
//   strip_meter::view(s, cx, tokens, &model, StripOrientation::Horizontal, 220.0)
//
// Numeric entry: compose exact_entry beside the gain row — Begin on gain
// tap, host parse "±dB", submit delivers the gain write (UIW199/200).
