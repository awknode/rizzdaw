use super::{Controller, Score, Studio, Transition, save_and_continue, save_dialog};
use rune::{Cx, Env, Runtime, el};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> anyhow::Result<Self> {
        let dir = std::env::temp_dir().join(format!(
            "rune-save-interrupt-{}",
            rizz_core::ProjectId::new()
        ));
        fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn runtime(path: &Path) -> anyhow::Result<Runtime<Studio>> {
    let studio = Studio::new(Score::load(path, true)?);
    let mut rt = Runtime::new(
        studio,
        |_: &Studio, _: &mut Cx<Studio>| el().size(200., 80.),
        (200., 80.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    Ok(rt)
}

fn rename(s: &mut Studio, name: &str) -> anyhow::Result<()> {
    let id = s.song.doc().tracks()[0].id();
    s.song.ctl.rename_track(id, name)?;
    Ok(())
}

fn answer(rt: &mut Runtime<Studio>, path: &Path) {
    rt.resolve_file_dialog(Some(path.to_owned())).unwrap();
    rt.frame(0.016);
}

#[test]
fn delayed_save_before_open_rejects_edit_and_undo_then_retries_without_replacing_files()
-> anyhow::Result<()> {
    let dir = Scratch::new()?;
    // A recovered backup has no permission to save in place.
    let source = Controller::create(&dir.0.join("Rune Backup original.rizz"))?;
    let other = Controller::create(&dir.0.join("Other.rizz"))?;
    let original = fs::read(&source)?;
    let existing = fs::read(&other)?;
    let mine = dir.0.join("Mine.rizz");
    let mut rt = runtime(&source)?;
    assert!(rt.state.target.is_none());
    let session = rt.state.session_id;
    rename(&mut rt.state, "First")?;
    rt.update(|s, tx| s.request(Transition::Open(other.clone()), tx));
    for undo in [false, true] {
        let at_request = rt.state.song.doc().clone();
        rt.update(save_and_continue);
        rt.frame(0.016);
        rename(&mut rt.state, if undo { "Transient" } else { "Latest" })?;
        if undo {
            assert!(rt.state.song.ctl.undo()?);
        }
        let live = rt.state.song.doc().clone();
        assert_eq!(Arc::ptr_eq(&at_request, &live), undo);
        answer(&mut rt, &mine);
        assert_eq!(rt.state.session_id, session);
        assert!(Arc::ptr_eq(&live, rt.state.song.doc()));
        assert!(rt.state.dirty() && rt.state.target.is_none());
        assert!(matches!(&rt.state.prompt, Some(Transition::Open(p)) if p == &other));
        assert!(rt.state.notice.contains("retry Save"));
        assert!(!mine.exists());
    }
    // A fresh answer still cannot overwrite the project about to be opened.
    rt.update(save_and_continue);
    rt.frame(0.016);
    answer(&mut rt, &other);
    assert_eq!(fs::read(&other)?, existing);
    assert!(rt.state.dirty() && rt.state.prompt.is_some());
    assert_eq!(rt.state.song.ctl.source(), source);
    rt.update(save_and_continue);
    rt.frame(0.016);
    answer(&mut rt, &mine);
    assert_ne!(rt.state.session_id, session);
    assert_eq!(rt.state.song.ctl.source(), other);
    assert!(rt.state.prompt.is_none());
    assert_eq!(fs::read(&source)?, original);
    assert_eq!(fs::read(&other)?, existing);
    let reopened = Controller::open_preserving(&mine, true)?;
    assert_eq!(reopened.project().tracks()[0].name(), "Latest");
    Ok(())
}

#[test]
fn stale_save_as_cannot_undo_a_new_destination_at_the_same_revision() -> anyhow::Result<()> {
    let dir = Scratch::new()?;
    let source = Controller::create(&dir.0.join("Source.rizz"))?;
    let mut rt = runtime(&source)?;
    rename(&mut rt.state, "New take")?;
    let revision = rt.state.song.ctl.document_revision();
    rt.update(|s, tx| save_dialog(s, tx, false));
    rt.frame(0.016);
    let chosen = source.with_file_name("Chosen.rizz");
    rt.state.target = rt.state.song.ctl.save_as_verified(&chosen)?;
    assert_eq!(rt.state.song.ctl.document_revision(), revision);
    let late = dir.0.join("Late.rizz");
    answer(&mut rt, &late);
    assert!(!late.exists());
    assert_eq!(rt.state.song.ctl.source(), chosen);
    assert!(!rt.state.dirty());
    assert_eq!(
        Controller::open_preserving(&chosen, true)?
            .project()
            .tracks()[0]
            .name(),
        "New take"
    );
    Ok(())
}

#[test]
fn reopen_same_project_does_not_inherit_a_save_as_reply() -> anyhow::Result<()> {
    let dir = Scratch::new()?;
    let source = Controller::create(&dir.0.join("Original.rizz"))?;
    let mut rt = runtime(&source)?;
    let old_session = rt.state.session_id;
    let revision = rt.state.song.ctl.document_revision();
    rt.update(|s, tx| save_dialog(s, tx, false));
    rt.frame(0.016);
    rt.update(|s, tx| s.request(Transition::Open(source.clone()), tx));
    assert_ne!(rt.state.session_id, old_session);
    assert_eq!(rt.state.song.ctl.document_revision(), revision);
    assert_eq!(rt.state.song.ctl.source(), source);
    let late = dir.0.join("Wrong session.rizz");
    rt.state.notice = "Reopened".into();
    answer(&mut rt, &late);
    assert_eq!(rt.state.notice, "Reopened");
    assert_eq!(rt.state.song.ctl.source(), source);
    assert!(!late.exists());
    Ok(())
}

#[cfg(any(unix, windows))]
#[test]
fn cancelled_prompt_cannot_authorize_a_late_in_place_save() -> anyhow::Result<()> {
    let dir = Scratch::new()?;
    let source = Controller::create(&dir.0.join("Cancel.rizz"))?;
    let original = fs::read(&source)?;
    let mut rt = runtime(&source)?;
    assert!(rt.state.target.is_some());
    rename(&mut rt.state, "Keep editing")?;
    rt.update(|s, tx| s.request(Transition::Quit, tx));
    assert!(matches!(rt.state.prompt.take(), Some(Transition::Quit)));
    rt.update(save_and_continue);
    assert!(rt.state.dirty());
    assert!(!rt.state.allow_close);
    assert_eq!(fs::read(&source)?, original);
    Ok(())
}

// Windows pins the name against external replacement. Unix instead checks
// the pinned generation at save time, even on a clean undo stack.
#[cfg(unix)]
#[test]
fn failed_in_place_save_cannot_consume_close_even_after_undo_to_clean() -> anyhow::Result<()> {
    let dir = Scratch::new()?;
    let source = Controller::create(&dir.0.join("Project.rizz"))?;
    let mut rt = runtime(&source)?;
    assert!(rt.state.target.is_some());
    rename(&mut rt.state, "Unsaved take")?;
    rt.update(|s, tx| s.request(Transition::Close, tx));
    assert!(matches!(rt.state.prompt, Some(Transition::Close)));
    assert!(rt.state.song.ctl.undo()?);
    assert!(!rt.state.dirty());
    let moved = dir.0.join("Moved.rizz");
    fs::rename(&source, &moved)?;
    Controller::create(&source)?;
    let replacement = fs::read(&source)?;
    rt.update(save_and_continue);
    assert!(rt.state.notice.contains("Save failed"));
    assert!(matches!(rt.state.prompt, Some(Transition::Close)));
    assert!(!rt.state.allow_close);
    // Cancel, recover the edit and explicitly save it to a fresh sibling.
    rt.state.prompt = None;
    assert!(rt.state.song.ctl.redo()?);
    let recovered = dir.0.join("Recovered.rizz");
    rt.update(|s, tx| save_dialog(s, tx, false));
    rt.frame(0.016);
    answer(&mut rt, &recovered);
    assert!(!rt.state.dirty() && rt.state.target.is_some());
    assert_eq!(fs::read(&source)?, replacement);
    assert_eq!(
        Controller::open_preserving(&recovered, true)?
            .project()
            .tracks()[0]
            .name(),
        "Unsaved take"
    );
    Ok(())
}
