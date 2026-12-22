//! Shared source vs destination chooser (UIW81/82): passive pair-picker
//! for future routing. Every choice is host-supplied — availability and
//! unsupported-key reasons come from the host, never invented. Honest
//! no-compatible-bus state when nothing can pair. Pointer and keyboard
//! operable throughout.

use crate::design::{CAPTION, Tokens};
use rune::tok::space::{S1, S2};
use rune::{Cx, El, Key, col, row, text, text_input};

#[derive(Clone, Debug, PartialEq)]
pub struct RouteEndpoint {
    /// Stable key — identity for selection, never the label.
    pub endpoint_id: String,
    pub label: String,
    /// Host truth: why this endpoint can't be chosen, if it can't
    /// (e.g. "bus does not accept sidechain input"). None = available.
    pub unsupported_reason: Option<String>,
    /// Connection truth (UIW111): a disconnected source is not the same as
    /// an offline engine — each state renders distinctly and neither is
    /// presented as a working endpoint.
    pub connection: RouteConnection,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum RouteConnection {
    #[default]
    Connected,
    /// Endpoint exists but is currently disconnected (e.g. bus removed).
    Disconnected,
    /// The engine/host feeding this endpoint is offline entirely.
    Offline,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RouteChooserModel {
    pub key: String,
    pub sources: Vec<RouteEndpoint>,
    pub destinations: Vec<RouteEndpoint>,
    /// Currently chosen pair, if any — host truth.
    pub active: Option<(String, String)>,
    /// Pair-specific host eligibility blocks (UIW93): (source, destination,
    /// exact accessible reason). Self-pairs and cycles the host forbids are
    /// supplied here — the module never invents topology rules.
    pub pair_blocks: Vec<(String, String, String)>,
    pub revision: u64,
}

/// Maximum mounted destination rows regardless of list size (UIW109).
pub const MAX_MOUNTED_ROWS: usize = 12;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RouteChooserUi {
    pub gesture_seq: u64,
    /// In-flight first half of a pairing — the source awaiting its
    /// destination plus the generation it was picked against (UIW92: a
    /// stale pending must neither pair nor consume a newer selection).
    pub pending_source: Option<(String, u64)>,
    /// Destination search query — interaction state, narrows the picker.
    pub search: rune::TextEdit,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RouteChooserAction {
    /// Choose a pairing. Both endpoints validated against supplied truth.
    Pair { chooser: String, source: String, destination: String, revision: u64 },
    /// First half of an interactive pairing — remember the source.
    PickSource { chooser: String, source: String, revision: u64 },
    /// Complete an interactive pairing against the pending source.
    PickDestination { chooser: String, destination: String, revision: u64 },
    /// Escape cancels only the in-flight pending source — the active pair
    /// is host truth and is never touched by keyboard cancellation.
    CancelPending { chooser: String },
    Clear { chooser: String, revision: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum RouteChooserIntent {
    PairRequested { chooser: String, source: String, destination: String, gesture_id: u64 },
    ClearRequested { chooser: String, gesture_id: u64 },
}

pub trait RouteChooserHost {
    fn route_chooser_ui(&self) -> &RouteChooserUi;
    fn route_chooser_ui_mut(&mut self) -> &mut RouteChooserUi;
    fn route_chooser_model(&self, key: &str) -> Option<&RouteChooserModel>;
    fn emit_route_chooser(&mut self, intent: RouteChooserIntent);
}

pub fn reduce<S: RouteChooserHost>(s: &mut S, action: RouteChooserAction) -> Vec<RouteChooserIntent> {
    match action {
        RouteChooserAction::Pair { chooser, source, destination, revision } => {
            let Some(model) = s.route_chooser_model(&chooser) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            // UIW93: a source can never pair into itself as destination —
            // identity collisions are structurally disallowed regardless of
            // which list supplied the endpoints.
            if source == destination {
                return vec![];
            }
            // Pair-specific host blocks — exact reason rendered in view.
            if model.pair_blocks.iter().any(|(bs, bd, _)| bs == &source && bd == &destination) {
                return vec![];
            }
            let src = model.sources.iter().find(|e| e.endpoint_id == source);
            let dst = model.destinations.iter().find(|e| e.endpoint_id == destination);
            let (Some(src), Some(dst)) = (src, dst) else { return vec![] }; // no invented routes
            if src.unsupported_reason.is_some() || dst.unsupported_reason.is_some() {
                return vec![]; // unsupported never pairs — reasons rendered in view
            }
            let ui = s.route_chooser_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![RouteChooserIntent::PairRequested { chooser, source, destination, gesture_id: id }]
        }
        RouteChooserAction::PickSource { chooser, source, revision } => {
            let Some(model) = s.route_chooser_model(&chooser) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let Some(ep) = model.sources.iter().find(|e| e.endpoint_id == source) else { return vec![] };
            if ep.unsupported_reason.is_some() {
                return vec![]; // unsupported can't start a pairing
            }
            s.route_chooser_ui_mut().pending_source = Some((source, revision));
            vec![]
        }
        RouteChooserAction::PickDestination { chooser, destination, revision } => {
            let pending = s.route_chooser_ui().pending_source.clone();
            let Some((source, picked_gen)) = pending else { return vec![] };
            // UIW92: the pending source is valid only in the generation it
            // was picked against. A stale destination completion neither
            // pairs NOR consumes the pending — a newer selection (made after
            // the model moved) is the host's truth, not ours to discard.
            let current = match s.route_chooser_model(&chooser) {
                Some(m) => m.revision,
                None => return vec![],
            };
            if picked_gen != current || revision != current {
                return vec![];
            }
            s.route_chooser_ui_mut().pending_source = None;
            reduce(s, RouteChooserAction::Pair { chooser, source, destination, revision })
        }
        RouteChooserAction::CancelPending { chooser: _ } => {
            s.route_chooser_ui_mut().pending_source = None;
            vec![]
        }
        RouteChooserAction::Clear { chooser, revision } => {
            let Some(model) = s.route_chooser_model(&chooser) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let ui = s.route_chooser_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![RouteChooserIntent::ClearRequested { chooser, gesture_id: id }]
        }
    }
}

pub fn dispatch_route_chooser<S: RouteChooserHost>(s: &mut S, action: RouteChooserAction) {
    for intent in reduce(s, action) {
        s.emit_route_chooser(intent);
    }
}

pub fn view<S: RouteChooserHost + 'static>(_s: &S, _cx: &mut Cx<S>, t: Tokens, model: &RouteChooserModel) -> El {
    let key = format!("wui-rc-{}", model.key);
    let mut panel = col().key(key.clone()).role("group").label("routing").focusable(true).gap(S1).padding(S2);
    // Honest no-compatible-bus state: when every destination is
    // unsupported (or none exist), say so exactly — never a dead picker.
    let any_destination = model.destinations.iter().any(|d| d.unsupported_reason.is_none());
    if model.destinations.is_empty() || !any_destination {
        panel = panel.child(
            row()
                .key(format!("{key}-none"))
                .role("status")
                .label("no compatible bus available")
                .child(
                    text("no compatible bus available")
                        .font(CAPTION)
                        .color(t.secondary)
                        .key(format!("{key}-none-label")),
                ),
        );
        return panel;
    }
    // UIW111: visibly named feedback paths — host-declared pair blocks render
    // with their exact cycle/topology reasons, never silently absent.
    for (bs, bd, reason) in &model.pair_blocks {
        let src_label = model.sources.iter().find(|e| &e.endpoint_id == bs).map(|e| e.label.clone()).unwrap_or_else(|| bs.clone());
        let dst_label = model.destinations.iter().find(|e| &e.endpoint_id == bd).map(|e| e.label.clone()).unwrap_or_else(|| bd.clone());
        panel = panel.child(
            text(format!("{src_label} → {dst_label} — unavailable: {reason}"))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-block-{bs}-{bd}")),
        );
    }
    // UIW109: search narrows genuinely long destination lists — interaction
    // state, never host truth.
    let query = _s.route_chooser_ui().search.text.clone();
    panel = panel.child(
        text_input(&_s.route_chooser_ui().search, CAPTION)
            .key(format!("{key}-search"))
            .label("search destinations")
            .on_edit(move |s: &mut S| &mut s.route_chooser_ui_mut().search)
    );
    let qlower = query.to_lowercase();
    for (role_name, endpoints) in [("source", &model.sources), ("destination", &model.destinations)] {
        let mut section = col().key(format!("{key}-{role_name}s")).gap(S1);
        let filtered: Vec<&RouteEndpoint> = if role_name == "destination" && !qlower.is_empty() {
            endpoints.iter().filter(|e| e.label.to_lowercase().contains(&qlower)).collect()
        } else {
            endpoints.iter().collect()
        };
        // UIW109/110: bounded mounting — never more than MAX rows regardless
        // of list size, overflow honestly counted.
        let overflow = filtered.len().saturating_sub(MAX_MOUNTED_ROWS);
        if overflow > 0 {
            section = section.child(
                text(format!("{} more — narrow with search", overflow))
                    .font(CAPTION)
                    .color(t.secondary)
                    .key(format!("{key}-{role_name}-overflow")),
            );
        }
        for ep in filtered.iter().take(MAX_MOUNTED_ROWS) {
            let disabled = ep.unsupported_reason.is_some();
            let mut r = row()
                .key(format!("{key}-{role_name}-{}", ep.endpoint_id))
                .focusable(true)
                .role("option")
                .label(match &ep.unsupported_reason {
                    Some(reason) => format!("{} — unsupported: {reason}", ep.label),
                    None => ep.label.clone(),
                })
                .gap(S1)
                .padding(S1)
                .radius(4.0)
                .border(1.0, t.stroke)
                .child(
                    text(ep.label.clone())
                        .font(CAPTION)
                        .color(if disabled { t.secondary } else { t.text })
                        .key(format!("{key}-{role_name}-label-{}", ep.endpoint_id)),
                );
            // UIW111: connection truth rendered distinctly — disconnected
            // and offline are different states, neither hidden.
            match ep.connection {
                RouteConnection::Disconnected => {
                    r = r.child(
                        text("disconnected".to_owned())
                            .font(CAPTION)
                            .color(t.accent)
                            .key(format!("{key}-{role_name}-conn-{}", ep.endpoint_id)),
                    );
                }
                RouteConnection::Offline => {
                    r = r.child(
                        text("offline source".to_owned())
                            .font(CAPTION)
                            .color(t.secondary)
                            .key(format!("{key}-{role_name}-conn-{}", ep.endpoint_id)),
                    );
                }
                RouteConnection::Connected => {}
            }
            if let Some(reason) = &ep.unsupported_reason {
                r = r.child(
                    text(format!("unsupported: {reason}"))
                        .font(CAPTION)
                        .color(t.secondary)
                        .key(format!("{key}-{role_name}-reason-{}", ep.endpoint_id)),
                );
            }
            if !disabled {
                let ckey = model.key.clone();
                let ckey2 = model.key.clone();
                let eid = ep.endpoint_id.clone();
                let eid2 = ep.endpoint_id.clone();
                let is_src = role_name == "source";
                r = r
                    .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                        let live = match s.route_chooser_model(&ckey) {
                            Some(m) => m.revision,
                            None => return,
                        };
                        dispatch_route_chooser(s, if is_src {
                            RouteChooserAction::PickSource { chooser: ckey.clone(), source: eid.clone(), revision: live }
                        } else {
                            RouteChooserAction::PickDestination { chooser: ckey.clone(), destination: eid.clone(), revision: live }
                        });
                    })
                    .on_key_preview(move |s: &mut S, ev, _tx| {
                        if ev.key != Key::Enter {
                            return false;
                        }
                        let live = match s.route_chooser_model(&ckey2) {
                            Some(m) => m.revision,
                            None => return false,
                        };
                        dispatch_route_chooser(s, if is_src {
                            RouteChooserAction::PickSource { chooser: ckey2.clone(), source: eid2.clone(), revision: live }
                        } else {
                            RouteChooserAction::PickDestination { chooser: ckey2.clone(), destination: eid2.clone(), revision: live }
                        });
                        true
                    });
            }
            section = section.child(r);
        }
        panel = panel.child(section);
    }
    // UIW110: keyboard escape layers — first the in-flight pending route,
    // then the search query. Neither touches the active pair (host truth).
    let ekey2 = model.key.clone();
    panel.on_key_preview(move |s: &mut S, ev, _tx| {
        if ev.key != Key::Escape {
            return false;
        }
        if s.route_chooser_ui().pending_source.is_some() {
            dispatch_route_chooser(s, RouteChooserAction::CancelPending { chooser: ekey2.clone() });
            return true;
        }
        if !s.route_chooser_ui().search.text.is_empty() {
            s.route_chooser_ui_mut().search.replace_text("");
            return true;
        }
        false
    })
}
