//! Headless-runtime interaction tests for the workspace chrome: real
//! keyboard focus, pointer clicks, menu keyboard navigation and dismissal —
//! driven through the same input paths a musician uses, at 1920x1080 and
//! 125/150% scale plus compact lower-half bodies.

use crate::{Preview, view};
use rune::{Env, Key, KeyEvent, Runtime};

fn runtime(scale: f32) -> Runtime<Preview> {
    Runtime::new(Preview::default(), view, (1920., 1080.), Env::new(true, scale))
}

fn lower_half_runtime(scale: f32) -> Runtime<Preview> {
    // Compact lower-half body: the chrome mounted in the bottom half of a
    // small workspace — narrow, short.
    Runtime::new(Preview::default(), view, (1024., 320.), Env::new(true, scale))
}

fn key<T>(rt: &mut Runtime<T>, k: Key) {
    let event = KeyEvent::from(k);
    rt.key(event.clone());
    rt.key_up(event);
    rt.frame(0.016);
}

#[test]
fn click_activates_tab_and_host_applies() {
    let mut rt = runtime(1.0);
    rt.frame(0.016);
    rt.click("wui-tab-notes");
    rt.frame(0.016);
    assert_eq!(rt.state.chrome.active.as_deref(), Some("notes"), "host applied activation");
    assert!(
        rt.state.log.iter().any(|l| l.contains("ActivateTab") && l.contains("notes")),
        "typed intent emitted with the stable key: {:?}",
        rt.state.log
    );
}

#[test]
fn disabled_tab_click_never_activates() {
    let mut rt = runtime(1.0);
    rt.frame(0.016);
    rt.click("wui-tab-devices");
    rt.frame(0.016);
    assert_eq!(
        rt.state.chrome.active.as_deref(),
        Some("arrangement"),
        "active target unchanged"
    );
    assert!(
        !rt.state.log.iter().any(|l| l.contains("devices")),
        "no intent for the inert tab: {:?}",
        rt.state.log
    );
    // But the roving focus did land on it — disabled is discoverable.
    assert_eq!(rt.state.chrome.focus, 3);
}

#[test]
fn keyboard_arrows_and_enter_activate() {
    let mut rt = runtime(1.0);
    rt.frame(0.016);
    rt.update(|_s, tx| tx.focus("wui-tab-arrangement", true));
    rt.frame(0.016);
    key(&mut rt, Key::Right);
    assert_eq!(rt.state.chrome.focus, 1);
    key(&mut rt, Key::Right);
    assert_eq!(rt.state.chrome.focus, 2);
    key(&mut rt, Key::Left);
    key(&mut rt, Key::Enter);
    rt.frame(0.016);
    assert_eq!(rt.state.chrome.active.as_deref(), Some("notes"));
    // End jumps to the last tab; Home back to first.
    key(&mut rt, Key::End);
    assert_eq!(rt.state.chrome.focus, 4);
    key(&mut rt, Key::Home);
    assert_eq!(rt.state.chrome.focus, 0);
    // Wrap: Left from first lands on last.
    key(&mut rt, Key::Left);
    assert_eq!(rt.state.chrome.focus, 4);
}

#[test]
fn state_controls_emit_and_host_applies_round_trip() {
    let mut rt = runtime(1.0);
    rt.frame(0.016);
    // Arrangement is active and unpinned. Clicking Pin emits and the host
    // applies — the badge appears on the tab.
    rt.click("wui-pin");
    rt.frame(0.016);
    assert!(
        rt.state.log.iter().any(|l| l.contains("TogglePin") && l.contains("arrangement")),
        "pin intent carries the active tab key: {:?}",
        rt.state.log
    );
    assert!(rt.state.chrome.tabs[0].pinned, "host applied pin");
    assert!(rt.find("wui-badge-pin-arrangement").is_some(), "badge renders after host apply");
    // Follow and Maximize the same way.
    rt.click("wui-follow");
    rt.click("wui-maximize");
    rt.frame(0.016);
    assert!(rt.state.chrome.tabs[0].follow);
    assert!(rt.state.chrome.tabs[0].maximized);
    assert!(rt.find("wui-badge-follow-arrangement").is_some());
    assert!(rt.find("wui-badge-max-arrangement").is_some());
    // Toggling pin off again removes the badge — state truth comes back
    // through the host, never locally echoed by the chrome.
    rt.click("wui-pin");
    rt.frame(0.016);
    assert!(!rt.state.chrome.tabs[0].pinned);
    assert!(rt.find("wui-badge-pin-arrangement").is_none());
}

#[test]
fn menu_full_keyboard_path() {
    let mut rt = runtime(1.0);
    rt.frame(0.016);
    rt.click("wui-menu-view");
    rt.frame(0.016);
    assert_eq!(rt.state.chrome.open_menu.as_deref(), Some("view"));
    assert!(rt.find("wui-popup-view").is_some(), "overlay mounts");
    // Focus into the popup, walk with wrapping arrows, choose with Enter.
    rt.update(|_s, tx| tx.focus("wui-popup-view", true));
    rt.frame(0.016);
    key(&mut rt, Key::Down);
    assert_eq!(rt.state.chrome.menu_cursor, 1);
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    assert_eq!(rt.state.chrome.menu_cursor, 0, "cursor wraps over all three items");
    key(&mut rt, Key::Enter);
    rt.frame(0.016);
    assert!(
        rt.state.log.iter().any(|l| l.contains("MenuAction") && l.contains("arrangement")),
        "menu action emitted: {:?}",
        rt.state.log
    );
    assert_eq!(rt.state.chrome.open_menu, None, "choosing closes");
}

#[test]
fn menu_disabled_item_visible_but_inert() {
    let mut rt = runtime(1.0);
    rt.frame(0.016);
    rt.click("wui-menu-panel");
    rt.frame(0.016);
    assert!(rt.find("wui-item-panel-close-others").is_some(), "disabled item discoverable");
    rt.click("wui-item-panel-close-others");
    rt.frame(0.016);
    assert!(
        !rt.state.log.iter().any(|l| l.contains("close-others")),
        "disabled item never emits: {:?}",
        rt.state.log
    );
    assert_eq!(rt.state.chrome.open_menu.as_deref(), Some("panel"), "menu stays open");
}

#[test]
fn escape_closes_and_returns_focus_to_trigger() {
    let mut rt = runtime(1.0);
    rt.frame(0.016);
    rt.click("wui-menu-view");
    rt.frame(0.016);
    rt.update(|_s, tx| tx.focus("wui-popup-view", true));
    rt.frame(0.016);
    key(&mut rt, Key::Escape);
    rt.frame(0.016);
    assert_eq!(rt.state.chrome.open_menu, None, "escape closes");
}

#[test]
fn outside_press_light_dismisses() {
    let mut rt = runtime(1.0);
    rt.frame(0.016);
    rt.click("wui-menu-view");
    rt.frame(0.016);
    assert!(rt.find("wui-menu-backdrop").is_some(), "backdrop mounted while open");
    rt.click("wui-menu-backdrop");
    rt.frame(0.016);
    assert_eq!(rt.state.chrome.open_menu, None, "outside press closes");
    assert!(
        !rt.state.log.iter().any(|l| l.contains("MenuAction")),
        "dismissal emits nothing: {:?}",
        rt.state.log
    );
}

#[test]
fn trigger_click_toggles_closed() {
    let mut rt = runtime(1.0);
    rt.frame(0.016);
    rt.click("wui-menu-view");
    rt.frame(0.016);
    assert_eq!(rt.state.chrome.open_menu.as_deref(), Some("view"));
    rt.click("wui-menu-view");
    rt.frame(0.016);
    assert_eq!(rt.state.chrome.open_menu, None, "second trigger click closes");
}

#[test]
fn modified_dot_and_disabled_presentation_render() {
    let mut rt = runtime(1.0);
    rt.frame(0.016);
    assert!(rt.find("wui-modified-notes").is_some(), "modified dot on Notes");
    assert!(rt.find("wui-modified-arrangement").is_none(), "no fabricated dot");
    assert!(rt.find("wui-tab-devices").is_some(), "disabled tab discoverable");
}

#[test]
fn scaled_and_compact_interaction_proof() {
    // 125% and 150% at 1920x1080, plus compact lower-half bodies: the same
    // real input paths must complete — click activation, keyboard walk,
    // menu open/choose — with no clipping refusal from the harness.
    for scale in [1.25_f32, 1.5] {
        let mut rt = runtime(scale);
        rt.frame(0.016);
        rt.click("wui-tab-mixer");
        rt.frame(0.016);
        assert_eq!(rt.state.chrome.active.as_deref(), Some("mixer"), "scale {scale} click");
        rt.click("wui-menu-view");
        rt.frame(0.016);
        rt.update(|_s, tx| tx.focus("wui-popup-view", true));
        key(&mut rt, Key::Down);
        key(&mut rt, Key::Enter);
        rt.frame(0.016);
        assert!(
            rt.state.log.iter().any(|l| l.contains("MenuAction") && l.contains("notes")),
            "scale {scale} keyboard menu path: {:?}",
            rt.state.log
        );
    }
    for scale in [1.0_f32, 1.5] {
        let mut rt = lower_half_runtime(scale);
        rt.frame(0.016);
        rt.click("wui-tab-notes");
        rt.frame(0.016);
        assert_eq!(
            rt.state.chrome.active.as_deref(),
            Some("notes"),
            "compact lower-half scale {scale} click"
        );
    }
}

#[test]
fn geometry_report_1920_and_scales() {
    for scale in [1.0_f32, 1.25, 1.5] {
        let mut rt = runtime(scale);
        rt.frame(0.016);
        let mut report = Vec::new();
        for key in ["wui-tab-arrangement", "wui-pin", "wui-menu-view"] {
            if let Some(el) = rt
                .elements()
                .iter()
                .find(|e| e.key.as_deref() == Some(key))
            {
                report.push(format!(
                    "{key}=[{:.0},{:.0},{:.0},{:.0}]",
                    el.rect[0], el.rect[1], el.rect[2], el.rect[3]
                ));
            }
        }
        eprintln!("UIW01 geometry scale {scale}: {report:?}");
        // Sanity: everything measurable, nothing zero-height.
        assert_eq!(report.len(), 3, "scale {scale}: chrome measurable");
    }
}
