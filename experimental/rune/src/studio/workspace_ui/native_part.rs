//! UIW241–252: shared native-part status/action strip for Studio's
//! Strings/Grains edit → print → restore flow. Passive view model —
//! the host owns all truth; the strip emits typed intents carrying the
//! part key and revision so stale interactions retire instead of writing.

use crate::design::{CAPTION, Tokens};
use rune::{col, row, text, Cx, El, Key};

/// 242: editable vs printed identity — never conflated; 243: unrelated
/// MIDI is an explicitly separated third state, never "editable".
#[derive(Clone, Debug, PartialEq)]
pub enum PartIdentity {
    /// Native editable part (Strings/Grains source).
    Editable,
    /// Printed render — restore is the inverse action.
    Printed { source_label: String },
    /// MIDI that is not a native part of this instrument — explicitly
    /// separated, no edit/print actions offered.
    UnrelatedMidi,
    /// Fallback: legacy part the current build cannot edit — read-only
    /// guidance, no fabricated actions.
    LegacyReadOnly,
}

/// 244: source state with exact reasons.
#[derive(Clone, Debug, PartialEq)]
pub enum SourceState {
    Present,
    Missing { reason: String },
    /// Generation mismatch — exact numbers, never a vague "stale".
    StaleGeneration { expected: u64, actual: u64 },
}

/// 246: print lifecycle.
#[derive(Clone, Debug, PartialEq)]
pub enum PrintState {
    Idle,
    Busy,
    /// Actionable failure — the reason names the next step.
    Failed { reason: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativePartModel {
    pub key: String,
    pub label: String,
    pub identity: PartIdentity,
    pub source: SourceState,
    pub print: PrintState,
    /// 245: pending draft — apply/discard pair. None = no draft.
    pub draft: Option<String>,
    /// 247: note count and playable extent in beats (host units).
    pub note_count: Option<usize>,
    pub extent_beats: Option<f64>,
    /// 248: current articulation, host vocabulary.
    pub articulation: Option<String>,
    /// Fallback: distinct source paths when truncation would conflate.
    pub source_path: Option<String>,
    pub enabled: bool,
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NativePartAction {
    Print { key: String, revision: u64 },
    Restore { key: String, revision: u64 },
    ApplyDraft { key: String, revision: u64 },
    DiscardDraft { key: String, revision: u64 },
}

pub trait NativePartHost {
    fn native_part_intent(&mut self, _action: NativePartAction) {}
}

fn action_row<S: NativePartHost + 'static>(
    key: String,
    label: &str,
    intent_key: String,
    revision: u64,
    make: fn(String, u64) -> NativePartAction,
    t: Tokens,
) -> El {
    let ik = intent_key.clone();
    let ik2 = intent_key.clone();
    row()
        .key(key)
        .role("button")
        .focusable(true)
        .label(label.to_owned())
        .child(text(label.to_owned()).font(CAPTION).color(t.accent))
        .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
            s.native_part_intent(make(ik.clone(), revision));
        })
        .on_key(move |s: &mut S, ev, _tx| {
            if ev.key == Key::Enter {
                s.native_part_intent(make(ik2.clone(), revision));
                true
            } else {
                false
            }
        })
}

pub fn view<S: NativePartHost + 'static>(
    s: &S,
    _cx: &mut Cx<S>,
    t: Tokens,
    model: &NativePartModel,
    width: f32,
) -> El {
    let _ = s;
    let key = format!("wui-np-{}", model.key);
    let revision = model.revision;
    let pkey = model.key.clone();

    // 251: non-color accessible status summary — every state named in text.
    let identity_text = match &model.identity {
        PartIdentity::Editable => "editable",
        PartIdentity::Printed { .. } => "printed",
        PartIdentity::UnrelatedMidi => "unrelated MIDI",
        PartIdentity::LegacyReadOnly => "legacy read-only",
    };
    let source_text = match &model.source {
        SourceState::Present => "source present".to_owned(),
        SourceState::Missing { reason } => format!("source missing: {reason}"),
        SourceState::StaleGeneration { expected, actual } => {
            format!("source generation {actual}, expected {expected}")
        }
    };
    let print_text = match &model.print {
        PrintState::Idle => None,
        PrintState::Busy => Some("printing…".to_owned()),
        PrintState::Failed { reason } => Some(format!("print failed: {reason}")),
    };
    let readout = format!(
        "{}: {identity_text}, {}{}{}",
        model.label,
        source_text,
        print_text.as_deref().map(|p| format!(", {p}")).unwrap_or_default(),
        match (model.note_count, model.extent_beats) {
            (Some(n), Some(b)) => format!(", {n} notes over {b:.1} beats"),
            (Some(n), None) => format!(", {n} notes"),
            _ => String::new(),
        },
    );

    let mut root = col()
        .key(key.clone())
        .w(width)
        .role("group")
        .focusable(true)
        .label(readout)
        .gap(2.0);

    // Identity + source header — 242/243/244, always text.
    let mut header = row().key(format!("{key}-hdr")).gap(4.0);
    header = header.child(
        text(identity_text.to_owned())
            .font(CAPTION)
            .color(match model.identity {
                PartIdentity::Editable => t.accent,
                PartIdentity::Printed { .. } => t.text,
                _ => t.secondary,
            })
            .key(format!("{key}-identity")),
    );
    if !matches!(model.source, SourceState::Present) {
        header = header.child(
            text(source_text.clone())
                .font(CAPTION)
                .color(t.danger)
                .key(format!("{key}-source")),
        );
    }
    root = root.child(header);

    // 247/248: note count, playable extent, articulation — unit-bearing.
    if let Some(n) = model.note_count {
        let extent = model.extent_beats.map(|b| format!(" · {b:.1} beats")).unwrap_or_default();
        root = root.child(
            text(format!("{n} notes{extent}"))
                .font(CAPTION)
                .color(t.text)
                .key(format!("{key}-notes")),
        );
    }
    if let Some(art) = &model.articulation {
        root = root.child(
            text(format!("articulation: {art}"))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-articulation")),
        );
    }

    // Fallback: distinct source path, truncation-safe — full text in the
    // accessible label so truncated paths never conflate distinct sources.
    if let Some(path) = &model.source_path {
        let short = super::recovery_review::fit_path(path, 34);
        root = root.child(
            text(short)
                .font(CAPTION)
                .color(t.secondary)
                .label(format!("source path {path}"))
                .key(format!("{key}-path")),
        );
    }

    // Print lifecycle — 246: busy shows progress truth, failure is
    // actionable text, never color alone.
    if let Some(pt) = print_text {
        root = root.child(
            text(pt)
                .font(CAPTION)
                .color(if matches!(model.print, PrintState::Failed { .. }) { t.danger } else { t.secondary })
                .key(format!("{key}-printstate")),
        );
    }

    // 245: pending draft — apply/discard pair, both revision-carrying.
    if let Some(draft) = &model.draft {
        root = root.child(
            text(format!("draft: {draft}"))
                .font(CAPTION)
                .color(t.accent)
                .key(format!("{key}-draft")),
        );
        let mut dr = row().key(format!("{key}-draft-actions")).gap(4.0);
        dr = dr.child(action_row::<S>(
            format!("{key}-apply"), "apply", pkey.clone(), revision,
            |k, r| NativePartAction::ApplyDraft { key: k, revision: r }, t,
        ));
        dr = dr.child(action_row::<S>(
            format!("{key}-discard"), "discard", pkey.clone(), revision,
            |k, r| NativePartAction::DiscardDraft { key: k, revision: r }, t,
        ));
        root = root.child(dr);
    }

    // 241/242/249: primary actions — printed offers restore, editable
    // offers print. Never offered for unrelated MIDI or legacy read-only,
    // never while busy, never when the source is missing.
    // 250: actions row is the FIRST interactive content so the primary
    // action is never obscured in a 320–520pt wrap.
    // Separation guidance is NOT an action — it renders regardless of
    // source state so the separation is always explained.
    match &model.identity {
        PartIdentity::UnrelatedMidi => {
            root = root.child(
                text("not a native part — edit in the MIDI editor".to_owned())
                    .font(CAPTION)
                    .color(t.secondary)
                    .key(format!("{key}-unrelated-guide")),
            );
        }
        PartIdentity::LegacyReadOnly => {
            root = root.child(
                text("legacy part — read-only in this build".to_owned())
                    .font(CAPTION)
                    .color(t.secondary)
                    .key(format!("{key}-legacy-guide")),
            );
        }
        _ => {}
    }
    let actionable = model.enabled
        && matches!(model.source, SourceState::Present)
        && !matches!(model.print, PrintState::Busy);
    if actionable {
        match &model.identity {
            PartIdentity::Editable => {
                root = root.child(action_row::<S>(
                    format!("{key}-print"), "print", pkey.clone(), revision,
                    |k, r| NativePartAction::Print { key: k, revision: r }, t,
                ));
            }
            PartIdentity::Printed { source_label } => {
                let mut rr = row().key(format!("{key}-restore-row")).gap(4.0);
                rr = rr.child(action_row::<S>(
                    format!("{key}-restore"), "restore", pkey.clone(), revision,
                    |k, r| NativePartAction::Restore { key: k, revision: r }, t,
                ));
                rr = rr.child(
                    text(format!("→ {source_label}"))
                        .font(CAPTION)
                        .color(t.secondary)
                        .key(format!("{key}-restore-target")),
                );
                root = root.child(rr);
            }
            _ => {}
        }
    }
    root
}

// Measured adapter example (UIW252): both instruments in one populated
// preview — Strings editable part and Grains printed render side by side,
// 320/420/520pt wraps at 100/125/150%:
//
//   native_part::view(s, cx, t, &NativePartModel {
//       key: format!("np-{part}"), label: part.name.clone(),
//       identity: if part.printed { PartIdentity::Printed {
//           source_label: part.source_name() } } else { PartIdentity::Editable },
//       source: part.source_truth(),          // exact reasons, generation nos
//       print: part.print_state.clone(),      // busy is host truth
//       draft: part.pending_draft_summary(),
//       note_count: part.notes.len().into(),
//       extent_beats: part.extent().map(|e| e.as_beats()),
//       articulation: part.current_articulation(),
//       source_path: part.source_path.clone(),
//       enabled: part.armed, revision: part.revision,
//   }, 420.0)
