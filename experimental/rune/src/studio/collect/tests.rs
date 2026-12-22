use super::{Studio, start, start_path};
use crate::{Controller, Palette, Score, session};
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime, el};
use std::{
    fs,
    path::{Path, PathBuf},
};

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fixture() -> anyhow::Result<(Scratch, Runtime<Studio>)> {
    let dir = std::env::temp_dir().join(format!("collect-path-{}", rizz_core::ProjectId::new()));
    fs::create_dir(&dir)?;
    let scratch = Scratch(dir);
    let source = Controller::create(&scratch.0.join("Song.rizz"))?;
    let mut studio = Studio::new(Score::load(&source, true)?);
    studio.paths.local = scratch.0.join("config");
    studio.browser = crate::browser::State::new(&studio.paths.local);
    let mut rt = Runtime::new(
        studio,
        |s: &Studio, _: &mut Cx<Studio>| {
            let p = Palette::new(s.style, 640., 400., 1.);
            session::project_overlay(s, &p, 640., 400., el().size(640., 400.))
        },
        (640., 400.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    Ok((scratch, rt))
}

fn settle(rt: &mut Runtime<Studio>) {
    rt.frame(0.016);
    rt.frame(0.016);
}

fn enter(rt: &mut Runtime<Studio>, path: &Path) {
    assert_eq!(rt.presented_focus_key(), Some("project-path"));
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            ..Default::default()
        },
    });
    rt.key(KeyEvent::from(Key::Text(path.to_str().unwrap().into())));
    rt.frame(0.016);
    rt.key(KeyEvent::from(Key::Enter));
    settle(rt);
}

#[test]
fn manual_collect_retries_invalid_folders_and_copies_unsaved_media() -> anyhow::Result<()> {
    let (scratch, mut rt) = fixture()?;
    let source = rt.state.song.ctl.source().to_owned();
    let original = fs::read(&source)?;
    let audio = scratch.0.join("Beat.wav");
    let bytes = include_bytes!("../../../../../examples/afterglow/break.wav");
    fs::write(&audio, bytes)?;
    let track = rt.state.song.doc().tracks()[0].id();
    rt.state.song.ctl.import_audio(&audio, track, 0)?;
    let rev = rt.state.song.ctl.document_revision();
    let parent = scratch.0.join("Portable 曲");
    rt.update(start_path);
    settle(&mut rt);
    assert!(rt.file_dialog().is_none());
    for invalid in [Path::new("relative"), &source, &parent] {
        enter(&mut rt, invalid);
        assert!(rt.state.project_path.active());
        assert!(!parent.exists());
    }
    fs::create_dir(&parent)?;
    fs::remove_file(&audio)?;
    enter(&mut rt, &parent);
    assert!(rt.state.project_path.active());
    assert!(rt.state.notice.contains("Collect failed"));
    assert_eq!(fs::read_dir(&parent)?.count(), 0);
    fs::write(&audio, bytes)?;
    enter(&mut rt, &parent);
    assert!(!rt.state.project_path.active());
    assert!(rt.state.notice.starts_with("Collected copy"));
    assert!(rt.state.notice.contains("Current session stays open"));
    assert!(rt.state.notice.contains("Song.rizz"));
    assert_eq!(rt.state.song.ctl.source(), source);
    assert_eq!(rt.state.song.ctl.document_revision(), rev);
    assert!(rt.state.song.ctl.undo_stack().is_dirty());
    assert_eq!(fs::read(source)?, original);
    fs::remove_file(audio)?;
    let copy = parent.join("Song Collected/Song.rizz");
    let reopened = Controller::open_preserving(&copy, true)?;
    assert_eq!(reopened.project().tracks()[0].clips().len(), 1);
    let media = reopened.project().media().values().next().unwrap();
    let relative = media.path_relative().unwrap();
    assert_eq!(
        fs::read(copy.parent().unwrap().join(relative))?,
        bytes.as_slice()
    );
    Ok(())
}

#[test]
fn picker_cancel_failure_late_reply_and_success_are_distinct() -> anyhow::Result<()> {
    let (scratch, mut rt) = fixture()?;
    let copy = scratch.0.join("Song Collected/Song.rizz");
    rt.update(start);
    settle(&mut rt);
    rt.resolve_file_dialog(None).unwrap();
    settle(&mut rt);
    assert!(!rt.state.project_path.active());

    // A second native request while one is outstanding produces a real Err.
    rt.update(start);
    settle(&mut rt);
    rt.update(start);
    settle(&mut rt);
    assert!(rt.state.project_path.active());
    rt.resolve_file_dialog(Some(scratch.0.clone())).unwrap();
    settle(&mut rt);
    assert!(!copy.exists());
    rt.key(KeyEvent::from(Key::Escape));
    settle(&mut rt);
    assert!(!rt.state.project_path.active());
    rt.update(start);
    settle(&mut rt);
    rt.resolve_file_dialog(Some(scratch.0.clone())).unwrap();
    settle(&mut rt);
    let original = fs::read(&copy)?;
    rt.update(start_path);
    settle(&mut rt);
    enter(&mut rt, &scratch.0);
    assert!(rt.state.project_path.active());
    assert!(rt.state.notice.contains("Destination already exists"));
    assert_eq!(fs::read(copy)?, original);
    Ok(())
}

#[test]
fn edit_undo_and_replaced_session_retire_both_collect_routes() -> anyhow::Result<()> {
    let (scratch, mut rt) = fixture()?;
    let folder = scratch.0.join("Song Collected");
    for manual in [false, true] {
        for replace in [false, true] {
            if manual {
                rt.update(start_path);
            } else {
                rt.update(start);
            }
            settle(&mut rt);
            rt.state.notice = "Current session".into();
            if replace {
                rt.state.session_id = rizz_core::ProjectId::new();
            } else {
                rt.state.song.ctl.set_tempo(143.)?;
                assert!(rt.state.song.ctl.undo()?);
            }
            if manual {
                enter(&mut rt, &scratch.0);
            } else {
                rt.resolve_file_dialog(Some(scratch.0.clone())).unwrap();
                settle(&mut rt);
            }
            assert!(!rt.state.project_path.active() && !folder.exists());
            if replace {
                assert_eq!(rt.state.notice, "Current session");
            } else {
                assert!(rt.state.notice.contains("retry Collect"));
            }
        }
    }
    Ok(())
}

#[test]
fn dirty_close_supersedes_picker_and_blocks_new_collect_requests() -> anyhow::Result<()> {
    let (scratch, mut rt) = fixture()?;
    rt.state.song.ctl.set_tempo(143.)?;
    rt.update(start);
    settle(&mut rt);
    rt.update(|s, tx| s.request(session::Transition::Close, tx));
    settle(&mut rt);
    rt.resolve_file_dialog(Some(scratch.0.clone())).unwrap();
    settle(&mut rt);
    rt.update(start);
    rt.update(start_path);
    settle(&mut rt);
    assert!(rt.file_dialog().is_none() && !rt.state.project_path.active());
    assert!(matches!(rt.state.prompt, Some(session::Transition::Close)));
    assert!(rt.state.song.ctl.undo_stack().is_dirty());
    assert!(!scratch.0.join("Song Collected").exists());
    Ok(())
}
