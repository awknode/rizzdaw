//! Pattern and Forge share the real Studio session and controller history.
use super::*;
use crate::{Controller, Score, pattern_panel};
use rune::{Cx, Env, Runtime};
use serde_json::json;

const PREVIEW: &str = "wui-pattern-rhythm-preview";
const COMMIT: &str = "wui-pattern-rhythm-commit";

fn mounted(folder: &rizzdaw_cli::Staging) -> anyhow::Result<(Runtime<Studio>, Target)> {
    let path = Controller::create(&folder.path().join("Pattern.rizz"))?;
    let mut song = Score::load(&path, true)?;
    let id = song.ctl.add_forge_track("Gold Finch")?;
    song.reindex();
    let mut s = Studio::new(song);
    s.select_track(
        s.song
            .doc()
            .tracks()
            .iter()
            .position(|t| t.id() == id)
            .unwrap(),
    );
    crate::forge::open_first_editor(&mut s);
    crate::forge::stop_audition(&mut s);
    let target = s.forge.editor.as_ref().unwrap().draft.target();
    assert_eq!(target.track, id);
    pattern_panel::sync(&mut s);
    let mut rt = Runtime::new(
        s,
        |s: &Studio, cx: &mut Cx<Studio>| {
            col()
                .size(960., 800.)
                .child(pattern_panel::view(s, cx, 960., 320.))
                .child(crate::forge::view(s, 960., 480.))
        },
        (960., 800.),
        Env::new(true, 1.),
    );
    rt.frame(0.016);
    Ok((rt, target))
}

fn status(rt: &Runtime<Studio>) -> String {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("pattern-status"))
        .unwrap()
        .text
        .unwrap()
}

#[test]
fn dirty_patch_survives_starter_and_append_then_applies_as_a_separate_undo_step()
-> anyhow::Result<()> {
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let (mut rt, target) = mounted(&folder)?;
    let initial = rt.state.song.doc().clone();
    let depth = rt.state.song.ctl.undo_stack().undo_len();
    rt.click(PREVIEW);
    // The patch may change locally *after* preview without changing the MIDI.
    rt.update(|s, _| edit(s, target, |d| d.set("filter1.cutoff", json!(0.38125))));
    let request = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .request()
        .unwrap();
    for take in 1..=2 {
        if take == 2 {
            rt.click(PREVIEW);
        }
        rt.click(COMMIT);
        let s = &rt.state;
        assert_eq!(
            s.song.ctl.undo_stack().undo_len(),
            depth + take,
            "{}",
            status(&rt)
        );
        let editor = s.forge.editor.as_ref().unwrap();
        assert!(editor.writable(s, target));
        assert!(!editor.audition.enabled());
        assert_eq!(editor.draft.request().as_ref(), Some(&request));
        let owner = s.song.doc().track(target.track).unwrap();
        assert_eq!(
            owner.native_instrument(),
            initial.track(target.track).unwrap().native_instrument()
        );
        assert_eq!(
            Controller::midi_grid(&owner.clips()[s.clip])?.notes.len(),
            3
        );
    }
    let midi = rt.state.song.doc().clone();
    rt.click("forge-apply");
    let s = &mut rt.state;
    assert!(s.forge.editor.is_none(), "{}", s.notice);
    let owner = s.song.doc().track(target.track).unwrap();
    let patch: serde_json::Value =
        serde_json::from_str(&owner.native_instrument().unwrap().patch_json)?;
    assert_eq!(patch["set"]["filter1.cutoff"], json!(0.38125));
    assert_eq!(owner.clips(), midi.track(target.track).unwrap().clips());
    assert_eq!(s.song.ctl.undo_stack().undo_len(), depth + 3);
    assert!(s.song.ctl.undo()?);
    assert!(Arc::ptr_eq(s.song.doc(), &midi));
    assert!(s.song.ctl.undo()?);
    assert!(s.song.ctl.undo()?);
    assert!(Arc::ptr_eq(s.song.doc(), &initial));
    Ok(())
}

#[test]
fn unfinished_control_blocks_before_consuming_preview_then_retries_cleanly() -> anyhow::Result<()> {
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let (mut rt, target) = mounted(&folder)?;
    let before = rt.state.song.doc().clone();
    rt.click(PREVIEW);
    rt.state.forge.controls.entry = Some(("filter1.cutoff", Default::default()));
    rt.click(COMMIT);
    assert!(Arc::ptr_eq(rt.state.song.doc(), &before));
    assert!(status(&rt).contains("Finish the Forge control"));
    assert!(rt.state.forge.controls.entry.take().is_some());
    rt.click(COMMIT);
    assert!(!Arc::ptr_eq(rt.state.song.doc(), &before));
    let e = rt.state.forge.editor.as_ref().unwrap();
    assert!(e.writable(&rt.state, target));
    assert!(!e.dirty());
    Ok(())
}

#[test]
fn another_tracks_take_preserves_the_patch_owner_but_does_not_authorize_later_edits()
-> anyhow::Result<()> {
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let (mut rt, target) = mounted(&folder)?;
    let other = rt.state.song.doc().tracks()[0].id();
    assert_ne!(other, target.track);
    rt.update(|s, _| {
        edit(s, target, |d| d.set("filter1.cutoff", json!(0.38125)));
        s.select_track(0);
        pattern_panel::sync(s);
    });
    let before = rt.state.song.doc().clone();
    rt.click(PREVIEW);
    rt.click(COMMIT);
    let s = &mut rt.state;
    assert_eq!(
        s.song.doc().track(other).unwrap().clips().len(),
        before.track(other).unwrap().clips().len() + 1
    );
    assert!(Arc::ptr_eq(
        s.song.doc().track(target.track).unwrap(),
        before.track(target.track).unwrap()
    ));
    assert!(s.forge.editor.as_ref().unwrap().writable(s, target));
    s.song.ctl.rename_track(other, "Separate edit")?;
    let renamed = s.song.doc().clone();
    apply(s, target);
    assert!(Arc::ptr_eq(s.song.doc(), &renamed));
    let editor = s.forge.editor.as_ref().unwrap();
    assert!(!editor.current(s));
    assert!(editor.dirty());
    Ok(())
}

#[test]
fn replaced_patch_blocks_dirty_commit_even_after_undo_restores_the_snapshot() -> anyhow::Result<()>
{
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let (mut rt, target) = mounted(&folder)?;
    let initial = rt.state.song.doc().clone();
    edit(&mut rt.state, target, |d| {
        d.set("filter1.cutoff", json!(0.38125))
    });
    let request = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .request()
        .unwrap();
    rt.state
        .song
        .ctl
        .assign_live_preset(target.track, "Ballast")?;
    for restored in [false, true] {
        if restored {
            assert!(rt.state.song.ctl.undo()?);
            assert!(Arc::ptr_eq(rt.state.song.doc(), &initial));
        }
        rt.update(|s, _| {
            pattern_panel::sync(s);
        });
        let before = rt.state.song.doc().clone();
        let depth = rt.state.song.ctl.undo_stack().undo_len();
        rt.click(PREVIEW);
        rt.click(COMMIT);
        assert!(status(&rt).contains("Forge source changed"));
        apply(&mut rt.state, target);
        assert!(Arc::ptr_eq(rt.state.song.doc(), &before));
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth);
        let editor = rt.state.forge.editor.as_ref().unwrap();
        assert!(!editor.current(&rt.state));
        assert_eq!(editor.draft.request().as_ref(), Some(&request));
    }
    Ok(())
}
