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
        // 255: name exactly which channels are latched — never a bare
        // "reset" that could mean either side.
        let channels = match (model.overload_latched[0], model.overload_latched[1]) {
            (true, true) => "left and right",
            (true, false) => "left",
            (false, true) => "right",
            (false, false) => unreachable!(),
        };
        let reset_label = format!("reset {} overload for {}", channels, model.label);
        let keyr = model.key.clone();
        let keyr2 = model.key.clone();
        root = root.child(
            row()
                .key(format!("{key}-clip-reset"))
                .role("button")
                .focusable(true)
                .label(reset_label)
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
                    .label(format!("{} strip gain down 0.1 dB", model.label))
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
                    .label(format!("{} strip gain up 0.1 dB", model.label))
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
                    .label(format!("center {} strip pan", model.label))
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

// ---- UIW229–240 narrow mixer strip meter (48–96pt) ----

/// Narrow passive stereo pair for strips beneath the full-detail width
/// threshold. Passive except for the explicit keyboard/pointer reset intent
/// — no new state models. Truth is five-valued in the same space: missing
/// vs stale vs silence vs clipped vs held, NONE of them relying on color
/// (UIW232): each state carries a distinct text mark.
#[derive(Clone, Debug, PartialEq)]
pub struct NarrowStripModel {
    pub key: String,
    pub label: String,
    pub levels: CueLevels,
    /// Host-supplied held peaks — marks only when supplied (UIW230).
    pub held_peaks: Option<[f32; 2]>,
    pub clipped: [bool; 2],
    /// Optional pre/post tap labels — rendered ONLY for supplied
    /// measurements, never fabricated (UIW231).
    pub tap_label: Option<String>,
    /// Key/source and send summary for narrow mode (UIW238).
    pub source_summary: Option<String>,
    /// Mono/phase caveat — non-color label (fallback).
    pub mono_phase_caveat: bool,
    /// Folded return bank membership, e.g. "RTN A" (fallback).
    pub folded_return: Option<String>,
    pub gain_db: f32,
    pub pan: f32,
    pub enabled: bool,
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NarrowStripAction {
    ResetClip { key: String, revision: u64 },
}

pub trait NarrowStripHost {
    fn narrow_strip_intent(&mut self, _action: NarrowStripAction) {}
}

/// Multi-selection group summary (UIW236/237): mixed values are explicit,
/// never averaged into fabricated means. `values` are the per-strip gains
/// supplied by the host; the group delta intent carries host-supplied
/// bounds and every member clamps individually host-side.
#[derive(Clone, Debug, PartialEq)]
pub enum GroupValue {
    /// All selected strips share exactly this value.
    Uniform(f32),
    /// Values differ — the exact spread is shown, never a fabricated mean.
    Mixed { min: f32, max: f32 },
    /// Selection empty or unsupplied.
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NarrowGroupModel {
    pub key: String,
    pub count: usize,
    pub gain: GroupValue,
    pub pan: GroupValue,
    /// Host-supplied bounds for relative delta intents.
    pub min_db: f32,
    pub max_db: f32,
    pub revision: u64,
}

pub fn narrow<S: NarrowStripHost + 'static>(
    s: &S,
    _cx: &mut Cx<S>,
    t: Tokens,
    model: &NarrowStripModel,
    width: f32,
) -> El {
    let _ = s;
    debug_assert!((48.0..=96.0).contains(&width), "narrow strip is for 48–96pt budgets");
    let key = format!("wui-nst-{}", model.key);
    let revision = model.revision;

    // Five-valued truth — text marks, never color alone (UIW232).
    let (state_mark, levels, live) = match &model.levels {
        CueLevels::Live(lv) => ("live", Some(*lv), true),
        CueLevels::MeasuredSilence => ("silence", Some([0.0, 0.0]), true),
        CueLevels::Unavailable => ("missing", None, false),
        CueLevels::Stale(lv) => ("stale", Some(*lv), false),
    };
    let clipped_any = model.clipped.iter().any(|c| *c);
    let held_any = model.held_peaks.is_some();

    // Accessible combined readout suitable for a channel bank (UIW234).
    let readout = match levels {
        Some([l, r]) => format!(
            "{}: {state_mark}, left {}, right {}{}{}",
            model.label,
            dbfs(l),
            dbfs(r),
            if clipped_any { ", clipped" } else { "" },
            if held_any { ", peak held" } else { "" },
        ),
        None => format!("{}: missing measurement", model.label),
    };

    let mut root = col()
        .key(key.clone())
        .role("meter")
        .w(width)
        .focusable(true)
        .label(readout);

    // Stereo pair bars — vertical, side by side, exact proportional heights.
    if let Some([l, r]) = levels {
        let lane_h = 48.0;
        let lane_w = ((width - 8.0) / 2.0).max(8.0);
        let mut pair = row().key(format!("{key}-pair")).gap(4.0).h(lane_h + 12.0);
        for (ch, v, idx) in [("l", l, 0usize), ("r", r, 1)] {
            let frac = bar_frac(v);
            let fill_h = frac * lane_h;
            let mut lane = col()
                .key(format!("{key}-{ch}"))
                .w(lane_w)
                .h(lane_h)
                .label(format!("{} channel {}%", ch.to_uppercase(), (frac * 100.0).round() as u32));
            if fill_h > 0.0 {
                lane = lane.child(
                    col()
                        .key(format!("{key}-{ch}-fill"))
                        .fill(if live { t.accent } else { t.secondary })
                        .w(lane_w)
                        .h(fill_h)
                        .absolute_frac(0.0, ((lane_h - fill_h) / lane_h).clamp(0.0, 1.0)),
                );
            } else {
                lane = lane.child(col().key(format!("{key}-{ch}-fill")).w(0.0).h(0.0));
            }
            // Held peak mark — exact supplied position (UIW230), a thin
            // full-width line, distinct from the fill itself.
            if let Some(hp) = model.held_peaks.map(|h| h[idx]) {
                let hy = bar_frac(hp).min(1.0);
                lane = lane.child(
                    col()
                        .key(format!("{key}-{ch}-held"))
                        .fill(t.text)
                        .w(lane_w)
                        .h(1.5)
                        .absolute_frac(0.0, (1.0 - hy).clamp(0.0, 1.0)),
                );
            }
            pair = pair.child(lane);
        }
        root = root.child(pair);
    }

    // Non-color state marks — text always (UIW232).
    let mut marks = row().key(format!("{key}-marks")).gap(3.0);
    if state_mark != "live" {
        marks = marks.child(
            text(state_mark.to_owned())
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-state")),
        );
    }
    if clipped_any {
        marks = marks.child(
            text("CLIP".to_owned())
                .font(CAPTION)
                .color(t.danger)
                .key(format!("{key}-clipmark")),
        );
    }
    if held_any {
        marks = marks.child(
            text("H".to_owned())
                .font(CAPTION)
                .color(t.secondary)
                .label("peak hold active".to_owned())
                .key(format!("{key}-holdmark")),
        );
    }
    if model.mono_phase_caveat {
        marks = marks.child(
            text("mono/phase".to_owned())
                .font(CAPTION)
                .color(t.danger)
                .key(format!("{key}-monophase")),
        );
    }
    if let Some(rtn) = &model.folded_return {
        marks = marks.child(
            text(format!("↩{rtn}"))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-return")),
        );
    }
    root = root.child(marks);

    // Optional pre/post tap label — only for supplied measurements (UIW231).
    if let Some(tap) = &model.tap_label {
        if levels.is_some() {
            root = root.child(
                text(tap.clone())
                    .font(CAPTION)
                    .color(t.secondary)
                    .key(format!("{key}-tap")),
            );
        }
    }
    // Key/source + send summary in narrow mode (UIW238).
    if let Some(src) = &model.source_summary {
        root = root.child(
            text(src.clone())
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-source")),
        );
    }

    // Keyboard + pointer reset intent — coexists with selection focus:
    // the reset is on a distinct child control so focusing the strip for
    // selection never triggers it and vice versa (UIW233).
    if clipped_any && model.enabled {
        let keyr = model.key.clone();
        let keyr2 = model.key.clone();
        let nchannels = match (model.clipped[0], model.clipped[1]) {
            (true, true) => "left and right",
            (true, false) => "left",
            (false, true) => "right",
            (false, false) => unreachable!(),
        };
        root = root.child(
            row()
                .key(format!("{key}-reset"))
                .role("button")
                .focusable(true)
                .label(format!("reset {nchannels} clip for {}", model.label))
                .child(text("rst".to_owned()).font(CAPTION).color(t.danger))
                .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                    s.narrow_strip_intent(NarrowStripAction::ResetClip { key: keyr.clone(), revision });
                })
                .on_key(move |s: &mut S, ev, _tx| {
                    if ev.key == Key::Enter {
                        s.narrow_strip_intent(NarrowStripAction::ResetClip { key: keyr2.clone(), revision });
                        true
                    } else {
                        false
                    }
                }),
        );
    }
    root
}

/// Group summary view — mixed values explicit, never averaged (UIW236).
pub fn group_view<S>(s: &S, _cx: &mut Cx<S>, t: Tokens, model: &NarrowGroupModel, width: f32) -> El
where
    S: NarrowStripHost + 'static,
{
    let _ = s;
    let key = format!("wui-ngr-{}", model.key);
    let fmt = |v: &GroupValue, unit: &str| -> String {
        match v {
            GroupValue::Uniform(x) => format!("{x:+.1}{unit}"),
            GroupValue::Mixed { min, max } => format!("mixed {min:+.1}…{max:+.1}{unit}"),
            GroupValue::None => "—".to_owned(),
        }
    };
    col()
        .key(key.clone())
        .w(width)
        .role("group")
        .label(format!("{} strips selected", model.count))
        .child(
            text(format!("{} strips · gain {} · pan {}", model.count, fmt(&model.gain, " dB"), fmt(&model.pan, "%")))
                .font(CAPTION)
                .color(t.text)
                .key(format!("{key}-summary")),
        )
        .child(
            text(format!("bounds {:+.1}…{:+.1} dB", model.min_db, model.max_db))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-bounds")),
        )
}

// Measured adapter example (UIW240) — Studio Mixer narrow strips:
//
//   narrow(s, cx, tokens, &NarrowStripModel {
//       key: format!("nst-{track}"), label: track.name.clone(),
//       levels: meter_truth(track),           // same four-valued CueLevels
//       held_peaks: track.held,               // None when hold unsupplied
//       clipped: track.clip_latched,
//       tap_label: track.tap.map(|t| t.name()), // pre/post, only when measured
//       source_summary: Some(format!("{} · {} sends", src, n)),
//       mono_phase_caveat: track.mono_phase_issue(),
//       folded_return: track.folded_return_name(),
//       enabled: track.armed, revision: track.revision,
//   }, 64.0)  // 48/64/96 budgets; 100/125/150% scale-safe — all geometry in
//   // points, proportional heights, no bitmap assets. 1080p: the narrow
//   // strip is 64pt wide × ~84pt tall — a 24-wide bank fits in 1920×1080.
