//! The tab strip: host-supplied tabs with their honest state (active target,
//! follow, pin, maximized, modified, disabled), plus the pin/follow/maximize
//! controls for the active tab. Keyboard contract: Left/Right move the
//! roving focus with wrap, Home/End jump, Enter/Space activates. Nothing
//! here binds a global shortcut — keys only act while the strip holds focus.

use super::state::{Action, State, Tab};
use super::{Host, dispatch};
use crate::design::{CAPTION, LABEL, Tokens};
use rune::tok::space::{S1, S2};
use rune::{El, Key, col, row, text};

fn badge(t: Tokens, label: &str, key: String) -> El {
    row()
        .key(key)
        .center()
        .px(S1)
        .h(14.0)
        .radius(3.0)
        .border(1.0, t.stroke)
        .child(text(label).font(CAPTION).color(t.secondary))
}

fn tab_face<S: Host + 'static>(state: &State, t: Tokens, index: usize, tab: &Tab) -> El {
    let active = state.active.as_deref() == Some(tab.key.as_str());
    let focused = state.focus == index;
    let disabled = tab.disabled.is_some();
    let key = format!("wui-tab-{}", tab.key);
    let mut title_row = row().center_y().gap(S1);
    if tab.modified {
        // Unsaved dot — shape, not a font glyph, so it renders identically
        // on every platform.
        title_row = title_row.child(
            col()
                .key(format!("wui-modified-{}", tab.key))
                .size(6.0, 6.0)
                .radius(3.0)
                .fill(t.accent),
        );
    }
    title_row = title_row.child(
        text(tab.title.clone())
            .font(LABEL)
            .color(if disabled {
                t.secondary
            } else if active {
                t.accent
            } else {
                t.text
            }),
    );
    let mut face = col()
        .key(key.clone())
        .role("tab")
        .label(tab.title.clone())
        .gap(S1 / 2.0)
        .padding(S2)
        .radius(5.0)
        .border(
            1.0,
            if active {
                t.accent
            } else if focused {
                t.text
            } else {
                t.stroke
            },
        )
        .fill(if active { t.raised } else { t.panel })
        .child(title_row);
    // State badges are host truth, rendered as small honest chips — never
    // invented, hidden when false.
    let mut badges = row().gap(S1);
    let mut any = false;
    if tab.pinned {
        badges = badges.child(badge(t, "pinned", format!("wui-badge-pin-{}", tab.key)));
        any = true;
    }
    if tab.follow {
        badges = badges.child(badge(t, "follow", format!("wui-badge-follow-{}", tab.key)));
        any = true;
    }
    if tab.maximized {
        badges = badges.child(badge(t, "max", format!("wui-badge-max-{}", tab.key)));
        any = true;
    }
    if any {
        face = face.child(badges);
    }
    let help = match &tab.disabled {
        Some(reason) => format!("{} — unavailable: {reason}", tab.title),
        None => format!(
            "{}. Arrows move between tabs, Enter activates.",
            tab.title
        ),
    };
    face = face.help(help);
    // One interaction path for enabled and disabled tabs alike: the
    // reducer is the single honest gate — ClickTab/ActivateFocused move the
    // roving focus (disabled stays discoverable) but never emit activation
    // for an inert tab.
    let face = t.interactive(face).focus_selected(focused).instant_changes();
    let tab_key = tab.key.clone();
    face
        .on_press(move |s: &mut S| dispatch(s, Action::ClickTab(tab_key.clone())))
        .on_key_preview(move |s: &mut S, ev, _tx| {
            if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
                return false;
            }
            match ev.key {
                Key::Left => {
                    dispatch(s, Action::MoveFocus(-1));
                    true
                }
                Key::Right => {
                    dispatch(s, Action::MoveFocus(1));
                    true
                }
                Key::Home => {
                    dispatch(s, Action::FocusFirst);
                    true
                }
                Key::End => {
                    dispatch(s, Action::FocusLast);
                    true
                }
                Key::Enter => {
                    dispatch(s, Action::ActivateFocused);
                    true
                }
                _ => false,
            }
        })
}

fn state_toggle<S: Host + 'static>(
    t: Tokens,
    label: &str,
    key: &str,
    on: bool,
    action: Action,
) -> El {
    let face = row()
        .key(format!("wui-{key}"))
        .role("button")
        .label(label)
        .center()
        .h(24.0)
        .px(S2)
        .radius(4.0)
        .border(1.0, if on { t.accent } else { t.stroke })
        .fill(if on { t.raised } else { t.panel })
        .child(
            text(label)
                .font(CAPTION)
                .color(if on { t.accent } else { t.secondary }),
        );
    t.interactive(face)
        .press_on_return()
        .on_press(move |s: &mut S| dispatch(s, action.clone()))
}

/// The strip. Tabs left, active-tab state controls right.
pub fn view<S: Host + 'static>(s: &S, t: Tokens) -> El {
    let state = s.workspace_ui();
    let mut strip = row()
        .key("wui-strip")
        .role("tablist")
        .label("Workspace tabs")
        .center_y()
        .gap(S2)
        .padding(S2);
    for (index, tab) in state.tabs.iter().enumerate() {
        strip = strip.child(tab_face::<S>(state, t, index, tab));
    }
    if let Some(active_key) = state.active.clone() {
        if let Some(active) = state.tabs.iter().find(|tb| tb.key == active_key) {
            let mut controls = row().center_y().gap(S1);
            controls = controls.child(state_toggle::<S>(
                t,
                "Pin",
                "pin",
                active.pinned,
                Action::TogglePin,
            ));
            controls = controls.child(state_toggle::<S>(
                t,
                "Follow",
                "follow",
                active.follow,
                Action::ToggleFollow,
            ));
            controls = controls.child(state_toggle::<S>(
                t,
                "Maximize",
                "maximize",
                active.maximized,
                Action::ToggleMaximize,
            ));
            strip = strip.child(col().grow(1.0)).child(
                col().key("wui-active-controls").child(controls),
            );
        }
    }
    strip
}
