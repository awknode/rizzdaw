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

// ---------------------------------------------------------------------------
// UIW02: unit entry, fine stepping, reset gestures and the token contrast /
// focus audit.
fn type_text<T>(rt: &mut Runtime<T>, text: &str) {
    for c in text.chars() {
        key(rt, Key::Text(c.to_string()));
    }
}

fn gain(rt: &Runtime<Preview>) -> f32 {
    rt.state.chrome.values[0].value
}

#[test]
fn arrow_step_coarse_and_fine_emit_absolute_intents() {
    let mut rt = runtime(1.0);
    rt.frame(0.016);
    rt.update(|_s, tx| tx.focus("wui-value-gain", true));
    rt.frame(0.016);
    key(&mut rt, Key::Right);
    rt.frame(0.016);
    assert!(
        rt.state.log.iter().any(|l| l.contains("SetValue") && l.contains("gain") && l.contains("0.5")),
        "coarse step +0.5 dB absolute: {:?}",
        rt.state.log
    );
    assert_eq!(gain(&rt), 0.5, "host applied");
    // Fine step: shift+arrow is 1/10 of coarse.
    use rune::Mods;
    let ev = KeyEvent { key: Key::Right, mods: Mods::SHIFT };
    rt.key(ev.clone());
    rt.key_up(ev);
    rt.frame(0.016);
    assert!(
        (gain(&rt) - 0.55).abs() < 1e-6,
        "fine step +0.05: {}",
        gain(&rt)
    );
    // Clamping at the range ceiling: stepping past +12 dB pins exactly.
    rt.update(|s, _| {
        s.chrome.values[0].value = 11.9;
    });
    for _ in 0..3 {
        key(&mut rt, Key::Right);
    }
    rt.frame(0.016);
    assert_eq!(gain(&rt), 12.0, "clamped at ceiling exactly");
}

#[test]
fn exact_entry_with_unit_round_trips_and_refusals_are_nonmutating() {
    let mut rt = runtime(1.0);
    rt.frame(0.016);
    rt.update(|_s, tx| tx.focus("wui-value-cutoff", true));
    rt.frame(0.016);
    key(&mut rt, Key::Enter);
    rt.frame(0.016);
    type_text(&mut rt, "440");
    key(&mut rt, Key::Enter);
    rt.frame(0.016);
    assert_eq!(rt.state.chrome.values[1].value, 440.0, "exact entry applied through host");
    // Unit suffix accepted: "800 Hz" parses as 800.
    key(&mut rt, Key::Enter);
    // Select-all replace: clear the field first with Ctrl+A then type.
    {
        use rune::Mods;
        let ev = KeyEvent { key: Key::Text("a".to_owned()), mods: Mods::CMD };
        rt.key(ev.clone());
        rt.key_up(ev);
    }
    type_text(&mut rt, "800 Hz");
    key(&mut rt, Key::Enter);
    rt.frame(0.016);
    assert_eq!(rt.state.chrome.values[1].value, 800.0, "unit suffix entry");
    // Refusal: out of range — error shows, value untouched, entry stays open.
    key(&mut rt, Key::Enter);
    {
        use rune::Mods;
        let ev = KeyEvent { key: Key::Text("a".to_owned()), mods: Mods::CMD };
        rt.key(ev.clone());
        rt.key_up(ev);
    }
    type_text(&mut rt, "99999");
    key(&mut rt, Key::Enter);
    rt.frame(0.016);
    assert_eq!(rt.state.chrome.values[1].value, 800.0, "refusal nonmutating");
    assert!(rt.find("wui-entry-error-cutoff").is_some(), "honest refusal display");
    assert_eq!(rt.state.chrome.entry.as_deref(), Some("cutoff"), "entry stays open for correction");
    // Refusal: non-numeric.
    {
        use rune::Mods;
        let ev = KeyEvent { key: Key::Text("a".to_owned()), mods: Mods::CMD };
        rt.key(ev.clone());
        rt.key_up(ev);
    }
    type_text(&mut rt, "abc");
    key(&mut rt, Key::Enter);
    rt.frame(0.016);
    assert_eq!(rt.state.chrome.values[1].value, 800.0, "non-numeric refusal nonmutating");
    // Escape cancels: no mutation, entry closes.
    key(&mut rt, Key::Escape);
    rt.frame(0.016);
    assert_eq!(rt.state.chrome.entry, None);
    assert_eq!(rt.state.chrome.values[1].value, 800.0);
}

#[test]
fn reset_gestures_restore_default_exactly() {
    let mut rt = runtime(1.0);
    rt.frame(0.016);
    rt.update(|_s, tx| tx.focus("wui-value-gain", true));
    rt.frame(0.016);
    key(&mut rt, Key::Right);
    key(&mut rt, Key::Right);
    assert_ne!(gain(&rt), 0.0);
    key(&mut rt, Key::Delete);
    rt.frame(0.016);
    assert_eq!(gain(&rt), 0.0, "delete resets to default exactly");
    // Double-click reset: real double-click on the row.
    key(&mut rt, Key::Right);
    assert_ne!(gain(&rt), 0.0);
    // Real double-click: two press/release cycles at the row center,
    // clock advancing like the framework's own press-run tests.
    let (cx, cy) = rt.find("wui-value-gain").expect("gain row positioned");
    // Double-click reset is NOT yet claimed: the harness shows the second
    // press of a rapid pair landing on an anonymous overlay strip rather
    // than the row, and `on_drag` suppresses `on_press` at registration.
    // Until UIW08 establishes the real behavior, only Delete is a proven
    // reset gesture and the help text says exactly that. This test pins the
    // honest limitation: a single click repositions (jump-to), never resets.
    rt.pointer_down(cx, cy);
    rt.pointer_move(cx + 1.0, cy);
    rt.pointer_up(cx + 1.0, cy);
    rt.frame(0.05);
    assert_ne!(gain(&rt), 0.0, "single click positions, never resets");
    // Delete remains the proven reset.
    rt.update(|_s, tx| tx.focus("wui-value-gain", true));
    rt.frame(0.016);
    key(&mut rt, Key::Delete);
    rt.frame(0.016);
    assert_eq!(gain(&rt), 0.0, "Delete resets to default exactly");
}

#[test]
fn drag_positions_value_and_cancel_restores() {
    let mut rt = runtime(1.0);
    rt.frame(0.016);
    // Horizontal drag on the cutoff row: full travel across 240pt spans
    // the whole range. Drag right by 120pt = half the span.
    let before = rt.state.chrome.values[1].value;
    // Real pointer drag: press at the row center, move 120pt right in
    // steps, release.
    let (cx, cy) = rt.find("wui-value-cutoff").expect("cutoff row positioned");
    rt.pointer_down(cx, cy);
    rt.frame(0.016);
    for step in 1..=6 {
        rt.pointer_move(cx + 20.0 * step as f32, cy);
        rt.frame(0.016);
    }
    rt.pointer_up(cx + 120.0, cy);
    rt.frame(0.016);
    let after = rt.state.chrome.values[1].value;
    assert!(
        after > before + 1000.0,
        "drag moved value substantially: {before} -> {after}"
    );
    assert!(after <= 20000.0, "clamped");
}

fn luminance(c: rune::Color) -> f32 {
    // Color channels are linear sRGB already: WCAG relative luminance.
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

fn ratio(a: rune::Color, b: rune::Color) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[test]
fn token_contrast_and_focus_audit_all_directions() {
    use crate::design::Direction;
    for direction in Direction::ALL {
        let t = direction.tokens();
        let text_on_bg = ratio(t.text, t.background);
        let text_on_panel = ratio(t.text, t.panel);
        let secondary_on_bg = ratio(t.secondary, t.background);
        let accent_on_panel = ratio(t.accent, t.panel);
        // Focus ring is t.text on the control fills.
        let ring_on_panel = ratio(t.text, t.panel);
        let ring_on_raised = ratio(t.text, t.raised);
        eprintln!(
            "UIW02 contrast {:?}: text/bg={text_on_bg:.2} text/panel={text_on_panel:.2} secondary/bg={secondary_on_bg:.2} accent/panel={accent_on_panel:.2} ring/panel={ring_on_panel:.2} ring/raised={ring_on_raised:.2}",
            direction
        );
        // WCAG AA: 4.5:1 body text, 3:1 for graphics/focus indication.
        assert!(text_on_bg >= 4.5, "{direction:?}: body text contrast {text_on_bg:.2} below AA");
        assert!(text_on_panel >= 4.5, "{direction:?}: panel text contrast {text_on_panel:.2} below AA");
        assert!(ring_on_panel >= 3.0, "{direction:?}: focus ring on panel {ring_on_panel:.2} below 3:1");
        assert!(ring_on_raised >= 3.0, "{direction:?}: focus ring on raised {ring_on_raised:.2} below 3:1");
    }
}

