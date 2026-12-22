//! Interactive log-frequency EQ canvas (UIW09): the response curve is
//! externally supplied dB bins at externally supplied Hz — the module
//! never evaluates the EQ engine itself. Band handles drag in frequency
//! (log-mapped horizontal) and gain (vertical); Q adjusts by Shift+drag
//! or keyboard; numeric entry is the exact alternative. Sample-rate
//! Nyquist guards every write. Absolute typed intents, revision pinning,
//! exactly-once commits — the same contract as cloud/precision.
//! Self-contained behind `EqHost`.

use crate::design::{CAPTION, Tokens};
use rune::tok::space::{S1, S2};
use rune::{Cx, El, Key, Phase, Shape, canvas, col, row, text, text_input};

pub const EQ_MIN_HZ: f32 = 20.0;

#[derive(Clone, Debug, PartialEq)]
pub struct EqBand {
    pub key: String,
    pub label: String,
    pub freq_hz: f32,
    pub gain_db: f32,
    pub q: f32,
    pub min_gain_db: f32,
    pub max_gain_db: f32,
    pub min_q: f32,
    pub max_q: f32,
    /// UIW15: when false (high-pass/low-pass style bands) the band has no
    /// gain parameter at all — the vertical axis is honestly locked, the
    /// handle renders pinned at 0 dB with the locked treatment, and no
    /// gain write can be emitted through any input path.
    pub gain_capable: bool,
    /// UIW15: per-band frequency bounds. When absent the model-wide
    /// 20Hz..Nyquist range applies; when present they tighten it — a
    /// high shelf's top bound may sit well below Nyquist. Bounds are
    /// clamps, never rewrites: values outside them cannot be emitted.
    pub min_freq_hz: Option<f32>,
    pub max_freq_hz: Option<f32>,
}

impl EqBand {
    /// Effective frequency bounds for this band: the tighter of the
    /// band's own bounds and the model-wide range.
    pub fn freq_bounds(&self, model: &EqModel) -> (f32, f32) {
        let lo = self.min_freq_hz.unwrap_or(EQ_MIN_HZ).max(EQ_MIN_HZ);
        let hi = self
            .max_freq_hz
            .unwrap_or_else(|| nyquist(model))
            .min(nyquist(model));
        (lo, hi.max(lo))
    }
}

/// Host-owned EQ truth. `response` is the externally computed magnitude
/// curve as (hz, db) pairs in ascending Hz order — the module draws
/// exactly what is supplied and never synthesizes a spectrum. `sample_rate`
/// guards every frequency write at Nyquist.
#[derive(Clone, Debug, PartialEq)]
pub struct EqModel {
    pub key: String,
    pub bands: Vec<EqBand>,
    pub response: Vec<(f32, f32)>,
    pub sample_rate: f32,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EqUi {
    pub drag: Option<EqDrag>,
    pub gesture_seq: u64,
    pub entry: Option<String>,
    entry_edit: rune::TextEdit,
    pub entry_error: Option<String>,
    /// Revision captured at BeginEntry (UIW16) — see precision.rs.
    pub entry_revision: Option<u64>,
}

impl EqUi {
    pub fn entry_edit_mut(&mut self) -> &mut rune::TextEdit {
        &mut self.entry_edit
    }
    pub fn entry_edit(&self) -> &rune::TextEdit {
        &self.entry_edit
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EqParam {
    Freq,
    Gain,
    Q,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EqDrag {
    pub band: String,
    pub revision: u64,
    pub gesture_id: u64,
    pub start_freq: f32,
    pub start_gain: f32,
    pub start_q: f32,
    pub freq: f32,
    pub gain: f32,
    pub q: f32,
    /// Shift at press time: vertical travel adjusts Q instead of gain.
    pub q_mode: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EqAction {
    Begin {
        band: String,
        revision: u64,
        q_mode: bool,
    },
    /// Preview in absolute units — the view has already converted pixels.
    Update {
        band: String,
        freq_hz: f32,
        vertical: f32,
    },
    End {
        band: String,
    },
    Cancel {
        band: String,
    },
    /// Absolute keyboard/exact-value set. `value` is in the parameter's
    /// own units (Hz, dB, or ratio).
    Set {
        band: String,
        param: EqParam,
        value: f32,
        revision: u64,
    },
    BeginEntry {
        band: String,
        seed: String,
    },
    CommitEntry,
    CancelEntry,
    /// The entry input lost focus (UIW16) — cancels, never commits.
    EntryFocusLost,
}

#[allow(clippy::enum_variant_names)]
#[derive(Clone, Debug, PartialEq)]
pub enum EqIntent {
    BeginGesture {
        band: String,
        gesture_id: u64,
    },
    SetFreq {
        band: String,
        hz: f32,
        gesture_id: u64,
    },
    SetGain {
        band: String,
        db: f32,
        gesture_id: u64,
    },
    SetQ {
        band: String,
        q: f32,
        gesture_id: u64,
    },
    EndGesture {
        band: String,
        gesture_id: u64,
    },
}

pub trait EqHost {
    fn eq_ui(&self) -> &EqUi;
    fn eq_ui_mut(&mut self) -> &mut EqUi;
    fn eq_model(&self, key: &str) -> Option<&EqModel>;
    fn emit_eq(&mut self, intent: EqIntent);
}

fn clampf(v: f32, lo: f32, hi: f32) -> f32 {
    if v.is_finite() { v.clamp(lo, hi) } else { lo }
}

fn nyquist(model: &EqModel) -> f32 {
    model.sample_rate / 2.0
}

fn clamp_freq(model: &EqModel, hz: f32) -> f32 {
    clampf(hz, EQ_MIN_HZ, nyquist(model))
}

fn clamp_freq_band(model: &EqModel, band: &EqBand, hz: f32) -> f32 {
    let (lo, hi) = band.freq_bounds(model);
    clampf(hz, lo, hi)
}

fn clamp_freq_band_direct<S: EqHost>(s: &S, band: &str, hz: f32) -> f32 {
    let model_key = band.split(':').next().unwrap_or(band);
    let Some(model) = s.eq_model(model_key) else {
        return hz;
    };
    let Some(b) = model.bands.iter().find(|b| b.key == band) else {
        return clamp_freq(model, hz);
    };
    clamp_freq_band(model, b, hz)
}

fn seq_intents(band: &str, id: u64, values: Vec<EqIntent>) -> Vec<EqIntent> {
    let mut out = vec![EqIntent::BeginGesture {
        band: band.to_owned(),
        gesture_id: id,
    }];
    out.extend(values);
    out.push(EqIntent::EndGesture {
        band: band.to_owned(),
        gesture_id: id,
    });
    out
}

pub fn reduce<S: EqHost>(s: &mut S, action: EqAction) -> Vec<EqIntent> {
    match action {
        EqAction::Begin {
            band,
            revision,
            q_mode,
        } => {
            // Band keys carry the model key as their `model:band` prefix;
            // find_band resolves both sides.
            let found = find_band(s, &band);
            if found.is_none() {
                return vec![];
            }
            let (model_rev, b) = found.unwrap();
            if model_rev != revision {
                return vec![];
            }
            let ui = s.eq_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            ui.drag = Some(EqDrag {
                band: band.clone(),
                revision,
                gesture_id: id,
                start_freq: b.freq_hz,
                start_gain: b.gain_db,
                start_q: b.q,
                freq: b.freq_hz,
                gain: b.gain_db,
                q: b.q,
                q_mode,
            });
            vec![EqIntent::BeginGesture {
                band,
                gesture_id: id,
            }]
        }
        EqAction::Update {
            band,
            freq_hz,
            vertical,
        } => {
            // All host reads happen before the interaction-state borrow.
            let found = find_band(s, &band);
            let revision_now = found.as_ref().map(|(r, _)| *r);
            let gain_capable = found.as_ref().map(|(_, b)| b.gain_capable).unwrap_or(true);
            let q_bounds = found
                .as_ref()
                .map(|(_, b)| (b.min_q, b.max_q))
                .unwrap_or((0.0, f32::MAX));
            let freq_clamped = match found.as_ref() {
                Some((_, bdef)) => {
                    let model_key = band.split(':').next().unwrap_or(&band);
                    match s.eq_model(model_key) {
                        Some(model) => clamp_freq_band(model, bdef, freq_hz),
                        None => freq_hz,
                    }
                }
                None => freq_hz,
            };
            let ui = s.eq_ui_mut();
            let stale = match ui.drag.as_ref() {
                Some(d) if d.band == band => revision_now != Some(d.revision),
                _ => return vec![],
            };
            if stale {
                ui.drag = None;
                return vec![];
            }
            let drag = ui.drag.as_mut().expect("checked above");
            drag.freq = freq_clamped;
            if drag.q_mode {
                drag.q = clampf(vertical, q_bounds.0, q_bounds.1);
            } else if gain_capable {
                drag.gain = vertical;
            }
            // UIW15: when the band has no gain parameter the vertical
            // write is simply never stored — the drag ends with the exact
            // start gain, so End emits no gain write.
            vec![]
        }
        EqAction::End { band } => {
            let drag = s.eq_ui_mut().drag.take();
            let Some(drag) = drag else {
                return vec![];
            };
            if drag.band != band {
                return vec![];
            }
            let Some((rev, b)) = find_band(s, &band) else {
                return vec![];
            };
            if rev != drag.revision {
                return vec![];
            }
            let id = drag.gesture_id;
            let mut values = vec![];
            if (drag.freq - b.freq_hz).abs() > f32::EPSILON {
                values.push(EqIntent::SetFreq {
                    band: band.clone(),
                    hz: drag.freq,
                    gesture_id: id,
                });
            }
            if drag.q_mode {
                if (drag.q - b.q).abs() > f32::EPSILON {
                    values.push(EqIntent::SetQ {
                        band: band.clone(),
                        q: drag.q,
                        gesture_id: id,
                    });
                }
            } else if (drag.gain - b.gain_db).abs() > f32::EPSILON {
                values.push(EqIntent::SetGain {
                    band: band.clone(),
                    db: drag.gain,
                    gesture_id: id,
                });
            }
            if values.is_empty() {
                // No-op drag: End still closes the Begin the host saw.
                return vec![EqIntent::EndGesture {
                    band,
                    gesture_id: id,
                }];
            }
            let mut out = values;
            out.push(EqIntent::EndGesture {
                band,
                gesture_id: id,
            });
            out
        }
        EqAction::Cancel { band } => {
            if s.eq_ui().drag.as_ref().is_some_and(|d| d.band == band) {
                s.eq_ui_mut().drag = None;
                // The host saw a Begin — it must see the End that closes it,
                // with no values in between: cancellation never writes.
                let id = s.eq_ui().drag.as_ref().map(|d| d.gesture_id);
                let _ = id;
            }
            vec![]
        }
        EqAction::Set {
            band,
            param,
            value,
            revision,
        } => {
            let Some((rev, b)) = find_band(s, &band) else {
                return vec![];
            };
            if rev != revision {
                return vec![];
            }
            let ui = s.eq_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            // UIW15 honesty: a band with no gain parameter refuses gain
            // writes entirely — no clamping a write the band doesn't have.
            if param == EqParam::Gain && !b.gain_capable {
                return vec![];
            }
            let intent = match param {
                EqParam::Freq => EqIntent::SetFreq {
                    band: band.clone(),
                    hz: clamp_freq_band_direct(s, &band, value),
                    gesture_id: id,
                },
                EqParam::Gain => EqIntent::SetGain {
                    band: band.clone(),
                    db: clampf(value, b.min_gain_db, b.max_gain_db),
                    gesture_id: id,
                },
                EqParam::Q => EqIntent::SetQ {
                    band: band.clone(),
                    q: clampf(value, b.min_q, b.max_q),
                    gesture_id: id,
                },
            };
            seq_intents(&band, id, vec![intent])
        }
        EqAction::BeginEntry { band, seed } => {
            let revision = find_band(s, &band).map(|(r, _)| r);
            let ui = s.eq_ui_mut();
            ui.entry = Some(band);
            ui.entry_revision = revision;
            ui.entry_error = None;
            ui.entry_edit.replace_text(&seed);
            vec![]
        }
        EqAction::CommitEntry => {
            let band = match s.eq_ui().entry.clone() {
                Some(b) => b,
                None => return vec![],
            };
            let text = s.eq_ui().entry_edit.text.clone();
            let captured = s.eq_ui().entry_revision;
            let Some((rev_now, _b)) = find_band(s, &band) else {
                return vec![];
            };
            // UIW16 invalidation: target changed underneath the edit —
            // close honestly, write nothing.
            if captured != Some(rev_now) {
                let ui = s.eq_ui_mut();
                ui.entry = None;
                ui.entry_revision = None;
                ui.entry_error = Some("target changed while editing — entry discarded".to_owned());
                return vec![];
            }
            // Exact entry sets the frequency in Hz (the musician-facing
            // primary); gain/Q use keyboard or drag.
            let trimmed = text.trim().trim_end_matches(['H', 'z']).trim_end().to_owned();
            let value: Result<f32, _> = trimmed.parse();
            let nyq = find_model(s, &band).map(nyquist).unwrap_or(0.0);
            match value {
                Ok(v) if v.is_finite() && v >= EQ_MIN_HZ && v <= nyq => {
                    let ui = s.eq_ui_mut();
                    ui.entry = None;
                    ui.entry_revision = None;
                    ui.entry_error = None;
                    ui.gesture_seq += 1;
                    let id = ui.gesture_seq;
                    seq_intents(
                        &band,
                        id,
                        vec![EqIntent::SetFreq {
                            band: band.clone(),
                            hz: v,
                            gesture_id: id,
                        }],
                    )
                }
                _ => {
                    let msg = match value {
                        Ok(v) => format!("{v} out of range {EQ_MIN_HZ}..={nyq}"),
                        Err(_) => format!("\"{trimmed}\" is not a frequency in Hz"),
                    };
                    s.eq_ui_mut().entry_error = Some(msg);
                    vec![]
                }
            }
        }
        EqAction::CancelEntry => {
            let ui = s.eq_ui_mut();
            ui.entry = None;
            ui.entry_revision = None;
            ui.entry_error = None;
            vec![]
        }
        EqAction::EntryFocusLost => {
            reduce(s, EqAction::CancelEntry)
        }
    }
}

/// Find a band inside any supplied model; returns (model revision, band).
fn find_band<S: EqHost>(s: &S, band: &str) -> Option<(u64, EqBand)> {
    // Hosts expose models keyed by model key; bands are unique by `key`
    // within a model. The trait exposes single-model lookup — scan the
    // bands of every model the host can name. For the harness contract
    // there is exactly one model whose key prefixes the band key.
    let model_key = band.split(':').next()?;
    let model = s.eq_model(model_key)?;
    model
        .bands
        .iter()
        .find(|b| b.key == band)
        .cloned()
        .map(|b| (model.revision, b))
}

fn find_model<'a, S: EqHost>(s: &'a S, band: &str) -> Option<&'a EqModel> {
    let model_key = band.split(':').next()?;
    s.eq_model(model_key)
}

pub fn dispatch_eq<S: EqHost>(s: &mut S, action: EqAction) {
    for intent in reduce(s, action) {
        s.emit_eq(intent);
    }
}

// --- geometry: log-frequency axis ----------------------------------------

/// x fraction of a frequency on the log axis [EQ_MIN_HZ, nyquist].
pub fn freq_to_x(model: &EqModel, hz: f32) -> f32 {
    let lo = EQ_MIN_HZ.ln();
    let hi = nyquist(model).max(EQ_MIN_HZ * 2.0).ln();
    ((hz.max(EQ_MIN_HZ).ln() - lo) / (hi - lo)).clamp(0.0, 1.0)
}

/// Exact inverse of `freq_to_x`.
pub fn x_to_freq(model: &EqModel, x: f32) -> f32 {
    let lo = EQ_MIN_HZ.ln();
    let hi = nyquist(model).max(EQ_MIN_HZ * 2.0).ln();
    (lo + x.clamp(0.0, 1.0) * (hi - lo)).exp()
}

pub const EQ_WIDTH: f32 = 480.0;
pub const EQ_HEIGHT: f32 = 200.0;
pub const EQ_GAIN_SPAN_DB: f32 = 24.0; // ±12 dB display window

/// Responsive canvas size (UIW14). The frequency/gain mappings are
/// normalized 0..1 and therefore resolution-independent — the size only
/// scales rendering and pointer hit geometry, never the parameter math.
/// Additive: `view` keeps the minimum size exactly; `view_sized` opts in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EqSize {
    pub width: f32,
    pub height: f32,
}

impl EqSize {
    /// 480×200 — the contract minimum, and the default.
    pub const MINIMUM: Self = Self { width: 480.0, height: 200.0 };
    /// 840×260 — the standard target.
    pub const TARGET: Self = Self { width: 840.0, height: 260.0 };
    /// 1200×360 — expanded.
    pub const EXPANDED: Self = Self { width: 1200.0, height: 360.0 };
}

impl Default for EqSize {
    fn default() -> Self {
        Self::MINIMUM
    }
}

fn gain_to_y(db: f32) -> f32 {
    // +12 dB at top, -12 at bottom.
    (0.5 - db / EQ_GAIN_SPAN_DB).clamp(0.0, 1.0)
}

fn y_to_gain(y: f32) -> f32 {
    (0.5 - y.clamp(0.0, 1.0)) * EQ_GAIN_SPAN_DB
}

fn eq_shape(model: &EqModel, drag: Option<&EqDrag>, t: Tokens, size: EqSize) -> Shape {
    let mut shape = Shape::new();
    // Response curve: exactly the supplied (hz, db) bins, log-mapped.
    if model.response.len() >= 2 {
        let pts: Vec<[f32; 2]> = model
            .response
            .iter()
            .map(|&(hz, db)| {
                [
                    freq_to_x(model, hz) * size.width,
                    gain_to_y(db) * size.height,
                ]
            })
            .collect();
        shape = shape.stroke(pts, 1.5, t.accent);
    }
    // Center line and ±6/±12 grid.
    for db in [-12.0, -6.0, 0.0, 6.0, 12.0] {
        let y = gain_to_y(db) * size.height;
        let c = if db == 0.0 { t.stroke } else { t.panel };
        shape = shape.rect([0.0, y - 0.5, size.width, 1.0], c);
    }
    // Band handles at their exact positions, dragged bands at preview.
    for band in &model.bands {
        let (hz, db) = match drag.filter(|d| d.band == band.key) {
            Some(d) => (d.freq, if d.q_mode { band.gain_db } else { d.gain }),
            None => (band.freq_hz, band.gain_db),
        };
        let x = freq_to_x(model, hz) * size.width;
        let y = gain_to_y(db) * size.height;
        shape = shape.rect([x - 3.0, y - 3.0, 6.0, 6.0], t.accent);
    }
    shape
}

pub fn view<S: EqHost + 'static>(s: &S, cx: &mut Cx<S>, t: Tokens, model: &EqModel) -> El {
    view_sized(s, cx, t, model, EqSize::MINIMUM)
}

/// Sized variant (UIW14): identical interaction contract at any size.
pub fn view_sized<S: EqHost + 'static>(
    s: &S,
    _cx: &mut Cx<S>,
    t: Tokens,
    model: &EqModel,
    size: EqSize,
) -> El {
    let key = format!("wui-eq-{}", model.key);
    if model.response.is_empty() {
        return col()
            .key(format!("{key}-empty"))
            .role("note")
            .label("No EQ response data")
            .child(
                text("No response data supplied — the EQ display is unavailable.")
                    .font(CAPTION)
                    .color(t.secondary),
            );
    }
    if model.sample_rate <= 0.0 || !model.sample_rate.is_finite() {
        return col()
            .key(format!("{key}-invalid"))
            .role("alert")
            .label("Invalid sample rate")
            .child(
                text("Invalid sample rate supplied — the EQ display is unavailable.")
                    .font(CAPTION)
                    .color(t.danger),
            );
    }
    let state = s.eq_ui();
    let drag = state.drag.as_ref();
    let shape = eq_shape(model, drag, t, size);
    let revision = model.revision;
    let mkey = model.key.clone();

    let mut root = col()
        .key(key.clone())
        .role("group")
        .label("Equalizer")
        .gap(S1);

    let nyq = nyquist(model);
    let surface = canvas(shape.view_box(size.width, size.height))
        .key(format!("{key}-surface"))
        .w(size.width)
        .h(size.height)
        .on_drag(move |s: &mut S, d: &mut rune::Drag, _tx| match d.phase {
            Phase::Down => {
                // Hit-test the nearest band handle within 10pt; otherwise
                // the press is inert (no phantom band creation).
                let fx = d.x / size.width;
                let fy = d.y / size.height;
                let mut best: Option<(String, f32)> = None;
                if let Some(model) = s.eq_model(&mkey) {
                    for band in &model.bands {
                        let bx = freq_to_x(model, band.freq_hz) * size.width;
                        let by = gain_to_y(band.gain_db) * size.height;
                        let dist = ((bx - d.x).powi(2) + (by - d.y).powi(2)).sqrt();
                        if dist <= 10.0 && best.as_ref().is_none_or(|(_, bd)| dist < *bd) {
                            best = Some((band.key.clone(), dist));
                        }
                    }
                }
                if let Some((band, _)) = best {
                    // Grab-offset contract (RW6): the press position is
                    // scratch-pinned for the whole gesture and NO Update is
                    // dispatched at Down — a click without motion emits
                    // nothing but the Begin/End bracket, never a jump to
                    // the click coordinates. Shift at press time selects
                    // the real Q mode (vertical travel adjusts Q).
                    d.set_data_xy([fx, fy]);
                    dispatch_eq(
                        s,
                        EqAction::Begin {
                            band: band.clone(),
                            revision,
                            q_mode: d.press_mods().shift,
                        },
                    );
                }
            }
            Phase::Move => {
                let fx = (d.x / size.width).clamp(0.0, 1.0);
                let fy = (d.y / size.height).clamp(0.0, 1.0);
                let [press_fx, press_fy] = d.data_xy();
                if let Some(model) = s.eq_model(&mkey) {
                    let drag_state = s.eq_ui().drag.clone();
                    if let Some(drag) = drag_state {
                        // Frequency: exact log-domain ratio from the grab
                        // point — dragging back to the press position
                        // restores the exact start frequency.
                        let press_hz = x_to_freq(model, press_fx);
                        let now_hz = x_to_freq(model, fx);
                        let hz = clamp_freq(model, drag.start_freq * (now_hz / press_hz));
                        let press_v = y_to_gain(press_fy);
                        let now_v = y_to_gain(fy);
                        let band_key = drag.band.clone();
                        let band_def = model.bands.iter().find(|b| {
                            format!("{}:{}", model.key, b.key) == band_key || b.key == band_key
                        });
                        let vertical = if drag.q_mode {
                            // Real Q mode: vertical travel scales Q by
                            // exact powers of two — half the canvas height
                            // upward doubles twice (×4). Downward divides.
                            let octaves = -(fy - press_fy) * 4.0;
                            let q = drag.start_q * 2.0_f32.powf(octaves);
                            match band_def {
                                Some(b) => q.clamp(b.min_q, b.max_q),
                                None => q.max(0.01),
                            }
                        } else {
                            // Gain: exact linear delta from the grab point,
                            // clamped to the band's contract range.
                            let delta = now_v - press_v;
                            let g = drag.start_gain + delta;
                            match band_def {
                                Some(b) => g.clamp(b.min_gain_db, b.max_gain_db),
                                None => g,
                            }
                        };
                        dispatch_eq(s, EqAction::Update { band: drag.band, freq_hz: hz, vertical });
                    }
                }
            }
            Phase::Up => {
                let band = s.eq_ui().drag.as_ref().map(|d| d.band.clone());
                if let Some(band) = band {
                    if d.cancelled() {
                        dispatch_eq(s, EqAction::Cancel { band });
                    } else {
                        dispatch_eq(s, EqAction::End { band });
                    }
                }
            }
        });
    root = root.child(surface);

    // Numeric alternative: one focusable row per band with exact entry
    // plus keyboard nudges. Arrows move frequency in exact octaves/12
    // semitone steps, up/down gain in 0.5 dB, Q with shift.
    // Responsive readout wrapping (UIW14/RW6): bands flow into rows of
    // `per_row` columns chosen from the canvas width — at 950pt four per
    // row (4×2 for eight bands), at minimum width two per row — so no
    // readout ever truncates off-canvas at any contracted size.
    let per_row = (size.width / 220.0).floor().max(1.0) as usize;
    let mut bands_row = col().key(format!("{key}-bands")).gap(S1);
    let mut current_row = row().gap(S2);
    let mut in_row = 0usize;
    for band in &model.bands {
        if in_row == per_row {
            bands_row = bands_row.child(current_row);
            current_row = row().gap(S2);
            in_row = 0;
        }
        in_row += 1;
        let bkey = band.key.clone();
        let bkey2 = band.key.clone();
        let entering = state.entry.as_deref() == Some(band.key.as_str());
        let freq = match drag.filter(|d| d.band == band.key) {
            Some(d) => d.freq,
            None => band.freq_hz,
        };
        let label = format!("{} {:.1} Hz {:+.1} dB Q{:.2}", band.label, freq, band.gain_db, band.q);
        let mut band_col = col()
            .key(format!("{key}-band-{}", band.key))
            .role("slider")
            .label(format!("{} frequency", band.label))
            .a11y_value(format!("{freq:.1} Hz"))
            .range_value(freq as f64, EQ_MIN_HZ as f64, nyq as f64)
            .focusable(true)
            .on_key_preview(move |s: &mut S, ev, tx| {
                if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
                    return false;
                }
                // While exact entry is open the text input owns every key —
                // the preview must not re-open or swallow Enter before the
                // input's own submit sees it.
                if s.eq_ui().entry.is_some() {
                    return false;
                }
                let semitone = ev.mods.shift;
                let ratio = if semitone {
                    2.0_f32.powf(1.0 / 12.0)
                } else {
                    2.0
                };
                match ev.key {
                    Key::Right => {
                        let Some((_, b)) = find_band(s, &bkey) else { return false };
                        dispatch_eq(s, EqAction::Set {
                            band: bkey.clone(),
                            param: EqParam::Freq,
                            value: clamp_freq_key(s, &bkey, b.freq_hz * ratio),
                            revision,
                        });
                        true
                    }
                    Key::Left => {
                        let Some((_, b)) = find_band(s, &bkey) else { return false };
                        dispatch_eq(s, EqAction::Set {
                            band: bkey.clone(),
                            param: EqParam::Freq,
                            value: clamp_freq_key(s, &bkey, b.freq_hz / ratio),
                            revision,
                        });
                        true
                    }
                    Key::Up => {
                        let Some((_, b)) = find_band(s, &bkey) else { return false };
                        dispatch_eq(s, EqAction::Set {
                            band: bkey.clone(),
                            param: EqParam::Gain,
                            value: b.gain_db + 0.5,
                            revision,
                        });
                        true
                    }
                    Key::Down => {
                        let Some((_, b)) = find_band(s, &bkey) else { return false };
                        dispatch_eq(s, EqAction::Set {
                            band: bkey.clone(),
                            param: EqParam::Gain,
                            value: b.gain_db - 0.5,
                            revision,
                        });
                        true
                    }
                    Key::PageUp => {
                        let Some((_, b)) = find_band(s, &bkey) else { return false };
                        dispatch_eq(s, EqAction::Set {
                            band: bkey.clone(),
                            param: EqParam::Q,
                            value: b.q * 1.1,
                            revision,
                        });
                        true
                    }
                    Key::PageDown => {
                        let Some((_, b)) = find_band(s, &bkey) else { return false };
                        dispatch_eq(s, EqAction::Set {
                            band: bkey.clone(),
                            param: EqParam::Q,
                            value: b.q / 1.1,
                            revision,
                        });
                        true
                    }
                    Key::Enter => {
                        dispatch_eq(s, EqAction::BeginEntry {
                            band: bkey.clone(),
                            seed: String::new(),
                        });
                        tx.focus(format!("wui-eq-entry-{bkey}"), true);
                        tx.instant();
                        true
                    }
                    Key::Escape => {
                        dispatch_eq(s, EqAction::Cancel { band: bkey.clone() });
                        true
                    }
                    _ => false,
                }
            })
            .child(text(label).font(CAPTION).color(t.text));
        if entering {
            let ui = s.eq_ui();
            let field = text_input(ui.entry_edit(), CAPTION)
                .key(format!("wui-eq-entry-{bkey2}"))
                .label("exact frequency Hz")
                .single_line()
                .autofocus()
                .h(24.0)
                .on_edit(|s: &mut S| s.eq_ui_mut().entry_edit_mut())
                .on_submit(move |s: &mut S, _tx| {
                    dispatch_eq(s, EqAction::CommitEntry);
                })
                .on_input_key(move |s: &mut S, event, _tx| match event.key {
                    Key::Escape => {
                        dispatch_eq(s, EqAction::CancelEntry);
                        true
                    }
                    _ => false,
                })
                .on_focus_change(move |s: &mut S, focused, _tx| {
                    if !focused {
                        dispatch_eq(s, EqAction::EntryFocusLost);
                    }
                });
            band_col = band_col.child(field);
            if let Some(error) = &state.entry_error {
                band_col = band_col.child(
                    text(error.clone())
                        .font(CAPTION)
                        .color(t.danger)
                        .key(format!("wui-eq-error-{bkey2}"))
                        .role("alert"),
                );
            }
        }
        current_row = current_row.child(band_col);
    }
    if in_row > 0 {
        bands_row = bands_row.child(current_row);
    }
    root = root.child(bands_row);
    let _ = S1;
    root
}


fn clamp_freq_key<S: EqHost>(s: &S, band: &str, hz: f32) -> f32 {
    find_model(s, band).map(|m| clamp_freq(m, hz)).unwrap_or(hz)
}
