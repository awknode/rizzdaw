//! UIW361–372 Mixer/Matrix — gap extension for rows not already covered by
//! prior waves. Mapping (per the rolling brief, "supply mapping to host and
//! prior work where already implemented"):
//!
//! - 361 grouped adjustment → `group_precision` (UIW265–276): membership,
//!   relative/absolute intents. Output target truth is HERE (365).
//! - 362 relative/absolute → `group_precision` RelativeGainDelta/AbsoluteGainSet.
//! - 363 group gain/pan limits → `group_precision` limiting_member/ExtendRange.
//! - 364 overload/peak hold → `strip_meter` overload latch + held peaks (UIW193+229).
//! - 366 interpolation → `automation_precision` SegmentShape (UIW337–348).
//! - 367 point precision → `automation_strip` shape-preserving insert/replace
//!   + tick-exact delete (UIW205–216) and precision entry (UIW359).
//! - 370 tap/return → `strip_meter` tap_label/folded_return + send strip taps.
//! - 371 sidechain/route eligibility incl. feedback → `route_chooser` self/cycle
//!   pair blocks with exact reasons (UIW107/111) + key_routes strip.
//! - 372 narrow keyboard navigation → narrow strip meter focus/keyboard +
//!   row_focus adapter (UIW63/229–240).
//!
//! This module fills the real remaining gaps only: 365 adjustment target
//! truth, 368 region feedback, 369 offline/bypass reason. Passive per
//! refresh; typed intents carry session+revision.

use crate::design::{Tokens, CAPTION};
use rune::{col, row, text, Cx, El, Key};

/// 365: what a grouped adjustment actually targets — exact identity, never
/// implied. Output routing is part of the truth.
#[derive(Clone, Debug, PartialEq)]
pub enum AdjustmentTarget {
    /// Every member of the named group.
    WholeGroup { group: String },
    /// Only the selected members — count exact.
    SelectedMembers { group: String, count: u32 },
    /// A single named channel.
    SingleChannel { label: String },
}

impl AdjustmentTarget {
    pub fn text(&self) -> String {
        match self {
            Self::WholeGroup { group } => format!("whole group {group}"),
            Self::SelectedMembers { group, count } => format!("{count} selected members of {group}"),
            Self::SingleChannel { label } => format!("single channel {label}"),
        }
    }
}

/// 368: region feedback — what an automation region edit actually did,
/// exact counts, host-computed facts only.
#[derive(Clone, Debug, PartialEq)]
pub struct RegionFeedback {
    pub region_start_tick: u64,
    pub region_end_tick: u64,
    pub points_written: u32,
    pub points_removed: u32,
    pub outside_region_untouched: bool,
}

/// 369: offline vs bypassed — distinct states, exact reasons, never a
/// silent dead strip.
#[derive(Clone, Debug, PartialEq)]
pub enum ProcessState {
    Active,
    Bypassed { reason: String },
    Offline { reason: String },
}

/// 365: group output truth — matching production Mixer's Keep/master/group
/// bus routing. Incompatible and missing are exact-reason states, never a
/// silent empty row; feedback-ineligible outputs are refused host-side.
#[derive(Clone, Debug, PartialEq)]
pub enum GroupOutput {
    /// Keep each member's existing routing.
    Keep,
    Master,
    NamedBus(String),
    Incompatible { reason: String },
    Missing { reason: String },
}

impl GroupOutput {
    pub fn text(&self) -> String {
        match self {
            Self::Keep => "keep existing per-member routing".to_owned(),
            Self::Master => "master".to_owned(),
            Self::NamedBus(b) => format!("bus {b}"),
            Self::Incompatible { reason } => format!("incompatible — {reason}"),
            Self::Missing { reason } => format!("missing — {reason}"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct MatrixExtModel {
    pub key: String,
    pub target: AdjustmentTarget,
    /// 365: group output identity — where the adjusted signal goes.
    pub output: GroupOutput,
    pub feedback: Option<RegionFeedback>,
    pub process: ProcessState,
    pub session: u64,
    pub revision: u64,
}

#[derive(Clone, Debug)]
pub enum MatrixExtAction {
    /// 372-adjacent: keyboard activation of the region feedback dismissal —
    /// acknowledgement only, never a mutation.
    DismissFeedback { key: String, session: u64, revision: u64 },
}

pub trait MatrixExtHost {
    fn matrix_ext_intent(&mut self, _action: MatrixExtAction) {}
}

pub fn view<S: MatrixExtHost + 'static>(
    s: &S,
    _cx: &mut Cx<S>,
    t: Tokens,
    model: &MatrixExtModel,
    width: f32,
) -> El {
    let _ = s;
    let key = format!("wui-mtx-{}", model.key);
    let (session, revision) = (model.session, model.revision);
    let mkey = model.key.clone();

    let process_text = match &model.process {
        ProcessState::Active => "active".to_owned(),
        ProcessState::Bypassed { reason } => format!("bypassed — {reason}"),
        ProcessState::Offline { reason } => format!("offline — {reason}"),
    };

    let mut root = col()
        .key(key.clone())
        .w(width)
        .role("group")
        .focusable(true)
        .label(format!(
            "matrix adjustment — target {}, {process_text}",
            model.target.text()
        ))
        .gap(2.0);

    // 365: adjustment target + output truth.
    root = root.child(
        text(format!("target: {}", model.target.text()))
            .font(CAPTION)
            .color(t.text)
            .key(format!("{key}-target")),
    );
    {
        let ot = model.output.text();
        let problematic = matches!(model.output, GroupOutput::Incompatible { .. } | GroupOutput::Missing { .. });
        root = root.child(
            text(format!("group output: {ot}"))
                .font(CAPTION)
                .color(if problematic { t.warning } else { t.secondary })
                .key(format!("{key}-output")),
        );
    }

    // 369: offline/bypass exact reason — distinct states.
    if !matches!(model.process, ProcessState::Active) {
        root = root.child(
            text(process_text.clone())
                .font(CAPTION)
                .color(t.warning)
                .key(format!("{key}-process")),
        );
    }

    // 368: region feedback — exact counts, outside-region truth.
    if let Some(fb) = &model.feedback {
        let mut parts = format!(
            "region ticks {}–{}: {} points written, {} removed",
            fb.region_start_tick, fb.region_end_tick, fb.points_written, fb.points_removed
        );
        if fb.outside_region_untouched {
            parts.push_str(" · outside the region untouched");
        }
        root = root.child(
            text(parts)
                .font(CAPTION)
                .color(t.text)
                .key(format!("{key}-feedback")),
        );
        let mk2 = mkey.clone();
        let mk3 = mkey.clone();
        root = root.child(
            row()
                .key(format!("{key}-dismiss"))
                .role("button")
                .focusable(true)
                .label("dismiss region feedback — acknowledgement only, nothing is undone")
                .child(text("dismiss".to_owned()).font(CAPTION).color(t.secondary))
                .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                    s.matrix_ext_intent(MatrixExtAction::DismissFeedback { key: mk2.clone(), session, revision });
                })
                .on_key(move |s: &mut S, ev, _tx| {
                    if ev.key == Key::Enter {
                        s.matrix_ext_intent(MatrixExtAction::DismissFeedback { key: mk3.clone(), session, revision });
                        true
                    } else {
                        false
                    }
                }),
        );
    }

    root
}
