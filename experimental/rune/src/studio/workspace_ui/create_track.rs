//! Compact create-track action strip (UIW35): a popover listing the
//! track kinds the HOST supplies — with honest unavailable reasons —
//! operable by single click or arrows/Enter, Escape closing with focus.
//! Outside-press dismissal is host-routed: the host dispatches `Close`
//! from its global press routing (same contract as the menu scrim);
//! late choices after close, session replacement or re-invocation are
//! refused at the reducer through every path.
//! returned to the invoker. The module NEVER writes the track model and
//! never switches pages: selection is a typed intent carrying the exact
//! supplied kind key; Astra owns actual track creation. Self-contained
//! behind `CreateTrackHost` — the narrow signature Studio implements:
//!
//! ```ignore
//! impl CreateTrackHost for Studio {
//!     fn create_track_ui(&self) -> &CreateTrackUi;
//!     fn create_track_ui_mut(&mut self) -> &mut CreateTrackUi;
//!     fn create_track_model(&self, key: &str) -> Option<&CreateTrackModel>;
//!     fn emit_create_track(&mut self, intent: CreateTrackIntent);
//! }
//! ```

use crate::design::{CAPTION, Tokens};
use rune::tok::space::S1;
use rune::{Cx, El, Key, col, row, text};

#[derive(Clone, Debug, PartialEq)]
pub struct TrackKind {
    /// Host-supplied stable kind key — the identity every intent carries.
    pub kind: String,
    pub label: String,
    /// Honest unavailability with exact reason (e.g. "Drum Rack requires
    /// a kit — none loaded"). `None` means available. Unavailable kinds
    /// stay visible for discoverability but never emit.
    pub unavailable_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CreateTrackModel {
    pub key: String,
    pub kinds: Vec<TrackKind>,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreateTrackUi {
    /// Whether the popover is open — interaction state, chrome-owned.
    pub open: bool,
    /// Roving cursor over kinds (available and unavailable alike —
    /// unavailable stays focusable for discoverability).
    pub cursor: usize,
    pub gesture_seq: u64,
    /// Invocation generation — incremented on every Open. Choices carry
    /// the generation they were rendered with; a queued choice from a
    /// dismissed invocation can never land in a reopened session even
    /// though the model key is reused.
    pub invocation: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CreateTrackAction {
    Open { strip: String },
    Close { strip: String },
    CursorKey { strip: String, dir: i32, revision: u64 },
    /// Window paging — clamps at bounds, never wraps: paging past the end
    /// lands on the last row rather than cycling back to the top.
    PageKey { strip: String, dir: i32, revision: u64 },
    /// Confirm the kind under the cursor.
    Confirm { strip: String, revision: u64, invocation: u64 },
    /// Pointer selection of an exact kind.
    Choose { strip: String, kind: String, revision: u64, invocation: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum CreateTrackIntent {
    /// Typed creation request — the host owns everything after this.
    CreateRequested { strip: String, kind: String, gesture_id: u64 },
}

pub trait CreateTrackHost {
    fn create_track_ui(&self) -> &CreateTrackUi;
    fn create_track_ui_mut(&mut self) -> &mut CreateTrackUi;
    fn create_track_model(&self, key: &str) -> Option<&CreateTrackModel>;
    fn emit_create_track(&mut self, intent: CreateTrackIntent);
}

pub fn reduce<S: CreateTrackHost>(s: &mut S, action: CreateTrackAction) -> Vec<CreateTrackIntent> {
    match action {
        CreateTrackAction::Open { strip } => {
            let Some(model) = s.create_track_model(&strip) else {
                return vec![];
            };
            // UIW45: the cursor lands on the first AVAILABLE kind — an
            // unavailable first entry is never pre-selected as if it were
            // a valid choice. All-unavailable lists land at 0 honestly
            // (the rows still show their exact reasons).
            let first_available = model.kinds.iter()
                .position(|k| k.unavailable_reason.is_none())
                .unwrap_or(0);
            let ui = s.create_track_ui_mut();
            ui.open = true;
            ui.cursor = first_available;
            ui.invocation += 1;
            vec![]
        }
        CreateTrackAction::Close { strip } => {
            if s.create_track_model(&strip).is_none() {
                return vec![];
            }
            s.create_track_ui_mut().open = false;
            vec![]
        }
        CreateTrackAction::CursorKey { strip, dir, revision } => {
            let Some(model) = s.create_track_model(&strip) else { return vec![] };
            if model.revision != revision || model.kinds.is_empty() {
                return vec![];
            }
            let n = model.kinds.len() as i32;
            let ui = s.create_track_ui_mut();
            ui.cursor = (ui.cursor as i32 + dir).rem_euclid(n) as usize;
            vec![]
        }
        CreateTrackAction::PageKey { strip, dir, revision } => {
            let Some(model) = s.create_track_model(&strip) else { return vec![] };
            if model.revision != revision || model.kinds.is_empty() {
                return vec![];
            }
            let n = model.kinds.len() as i32;
            let ui = s.create_track_ui_mut();
            ui.cursor = (ui.cursor as i32 + dir).clamp(0, n - 1) as usize;
            vec![]
        }
        CreateTrackAction::Confirm { strip, revision, invocation } => {
            let Some(model) = s.create_track_model(&strip) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            if !s.create_track_ui().open {
                return vec![]; // late choice after close — ignored
            }
            if s.create_track_ui().invocation != invocation {
                return vec![]; // UIW55: queued choice from a dismissed invocation
            }
            let cursor = s.create_track_ui().cursor;
            let Some(kind) = model.kinds.get(cursor) else { return vec![] };
            if kind.unavailable_reason.is_some() {
                return vec![]; // unavailable never emits
            }
            let key = kind.kind.clone();
            let ui = s.create_track_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            ui.open = false; // choosing closes — focus return is the view's job
            vec![CreateTrackIntent::CreateRequested { strip, kind: key, gesture_id: id }]
        }
        CreateTrackAction::Choose { strip, kind, revision, invocation } => {
            let Some(model) = s.create_track_model(&strip) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            if !s.create_track_ui().open {
                return vec![]; // late choice after close — ignored
            }
            if s.create_track_ui().invocation != invocation {
                return vec![]; // UIW55: queued choice from a dismissed invocation
            }
            let Some(k) = model.kinds.iter().find(|k| k.kind == kind) else { return vec![] };
            if k.unavailable_reason.is_some() {
                return vec![]; // unavailable never emits
            }
            let key = kind.clone();
            let ui = s.create_track_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            ui.open = false;
            vec![CreateTrackIntent::CreateRequested { strip, kind: key, gesture_id: id }]
        }
    }
}

pub fn dispatch_create_track<S: CreateTrackHost>(s: &mut S, action: CreateTrackAction) {
    for intent in reduce(s, action) {
        s.emit_create_track(intent);
    }
}

/// The strip: a trigger button plus, when open, the compact popover.
/// `invoker_key` is the element focus returns to on Escape/close — the
/// host names it because only the host knows its own chrome.
pub fn view<S: CreateTrackHost + 'static>(_s: &S, _cx: &mut Cx<S>, t: Tokens, model: &CreateTrackModel, invoker_key: &str) -> El {
    let key = format!("wui-ct-{}", model.key);
    let ui = _s.create_track_ui();
    let inv = ui.invocation; // generation this render belongs to (UIW55)
    let ckey = model.key.clone();
    let ckey2 = model.key.clone();

    let mut panel = col()
        .key(key.clone())
        .role("group")
        .label("Create track")
        .gap(S1);

    // Trigger: single click or keyboard opens. No page switch — the
    // popover mounts inline in place.
    panel = panel.child(
        row()
            .key(format!("{key}-trigger"))
            .focusable(true)
            .role("button")
            .label("create track")
            .child(text(if ui.open { "create track ▴" } else { "create track ▾" }).font(CAPTION).color(t.accent).key(format!("{key}-trigger-label")))
            .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                let open = s.create_track_ui().open;
                dispatch_create_track(s, if open {
                    CreateTrackAction::Close { strip: ckey.clone() }
                } else {
                    CreateTrackAction::Open { strip: ckey.clone() }
                });
                if !open {
                    // UIW45: opening hands focus straight into the list —
                    // arrows/Enter work with no manual focus step.
                    tx.focus(format!("wui-ct-{}-popover", ckey), true);
                }
            })
            .on_key_preview(move |s: &mut S, ev, tx| {
                if ev.key != Key::Enter {
                    return false;
                }
                let open = s.create_track_ui().open;
                dispatch_create_track(s, if open {
                    CreateTrackAction::Close { strip: ckey2.clone() }
                } else {
                    CreateTrackAction::Open { strip: ckey2.clone() }
                });
                if !open {
                    tx.focus(format!("wui-ct-{}-popover", ckey2), true);
                }
                true
            }),
    );

    if ui.open {
        let ckey3 = model.key.clone();
        let invoker = invoker_key.to_owned();
        let invoker2 = invoker_key.to_owned();
        let mut list = col()
            .key(format!("{key}-popover"))
            .role("listbox")
            .label("track kinds")
            .gap(S1)
            .on_key_preview(move |s: &mut S, ev, tx| {
                let live = match s.create_track_model(&ckey3) {
                    Some(m) => m.revision,
                    None => return false,
                };
                match ev.key {
                    Key::Down => {
                        dispatch_create_track(s, CreateTrackAction::CursorKey { strip: ckey3.clone(), dir: 1, revision: live });
                        true
                    }
                    Key::Up => {
                        dispatch_create_track(s, CreateTrackAction::CursorKey { strip: ckey3.clone(), dir: -1, revision: live });
                        true
                    }
                    Key::PageDown => {
                        dispatch_create_track(s, CreateTrackAction::PageKey { strip: ckey3.clone(), dir: 6, revision: live });
                        true
                    }
                    Key::PageUp => {
                        dispatch_create_track(s, CreateTrackAction::PageKey { strip: ckey3.clone(), dir: -6, revision: live });
                        true
                    }
                    Key::Enter => {
                        dispatch_create_track(s, CreateTrackAction::Confirm { strip: ckey3.clone(), revision: live, invocation: inv });
                        tx.focus(&invoker2, true);
                        true
                    }
                    // Escape closes and returns focus to the invoker.
                    Key::Escape => {
                        dispatch_create_track(s, CreateTrackAction::Close { strip: ckey3.clone() });
                        tx.focus(&invoker2, true);
                        true
                    }
                    _ => false,
                }
            });
        if model.kinds.is_empty() {
            list = list.child(
                text("No track kinds available.")
                    .font(CAPTION)
                    .color(t.secondary)
                    .key(format!("{key}-empty")),
            );
        }
        // UIW47: bounded short-height popup — at most MAX_VISIBLE_KINDS
        // rows mount, windowed around the cursor so keyboard navigation
        // always reveals the exact row; the rest is honest counts, never
        // phantom rows or overflow that intersects the editor beneath.
        const MAX_VISIBLE_KINDS: usize = 6;
        let total = model.kinds.len();
        let (wstart, wlen) = if total <= MAX_VISIBLE_KINDS {
            (0, total)
        } else {
            let half = MAX_VISIBLE_KINDS / 2;
            let start = ui.cursor.saturating_sub(half).min(total - MAX_VISIBLE_KINDS);
            (start, MAX_VISIBLE_KINDS)
        };
        if wstart > 0 {
            // UIW68: pointer windowing — the count row is also the
            // previous-window control. Keyboard users window through the
            // cursor; pointer users were stranded without this.
            let ckey_up = model.key.clone();
            list = list.child(
                row()
                    .key(format!("{key}-above"))
                    .focusable(true)
                    .role("button")
                    .label(format!("show {wstart} more above"))
                    .child(
                        text(format!("{wstart} more above"))
                            .font(CAPTION)
                            .color(t.accent)
                            .key(format!("{key}-above-label")),
                    )
                    .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                        let live = match s.create_track_model(&ckey_up) {
                            Some(m) => m.revision,
                            None => return,
                        };
                        dispatch_create_track(s, CreateTrackAction::PageKey { strip: ckey_up.clone(), dir: -(wlen as i32), revision: live });
                    }),
            );
        }
        for (i, kind) in model.kinds.iter().enumerate().skip(wstart).take(wlen) {
            let available = kind.unavailable_reason.is_none();
            let hot = ui.cursor == i;
            // Compact bounded labels — long kind names fit through the
            // Unicode-safe helper at 32 chars.
            let fitted = super::label_fit::fit(&kind.label, 32);
            let label = match &kind.unavailable_reason {
                Some(reason) => format!("{fitted} — unavailable: {}", super::label_fit::fit(reason, 24)),
                None => fitted,
            };
            let ckey_row = model.key.clone();
            let kind_key = kind.kind.clone();
            let invoker3 = invoker.clone();
            list = list.child(
                row()
                    .key(format!("{key}-kind-{}", kind.kind))
                    .focusable(true)
                    .role("option")
                    .label(format!("create {} track", kind.label))
                    .border(1.0, if hot { t.accent } else { t.panel })
                    .radius(3.0)
                    .child(
                        text(label)
                            .font(CAPTION)
                            .color(if available { t.text } else { t.secondary })
                            .key(format!("{key}-kind-label-{i}")),
                    )
                    .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                        let live = match s.create_track_model(&ckey_row) {
                            Some(m) => m.revision,
                            None => return,
                        };
                        dispatch_create_track(s, CreateTrackAction::Choose {
                            strip: ckey_row.clone(),
                            kind: kind_key.clone(),
                            invocation: inv,
                            revision: live,
                        });
                        tx.focus(&invoker3, true);
                    }),
            );
        }
        let below = total.saturating_sub(wstart + wlen);
        if below > 0 {
            let ckey_dn = model.key.clone();
            list = list.child(
                row()
                    .key(format!("{key}-below"))
                    .focusable(true)
                    .role("button")
                    .label(format!("show {below} more below"))
                    .child(
                        text(format!("{below} more below"))
                            .font(CAPTION)
                            .color(t.accent)
                            .key(format!("{key}-below-label")),
                    )
                    .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                        let live = match s.create_track_model(&ckey_dn) {
                            Some(m) => m.revision,
                            None => return,
                        };
                        dispatch_create_track(s, CreateTrackAction::PageKey { strip: ckey_dn.clone(), dir: wlen as i32, revision: live });
                    }),
            );
        }
        panel = panel.child(list);
    }
    panel
}
