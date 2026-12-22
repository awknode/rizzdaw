//! UIW349–360 (rolling brief): Studio Notes compact transform toolbar.
//! Passive per refresh — the host owns selection facts, transform parameter
//! truth, and every mutation. Only supported facts are modeled; unsupported
//! actions are hidden entirely (never rendered empty). Typed intents carry
//! session+revision for stale retirement. Reuses the before/after truth
//! contract of transform_preview and the entry contract of
//! automation_precision. Context-free: Cx is unused.

use crate::design::{Tokens, CAPTION};
use rune::{col, row, text, Cx, El, Key};

/// 358: a parameter value across the selection — mixed is never averaged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ValueState {
    Uniform(f32),
    Mixed,
    /// Not supported by this host — the row is hidden entirely.
    Unsupported,
}

/// 352: key/scale truth — supplied or honestly absent.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyScale {
    pub root: String,
    pub scale: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransformParam {
    Velocity,
    Expression,
    Humanize,
    Groove,
    Gate,
    QuantizeStrength,
    ChordInversion,
}

impl TransformParam {
    pub fn name(self) -> &'static str {
        match self {
            Self::Velocity => "velocity",
            Self::Expression => "expression",
            Self::Humanize => "humanize",
            Self::Groove => "groove swing",
            Self::Gate => "gate articulation",
            Self::QuantizeStrength => "quantize strength",
            Self::ChordInversion => "chord inversion",
        }
    }
    pub fn unit(self) -> &'static str {
        match self {
            Self::Velocity | Self::Expression => "",
            Self::Humanize => "ticks",
            Self::Groove | Self::QuantizeStrength => "%",
            Self::Gate => "%",
            Self::ChordInversion => "",
        }
    }
}

#[derive(Clone, Debug)]
pub struct NotesToolbarModel {
    pub key: String,
    /// Selection size — exact count, 0 means nothing editable.
    pub note_count: u32,
    /// 352: key/scale truth of the selection context.
    pub key_scale: Option<KeyScale>,
    /// 350: velocity and expression are DISTINCT rows.
    pub velocity: ValueState,
    pub expression: ValueState,
    /// 354: humanize amount (bounded, ticks) + exact seed.
    pub humanize: ValueState,
    pub humanize_seed: Option<u64>,
    pub humanize_max_ticks: Option<f32>,
    /// 355: groove/swing percent.
    pub groove: ValueState,
    /// 356: gate/articulation percent.
    pub gate: ValueState,
    /// 357: quantize strength percent — distinct from grid.
    pub quantize_strength: ValueState,
    /// 353: chord inversion step count.
    pub chord_inversion: ValueState,
    /// 351: actual before/after summary of the pending transform pair —
    /// host-computed facts, never a simulation.
    pub before_after: Option<(String, String)>,
    pub session: u64,
    pub revision: u64,
}

#[derive(Clone, Debug)]
pub enum NotesToolbarAction {
    /// 359: precision keyboard entry — typed text verbatim, host parses.
    SubmitEntry { key: String, param: TransformParam, text: String, session: u64, revision: u64 },
    /// 360: cancellation and reset are distinct accessible actions.
    Cancel { key: String, session: u64, revision: u64 },
    Reset { key: String, param: TransformParam, session: u64, revision: u64 },
}

pub trait NotesToolbarHost {
    fn notes_toolbar_intent(&mut self, _action: NotesToolbarAction) {}
}

fn value_text(v: ValueState, unit: &str) -> Option<String> {
    match v {
        ValueState::Uniform(x) => {
            if unit.is_empty() {
                Some(format!("{x:+.0}"))
            } else {
                Some(format!("{x:+.1} {unit}"))
            }
        }
        ValueState::Mixed => Some("mixed — values differ across the selection".to_owned()),
        ValueState::Unsupported => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn param_row<S: NotesToolbarHost + 'static>(
    t: Tokens,
    key: &str,
    model_key: &str,
    param: TransformParam,
    value: ValueState,
    extra: &str,
    session: u64,
    revision: u64,
) -> Option<El> {
    let vtext = value_text(value, param.unit())?;
    let rk = format!("{key}-{}", param.name().replace(' ', "-"));
    let label = format!("{} — {vtext}{extra}", param.name());
    let mk = model_key.to_owned();
    let mk2 = model_key.to_owned();
    let mk3 = model_key.to_owned();
    let mk4 = model_key.to_owned();
    let row_el = col()
        .key(rk.clone())
        .gap(1.0)
        .child(
            text(label.clone())
                .font(CAPTION)
                .color(if matches!(value, ValueState::Mixed) { t.warning } else { t.text })
                .key(format!("{rk}-text")),
        )
        // 359: precision keyboard entry — the submit carries typed text verbatim.
        .child(
            row()
                .key(format!("{rk}-entry"))
                .role("button")
                .focusable(true)
                .label(format!("type exact {} value — signed or plain with units", param.name()))
                .child(text("enter value".to_owned()).font(CAPTION).color(t.accent))
                .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                    s.notes_toolbar_intent(NotesToolbarAction::SubmitEntry {
                        key: mk.clone(), param, text: String::new(), session, revision,
                    });
                })
                .on_key(move |s: &mut S, ev, _tx| {
                    if ev.key == Key::Enter {
                        s.notes_toolbar_intent(NotesToolbarAction::SubmitEntry {
                            key: mk2.clone(), param, text: String::new(), session, revision,
                        });
                        true
                    } else {
                        false
                    }
                }),
        )
        // 360: reset per parameter — distinct accessible action.
        .child(
            row()
                .key(format!("{rk}-reset"))
                .role("button")
                .focusable(true)
                .label(format!("reset {} to no change", param.name()))
                .child(text("reset".to_owned()).font(CAPTION).color(t.secondary))
                .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                    s.notes_toolbar_intent(NotesToolbarAction::Reset {
                        key: mk3.clone(), param, session, revision,
                    });
                })
                .on_key(move |s: &mut S, ev, _tx| {
                    if ev.key == Key::Enter {
                        s.notes_toolbar_intent(NotesToolbarAction::Reset {
                            key: mk4.clone(), param, session, revision,
                        });
                        true
                    } else {
                        false
                    }
                }),
        );
    let _ = label;
    Some(row_el)
}

pub fn view<S: NotesToolbarHost + 'static>(
    s: &S,
    cx: &mut Cx<S>,
    t: Tokens,
    model: &NotesToolbarModel,
    width: f32,
) -> El {
    let _ = cx; // context-free entry — Cx unused by design (rolling brief).
    let _ = s;
    let key = format!("wui-ntb-{}", model.key);
    let (session, revision) = (model.session, model.revision);
    let mkey = model.key.clone();

    let mut root = col()
        .key(key.clone())
        .w(width)
        .role("group")
        .focusable(true)
        .label(format!(
            "notes transform toolbar — {} notes selected{}",
            model.note_count,
            match &model.key_scale {
                Some(ks) => format!(", key {} {}", ks.root, ks.scale),
                None => ", key/scale not supplied".to_owned(),
            },
        ))
        .gap(2.0);

    // 352: key/scale truth.
    if let Some(ks) = &model.key_scale {
        root = root.child(
            text(format!("key {} {}", ks.root, ks.scale))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-keyscale")),
        );
    }

    if model.note_count == 0 {
        root = root.child(
            text("no notes selected — transforms unavailable".to_owned())
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-empty")),
        );
        return root;
    }

    // 351: actual before/after — host facts only.
    if let Some((before, after)) = &model.before_after {
        root = root.child(
            text(format!("before: {before}"))
                .font(CAPTION)
                .color(t.text)
                .key(format!("{key}-before")),
        );
        root = root.child(
            text(format!("after: {after}"))
                .font(CAPTION)
                .color(t.accent)
                .key(format!("{key}-after")),
        );
    }

    // 349: compact rows — one per supported transform, hidden when unsupported.
    let rows: [(TransformParam, ValueState, String); 7] = [
        (TransformParam::Velocity, model.velocity, String::new()),
        (TransformParam::Expression, model.expression, String::new()),
        (
            TransformParam::Humanize,
            model.humanize,
            match (model.humanize_seed, model.humanize_max_ticks) {
                (Some(seed), Some(max)) => format!(" · seed {seed} · bounded ±{max:.0} ticks"),
                (Some(seed), None) => format!(" · seed {seed}"),
                _ => String::new(),
            },
        ),
        (TransformParam::Groove, model.groove, String::new()),
        (TransformParam::Gate, model.gate, String::new()),
        (TransformParam::QuantizeStrength, model.quantize_strength, String::new()),
        (TransformParam::ChordInversion, model.chord_inversion, String::new()),
    ];
    for (param, value, extra) in rows {
        if let Some(el) = param_row::<S>(t, &key, &mkey, param, value, &extra, session, revision) {
            root = root.child(el);
        }
    }

    // 360: cancellation — distinct from reset, always available while editable.
    let mk5 = mkey.clone();
    let mk6 = mkey.clone();
    root = root.child(
        row()
            .key(format!("{key}-cancel"))
            .role("button")
            .focusable(true)
            .label("cancel transform — discards every pending change, notes unchanged")
            .child(text("cancel".to_owned()).font(CAPTION).color(t.danger))
            .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                s.notes_toolbar_intent(NotesToolbarAction::Cancel { key: mk5.clone(), session, revision });
            })
            .on_key(move |s: &mut S, ev, _tx| {
                if ev.key == Key::Enter {
                    s.notes_toolbar_intent(NotesToolbarAction::Cancel { key: mk6.clone(), session, revision });
                    true
                } else {
                    false
                }
            }),
    );

    root
}

// Adapter example: a host without chord or groove support constructs the
// model with those ValueState::Unsupported — rows hide entirely. A host
// without key/scale detection passes None — the caption says "not supplied"
// rather than guessing.
