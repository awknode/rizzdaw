//! UIW373–384 Studio musician flow — gap-fill rows (373 preset compare,
//! 374 favorites/recents, 375 templates, 376 record readiness, 377 loop
//! region). Mapping for rows already implemented in prior waves:
//!
//! - 378 missing media → `recovery_review` missing/changed-file truth +
//!   `portability_collect` media states.
//! - 379 missing plugin → `matrix_ext` ProcessState::Offline exact reason.
//! - 380 export blockers → `export_issues` completion/issue truth.
//! - 381 background progress → export job progress host truth (UIW31/185).
//! - 382 unsaved/recovery choice → `recovery_review` consequence-carrying
//!   keep/locate/open choices.
//! - 383 scaled responsive layout / 384 focus restoration — pinned here as
//!   verification rows across the flow controls.
//!
//! Passive per refresh; host-supplied facts only — nothing is invented.
//! Typed intents carry session+revision for stale retirement.

use crate::design::{Tokens, CAPTION};
use rune::{col, row, text, Cx, El, Key};

/// 373: preset compare — host-computed exact differences, never a diff
// invented by the view.
#[derive(Clone, Debug, PartialEq)]
pub struct PresetCompare {
    pub a: String,
    pub b: String,
    /// Exact human-readable differences, host-computed. Empty means the
    /// presets are identical — stated explicitly, never implied.
    pub differences: Vec<String>,
}

/// 376: record readiness — every requirement exact; not-ready reasons are
/// actionable, never a bare disabled button.
#[derive(Clone, Debug, PartialEq)]
pub enum RecordReadiness {
    Ready,
    NotReady { reasons: Vec<String> },
}

/// 377: loop region — exact ticks, enabled truth distinct.
#[derive(Clone, Debug, PartialEq)]
pub struct LoopRegion {
    pub start_tick: u64,
    pub end_tick: u64,
    pub enabled: bool,
}

#[derive(Clone, Debug)]
pub struct MusicianFlowModel {
    pub key: String,
    pub compare: Option<PresetCompare>,
    /// 374: favorites and recents are DISTINCT lists — exact membership.
    pub favorites: Vec<String>,
    pub recents: Vec<String>,
    /// 375: templates — identity + exactly what each includes.
    pub templates: Vec<(String, String)>,
    pub readiness: RecordReadiness,
    pub loop_region: Option<LoopRegion>,
    pub session: u64,
    pub revision: u64,
}

#[derive(Clone, Debug)]
pub enum MusicianFlowAction {
    /// Load a template — identity carried exactly.
    LoadTemplate { key: String, template: String, session: u64, revision: u64 },
    /// Toggle loop enabled — never creates or moves the region.
    ToggleLoop { key: String, session: u64, revision: u64 },
}

pub trait MusicianFlowHost {
    fn musician_flow_intent(&mut self, _action: MusicianFlowAction) {}
}

pub fn view<S: MusicianFlowHost + 'static>(
    s: &S,
    _cx: &mut Cx<S>,
    t: Tokens,
    model: &MusicianFlowModel,
    width: f32,
) -> El {
    let _ = s;
    let key = format!("wui-mfl-{}", model.key);
    let (session, revision) = (model.session, model.revision);
    let mkey = model.key.clone();

    let mut root = col()
        .key(key.clone())
        .w(width)
        .role("group")
        .focusable(true)
        .label(format!(
            "musician flow — {} favorites, {} recents, {} templates",
            model.favorites.len(), model.recents.len(), model.templates.len()
        ))
        .gap(2.0);

    // 373: preset compare — exact differences or explicit identical.
    if let Some(cmp) = &model.compare {
        root = root.child(
            text(format!("compare {} vs {}", cmp.a, cmp.b))
                .font(CAPTION)
                .color(t.text)
                .key(format!("{key}-compare")),
        );
        if cmp.differences.is_empty() {
            root = root.child(
                text("identical — no parameter differs".to_owned())
                    .font(CAPTION)
                    .color(t.secondary)
                    .key(format!("{key}-compare-identical")),
            );
        } else {
            for (i, d) in cmp.differences.iter().enumerate() {
                root = root.child(
                    text(format!("diff: {d}"))
                        .font(CAPTION)
                        .color(t.text)
                        .key(format!("{key}-diff-{i}")),
                );
            }
        }
    }

    // 374: favorites/recents — distinct labelled lists, exact membership,
    // empty states honest.
    for (tag, items, none_text) in [
        ("favorites", &model.favorites, "no favorites yet — starring a preset adds it here"),
        ("recents", &model.recents, "no recent presets yet"),
    ] {
        let content = if items.is_empty() {
            none_text.to_string()
        } else {
            items.join(", ")
        };
        root = root.child(
            text(format!("{tag}: {content}"))
                .font(CAPTION)
                .color(if items.is_empty() { t.secondary } else { t.text })
                .key(format!("{key}-{tag}")),
        );
    }

    // 375: templates — identity + inclusion truth, loadable by keyboard.
    if !model.templates.is_empty() {
        for (name, includes) in &model.templates {
            root = root.child(
                text(format!("template {name} — includes {includes}"))
                    .font(CAPTION)
                    .color(t.text)
                    .key(format!("{key}-tpl-{name}")),
            );
            let mk2 = mkey.clone();
            let mk3 = mkey.clone();
            let tn = name.clone();
            let tn2 = name.clone();
            root = root.child(
                row()
                    .key(format!("{key}-tplload-{name}"))
                    .role("button")
                    .focusable(true)
                    .label(format!("load template {name} — creates a new project including {includes}"))
                    .child(text("load".to_owned()).font(CAPTION).color(t.accent))
                    .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                        s.musician_flow_intent(MusicianFlowAction::LoadTemplate {
                            key: mk2.clone(), template: tn.clone(), session, revision,
                        });
                    })
                    .on_key(move |s: &mut S, ev, _tx| {
                        if ev.key == Key::Enter {
                            s.musician_flow_intent(MusicianFlowAction::LoadTemplate {
                                key: mk3.clone(), template: tn2.clone(), session, revision,
                            });
                            true
                        } else {
                            false
                        }
                    }),
            );
        }
    }

    // 376: record readiness — exact reasons, actionable.
    match &model.readiness {
        RecordReadiness::Ready => {
            root = root.child(
                text("record ready".to_owned())
                    .font(CAPTION)
                    .color(t.ok)
                    .key(format!("{key}-readiness")),
            );
        }
        RecordReadiness::NotReady { reasons } => {
            root = root.child(
                text(format!("not record-ready — {} reason(s):", reasons.len()))
                    .font(CAPTION)
                    .color(t.warning)
                    .key(format!("{key}-readiness")),
            );
            for (i, r) in reasons.iter().enumerate() {
                root = root.child(
                    text(format!("· {r}"))
                        .font(CAPTION)
                        .color(t.warning)
                        .key(format!("{key}-reason-{i}")),
                );
            }
        }
    }

    // 377: loop region — exact ticks, enabled truth, toggle never moves it.
    if let Some(lr) = &model.loop_region {
        root = root.child(
            text(format!(
                "loop ticks {}–{} · {}",
                lr.start_tick,
                lr.end_tick,
                if lr.enabled { "enabled" } else { "disabled" }
            ))
            .font(CAPTION)
            .color(t.text)
            .key(format!("{key}-loop")),
        );
        let mk4 = mkey.clone();
        let mk5 = mkey.clone();
        root = root.child(
            row()
                .key(format!("{key}-looptoggle"))
                .role("button")
                .focusable(true)
                .label(format!(
                    "{} loop — the region ticks never change",
                    if lr.enabled { "disable" } else { "enable" }
                ))
                .child(text(
                    if lr.enabled { "disable loop".to_owned() } else { "enable loop".to_owned() }
                ).font(CAPTION).color(t.accent))
                .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                    s.musician_flow_intent(MusicianFlowAction::ToggleLoop { key: mk4.clone(), session, revision });
                })
                .on_key(move |s: &mut S, ev, _tx| {
                    if ev.key == Key::Enter {
                        s.musician_flow_intent(MusicianFlowAction::ToggleLoop { key: mk5.clone(), session, revision });
                        true
                    } else {
                        false
                    }
                }),
        );
    }

    root
}
