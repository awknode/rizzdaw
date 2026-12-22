use super::*;
use add::{CreateTrackAction as Action, dispatch_create_track};
use rune::{Cx, Env, Key, KeyEvent, Runtime};

fn mounted() -> anyhow::Result<Runtime<Studio>> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/afterglow/Afterglow.rizz.json");
    let mut s = Studio::new(crate::Score::load(&path, true)?);
    s.switch(crate::Page::Arrange);
    s.layout = Default::default();
    s.layout.bottom_open = true;
    s.layout.bottom_tab = BottomTab::Editor;
    open(&mut s);
    let mut rt = Runtime::new(
        s,
        |s: &Studio, cx: &mut Cx<Studio>| {
            let p = Palette::new(s.style, 1600., 920., 1.);
            view(s, cx, &p, 1600., 430.)
        },
        (1600., 430.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    settle(&mut rt);
    Ok(rt)
}

// Rune queues raw input. settle_all only requests that motion land on the
// next frame; that frame actually dispatches the events and commits focus.
fn settle(rt: &mut Runtime<Studio>) {
    rt.settle_all();
    rt.frame(1. / 60.);
}

fn key(rt: &mut Runtime<Studio>, key: Key) {
    let ev = KeyEvent::from(key);
    rt.key(ev.clone());
    rt.key_up(ev);
    settle(rt);
}

fn assert_list_focus(rt: &mut Runtime<Studio>) {
    // A focus request on the list may resolve to its first focusable child.
    let list = format!("wui-ct-{}-popover", rt.state.workspace.add_model.key);
    rt.update_if(|_, tx| {
        assert!(tx.focus_within(&list), "expected focus inside {list}");
        false
    });
}

fn center(rt: &Runtime<Studio>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rt
        .elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap()
        .rect;
    (x + w * 0.5, y + h * 0.5)
}

#[test]
fn outside_press_consumes_the_gesture_and_restores_keyboard_invocation() -> anyhow::Result<()> {
    let mut rt = mounted()?;
    let before = rt.state.song.doc().tracks().len();
    let (x, y) = center(&rt, "compose-left");
    rt.click(ADD_TRIGGER);
    settle(&mut rt);
    assert!(menu_open(&rt.state));
    assert_list_focus(&mut rt);
    key(&mut rt, Key::Down);
    assert_eq!(rt.state.workspace.add_ui.cursor, 1);
    rt.pointer_down(x, y);
    rt.frame(0.016);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(!menu_open(&rt.state));
    assert!(!maximized(&rt.state));
    assert_eq!(rt.presented_focus_key(), Some(ADD_TRIGGER));
    key(&mut rt, Key::Enter);
    assert!(menu_open(&rt.state));
    assert_list_focus(&mut rt);
    assert_eq!(rt.state.workspace.add_ui.cursor, 0);
    key(&mut rt, Key::Escape);
    assert!(!menu_open(&rt.state));
    assert_eq!(rt.presented_focus_key(), Some(ADD_TRIGGER));
    assert_eq!(rt.state.song.doc().tracks().len(), before);
    // The same actual control works again after the dismissing press.
    rt.click("compose-left");
    settle(&mut rt);
    assert!(maximized(&rt.state));
    Ok(())
}

#[test]
fn keyboard_opens_on_first_available_and_reveals_a_windowed_kind() -> anyhow::Result<()> {
    let mut rt = mounted()?;
    let before = rt.state.song.doc().tracks().len();
    rt.update(|s, tx| {
        let kinds = &mut s.workspace.add_model.kinds;
        let audio = kinds.remove(0);
        for i in 0..7 {
            kinds.insert(
                0,
                add::TrackKind {
                    kind: format!("missing-{i}"),
                    label: format!("Unavailable {i}"),
                    unavailable_reason: Some("Offline".into()),
                },
            );
        }
        kinds.insert(7, audio);
        tx.focus(ADD_TRIGGER, true);
    });
    settle(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some(ADD_TRIGGER));
    key(&mut rt, Key::Enter);
    assert_list_focus(&mut rt);
    assert_eq!(rt.state.workspace.add_ui.cursor, 7);
    let prefix = format!("wui-ct-{}", rt.state.workspace.add_model.key);
    assert!(rt.find(&format!("{prefix}-above")).is_some());
    assert!(rt.find(&format!("{prefix}-kind-audio")).is_some());
    key(&mut rt, Key::Up);
    assert_eq!(rt.state.workspace.add_ui.cursor, 6);
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    assert!(!menu_open(&rt.state));
    assert_eq!(rt.state.song.doc().tracks().len(), before + 1);
    assert_eq!(rt.state.track, before);
    assert_eq!(rt.presented_focus_key(), Some(ADD_TRIGGER));
    Ok(())
}

#[test]
fn retired_list_cannot_reopen_close_or_choose_for_a_new_invocation() -> anyhow::Result<()> {
    let mut rt = mounted()?;
    let before = rt.state.song.doc().tracks().len();
    rt.click(ADD_TRIGGER);
    settle(&mut rt);
    let strip = rt.state.workspace.add_model.key.clone();
    let revision = rt.state.workspace.add_model.revision;
    let retired = rt.state.workspace.add_ui.invocation;
    rt.click(&format!("wui-ct-{strip}-trigger"));
    settle(&mut rt);
    assert!(!menu_open(&rt.state));
    assert_eq!(rt.presented_focus_key(), Some(ADD_TRIGGER));
    rt.update(|s, _| {
        dispatch_create_track(
            s,
            Action::Open {
                strip: strip.clone(),
            },
        )
    });
    settle(&mut rt);
    assert!(!menu_open(&rt.state));
    assert_eq!(rt.presented_focus_key(), Some(ADD_TRIGGER));
    key(&mut rt, Key::Enter);
    let current = rt.state.workspace.add_model.key.clone();
    assert_ne!(strip, current);
    assert!(menu_open(&rt.state));
    assert_list_focus(&mut rt);
    rt.update(|s, tx| {
        let live = s.workspace.add_model.revision;
        let invocation = s.workspace.add_ui.invocation;
        assert_ne!(invocation, retired);
        dismiss_chooser(s, tx, revision);
        dispatch_create_track(
            s,
            Action::Close {
                strip: strip.clone(),
            },
        );
        dispatch_create_track(
            s,
            Action::Confirm {
                strip: current.clone(),
                revision,
                invocation,
            },
        );
        dispatch_create_track(
            s,
            Action::Confirm {
                strip: current.clone(),
                revision: live,
                invocation: retired,
            },
        );
        // A delayed row reads the live revision. The old key must still fail.
        dispatch_create_track(
            s,
            Action::Choose {
                strip,
                kind: "audio".into(),
                revision: live,
                invocation,
            },
        );
    });
    settle(&mut rt);
    assert!(menu_open(&rt.state));
    assert_list_focus(&mut rt);
    assert_eq!(rt.state.song.doc().tracks().len(), before);
    rt.click(&format!("wui-ct-{current}-kind-audio"));
    settle(&mut rt);
    assert!(!menu_open(&rt.state));
    assert_eq!(rt.state.song.doc().tracks().len(), before + 1);
    Ok(())
}

#[test]
fn session_replacement_during_a_row_press_retires_the_release() -> anyhow::Result<()> {
    let mut rt = mounted()?;
    let before = rt.state.song.doc().tracks().len();
    rt.click(ADD_TRIGGER);
    settle(&mut rt);
    let old = rt.state.workspace.add_model.key.clone();
    let (x, y) = center(&rt, &format!("wui-ct-{old}-kind-audio"));
    rt.pointer_down(x, y);
    rt.frame(0.016);
    rt.update(|s, tx| {
        s.session_id = rizz_core::ProjectId::new();
        sync(s, tx);
    });
    rt.frame(0.016);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.song.doc().tracks().len(), before);
    assert!(!menu_open(&rt.state));
    Ok(())
}
