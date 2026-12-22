use super::*;
use crate::Score;
use rune::{Cx, Env, Key, KeyEvent, Runtime};

fn session(folder: &rizzdaw_cli::Staging) -> anyhow::Result<Studio> {
    let path = Controller::create(&folder.path().join("Discovery.rizz"))?;
    let mut score = Score::load(&path, true)?;
    let id = score.ctl.add_forge_track("Gold Finch")?;
    score.reindex();
    let mut s = Studio::new(score);
    s.select_track(
        s.song
            .doc()
            .tracks()
            .iter()
            .position(|t| t.id() == id)
            .unwrap(),
    );
    Ok(s)
}

fn key(rt: &mut Runtime<Studio>, key: Key, shift: bool) {
    let mut event = KeyEvent::from(key);
    event.mods.shift = shift;
    rt.key(event.clone());
    rt.key_up(event);
    rt.frame(0.016);
}

#[test]
fn search_and_confirm_preserve_the_midi_and_undo_in_one_step() -> anyhow::Result<()> {
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let studio = session(&folder)?;
    let before = studio.song.doc().clone();
    let owner = before.tracks()[studio.track].id();
    let mut rt = Runtime::new(
        studio,
        |s: &Studio, cx: &mut Cx<Studio>| view(s, cx, 640., 300.),
        (640., 300.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    rt.update(|_, tx| tx.focus("discovery-search", true));
    rt.frame(0.016);
    key(&mut rt, Key::Down, true);
    assert_eq!(rt.state.discovery.category, Category::Forge);
    key(&mut rt, Key::PageDown, false);
    assert!(rt.state.discovery.cursor > 0);
    for ch in "ballast".chars() {
        key(&mut rt, Key::Text(ch.to_string()), false);
    }
    assert_eq!(rt.state.discovery.selected(), Some(Item::Forge("Ballast")));
    key(&mut rt, Key::Enter, false);
    assert!(rt.state.discovery.review.is_some());
    key(&mut rt, Key::Enter, false);
    key(&mut rt, Key::Escape, false);
    assert!(rt.state.discovery.review.is_none());
    key(&mut rt, Key::Enter, false);
    assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
    key(&mut rt, Key::Enter, true);
    let s = &mut rt.state;
    let track = s.song.doc().track(owner).unwrap();
    assert!(
        track
            .native_instrument()
            .unwrap()
            .patch_json
            .contains("Ballast"),
        "{}",
        s.notice
    );
    assert!(Arc::ptr_eq(
        &track.clips()[0],
        &before.track(owner).unwrap().clips()[0]
    ));
    assert!(s.song.ctl.undo()?);
    assert!(Arc::ptr_eq(&before, s.song.doc()));
    Ok(())
}

#[test]
fn identity_survives_filtering_and_missing_items_have_no_cursor_target() {
    let mut state = State::default();
    let index = state
        .rows
        .iter()
        .position(|i| *i == Item::Forge("Ballast"))
        .unwrap();
    state.move_to(index);
    state.query.text = "ballast".into();
    state.filter(Category::Forge);
    assert_eq!(state.selected(), Some(Item::Forge("Ballast")));
    state.query.text = "no-such-factory-effect-7193".into();
    state.filter(Category::Effects);
    state.move_to(usize::MAX);
    assert_eq!(state.selected(), None);
    state.query.text.clear();
    state.filter(Category::Effects);
    assert_eq!(
        state.rows,
        rizz_dsp::available_builtins()
            .map(Item::Effect)
            .collect::<Vec<_>>()
    );
}

fn review(s: &mut Studio) -> Arc<Ticket> {
    let ticket = Arc::new(Ticket::capture(s).unwrap());
    ticket.activate(s, false);
    s.discovery.review.clone().unwrap()
}

#[test]
fn opening_the_forge_editor_invalidates_a_pending_review() -> anyhow::Result<()> {
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let mut s = session(&folder)?;
    let before = s.song.doc().clone();
    s.discovery.filter(Category::Forge);
    let old = review(&mut s);
    forge::open_first_editor(&mut s);
    assert!(forge::editing(&s));
    old.activate(&mut s, true);
    assert!(s.discovery.review.is_none());
    assert!(forge::editing(&s));
    assert!(Arc::ptr_eq(&before, s.song.doc()));
    Ok(())
}

#[test]
fn missing_track_and_undo_to_identical_snapshot_reject_old_callbacks() -> anyhow::Result<()> {
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let mut s = session(&folder)?;
    let before = s.song.doc().clone();
    let lane = s.track;
    let owner = before.tracks()[lane].id();
    s.discovery.filter(Category::Effects);
    let missing = review(&mut s);
    s.track = usize::MAX;
    assert!(Ticket::capture(&s).is_err());
    missing.activate(&mut s, true);
    assert!(s.discovery.review.is_none());
    s.track = lane;
    let stale = review(&mut s);
    s.song.ctl.rename_track(owner, "Edited")?;
    assert!(s.song.ctl.undo()?);
    assert!(Arc::ptr_eq(s.song.doc(), &before));
    stale.activate(&mut s, true);
    assert!(Arc::ptr_eq(s.song.doc(), &before));
    assert!(s.discovery.review.is_none());
    Ok(())
}

#[test]
fn cancelled_review_cannot_consume_a_new_confirmation() -> anyhow::Result<()> {
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let mut s = session(&folder)?;
    let before = s.song.doc().clone();
    s.discovery.filter(Category::Effects);
    let old = review(&mut s);
    s.discovery.move_to(0);
    let new = review(&mut s);
    old.activate(&mut s, true);
    assert!(Arc::ptr_eq(s.song.doc(), &before));
    new.activate(&mut s, true);
    assert_eq!(
        s.song.doc().tracks()[s.track].devices().len(),
        before.tracks()[s.track].devices().len() + 1,
        "{}",
        s.notice
    );
    assert!(s.song.ctl.undo()?);
    assert!(Arc::ptr_eq(s.song.doc(), &before));
    Ok(())
}

#[cfg(feature = "manifold-experimental")]
#[test]
fn staging_a_string_preset_never_writes_or_replaces_the_draft() -> anyhow::Result<()> {
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let mut s = session(&folder)?;
    let snapshot = s.song.doc().clone();
    let track = s.song.ctl.add_manifold_track(&snapshot)?;
    s.song.reindex();
    let before = s.song.doc().clone();
    s.select_track(
        before
            .tracks()
            .iter()
            .position(|t| t.id() == track)
            .unwrap(),
    );
    s.discovery.query.text = "glass bow".into();
    s.discovery.filter(Category::Strings);
    assert_eq!(s.discovery.selected(), Some(Item::Strings("Glass Bow")));
    review(&mut s).activate(&mut s, true);
    assert!(crate::native_part::discovery::busy(&s));
    s.discovery.query.text = "nylon bloom".into();
    assert!(sync(&mut s));
    assert!(Ticket::capture(&s).is_err());
    assert!(Arc::ptr_eq(s.song.doc(), &before));
    Ok(())
}
