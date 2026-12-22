//! UIW385–396: reusable navigation-stop adapter — distinguishing accessible
//! NAMES from navigation STOPS. Not an independent focus engine: rune owns
//! all focus; this adapter supplies the passive truth a host needs to make
//! composite surfaces (toolbars, rulers, docked editors) behave as ONE stop
//! with drill-in, rather than a spray of top-level tab stops.
//!
//! Contract:
//! - 385/393: a composite root is exactly one navigation stop; members are
//!   reachable by drill-in, never as parallel top-level stops.
//! - 386: ruler seek buttons are NAMED distinctly from toolbar actions so
//!   assistive navigation never confuses transport-like seeks with edits.
//! - 387: disabled-but-readable controls stay focusable with their reason —
//!   matching the menu contract (discoverability); never vanished.
//! - 391: modal masking — when a modal is active, background content is
//!   marked masked in the adapter truth so hosts keep it out of the
//!   accessible navigation path.
//! - 389/390: drill-in and Escape-back are host-driven intent pairs; the
//!   adapter carries entry/return identity so focus can be restored exactly.
//!
//! Everything is passive truth + typed intents; rune focus does the rest.

use crate::design::{Tokens, CAPTION};
use rune::{col, row, text, Cx, El, Key};

/// What kind of navigation stop something is — drives distinct naming.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopKind {
    /// Composite root — one stop, drill-in for members (385/393).
    CompositeRoot,
    /// Member inside a composite — reachable only by drill-in.
    Member,
    /// Ruler seek — transport-like navigation, NOT an edit action (386).
    RulerSeek,
    /// Toolbar action — an edit/command, distinct from seeks (386).
    ToolbarAction,
    /// Standalone control.
    Standalone,
}

#[derive(Clone, Debug)]
pub struct NavMember {
    pub key: String,
    pub label: String,
    pub kind: StopKind,
    /// 387: disabled members stay readable — reason exact, never vanished.
    pub disabled_reason: Option<String>,
    /// 388: active member identity — retained across resize by stable key.
    pub active: bool,
}

/// 391: modal masking truth.
#[derive(Clone, Debug, PartialEq)]
pub enum ModalMask {
    None,
    /// A modal is active — background masked with the exact modal identity.
    Masked { modal: String },
}

#[derive(Clone, Debug)]
pub struct NavStopModel {
    pub key: String,
    pub root_label: String,
    pub kind: StopKind,
    pub members: Vec<NavMember>,
    pub mask: ModalMask,
    /// 389: drill-in state — which member is drilled into, host-owned.
    pub drilled: Option<String>,
    /// 390: entry identity — Escape returns here exactly.
    pub entry_key: Option<String>,
    /// 394/395: layout context truth — narrow or wide, page identity.
    pub narrow: bool,
    pub page: String,
    pub session: u64,
    pub revision: u64,
}

#[derive(Clone, Debug)]
pub enum NavStopAction {
    /// 389: drill into the composite — focus first/active member.
    DrillIn { key: String, session: u64, revision: u64 },
    /// 390: Escape back to the entry point exactly.
    EscapeBack { key: String, session: u64, revision: u64 },
    /// Activate one member — identity exact.
    Activate { key: String, member: String, session: u64, revision: u64 },
}

pub trait NavStopHost {
    fn navstop_intent(&mut self, _action: NavStopAction) {}
}

/// 386: distinct accessible naming per stop kind — seeks are never actions.
pub fn accessible_name(kind: StopKind, label: &str, disabled: Option<&str>) -> String {
    let base = match kind {
        StopKind::CompositeRoot => format!("{label} — group, press Enter to enter"),
        StopKind::Member => format!("{label} — member"),
        StopKind::RulerSeek => format!("seek to {label} — navigation, not an edit"),
        StopKind::ToolbarAction => format!("{label} — action"),
        StopKind::Standalone => label.to_owned(),
    };
    match disabled {
        Some(reason) => format!("{base} (unavailable — {reason})"),
        None => base,
    }
}

pub fn view<S: NavStopHost + 'static>(
    s: &S,
    _cx: &mut Cx<S>,
    t: Tokens,
    model: &NavStopModel,
    width: f32,
) -> El {
    let _ = s;
    let key = format!("wui-nav-{}", model.key);
    let (session, revision) = (model.session, model.revision);
    let mkey = model.key.clone();

    // 391: masked background — the whole composite reports masking, members
    // are not offered as navigation content while masked.
    let masked = matches!(&model.mask, ModalMask::Masked { .. });

    let mut root = col()
        .key(key.clone())
        .w(width)
        .role("group")
        .label({
            let mut l = accessible_name(model.kind, &model.root_label, None);
            if let ModalMask::Masked { modal } = &model.mask {
                l.push_str(&format!(" — masked behind modal {modal}"));
            }
            l
        })
        .gap(2.0);

    if masked {
        if let ModalMask::Masked { modal } = &model.mask {
            root = root.child(
                text(format!("masked behind modal {modal} — background not navigable"))
                    .font(CAPTION)
                    .color(t.secondary)
                    .key(format!("{key}-masked")),
            );
        }
        return root;
    }

    // 385/393: the root is one stop — drill-in affordance named exactly.
    let mk0 = mkey.clone();
    let mk0k = mkey.clone();
    root = root.child(
        row()
            .key(format!("{key}-root"))
            .role("button")
            .focusable(true)
            .label(accessible_name(StopKind::CompositeRoot, &model.root_label, None))
            .child(text(model.root_label.clone()).font(CAPTION).color(t.text))
            .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                s.navstop_intent(NavStopAction::DrillIn { key: mk0.clone(), session, revision });
            })
            .on_key(move |s: &mut S, ev, _tx| {
                if ev.key == Key::Enter {
                    s.navstop_intent(NavStopAction::DrillIn { key: mk0k.clone(), session, revision });
                    true
                } else {
                    false
                }
            }),
    );

    // Members — mounted for drill-in navigation; each named per its kind.
    // 387: disabled members remain present and readable with their reason.
    for m in &model.members {
        let mk1 = mkey.clone();
        let mk1k = mkey.clone();
        let mem = m.key.clone();
        let mem2 = m.key.clone();
        let mk_key = format!("{key}-member-{}", m.key);
        let mut el = row()
            .key(mk_key.clone())
            .role("button")
            .focusable(true)
            .label(accessible_name(m.kind, &m.label, m.disabled_reason.as_deref()))
            .child(
                text(format!(
                    "{}{}{}",
                    m.label,
                    if m.active { " ●" } else { "" },
                    match &m.disabled_reason {
                        Some(r) => format!(" (unavailable — {r})"),
                        None => String::new(),
                    }
                ))
                .font(CAPTION)
                .color(if m.disabled_reason.is_some() { t.secondary } else if m.active { t.accent } else { t.text })
                .key(format!("{mk_key}-text")),
            );
        if m.disabled_reason.is_none() {
            el = el
                .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                    s.navstop_intent(NavStopAction::Activate {
                        key: mk1.clone(), member: mem.clone(), session, revision,
                    });
                })
                .on_key(move |s: &mut S, ev, _tx| {
                    if ev.key == Key::Enter {
                        s.navstop_intent(NavStopAction::Activate {
                            key: mk1k.clone(), member: mem2.clone(), session, revision,
                        });
                        true
                    } else {
                        false
                    }
                });
        }
        root = root.child(el);
    }

    // 390: Escape-back affordance — present while drilled, exact entry identity.
    if model.drilled.is_some() {
        let mk2 = mkey.clone();
        let mk2k = mkey.clone();
        root = root.child(
            row()
                .key(format!("{key}-escapeback"))
                .role("button")
                .focusable(true)
                .label(format!(
                    "back — Escape returns to {}",
                    model.entry_key.as_deref().unwrap_or("the entry point")
                ))
                .child(text("back".to_owned()).font(CAPTION).color(t.secondary))
                .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                    s.navstop_intent(NavStopAction::EscapeBack { key: mk2.clone(), session, revision });
                })
                .on_key(move |s: &mut S, ev, _tx| {
                    if ev.key == Key::Escape || ev.key == Key::Enter {
                        s.navstop_intent(NavStopAction::EscapeBack { key: mk2k.clone(), session, revision });
                        true
                    } else {
                        false
                    }
                }),
        );
    }

    // 394/395: layout truth — narrow + page identity visible to the adapter.
    root = root.child(
        text(format!(
            "layout {} · page {}",
            if model.narrow { "narrow" } else { "wide" },
            model.page
        ))
        .font(CAPTION)
        .color(t.secondary)
        .key(format!("{key}-layout")),
    );

    root
}
