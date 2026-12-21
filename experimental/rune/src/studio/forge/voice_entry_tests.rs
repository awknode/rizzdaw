//! Full Devices uses direct focus, so Enter on a Voice knob must mount an
//! editable field. Exercise the Studio root too: it handles Escape first.
use crate::{Controller, Page, Score, Studio};
use rizz_core::TrackId;
use rizz_vm::forge::Draft;
use rizzdaw_rune::controller::{
    MidiNote,
    forge::{live_midi, patch_control},
};
use rune::{Env, Key, KeyEvent, Runtime};
use std::{fs, path::PathBuf, sync::Arc};

const KNOB: &str = "forge-deep-glide.time";
const ENTRY: &str = "forge-entry-glide.time";
const NOTES: [MidiNote; 2] = [
    MidiNote {
        start: 0,
        duration: 960,
        key: 48,
        velocity: 100,
    },
    MidiNote {
        start: 720,
        duration: 480,
        key: 55,
        velocity: 82,
    },
];

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn live_voice() -> anyhow::Result<(Folder, Runtime<Studio>)> {
    let folder = Folder(
        std::env::temp_dir().join(format!("rune-voice-entry-{}", rizz_core::ProjectId::new())),
    );
    fs::create_dir(&folder.0)?;
    let path = Controller::create(&folder.0.join("Song.rizz"))?;
    let mut song = Score::load(&path, true)?;
    let track = song.ctl.add_forge_track("Lip Slide")?;
    song.ctl.record_midi(track, 0, NOTES.to_vec())?;
    song.reindex();
    Ok((folder, devices(song, track)))
}

fn devices(song: Score, track: TrackId) -> Runtime<Studio> {
    let lane = song
        .doc()
        .tracks()
        .iter()
        .position(|t| t.id() == track)
        .unwrap();
    assert!(live_midi(&song.doc().tracks()[lane]));
    let mut studio = Studio::new(song);
    studio.select_track(lane);
    crate::forge::reveal(&mut studio);
    let mut rt = Runtime::new(studio, crate::view, (1440., 960.), Env::new(true, 1.));
    rt.poll = Some(crate::poll);
    rt.frame(0.016);
    rt.click("forge-edit");
    rt.frame(0.016);
    assert!(rt.state.page == Page::Devices);
    assert!(rt.find("forge-voice").is_some(), "{}", rt.state.notice);
    assert_eq!(draft(&rt).target().track, track);
    rt
}

fn draft(rt: &Runtime<Studio>) -> &Draft {
    &rt.state
        .forge
        .editor
        .as_ref()
        .expect("open Forge editor")
        .draft
}

fn key(rt: &mut Runtime<Studio>, key: Key) {
    let event = KeyEvent::from(key);
    rt.key(event.clone());
    rt.key_up(event);
    rt.frame(0.016);
}

fn enter_glide(rt: &mut Runtime<Studio>) {
    // Reach the knob without a pointer gesture changing the starting value.
    for _ in 0..16 {
        if rt.presented_focus_key() == Some("forge-deep-mode") {
            break;
        }
        key(rt, Key::Tab);
    }
    assert_eq!(rt.presented_focus_key(), Some("forge-deep-mode"));
    for expected in ["forge-deep-polyphony", "forge-deep-routing", KNOB] {
        key(rt, Key::PageDown);
        assert_eq!(rt.presented_focus_key(), Some(expected));
    }
    assert!(rt.find(ENTRY).is_none());
    key(rt, Key::Enter);
    rt.frame(0.016);
    assert!(rt.find(ENTRY).is_some(), "Enter did not mount {ENTRY}");
    assert_eq!(rt.presented_focus_key(), Some(ENTRY));
}

fn assert_glide(rt: &Runtime<Studio>) {
    let seconds = draft(rt).plain("glide.time").unwrap();
    assert!((seconds - 1.42).abs() < 1e-6, "got {seconds} s");
    let readout = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("forge-readout-glide.time"))
        .and_then(|e| e.text);
    assert_eq!(readout.as_deref(), Some("1.42 s"));
}

#[test]
fn voice_glide_entry_retries_applies_and_reopens_with_live_notes() -> anyhow::Result<()> {
    let (folder, mut rt) = live_voice()?;
    let target = draft(&rt).target();
    let before = rt.state.song.doc().clone();
    let clip = &before.track(target.track).unwrap().clips()[0];
    let history = rt.state.song.ctl.undo_stack().undo_len();
    enter_glide(&mut rt);
    key(&mut rt, Key::Text("1.42 x".into()));
    key(&mut rt, Key::Enter);
    assert!(
        rt.state.notice.contains("glide.time"),
        "{}",
        rt.state.notice
    );
    assert!(rt.find(ENTRY).is_some());
    assert_eq!(rt.presented_focus_key(), Some(ENTRY));
    assert!(!draft(&rt).dirty());

    // Only repair the suffix: a retry must keep the rejected text editable.
    key(&mut rt, Key::End);
    key(&mut rt, Key::Backspace);
    key(&mut rt, Key::Text("s".into()));
    key(&mut rt, Key::Enter);
    rt.frame(0.016);
    assert!(rt.find(ENTRY).is_none(), "{}", rt.state.notice);
    assert_eq!(rt.presented_focus_key(), Some(KNOB));
    assert_glide(&rt);
    assert!(draft(&rt).dirty());
    assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
    assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), history);

    rt.click("forge-apply");
    rt.frame(0.016);
    assert!(rt.state.forge.editor.is_none(), "{}", rt.state.notice);
    assert!(!rt.state.song.ctl.forge_edit_active());
    assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), history + 1);
    let applied = rt.state.song.doc().track(target.track).unwrap();
    assert!(live_midi(applied));
    assert!(Arc::ptr_eq(clip, applied.clip(clip.id()).unwrap()));
    // Glide is a linear 0–2 s control. Check the stored value separately
    // from the editor's display conversion.
    let patch = &applied.native_instrument().unwrap().patch_json;
    let wire = patch_control(patch, "glide.time").unwrap();
    assert!((wire - 0.71).abs() < 1e-6, "stored glide: {wire}");

    let saved = folder.0.join("Glide.rizz");
    rt.state.song.ctl.save_as(&saved)?;
    drop(rt);
    let reopened = devices(Score::load(&saved, true)?, target.track);
    assert_eq!(draft(&reopened).target().slot, target.slot);
    assert!(!draft(&reopened).dirty());
    assert_glide(&reopened);
    let track = reopened.state.song.doc().track(target.track).unwrap();
    let retained = track.clip(clip.id()).expect("original MIDI clip");
    assert_eq!(Controller::midi_grid(retained)?.notes, NOTES);
    Ok(())
}

#[test]
fn voice_glide_entry_escape_preserves_devices_and_dirty_draft() -> anyhow::Result<()> {
    let (_folder, mut rt) = live_voice()?;
    let before = rt.state.song.doc().clone();
    enter_glide(&mut rt);
    key(&mut rt, Key::Text("1.42 s".into()));
    key(&mut rt, Key::Enter);
    rt.frame(0.016);
    assert_glide(&rt);
    assert_eq!(rt.presented_focus_key(), Some(KNOB));
    let patch = draft(&rt).patch().clone();

    key(&mut rt, Key::Enter);
    rt.frame(0.016);
    assert_eq!(rt.presented_focus_key(), Some(ENTRY));
    key(&mut rt, Key::Text("250 ms".into()));
    key(&mut rt, Key::Escape);
    rt.frame(0.016);
    assert!(rt.find(ENTRY).is_none());
    assert!(rt.state.page == Page::Devices);
    assert!(draft(&rt).dirty());
    assert_eq!(draft(&rt).patch(), &patch);
    assert_glide(&rt);
    assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
    Ok(())
}
