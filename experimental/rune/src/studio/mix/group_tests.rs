use super::*;
use rune::{Env, KeyEvent, Runtime};

fn mixer() -> anyhow::Result<Runtime<Studio>> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/afterglow/Afterglow.rizz.json");
    let studio = Studio::new(crate::score::Score::load(&path, true)?);
    Ok(Runtime::new(
        studio,
        |s, _| crate::mix::view(s, 1100., 430.),
        (1100., 430.),
        Env::new(true, 1.),
    ))
}

fn press(rt: &mut Runtime<Studio>, key: Key, shift: bool) {
    let mut event = KeyEvent::from(key);
    event.mods.shift = shift;
    rt.key(event.clone());
    rt.key_up(event);
    rt.frame(0.016);
}

fn caption(rt: &Runtime<Studio>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
        .unwrap_or_else(|| panic!("missing {key}"))
}

#[test]
fn keyboard_range_uses_visible_bank_order_and_keeps_anchor_and_limits() -> anyhow::Result<()> {
    let mut rt = mixer()?;
    let ids = [0, 1, 2, 3].map(|i| rt.state.song.doc().tracks()[i].id());
    rt.state.song.ctl.set_volume(ids[1], 5.)?;
    rt.state.song.ctl.set_pan(ids[1], 0.75)?;
    let before = rt.state.song.doc().clone();
    rt.frame(0.);
    rt.click(&format!("mix-mark-{}", ids[0]));
    rt.frame(0.016);
    press(&mut rt, Key::Right, false);
    press(&mut rt, Key::Right, false);
    press(&mut rt, Key::Text("X".into()), true);
    let group = selection(&rt.state).unwrap();
    assert_eq!(group.anchor, Some(ids[0]));
    assert_eq!(group.tracks, HashSet::from([ids[0], ids[1], ids[2]]));
    press(&mut rt, Key::End, false);
    press(&mut rt, Key::Text("X".into()), true);
    assert_eq!(count(&rt.state), 3);
    press(&mut rt, Key::Text("g".into()), false);
    let ranges = caption(&rt, "mix-group-limits");
    assert!(ranges.contains("…+1.00 dB") && ranges.contains("…+25.00%"));
    #[cfg(feature = "workspace-experimental")]
    {
        assert!(caption(&rt, "wui-mtx-mix-group-target").contains("3 selected members"));
        assert!(caption(&rt, "wui-mtx-mix-group-output").contains("keep existing"));
        assert!(rt.find("wui-mtx-mix-group-dismiss").is_none());
    }
    press(&mut rt, Key::Escape, false);
    assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
    Ok(())
}

#[test]
fn output_explains_conflicts_before_apply_and_arrows_reach_a_valid_bus() -> anyhow::Result<()> {
    let mut rt = mixer()?;
    let source = rt.state.song.doc().tracks()[0].id();
    let conflict = rt.state.song.ctl.add_return(ReturnKind::Group)?;
    let locked = rt.state.song.ctl.add_return(ReturnKind::Group)?;
    let safe = rt.state.song.ctl.add_return(ReturnKind::Group)?;
    rt.state
        .song
        .ctl
        .set_mix_send(source, Some(conflict), -9.)?;
    rt.state.song.ctl.set_track_locked(locked, true)?;
    let before = rt.state.song.doc().clone();
    let depth = rt.state.song.ctl.undo_stack().undo_len();
    rt.frame(0.);
    rt.click(&format!("mix-mark-{source}"));
    rt.frame(0.016);
    press(&mut rt, Key::Text("g".into()), false);
    rt.paste("+1");
    for _ in 0..2 {
        rt.click("mix-group-output");
        rt.frame(0.016);
    }
    assert!(caption(&rt, "mix-group-error").contains("Remove send 1"));
    #[cfg(feature = "workspace-experimental")]
    assert!(caption(&rt, "wui-mtx-mix-group-output").contains("incompatible"));
    rt.click("mix-group-apply");
    rt.frame(0.016);
    assert_eq!(rt.presented_focus_key(), Some("mix-group-output"));
    press(&mut rt, Key::Right, false);
    assert!(caption(&rt, "mix-group-error").contains("Unlock"));
    press(&mut rt, Key::Right, false);
    assert!(rt.find("mix-group-error").is_none());
    #[cfg(feature = "workspace-experimental")]
    assert!(caption(&rt, "wui-mtx-mix-group-output").contains(before.track(safe).unwrap().name()));
    assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
    rt.click("mix-group-apply");
    rt.frame(0.016);
    let route = routing_strip(&rt.state, source).unwrap();
    assert_eq!(route.output, Some(safe));
    assert_eq!(route.sends[0].target, conflict);
    assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth + 1);
    assert!(rt.state.song.ctl.undo()?);
    assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
    Ok(())
}
