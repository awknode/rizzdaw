//! Drive the actual Ctrl+K binding, focused search field and submit handler.
use super::*;
use crate::{
    layout::BottomTab,
    workspace::{self, Panel},
};
use rune::{AppSpec, Env, KeyEvent, Runtime};
use std::sync::Arc;

fn session(dir: &rizzdaw_cli::Staging) -> anyhow::Result<Runtime<Studio>> {
    let path = crate::Controller::create(&dir.path().join("Create.rizz"))?;
    let mut s = Studio::new(crate::Score::load(&path, true)?);
    s.switch(Page::Arrange);
    s.layout.bottom_open = false;
    s.layout.bottom_tab = BottomTab::Mixer;
    s.layout.float_editor = false;
    let mut rt = AppSpec {
        on_key: Some(crate::studio_key),
        ..AppSpec::without_init("Studio", (1600., 920.), crate::view)
    }
    .with_state(s)
    .on_key_capture(crate::studio_key_capture)
    .modifier_keys()
    .headless_runtime((1600., 920.), Env::new(true, 1.));
    rt.frame(0.);
    Ok(rt)
}

fn command(rt: &mut Runtime<Studio>, query: &str) {
    let key = |rt: &mut Runtime<Studio>, k| {
        let ev = KeyEvent::from(k);
        rt.key(ev.clone());
        rt.key_up(ev);
        rt.frame(0.016);
    };
    key(rt, Key::Command('k'));
    assert!(rt.find("command-search").is_some());
    key(rt, Key::Text(query.into()));
    assert_eq!(rt.state.commands.query.text, query);
    assert_eq!(rt.state.commands.results().len(), 1, "{query}");
    key(rt, Key::Enter);
    assert!(!rt.state.commands.is_open());
}

fn docked(s: &Studio, panel: Panel) {
    assert!(s.page == Page::Arrange, "{}", s.notice);
    assert!(workspace::mounted(s, panel), "{}", s.notice);
}

#[test]
fn ctrl_k_compose_keeps_new_instruments_and_selection_in_place() -> anyhow::Result<()> {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let mut rt = session(&dir)?;
    let before = rt.state.song.doc().clone();
    let depth = rt.state.song.ctl.undo_stack().undo_len();
    command(&mut rt, "compose");
    command(&mut rt, "compose");
    assert!(workspace::active(&rt.state));
    assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
    command(&mut rt, "drum rack");
    docked(&rt.state, Panel::Drums);
    let drum = &rt.state.song.doc().tracks()[rt.state.track];
    assert!(before.track(drum.id()).is_none());
    assert!(
        rt.state
            .song
            .ctl
            .drum_rack(drum.clips()[rt.state.clip].id())
            .is_ok()
    );
    command(&mut rt, "forge");
    docked(&rt.state, Panel::Notes);
    let forge = &rt.state.song.doc().tracks()[rt.state.track];
    assert!(forge.native_instrument().is_some());
    assert!(crate::Controller::midi_grid(&forge.clips()[rt.state.clip]).is_ok());
    command(&mut rt, "audio track");
    docked(&rt.state, Panel::Notes);
    let audio = &rt.state.song.doc().tracks()[rt.state.track];
    assert!(audio.clips().is_empty() && audio.native_instrument().is_none());
    assert_eq!(
        rt.state.song.doc().tracks().len(),
        before.tracks().len() + 3
    );
    assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth + 3);
    Ok(())
}

#[cfg(feature = "manifold-experimental")]
#[test]
fn ctrl_k_strings_opens_and_plucked_creates_one_editable_instrument() -> anyhow::Result<()> {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let mut rt = session(&dir)?;
    let before = rt.state.song.doc().clone();
    let depth = rt.state.song.ctl.undo_stack().undo_len();
    command(&mut rt, "strings");
    docked(&rt.state, Panel::Strings);
    assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
    command(&mut rt, "plucked");
    docked(&rt.state, Panel::Strings);
    let selected = &rt.state.song.doc().tracks()[rt.state.track];
    assert!(before.track(selected.id()).is_none());
    assert!(crate::typing::native_candidate(selected));
    assert!(selected.clips().is_empty());
    assert!(rt.find("strings-workspace").is_some());
    assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth + 1);
    Ok(())
}

#[test]
fn chooser_preserves_standalone_pages_and_respects_floating_editor() -> anyhow::Result<()> {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let mut rt = session(&dir)?;
    rt.state.layout.float_editor = true;
    let before = rt.state.song.doc().clone();
    command(&mut rt, "compose");
    assert!(rt.state.layout.float_editor && !workspace::active(&rt.state));
    assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
    rt.state.layout.float_editor = false;
    tracks::create(&mut rt.state, Create::Forge);
    assert!(rt.state.page == Page::Notes);
    tracks::create(&mut rt.state, Create::Drums);
    assert!(rt.state.page == Page::Drums);
    #[cfg(feature = "manifold-experimental")]
    {
        tracks::create(&mut rt.state, Create::Strings);
        assert!(rt.state.page == Page::Notes);
    }
    Ok(())
}
