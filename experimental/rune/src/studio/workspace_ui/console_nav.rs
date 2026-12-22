//! Channel bank navigator (UIW23): host truth only — channels, groups,
//! fold state and selection are all host-supplied. Returns and master
//! render in a separate pinned section, never inside the bank. Folded
//! groups hide their members and surface the exact hidden count;
//! revealing is a typed intent, never local mutation. Keyboard moves the
//! selection cursor across visible rows only; selecting a channel inside
//! a folded group is impossible because it is not rendered. Scroll-to-
//! selected is a typed reveal request — the host owns scrolling.
//! Self-contained behind `ConsoleNavHost`.

use crate::design::{CAPTION, Tokens};
use rune::tok::space::S1;
use rune::{Cx, El, Key, col, row, text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavKind {
    Channel,
    Return,
    Master,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NavChannel {
    /// Host-supplied stable identifier.
    pub id: String,
    pub label: String,
    pub kind: NavKind,
    /// Group membership by host-supplied group key, if any.
    pub group: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConsoleNavModel {
    pub key: String,
    pub channels: Vec<NavChannel>,
    /// Folded groups, host truth. Toggling is a typed intent.
    pub folded: Vec<String>,
    pub selected: Option<String>,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConsoleNavUi {
    /// Cursor over the visible-row order (computed, never stored rows).
    pub cursor: Option<usize>,
    pub gesture_seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConsoleNavAction {
    Select { nav: String, channel: String, revision: u64 },
    ToggleGroup { nav: String, group: String, revision: u64 },
    CursorKey { nav: String, dir: i32, revision: u64 },
    CursorConfirm { nav: String, revision: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConsoleNavIntent {
    SelectRequested { nav: String, channel: String, gesture_id: u64 },
    /// Host scrolls the bank so this channel is visible.
    RevealRequested { nav: String, channel: String, gesture_id: u64 },
    GroupFoldRequested { nav: String, group: String, folded: bool, gesture_id: u64 },
}

pub trait ConsoleNavHost {
    fn console_nav_ui(&self) -> &ConsoleNavUi;
    fn console_nav_ui_mut(&mut self) -> &mut ConsoleNavUi;
    fn console_nav_model(&self, key: &str) -> Option<&ConsoleNavModel>;
    fn emit_console_nav(&mut self, intent: ConsoleNavIntent);
}

/// Visible bank rows in order: channels (not returns/master) whose group
/// is not folded. Pure — render and keyboard share this exact order.
pub fn visible_rows(model: &ConsoleNavModel) -> Vec<&NavChannel> {
    model.channels.iter().filter(|c| {
        c.kind == NavKind::Channel
            && !c.group.as_ref().is_some_and(|g| model.folded.contains(g))
    }).collect()
}

/// Exact hidden count for a folded group (or any group).
pub fn hidden_count(model: &ConsoleNavModel, group: &str) -> usize {
    model.channels.iter().filter(|c| c.group.as_deref() == Some(group)).count()
}

/// Pinned rows: returns then master, in supplied order.
pub fn pinned_rows(model: &ConsoleNavModel) -> Vec<&NavChannel> {
    model.channels.iter().filter(|c| c.kind != NavKind::Channel).collect()
}

pub fn reduce<S: ConsoleNavHost>(s: &mut S, action: ConsoleNavAction) -> Vec<ConsoleNavIntent> {
    match action {
        ConsoleNavAction::Select { nav, channel, revision } => {
            let Some(model) = s.console_nav_model(&nav) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            // Only visible rows can be selected — hidden members of folded
            // groups refuse, because the user cannot see what they chose.
            if !visible_rows(model).iter().any(|c| c.id == channel)
                && !pinned_rows(model).iter().any(|c| c.id == channel)
            {
                return vec![];
            }
            let ui = s.console_nav_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![
                ConsoleNavIntent::SelectRequested { nav: nav.clone(), channel: channel.clone(), gesture_id: id },
                ConsoleNavIntent::RevealRequested { nav, channel, gesture_id: id },
            ]
        }
        ConsoleNavAction::ToggleGroup { nav, group, revision } => {
            let Some(model) = s.console_nav_model(&nav) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            if hidden_count(model, &group) == 0 {
                return vec![]; // groups with no members are not foldable truth
            }
            let folded = !model.folded.contains(&group);
            let ui = s.console_nav_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![ConsoleNavIntent::GroupFoldRequested { nav, group, folded, gesture_id: id }]
        }
        ConsoleNavAction::CursorKey { nav, dir, revision } => {
            let Some(model) = s.console_nav_model(&nav) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let n = visible_rows(model).len();
            if n == 0 {
                return vec![];
            }
            let ui = s.console_nav_ui_mut();
            let next = match ui.cursor {
                None => 0usize,
                Some(c) => (c as i32 + dir).clamp(0, n as i32 - 1) as usize,
            };
            ui.cursor = Some(next);
            vec![]
        }
        ConsoleNavAction::CursorConfirm { nav, revision } => {
            let Some(model) = s.console_nav_model(&nav) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let cursor = s.console_nav_ui().cursor;
            let Some(c) = cursor else { return vec![] };
            let rows = visible_rows(model);
            let Some(channel) = rows.get(c) else { return vec![] };
            let channel = channel.id.clone();
            let ui = s.console_nav_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![
                ConsoleNavIntent::SelectRequested { nav: nav.clone(), channel: channel.clone(), gesture_id: id },
                ConsoleNavIntent::RevealRequested { nav, channel, gesture_id: id },
            ]
        }
    }
}

pub fn dispatch_console_nav<S: ConsoleNavHost>(s: &mut S, action: ConsoleNavAction) {
    for intent in reduce(s, action) {
        s.emit_console_nav(intent);
    }
}

pub fn view<S: ConsoleNavHost + 'static>(_s: &S, _cx: &mut Cx<S>, t: Tokens, model: &ConsoleNavModel) -> El {
    let key = format!("wui-nav-{}", model.key);
    let nkey = model.key.clone();
    let revision = model.revision;

    let mut bank = col()
        .key(key.clone())
        .role("listbox")
        .label("Channel bank")
        .gap(S1)
        .focusable(true)
        .on_key_preview(move |s: &mut S, ev, _tx| {
            let live = match s.console_nav_model(&nkey) {
                Some(m) => m.revision,
                None => return false,
            };
            match ev.key {
                Key::Down => {
                    dispatch_console_nav(s, ConsoleNavAction::CursorKey { nav: nkey.clone(), dir: 1, revision: live });
                    true
                }
                Key::Up => {
                    dispatch_console_nav(s, ConsoleNavAction::CursorKey { nav: nkey.clone(), dir: -1, revision: live });
                    true
                }
                Key::Enter => {
                    dispatch_console_nav(s, ConsoleNavAction::CursorConfirm { nav: nkey.clone(), revision: live });
                    true
                }
                _ => false,
            }
        });

    let visible = visible_rows(model);
    let cursor = _s.console_nav_ui().cursor;
    for (i, ch) in visible.iter().enumerate() {
        let selected = model.selected.as_deref() == Some(&ch.id);
        let is_cursor = cursor == Some(i);
        let label = if selected {
            format!("● {}", ch.label)
        } else if is_cursor {
            format!("› {}", ch.label)
        } else {
            ch.label.clone()
        };
        bank = bank.child(
            row()
                .key(format!("{key}-ch-{}", ch.id))
                .child(
                    text(label)
                        .font(CAPTION)
                        .color(if selected { t.accent } else { t.text })
                        .key(format!("{key}-ch-label-{i}")),
                ),
        );
    }
    // Folded groups: exact hidden count, keyboard reveal.
    let mut groups: Vec<String> = Vec::new();
    for c in &model.channels {
        if let Some(g) = &c.group {
            if model.folded.contains(g) && !groups.contains(g) {
                groups.push(g.clone());
            }
        }
    }
    for g in groups {
        let count = hidden_count(model, &g);
        bank = bank.child(
            row()
                .key(format!("{key}-folded-{g}"))
                .child(
                    text(format!("{g} — {count} hidden"))
                        .font(CAPTION)
                        .color(t.secondary)
                        .key(format!("{key}-folded-label-{g}")),
                ),
        );
    }
    // Pinned section: returns + master, separate.
    let mut pinned = col().key(format!("{key}-pinned")).role("group").label("Returns and master");
    for ch in pinned_rows(model) {
        let kind = if ch.kind == NavKind::Master { "master" } else { "return" };
        pinned = pinned.child(
            row()
                .key(format!("{key}-pin-{}", ch.id))
                .child(
                    text(format!("{} ({kind})", ch.label))
                        .font(CAPTION)
                        .color(t.text)
                        .key(format!("{key}-pin-label-{}", ch.id)),
                ),
        );
    }
    let _ = revision;
    col().key(format!("{key}-outer")).child(bank).child(pinned)
}
