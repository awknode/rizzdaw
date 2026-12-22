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
    rt.settle_all();
    Ok(rt)
}

fn key(rt: &mut Runtime<Studio>, key: Key) {
    let ev = KeyEvent::from(key);
    rt.key(ev.clone());
    rt.key_up(ev);
    rt.settle_all();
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
    rt.settle_all();
    assert!(menu_open(&rt.state));
    key(&mut rt, Key::Down);
    assert_eq!(rt.state.workspace.add_ui.cursor, 1);
    rt.pointer_down(x, y);
    rt.frame(0.016);
    rt.pointer_up(x, y);
    rt.settle_all();
    assert!(!menu_open(&rt.state));
    assert!(!maximized(&rt.state));
    assert_eq!(rt.presented_focus_key(), Some(ADD_TRIGGER));
    key(&mut rt, Key::Enter);
    assert!(menu_open(&rt.state));
    assert_eq!(rt.state.workspace.add_ui.cursor, 0);
    key(&mut rt, Key::Escape);
    assert!(!menu_open(&rt.state));
    assert_eq!(rt.presented_focus_key(), Some(ADD_TRIGGER));
    assert_eq!(rt.state.song.doc().tracks().len(), before);
    // The same actual control works again after the dismissing press.
    rt.click("compose-left");
    rt.settle_all();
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
    rt.settle_all();
    key(&mut rt, Key::Enter);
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
    rt.settle_all();
    let strip = rt.state.workspace.add_model.key.clone();
    let revision = rt.state.workspace.add_model.revision;
    let retired = rt.state.workspace.add_ui.invocation;
    rt.click(&format!("wui-ct-{strip}-trigger"));
    rt.settle_all();
    assert!(!menu_open(&rt.state));
    rt.update(|s, _| {
        dispatch_create_track(
            s,
            Action::Open {
                strip: strip.clone(),
            },
        )
    });
    assert!(!menu_open(&rt.state));
    key(&mut rt, Key::Enter);
    let current = rt.state.workspace.add_model.key.clone();
    assert_ne!(strip, current);
    assert!(menu_open(&rt.state));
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
    rt.settle_all();
    assert!(menu_open(&rt.state));
    assert_eq!(rt.state.song.doc().tracks().len(), before);
    rt.click(&format!("wui-ct-{current}-kind-audio"));
    rt.settle_all();
    assert!(!menu_open(&rt.state));
    assert_eq!(rt.state.song.doc().tracks().len(), before + 1);
    Ok(())
}

#[test]
fn session_replacement_during_a_row_press_retires_the_release() -> anyhow::Result<()> {
    let mut rt = mounted()?;
    let before = rt.state.song.doc().tracks().len();
    rt.click(ADD_TRIGGER);
    rt.settle_all();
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
    rt.settle_all();
    assert_eq!(rt.state.song.doc().tracks().len(), before);
    assert!(!menu_open(&rt.state));
    Ok(())
}
