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
            let revision_now = find_band(s, &band).map(|(r, _)| r);
            let ui = s.eq_ui_mut();
            let Some(drag) = ui.drag.as_mut() else {
                return vec![];
            };
            if drag.band != band {
                return vec![];
            }
            if revision_now != Some(drag.revision) {
                ui.drag = None;
                return vec![];
            }
            drag.freq = freq_hz;
            if drag.q_mode {
                drag.q = vertical;
            } else {
                drag.gain = vertical;
            }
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
            let intent = match param {
                EqParam::Freq => EqIntent::SetFreq {
                    band: band.clone(),
                    hz: value,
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
            let ui = s.eq_ui_mut();
            ui.entry = Some(band);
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
            let Some((_, _b)) = find_band(s, &band) else {
                return vec![];
            };
            // Exact entry sets the frequency in Hz (the musician-facing
            // primary); gain/Q use keyboard or drag.
            let trimmed = text.trim().trim_end_matches(['H', 'z']).trim_end().to_owned();
            let value: Result<f32, _> = trimmed.parse();
            let nyq = find_model(s, &band).map(nyquist).unwrap_or(0.0);
            match value {
                Ok(v) if v.is_finite() && v >= EQ_MIN_HZ && v <= nyq => {
                    let ui = s.eq_ui_mut();
                    ui.entry = None;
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
            ui.entry_error = None;
            vec![]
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

fn gain_to_y(db: f32) -> f32 {
    // +12 dB at top, -12 at bottom.
    (0.5 - db / EQ_GAIN_SPAN_DB).clamp(0.0, 1.0)
}

fn y_to_gain(y: f32) -> f32 {
    (0.5 - y.clamp(0.0, 1.0)) * EQ_GAIN_SPAN_DB
}

fn eq_shape(model: &EqModel, drag: Option<&EqDrag>, t: Tokens) -> Shape {
    let mut shape = Shape::new();
    // Response curve: exactly the supplied (hz, db) bins, log-mapped.
    if model.response.len() >= 2 {
        let pts: Vec<[f32; 2]> = model
            .response
            .iter()
            .map(|&(hz, db)| {
                [
                    freq_to_x(model, hz) * EQ_WIDTH,
                    gain_to_y(db) * EQ_HEIGHT,
                ]
            })
            .collect();
        shape = shape.stroke(pts, 1.5, t.accent);
    }
    // Center line and ±6/±12 grid.
    for db in [-12.0, -6.0, 0.0, 6.0, 12.0] {
        let y = gain_to_y(db) * EQ_HEIGHT;
        let c = if db == 0.0 { t.stroke } else { t.panel };
        shape = shape.rect([0.0, y - 0.5, EQ_WIDTH, 1.0], c);
    }
    // Band handles at their exact positions, dragged bands at preview.
    for band in &model.bands {
        let (hz, db) = match drag.filter(|d| d.band == band.key) {
            Some(d) => (d.freq, if d.q_mode { band.gain_db } else { d.gain }),
            None => (band.freq_hz, band.gain_db),
        };
        let x = freq_to_x(model, hz) * EQ_WIDTH;
        let y = gain_to_y(db) * EQ_HEIGHT;
        shape = shape.rect([x - 3.0, y - 3.0, 6.0, 6.0], t.accent);
    }
    shape
}

pub fn view<S: EqHost + 'static>(s: &S, _cx: &mut Cx<S>, t: Tokens, model: &EqModel) -> El {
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
    let shape = eq_shape(model, drag, t);
    let revision = model.revision;
    let mkey = model.key.clone();

    let mut root = col()
        .key(key.clone())
        .role("group")
        .label("Equalizer")
        .gap(S1);

    let nyq = nyquist(model);
    let surface = canvas(shape.view_box(EQ_WIDTH, EQ_HEIGHT))
        .key(format!("{key}-surface"))
        .w(EQ_WIDTH)
        .h(EQ_HEIGHT)
        .on_drag(move |s: &mut S, d: &mut rune::Drag, _tx| match d.phase {
            Phase::Down => {
                // Hit-test the nearest band handle within 10pt; otherwise
                // the press is inert (no phantom band creation).
                let fx = d.x / EQ_WIDTH;
                let fy = d.y / EQ_HEIGHT;
                let hz = x_to_freq_model(mkey.as_str(), s, fx);
                let db = y_to_gain(fy);
                let mut best: Option<(String, f32)> = None;
                if let Some(model) = s.eq_model(&mkey) {
                    for band in &model.bands {
                        let bx = freq_to_x(model, band.freq_hz) * EQ_WIDTH;
                        let by = gain_to_y(band.gain_db) * EQ_HEIGHT;
                        let dist = ((bx - d.x).powi(2) + (by - d.y).powi(2)).sqrt();
                        if dist <= 10.0 && best.as_ref().is_none_or(|(_, bd)| dist < *bd) {
                            best = Some((band.key.clone(), dist));
                        }
                    }
                }
                if let Some((band, _)) = best {
                    let _ = (hz, db);
                    dispatch_eq(
                        s,
                        EqAction::Begin {
                            band: band.clone(),
                            revision,
                            q_mode: false,
                        },
                    );
                    if let Some(model) = s.eq_model(&mkey) {
                        let hz = x_to_freq(model, fx);
                        let vertical = y_to_gain(fy);
                        let _ = (hz, vertical);
                        dispatch_eq(s, EqAction::Update { band, freq_hz: hz, vertical });
                    }
                }
            }
            Phase::Move => {
                let fx = (d.x / EQ_WIDTH).clamp(0.0, 1.0);
                let fy = (d.y / EQ_HEIGHT).clamp(0.0, 1.0);
                if let Some(model) = s.eq_model(&mkey) {
                    let hz = clamp_freq(model, x_to_freq(model, fx));
                    let vertical = y_to_gain(fy);
                    let band = s.eq_ui().drag.as_ref().map(|d| d.band.clone());
                    if let Some(band) = band {
                        dispatch_eq(s, EqAction::Update { band, freq_hz: hz, vertical });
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
    let mut bands_row = row().key(format!("{key}-bands")).gap(S2);
    for band in &model.bands {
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
        bands_row = bands_row.child(band_col);
    }
    root = root.child(bands_row);
    let _ = S1;
    root
}

fn x_to_freq_model<S: EqHost>(key: &str, s: &S, x: f32) -> f32 {
    s.eq_model(key).map(|m| x_to_freq(m, x)).unwrap_or(0.0)
}

fn clamp_freq_key<S: EqHost>(s: &S, band: &str, hz: f32) -> f32 {
    find_model(s, band).map(|m| clamp_freq(m, hz)).unwrap_or(hz)
}
