use super::{
    Controller, Score, Scratch, Studio, Transition, answer, fs, rename, save_and_continue,
    save_dialog,
};
use crate::session::{Palette, open, project_overlay};
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime, el};
use std::path::Path;

fn runtime(source: &Path) -> anyhow::Result<Runtime<Studio>> {
    let s = Studio::new(Score::load(source, true)?);
    let mut rt = Runtime::new(
        s,
        |s: &Studio, _: &mut Cx<Studio>| {
            let p = Palette::new(s.style, 640., 400., 1.);
            let tree = el()
                .size(640., 400.)
                .child(s.project_path.footer(&p).absolute(8., 8.));
            project_overlay(s, &p, 640., 400., tree)
        },
        (640., 400.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    Ok(rt)
}

fn settle(rt: &mut Runtime<Studio>) {
    rt.frame(0.016);
    rt.frame(0.016);
}

#[test]
fn studio_footer_is_one_stop_with_two_named_manual_path_actions() -> anyhow::Result<()> {
    const BAR: &str = "project-path-actions";
    const OPEN: &str = "project-open-path";
    const SAVE: &str = "project-save-path";

    fn press(rt: &mut Runtime<Studio>, key: Key, shift: bool) {
        let mut event = KeyEvent::from(key);
        event.mods.shift = shift;
        rt.key(event.clone());
        rt.key_up(event);
        settle(rt);
    }

    fn selected(rt: &Runtime<Studio>, key: &str) {
        assert_eq!(rt.presented_focus_key(), Some(BAR));
        assert!(!rt.state.project_path.active());
        let tree = rt.accessibility_tree();
        let (_, bar) = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
        assert_eq!(bar.author_id(), Some(BAR));
        assert!(
            tree.nodes.iter().any(|(id, n)| {
                Some(*id) == bar.active_descendant() && n.author_id() == Some(key)
            })
        );
    }

    let scratch = Scratch::new()?;
    let source = Controller::create(&scratch.0.join("Original.rizz"))?;
    let mut s = Studio::new(Score::load(&source, true)?);
    s.switch(crate::Page::Arrange);
    s.layout = Default::default();
    s.layout.bottom_open = true;
    let mut rt = Runtime::new(s, crate::view, (911., 512.), Env::new(true, 1.5));
    settle(&mut rt);
    let elements = rt.elements();
    for (key, label, stop) in [
        (BAR, "Project paths", true),
        (OPEN, "Open path…", false),
        (SAVE, "Save as path…", false),
    ] {
        let node = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap();
        assert_eq!(node.label.as_deref(), Some(label));
        assert_eq!(node.focusable, stop);
        assert!(!node.disabled && !node.inert);
    }
    rt.update(|_, tx| tx.focus("resize-bottom", true));
    settle(&mut rt);
    press(&mut rt, Key::Tab, false);
    selected(&rt, OPEN);
    press(&mut rt, Key::Right, true);
    selected(&rt, OPEN);
    for (arrow, action, title) in [
        (Key::Right, SAVE, "Save project as"),
        (Key::Left, OPEN, "Open project"),
    ] {
        press(&mut rt, arrow, false);
        selected(&rt, action);
        press(&mut rt, Key::Enter, false);
        assert_eq!(rt.presented_focus_key(), Some("project-path"));
        assert!(rt.file_dialog().is_none());
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("project-path-dialog")
                    && e.label.as_deref() == Some(title))
        );
        press(&mut rt, Key::Escape, false);
        selected(&rt, action);
    }
    press(&mut rt, Key::Tab, true);
    assert_eq!(rt.presented_focus_key(), Some("resize-bottom"));
    assert_eq!(rt.state.song.ctl.source(), source);
    Ok(())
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
fn failed_picker_retries_open_and_ignores_superseded_reply() -> anyhow::Result<()> {
    let scratch = Scratch::new()?;
    let source = Controller::create(&scratch.0.join("Original.rizz"))?;
    let chosen = Controller::create(&scratch.0.join("夜 Mix.rizz"))?;
    let mut rt = runtime(&source)?;
    rt.update(open);
    rt.frame(0.016);
    rt.resolve_file_dialog(None).unwrap();
    settle(&mut rt);
    assert!(
        !rt.state.project_path.active(),
        "Cancel is not a chooser failure"
    );

    // Rune returns a genuine Err to the second request while the first
    // chooser is outstanding. This exercises the same callback as no portal.
    rt.update(|s, tx| save_dialog(s, tx, false));
    rt.frame(0.016);
    rt.update(open);
    settle(&mut rt);
    assert!(rt.state.project_path.active());
    let late = scratch.0.join("Late.rizz");
    answer(&mut rt, &late);
    assert!(!late.exists());
    let broken = scratch.0.join("Bad.rizz");
    fs::write(&broken, b"not a project")?;
    enter(&mut rt, &broken);
    assert_eq!(rt.state.song.ctl.source(), source);
    assert!(rt.state.project_path.active());
    enter(&mut rt, &chosen);
    assert_eq!(rt.state.song.ctl.source(), chosen);
    assert!(!rt.state.project_path.active());
    Ok(())
}

#[test]
fn failed_save_picker_escape_and_manual_retry_keep_the_original_open_decision() -> anyhow::Result<()>
{
    let scratch = Scratch::new()?;
    let source = Controller::create(&scratch.0.join("Rune Backup keep.rizz"))?;
    let other = Controller::create(&scratch.0.join("Other.rizz"))?;
    let before = (fs::read(&source)?, fs::read(&other)?);
    let mut rt = runtime(&source)?;
    rename(&mut rt.state, "My edit")?;
    rt.click("project-open-path");
    settle(&mut rt);
    assert!(rt.file_dialog().is_none());
    enter(&mut rt, &other);
    assert!(rt.state.target.is_none());
    for _ in 0..2 {
        rt.update(save_and_continue);
        settle(&mut rt);
    }
    assert_eq!(rt.presented_focus_key(), Some("project-path"));
    rt.key(KeyEvent::from(Key::Escape));
    settle(&mut rt);
    assert!(!rt.state.project_path.active());
    assert!(matches!(&rt.state.prompt, Some(Transition::Open(p)) if p == &other));
    let late = scratch.0.join("Late.rizz");
    answer(&mut rt, &late);
    assert!(!late.exists());
    rt.click("save-path-continue");
    settle(&mut rt);
    enter(&mut rt, &other);
    assert!(rt.state.project_path.active() && rt.state.dirty());
    assert!(matches!(&rt.state.prompt, Some(Transition::Open(p)) if p == &other));
    assert_eq!(rt.state.song.ctl.source(), source);
    let mine = scratch.0.join("My take 曲");
    enter(&mut rt, &mine);
    assert_eq!(rt.state.song.ctl.source(), other);
    assert!(rt.state.prompt.is_none() && !rt.state.project_path.active());
    assert_eq!((fs::read(&source)?, fs::read(&other)?), before);
    let saved = Controller::open_preserving(&mine.with_extension("rizz"), true)?;
    assert_eq!(saved.project().tracks()[0].name(), "My edit");
    Ok(())
}

#[test]
fn explicit_save_rejects_stale_edit_undo_and_out_of_folder_then_adopts_verified_sibling()
-> anyhow::Result<()> {
    let scratch = Scratch::new()?;
    let source = Controller::create(&scratch.0.join("Source.rizz"))?;
    let original = fs::read(&source)?;
    let target = source.with_file_name("Take.rizz");
    let mut rt = runtime(&source)?;
    rename(&mut rt.state, "Keep")?;
    rt.click("project-save-path");
    settle(&mut rt);
    assert!(rt.file_dialog().is_none());
    rename(&mut rt.state, "Transient")?;
    assert!(rt.state.song.ctl.undo()?);
    enter(&mut rt, &target);
    assert!(rt.state.notice.contains("retry Save"));
    assert!(!target.exists() && rt.state.dirty());
    rt.click("project-save-path");
    settle(&mut rt);
    let foreign = scratch.0.join("sub");
    fs::create_dir(&foreign)?;
    for invalid in [
        Path::new("Relative").to_owned(),
        foreign.join("Bad.rizz"),
        source.with_file_name("Bad.wav"),
    ] {
        enter(&mut rt, &invalid);
        assert!(rt.state.project_path.active() && rt.state.dirty());
        assert_eq!(rt.state.song.ctl.source(), source);
    }
    assert_eq!(fs::read_dir(foreign)?.count(), 0);
    enter(&mut rt, &target);
    assert_eq!(rt.state.song.ctl.source(), target);
    assert!(!rt.state.dirty());
    #[cfg(any(unix, windows))]
    assert!(rt.state.target.is_some());
    assert_eq!(fs::read(source)?, original);
    Ok(())
}
