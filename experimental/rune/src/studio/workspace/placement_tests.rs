use super::*;
use crate::workspace;
use rune::{AppSpec, Env, KeyEvent, Runtime};

fn mounted(size: (f32, f32)) -> anyhow::Result<Runtime<Studio>> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/afterglow/Afterglow.rizz.json");
    let mut s = Studio::new(crate::Score::load(&path, true)?);
    s.switch(crate::Page::Arrange);
    s.layout = Default::default();
    s.layout.bottom_open = true;
    s.layout.bottom_tab = crate::layout::BottomTab::Editor;
    workspace::open(&mut s);
    let mut rt = AppSpec {
        on_key: Some(crate::studio_key),
        ..AppSpec::without_init("Studio", size, crate::view)
    }
    .with_state(s)
    .on_key_capture(crate::studio_key_capture)
    .modifier_keys()
    .headless_runtime(size, Env::new(true, 1.));
    rt.frame(0.);
    settle(&mut rt);
    assert!(rt.find("arrangement").is_some());
    assert!(rt.find("compose-pane-notes").is_some());
    Ok(rt)
}

fn settle(rt: &mut Runtime<Studio>) {
    rt.settle_all();
    rt.frame(0.016);
}

fn key(rt: &mut Runtime<Studio>, key: Key, alt: bool) {
    let mut event = KeyEvent::from(key);
    event.mods.alt = alt;
    rt.key(event.clone());
    rt.key_up(event);
    settle(rt);
    settle(rt);
}

fn click(rt: &mut Runtime<Studio>, id: &str) {
    rt.click(id);
    settle(rt);
}

#[test]
fn focused_inactive_tab_previews_cancels_then_splits_below_forge() -> anyhow::Result<()> {
    let mut rt = mounted((1920., 1080.))?;
    let doc = rt.state.song.doc().clone();
    let depth = rt.state.song.ctl.undo_stack().undo_len();
    let arrangement = rt.find("arrangement").unwrap();
    let original = rt.state.workspace.lower.current().clone();
    click(&mut rt, "wui-tab-notes");
    key(&mut rt, Key::Right, false);
    assert_eq!(rt.presented_focus_key(), Some("wui-tab-automation"));
    assert_eq!(rt.state.workspace.lower.left(), Panel::Notes);
    key(&mut rt, Key::Enter, true);
    assert_eq!(rt.presented_focus_key(), Some("compose-drop-2-Below"));
    assert!(rt.find("compose-drop-3-Tab").is_none());
    key(&mut rt, Key::Down, false);
    assert_eq!(rt.presented_focus_key(), Some("compose-drop-3-Below"));
    key(&mut rt, Key::Left, false);
    assert_eq!(rt.presented_focus_key(), Some("compose-drop-3-Above"));
    assert!(
        rt.find("compose-preview-automation").unwrap().1
            < rt.find("compose-preview-forge").unwrap().1
    );
    assert!(rt.find("compose-pane-automation").is_none());
    key(&mut rt, Key::Escape, false);
    assert_eq!(rt.presented_focus_key(), Some("wui-tab-automation"));
    assert_eq!(rt.state.workspace.lower.current(), &original);
    assert!(!workspace::menu_open(&rt.state));

    key(&mut rt, Key::Enter, true);
    key(&mut rt, Key::Down, false);
    assert!(
        rt.find("compose-preview-automation").unwrap().1
            > rt.find("compose-preview-forge").unwrap().1
    );
    key(&mut rt, Key::Enter, false);
    assert_eq!(rt.presented_focus_key(), Some("wui-tab-automation"));
    assert!(rt.find("compose-placement").is_none());
    let (fx, fy) = rt.find("compose-pane-forge").unwrap();
    let (ax, ay) = rt.find("compose-pane-automation").unwrap();
    assert!(ay > fy && (ax - fx).abs() < 1.);
    assert!(rt.find("compose-pane-notes").unwrap().0 < ax);
    assert_eq!(
        rt.state.workspace.lower.current().revision(),
        original.revision() + 1
    );
    assert_eq!(rt.find("arrangement"), Some(arrangement));
    assert!(std::sync::Arc::ptr_eq(&doc, rt.state.song.doc()));
    assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth);
    Ok(())
}

#[test]
fn menu_cancel_preserves_maximized_editor_and_returns_to_menu_button() -> anyhow::Result<()> {
    let mut rt = mounted((1280., 900.))?;
    click(&mut rt, "compose-left");
    assert!(workspace::maximized(&rt.state));
    let original = rt.state.workspace.lower.current().clone();
    click(&mut rt, "wui-menu-compose");
    click(&mut rt, "wui-item-compose-move");
    key(&mut rt, Key::End, false);
    assert_eq!(rt.presented_focus_key(), Some("compose-drop-3-Right"));
    click(&mut rt, "compose-move-cancel");
    assert_eq!(rt.presented_focus_key(), Some("wui-menu-compose"));
    assert!(workspace::maximized(&rt.state));
    assert_eq!(rt.state.workspace.lower.current(), &original);
    assert!(rt.find("compose-pane-forge").is_none());
    click(&mut rt, "compose-left");
    assert!(rt.find("arrangement").is_some());
    assert!(rt.find("compose-pane-forge").is_some());
    Ok(())
}

#[test]
fn pointer_can_split_and_rejoin_beyond_the_visible_surface() -> anyhow::Result<()> {
    let mut rt = mounted((960., 840.))?;
    let first = rt.state.workspace.lower.current().clone();
    let (x, y) = rt.find("compose-left").unwrap();
    click(&mut rt, "compose-move");
    rt.pointer_down(x, y);
    rt.frame(0.016);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(!workspace::maximized(&rt.state));
    assert_eq!(rt.presented_focus_key(), Some("compose-move"));
    assert_eq!(rt.state.workspace.lower.current(), &first);

    click(&mut rt, "compose-move");
    click(&mut rt, "compose-drop-3-Right");
    settle(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some("wui-tab-notes"));
    let (x, _) = rt.find("compose-pane-notes").unwrap();
    assert!(
        (0.0..960.).contains(&x),
        "reveal the newly split Piano Roll"
    );
    assert!(workspace::mounted(&rt.state, Panel::Forge));
    assert!(workspace::mounted(&rt.state, Panel::Automation));
    assert!(workspace::mounted(&rt.state, Panel::Notes));
    assert_ne!(
        rt.state.workspace.lower.group_of(Panel::Notes),
        rt.state.workspace.lower.group_of(Panel::Automation)
    );
    click(&mut rt, "compose-move");
    click(&mut rt, "compose-drop-2-Tab");
    assert_eq!(rt.presented_focus_key(), Some("wui-tab-notes"));
    assert_eq!(
        rt.state.workspace.lower.group_of(Panel::Notes),
        rt.state.workspace.lower.group_of(Panel::Automation)
    );
    assert!(!workspace::mounted(&rt.state, Panel::Automation));
    assert!(rt.find("arrangement").is_some());
    assert!(rt.find("compose-pane-notes").is_some());
    assert!(rt.find("compose-pane-forge").is_some());
    Ok(())
}
