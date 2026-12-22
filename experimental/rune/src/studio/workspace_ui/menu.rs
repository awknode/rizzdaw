//! Chrome menus: a bar of triggers with anchored dropdown overlays. The
//! interaction contract mirrors mature desktop menu bars: click toggles,
//! arrows move with wrap, Enter/Space activates, Escape or outside-press
//! light-dismisses and focus returns to the trigger, disabled items stay
//! visible and focusable but never emit. One level only — no submenus.

use super::state::{Action, State};
use super::{Host, dispatch};
use crate::design::{CAPTION, LABEL, Tokens};
use rune::tok::space::{S1, S2, S3};
use rune::{Align, El, HasPopup, Key, Side, Tx, col, row, text};

const ITEM_H: f32 = 26.0;
const MENU_W: f32 = 220.0;

fn close_and_refocus<S: Host + 'static>(s: &mut S, tx: &mut Tx, trigger: String) {
    dispatch(s, Action::CloseMenu);
    tx.focus(trigger, false);
}

fn item_row<S: Host + 'static>(
    state: &State,
    t: Tokens,
    menu_key: &str,
    index: usize,
) -> El {
    let menu = state
        .menus
        .iter()
        .find(|m| m.key == menu_key)
        .expect("open menu exists");
    let item = &menu.items[index];
    let hot = state.menu_cursor == index;
    let key = format!("wui-item-{}-{}", menu_key, item.key);
    let mut item_row = row()
        .key(key)
        .role("menuitem")
        .label(item.label.clone())
        .center_y()
        .h(ITEM_H)
        .px(S2)
        .gap(S2)
        .radius(4.0)
        .fill(if hot { t.raised } else { t.panel })
        // High-contrast focus truth: the raised/panel fill difference is
        // measured at ~1.01:1 in some directions — effectively invisible.
        // The keyboard cursor therefore carries an accent border (cold
        // rows keep a panel-colored border so geometry never shifts).
        .border(1.0, if hot { t.accent } else { t.panel })
        .child(
            text(item.label.clone()).font(LABEL).color(if item.enabled {
                t.text
            } else {
                t.secondary
            }),
        );
    if let Some(hint) = &item.shortcut_hint {
        item_row = item_row.child(col().grow(1.0)).child(
            text(hint.clone()).font(CAPTION).color(t.secondary),
        );
    }
    if !item.enabled {
        item_row = item_row.help("Not available right now.".to_owned());
    }
    let menu_owned = menu_key.to_owned();
    let item_owned = item.key.clone();
    let interactive = t.interactive_roving(item_row).focus_selected(hot);
    if !item.enabled {
        // Discoverable but inert: hit-tested (so the press never falls
        // through to the dismiss backdrop) yet activation does nothing.
        return interactive.on_press(|_: &mut S| {});
    }
    interactive
        .press_on_return()
        .on_press(move |s: &mut S| {
            dispatch(
                s,
                Action::ClickMenuItem {
                    menu: menu_owned.clone(),
                    item: item_owned.clone(),
                },
            );
        })
}

/// The anchored dropdown for whichever menu is open, plus its outside-press
/// backdrop. Mount as the last child of the chrome root so paint and hit
/// order sit above the bar.
pub fn overlay<S: Host + 'static>(s: &S, t: Tokens) -> El {
    let state = s.workspace_ui();
    let Some(open) = state.open_menu.clone() else {
        return col().key("wui-menu-layer");
    };
    let Some(menu) = state.menus.iter().find(|m| m.key == open) else {
        return col().key("wui-menu-layer");
    };
    let trigger = format!("wui-menu-{}", menu.key);
    // Full-window dismiss scrim: hit-tested below the popup, any press
    // outside light-dismisses and focus returns to the trigger.
    let trigger_for_backdrop = trigger.clone();
    let backdrop = col()
        .key("wui-menu-backdrop")
        .size(4096.0, 4096.0)
        .anchored_backdrop(trigger.clone())
        .on_press(move |s: &mut S, tx: &mut Tx| {
            close_and_refocus(s, tx, trigger_for_backdrop.clone())
        });
    let mut list = col()
        .key(format!("wui-popup-{}", menu.key))
        .role("menu")
        .label(menu.label.clone())
        .gap(S1 / 2.0)
        .padding(S1)
        .w(MENU_W)
        .radius(6.0)
        .border(1.0, t.stroke)
        .fill(t.panel)
        .a11y_modal();
    for index in 0..menu.items.len() {
        list = list.child(item_row::<S>(state, t, &menu.key, index));
    }
    let trigger_for_keys = trigger.clone();
    let popup = list
        .focusable(true)
        .anchored(trigger.clone(), Side::Bottom, Align::Start, 2.0)
        .anchored_round()
        .on_key_preview(move |s: &mut S, ev, tx| {
            if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
                return false;
            }
            match ev.key {
                Key::Up => {
                    dispatch(s, Action::MoveMenuCursor(-1));
                    true
                }
                Key::Down => {
                    dispatch(s, Action::MoveMenuCursor(1));
                    true
                }
                Key::Enter => {
                    let before = s.workspace_ui().open_menu.clone();
                    dispatch(s, Action::ActivateMenuItem);
                    let closed = s.workspace_ui().open_menu.is_none();
                    if closed && before.is_some() {
                        tx.focus(trigger_for_keys.clone(), false);
                    }
                    true
                }
                Key::Escape => {
                    close_and_refocus(s, tx, trigger_for_keys.clone());
                    true
                }
                _ => false,
            }
        });
    col()
        .key("wui-menu-layer")
        .child(backdrop)
        .child(popup)
}

/// The menu bar itself: one trigger per host-supplied menu.
pub fn bar<S: Host + 'static>(s: &S, t: Tokens) -> El {
    let state = s.workspace_ui();
    let mut bar = row()
        .key("wui-menubar")
        .role("menubar")
        .label("Workspace menus")
        .center_y()
        .gap(S2)
        .padding(S2);
    for menu in state.menus.iter() {
        let open = state.open_menu.as_deref() == Some(menu.key.as_str());
        let key = format!("wui-menu-{}", menu.key);
        let menu_key = menu.key.clone();
        let face = row()
            .key(key)
            .role("button")
            .label(menu.label.clone())
            .has_popup(HasPopup::Menu)
            .center()
            .h(26.0)
            .px(S3)
            .radius(5.0)
            .border(1.0, if open { t.accent } else { t.stroke })
            .fill(if open { t.raised } else { t.panel })
            .child(
                text(menu.label.clone())
                    .font(LABEL)
                    .color(if open { t.accent } else { t.text }),
            );
        bar = bar.child(
            t.interactive(face)
                .press_on_return()
                .on_press(move |s: &mut S| dispatch(s, Action::ToggleMenu(menu_key.clone()))),
        );
    }
    bar
}
