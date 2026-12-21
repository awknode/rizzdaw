//! Journey tests for the playable Forge instrument surface: the milestone
//! musician chain end to end through real UI input on the headless runtime.
//!
//! Fixture arrangement builds a verified editable Forge instrument through
//! the production controller conversion path; every step after that is the
//! musician's own workflow — pedal Play press, knob edits, audition, Cancel,
//! Apply, Undo/Redo, save and reopen.

use super::super::{Score, Studio, poll, view};
use rizzdaw_rune::controller::Controller;
use rizzdaw_rune::controller::forge::{ForgeEdit, ForgeEditPoll};
use rune::{Env, Runtime};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

struct CopyFolder(PathBuf);
impl Drop for CopyFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn midi_file(dir: &Path) -> anyhow::Result<PathBuf> {
    let path = dir.join("phrase.mid");
    // Type 1, 480 PPQ, two bars including silence, one C4 quarter note.
    let raw = b"MThd\0\0\0\x06\0\x01\0\x02\x01\xe0MTrk\0\0\0\x05\x9e\0\xff\x2f\0MTrk\0\0\0\x0d\x81\x70\x92\x40\x60\x83\x60\x40\0\0\xff\x2f\0";
    fs::write(&path, raw)?;
    Ok(path)
}

fn finish_forge(ctl: &mut Controller) -> anyhow::Result<()> {
    for _ in 0..4_000 {
        match ctl.poll_forge_edit() {
            ForgeEditPoll::Finished(result) => {
                return result.map(|_| ()).map_err(anyhow::Error::msg);
            }
            ForgeEditPoll::Running => std::thread::sleep(Duration::from_millis(2)),
            ForgeEditPoll::None => anyhow::bail!("Forge job disappeared"),
        }
    }
    anyhow::bail!("Forge job did not finish")
}

/// Build a scratch project whose first tracks carry verified, editable Forge
/// instruments. `presets[i]` lands on track `i` through the production
/// conversion path, so verification, print media and undo history are exactly
/// what a musician's browser install would produce.
fn forge_project(label: &str, presets: &[&str]) -> anyhow::Result<(CopyFolder, PathBuf)> {
    let temp = std::env::temp_dir().join(format!(
        "rune-playable-{label}-{}",
        rizz_core::ProjectId::new()
    ));
    fs::create_dir(&temp)?;
    let cleanup = CopyFolder(temp.clone());
    let seed = Controller::create(&temp.join("Seed.rizz"))?;
    let mut ctl = Controller::open(&seed, true)?;
    let midi = midi_file(&temp)?;
    for _ in 1..presets.len() {
        ctl.add_track("Forge lane")?;
    }
    for (lane, preset) in presets.iter().enumerate() {
        let track_id = ctl.project().tracks()[lane].id();
        ctl.import_midi(track_id, &midi)?;
        ctl.start_forge_edit(
            track_id,
            ForgeEdit::ApplyPreset {
                preset: (*preset).into(),
            },
        )?;
        finish_forge(&mut ctl)?;
    }
    // Save As a sibling: in-place save is a session-target operation, and the
    // fixture only needs a verified project on disk.
    let source = temp.join("Song.rizz");
    ctl.save_as(&source)?;
    drop(ctl);
    Ok((cleanup, source))
}

fn runtime(source: &Path) -> anyhow::Result<Runtime<Studio>> {
    let score = Score::load(source, true)?;
    let mut rt = Runtime::new(Studio::new(score), view, (1920., 1080.), Env::new(true, 1.));
    rt.poll = Some(poll);
    rt.frame(0.);
    Ok(rt)
}

fn key(rt: &mut Runtime<Studio>, key: rune::Key) {
    let event = rune::KeyEvent {
        key,
        mods: rune::Mods::default(),
    };
    rt.key(event.clone());
    rt.key_up(event);
    rt.frame(0.016);
}

fn await_deadline(rt: &mut Runtime<Studio>, what: &str, ready: impl Fn(&Studio) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !ready(&rt.state) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(4));
        rt.frame(0.01);
    }
}

fn a11y_name(rt: &Runtime<Studio>, key: &str) -> Option<String> {
    fn find<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
        if node["key"].as_str() == Some(key) {
            return Some(node);
        }
        node["children"]
            .as_array()?
            .iter()
            .find_map(|child| find(child, key))
    }
    let tree = rt.accessibility_json();
    find(&tree, key).and_then(|node| node["name"].as_str().map(str::to_owned))
}

fn pump_for(rt: &mut Runtime<Studio>, millis: u64) {
    let until = Instant::now() + Duration::from_millis(millis);
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(4));
        rt.frame(0.01);
    }
}

/// The mixer witness for measured peak hold: monitor input latches held peaks
/// on the monitored track and the master, the holds never decay with time,
/// and the strip's explicit reset is the only way they clear. Track mute
/// silences the measured buses on the spot, so the reset witness never waits
/// out an envelope tail.
#[test]
fn monitored_peak_hold_persists_until_explicit_reset_on_track_and_master() -> anyhow::Result<()> {
    let preset = rizz_dsp::forge::presets::ALL[0].name;
    let (_cleanup, source) = forge_project("peak-hold", &[preset])?;
    let mut rt = runtime(&source)?;
    open_playable(&mut rt);
    let track = rt.state.song.doc().tracks()[0].id();
    let track_peak_key = format!("mix-peak-{track}");

    let (x, y) = element_center(&rt, "forge-keybed-key-60");
    rt.pointer_down(x, y);
    rt.frame(0.016);
    // Let the monitored note latch real measured peaks, then show the mixer.
    pump_for(&mut rt, 700);
    rt.click("bottom-tab-mixer");
    rt.frame(0.016);
    pump_for(&mut rt, 500);

    let mut holds = Vec::new();
    for key in [&track_peak_key, &"mix-peak-master".to_string()] {
        let label = a11y_name(&rt, key)
            .unwrap_or_else(|| panic!("{key} must be mounted in the bottom mixer"));
        assert!(
            label.contains("peak hold and clip indicator: ") && label.contains("dBFS"),
            "{key} must identify a measured held peak, got: {label}"
        );
        assert!(
            !label.contains("no peak held"),
            "{key} shows measured evidence while monitoring: {label}"
        );
        holds.push(label);
    }

    // Muting silences the measured post-fader buses immediately; the held
    // peaks are latched evidence and must not follow the bars down.
    rt.click(&format!("mix-mute-{track}"));
    rt.frame(0.016);
    pump_for(&mut rt, 2400);
    for (key, before) in [&track_peak_key, &"mix-peak-master".to_string()]
        .into_iter()
        .zip(&holds)
    {
        let label = a11y_name(&rt, key).expect("peak row still mounted");
        assert_eq!(
            &label, before,
            "{key} held peak must never decay with time or silence"
        );
    }

    // The explicit reset is the one way out — and with the buses measuring
    // silence it clears to the floor honestly.
    for key in [&track_peak_key, &"mix-peak-master".to_string()] {
        rt.click(key);
        rt.frame(0.016);
    }
    pump_for(&mut rt, 300);
    for key in [&track_peak_key, &"mix-peak-master".to_string()] {
        let label = a11y_name(&rt, key).expect("peak row still mounted");
        assert!(
            label.contains("no peak held"),
            "{key} must clear on the explicit reset, got: {label}"
        );
    }
    rt.pointer_up(x, y);
    rt.frame(0.016);
    drop(rt);
    Ok(())
}

/// Show the instrument the way a musician does: click the Devices bottom tab
/// in the arrangement. The docked surface presents one composite keyboard
/// ring — Left/Right move between controls, Up/Down adjust the selected one —
/// which is exactly how a keyboard-driven musician plays it.
fn show_devices(rt: &mut Runtime<Studio>) {
    rt.click("bottom-tab-devices");
    for _ in 0..3 {
        rt.frame(0.03);
    }
}

fn patch_scalar(patch_json: &str, key: &str) -> Option<serde_json::Value> {
    let patch: serde_json::Value = serde_json::from_str(patch_json).ok()?;
    patch["set"].get(key).cloned()
}

fn element_center(rt: &Runtime<Studio>, key: &str) -> (f32, f32) {
    let rect = rt
        .elements()
        .iter()
        .find(|element| element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is mounted"))
        .rect;
    (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.)
}

/// A held monitored note is measured at the track's post-fader meter and at
/// the master even while the transport is stopped. Direct audition output
/// that bypasses those measured buses cannot satisfy this witness.
#[test]
fn keybed_monitor_peak_reaches_track_and_master_while_stopped() -> anyhow::Result<()> {
    let preset = rizz_dsp::forge::presets::ALL[0].name;
    let (_cleanup, source) = forge_project("monitor-meter", &[preset])?;
    let mut rt = runtime(&source)?;
    open_playable(&mut rt);
    let track = rt.state.song.doc().tracks()[0].id();
    assert!(!rt.state.playing, "fixture transport starts stopped");

    let (x, y) = element_center(&rt, "forge-keybed-key-60");
    rt.pointer_down(x, y);
    rt.frame(0.016);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let measured = rt.state.frame.as_ref().is_some_and(|frame| {
            let track_peak = frame
                .tracks
                .get(&track)
                .is_some_and(|meter| meter.peak_l.max(meter.peak_r) > 0.001);
            let master_peak = frame
                .master
                .is_some_and(|meter| meter.peak_l.max(meter.peak_r) > 0.001);
            track_peak && master_peak
        });
        if measured {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for measured stopped monitor peaks: {:?}",
            rt.state
                .frame
                .as_ref()
                .map(|frame| (frame.tracks.get(&track), frame.master))
        );
        std::thread::sleep(Duration::from_millis(4));
        rt.frame(0.01);
    }
    rt.pointer_up(x, y);
    rt.frame(0.016);
    drop(rt);
    Ok(())
}

fn open_playable(rt: &mut Runtime<Studio>) {
    show_devices(rt);
    assert!(
        rt.find("forge-play").is_some(),
        "pedal Play button missing — is a Forge track selected?"
    );
    rt.click("forge-play");
    rt.frame(0.016);
    assert!(
        rt.state.forge.editor.is_some(),
        "playable surface did not open a session"
    );
    assert!(rt.state.forge.playable, "session is not in playable mode");
    assert!(rt.find("forge-play-filter1.cutoff").is_some());
}

/// The milestone chain: select a Forge track, open the playable surface,
/// edit bound state, audition, Cancel without document history, Apply as one
/// undoable operation, Undo and Redo, save and reopen with the sound intact.
#[test]
fn playable_instrument_milestone_chain() -> anyhow::Result<()> {
    let preset = rizz_dsp::forge::presets::ALL[0].name;
    let (_cleanup, source) = forge_project("chain", &[preset])?;
    let baseline_bytes = fs::read(&source)?;
    let mut rt = runtime(&source)?;

    // 1–2. Select the real Forge instrument track and open the interactive
    // surface through the pedal's Play press.
    assert_eq!(rt.state.track, 0);
    open_playable(&mut rt);

    // Fresh factory presets show no Modified marker: the oracle comparison
    // must hold exactly for an untouched preset.
    assert!(
        rt.find("forge-play-modified").is_none(),
        "untouched factory preset must not read as modified"
    );

    // 3. Edit the bound instrument state: focus the osc1.pos knob and step it.
    let original_patch = rt.state.song.doc().tracks()[0]
        .native_instrument()
        .expect("forge instrument")
        .patch_json
        .clone();
    let original_pos = patch_scalar(&original_patch, "filter1.cutoff");
    key(&mut rt, rune::Key::Up);
    key(&mut rt, rune::Key::Up);
    let editor = rt.state.forge.editor.as_ref().expect("session open");
    assert!(editor.draft.dirty(), "knob steps must dirty the draft");
    let draft_pos = editor.draft.patch()["set"].get("filter1.cutoff").cloned();
    assert_ne!(
        draft_pos, original_pos,
        "draft filter1.cutoff did not move: {draft_pos:?} vs {original_pos:?}"
    );

    // The document itself is untouched while the draft is being edited.
    assert_eq!(
        rt.state.song.doc().tracks()[0]
            .native_instrument()
            .unwrap()
            .patch_json,
        original_patch,
        "draft edits must not touch the document"
    );

    // Modified-state feedback appears once the draft diverges from the preset.
    rt.frame(0.016);
    assert!(
        rt.find("forge-play-modified").is_some(),
        "edited draft must read as modified"
    );

    // 4. Audition rides the session: shared behavior is enabled-by-default
    // so musicians hear edits immediately, and the toggle round-trips.
    // (Rendering is environmental; the lifecycle contract under test is the
    // mirrored draft preview worker.)
    assert!(
        rt.state.forge.editor.as_ref().unwrap().audition.enabled(),
        "shared behavior: audition is live from the moment the session opens"
    );
    rt.click("forge-audition");
    rt.frame(0.016);
    assert!(
        !rt.state.forge.editor.as_ref().unwrap().audition.enabled(),
        "audition toggle did not switch off"
    );
    rt.click("forge-audition");
    rt.frame(0.016);
    assert!(
        rt.state.forge.editor.as_ref().unwrap().audition.enabled(),
        "audition toggle did not switch back on"
    );

    // 5. Cancel: no document mutation, no history entry, session closed.
    let undo_len_before = rt.state.song.ctl.undo_stack().undo_len();
    rt.click("forge-cancel");
    rt.frame(0.016);
    assert!(
        rt.state.forge.editor.is_none(),
        "cancel must close the session"
    );
    assert!(
        !rt.state.forge.playable,
        "playable mode must clear with the session"
    );
    assert_eq!(
        rt.state.song.doc().tracks()[0]
            .native_instrument()
            .unwrap()
            .patch_json,
        original_patch,
        "Cancel mutated the document"
    );
    assert_eq!(
        rt.state.song.ctl.undo_stack().undo_len(),
        undo_len_before,
        "Cancel created document history"
    );

    // 6. Apply: reopen, make the same edit, commit as one undoable operation.
    open_playable(&mut rt);
    key(&mut rt, rune::Key::Up);
    key(&mut rt, rune::Key::Up);
    let applied_draft_pos = rt.state.forge.editor.as_ref().unwrap().draft.patch()["set"]
        .get("filter1.cutoff")
        .cloned();
    assert!(applied_draft_pos.is_some());
    let undo_len_before_apply = rt.state.song.ctl.undo_stack().undo_len();
    rt.click("forge-apply");
    rt.frame(0.016);
    await_deadline(&mut rt, "verified print", |s| {
        !s.song.ctl.forge_edit_active() && s.forge.editor.is_none()
    });
    let applied_patch = rt.state.song.doc().tracks()[0]
        .native_instrument()
        .unwrap()
        .patch_json
        .clone();
    assert_ne!(
        applied_patch, original_patch,
        "Apply did not change the document patch"
    );
    assert_eq!(
        patch_scalar(&applied_patch, "filter1.cutoff"),
        applied_draft_pos,
        "applied patch must carry the exact drafted value"
    );
    assert_eq!(
        rt.state.song.ctl.undo_stack().undo_len(),
        undo_len_before_apply + 1,
        "Apply must be exactly one undoable operation"
    );

    // 7. Undo restores the original sound; Redo restores the applied sound.
    assert!(rt.state.song.ctl.undo()?);
    assert_eq!(
        rt.state.song.doc().tracks()[0]
            .native_instrument()
            .unwrap()
            .patch_json,
        original_patch,
        "Undo did not restore the original patch"
    );
    assert!(rt.state.song.ctl.redo()?);
    assert_eq!(
        rt.state.song.doc().tracks()[0]
            .native_instrument()
            .unwrap()
            .patch_json,
        applied_patch,
        "Redo did not restore the applied patch"
    );

    // 8. Save and reopen: the intended sound survives the round trip. File →
    // Save is the in-place session save a musician's Ctrl+S dispatches to.
    rt.click("menu-file");
    rt.frame(0.016);
    rt.click("menu-save");
    rt.frame(0.1);
    assert!(
        !rt.state.song.ctl.undo_stack().is_dirty(),
        "in-place save must clear the dirty state"
    );
    drop(rt);
    let reopened = Score::load(&source, true)?;
    assert_eq!(
        reopened.doc().tracks()[0]
            .native_instrument()
            .unwrap()
            .patch_json,
        applied_patch,
        "reopened project lost the applied sound"
    );
    // Reopening in the surface shows the preset state honestly: the applied
    // patch still diverges from the factory preset, so Modified must return.
    let mut rt2 = runtime(&source)?;
    open_playable(&mut rt2);
    rt2.frame(0.016);
    assert!(
        rt2.find("forge-play-modified").is_some(),
        "reopened modified preset lost its Modified marker"
    );
    drop(rt2);

    // The fixture bytes themselves were only ever written through the save
    // path; the baseline comparison is against the pre-session save.
    assert_ne!(
        fs::read(&source)?,
        baseline_bytes,
        "the applied sound must be persisted, not just held in memory"
    );
    Ok(())
}

/// Two-track isolation: an edit applied on one lane must never leak into the
/// other lane's patch, print or slot identity.
#[test]
fn playable_two_track_isolation() -> anyhow::Result<()> {
    let first = rizz_dsp::forge::presets::ALL[0].name;
    let second = rizz_dsp::forge::presets::ALL[1].name;
    let (_cleanup, source) = forge_project("isolation", &[first, second])?;
    let mut rt = runtime(&source)?;

    let untouched = rt.state.song.doc().tracks()[1]
        .native_instrument()
        .expect("second forge instrument")
        .patch_json
        .clone();
    let second_slot = rt.state.song.doc().tracks()[1]
        .native_instrument()
        .unwrap()
        .id;

    // Edit and apply on track 0 only.
    open_playable(&mut rt);
    key(&mut rt, rune::Key::Up);
    rt.click("forge-play-preset-next");
    rt.frame(0.016);
    rt.click("forge-apply");
    await_deadline(&mut rt, "verified print", |s| {
        !s.song.ctl.forge_edit_active() && s.forge.editor.is_none()
    });

    let track1 = rt.state.song.doc().tracks()[1]
        .native_instrument()
        .unwrap()
        .clone();
    assert_eq!(
        track1.patch_json, untouched,
        "applying on track 0 leaked into track 1's patch"
    );
    assert_eq!(
        track1.id, second_slot,
        "applying on track 0 rebound track 1's slot identity"
    );
    Ok(())
}

/// Preset stepping is an ordinary draft edit: it updates the audible draft,
/// carries the modified state honestly, and Cancel restores the document.
#[test]
fn playable_preset_stepping_and_cancel_restore() -> anyhow::Result<()> {
    let preset = rizz_dsp::forge::presets::ALL[0].name;
    let (_cleanup, source) = forge_project("presets", &[preset])?;
    let mut rt = runtime(&source)?;
    open_playable(&mut rt);

    let original_patch = rt.state.song.doc().tracks()[0]
        .native_instrument()
        .unwrap()
        .patch_json
        .clone();

    rt.click("forge-play-preset-next");
    rt.frame(0.016);
    let editor = rt.state.forge.editor.as_ref().unwrap();
    let stepped = editor.draft.name().to_owned();
    assert_ne!(
        stepped, preset,
        "preset step did not change the draft preset"
    );
    assert!(editor.draft.dirty());
    // A freshly stepped preset matches its own factory expansion, so the
    // Modified marker must clear even though the draft differs from the
    // document.
    assert!(
        rt.find("forge-play-modified").is_none(),
        "untouched stepped preset must not read as modified"
    );

    // A scalar edit on top of the stepped preset brings Modified back. End
    // moves the ring cursor to the last control (glide.time) regardless of
    // where the preset click left it; the step direction follows the current
    // position so the edit can never clamp into a no-op.
    key(&mut rt, rune::Key::End);
    let pos = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .value("glide.time")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.5);
    key(
        &mut rt,
        if pos < 0.5 {
            rune::Key::Up
        } else {
            rune::Key::Down
        },
    );
    rt.frame(0.016);
    assert!(rt.find("forge-play-modified").is_some());

    // Cancel restores everything: document patch and history untouched.
    rt.click("forge-cancel");
    rt.frame(0.016);
    assert_eq!(
        rt.state.song.doc().tracks()[0]
            .native_instrument()
            .unwrap()
            .patch_json,
        original_patch
    );
    Ok(())
}

/// Stale-session rejection: the arrangement moves underneath an open
/// session — the musician edits something else — and the surface must refuse
/// to write a draft that no longer describes the live document, while still
/// offering a clean cancel.
#[test]
fn playable_stale_session_rejects_writes() -> anyhow::Result<()> {
    let preset = rizz_dsp::forge::presets::ALL[0].name;
    let (_cleanup, source) = forge_project("stale", &[preset])?;
    let mut rt = runtime(&source)?;
    open_playable(&mut rt);

    // Pre-stale baseline: the writable path answers keyboard input.
    key(&mut rt, rune::Key::Up);
    let draft_pos = rt.state.forge.editor.as_ref().unwrap().draft.patch()["set"]
        .get("filter1.cutoff")
        .cloned();
    assert!(draft_pos.is_some(), "pre-stale write must land");

    // The arrangement moves on: an ordinary document edit lands outside the
    // session, replacing the immutable document the session is bound to.
    let track = rt.state.song.doc().tracks()[0].id();
    rt.state.run(|c| {
        c.rename_track(track, "Moved on")?;
        Ok(())
    });
    rt.invalidate();
    rt.frame(0.016);
    rt.frame(0.016);

    // The musician sees the staleness rather than a silently dead surface.
    assert!(
        rt.find("forge-play-stale").is_some(),
        "stale session must read as source-changed"
    );

    // Keyboard writes no longer reach the draft.
    let before = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .patch()
        .clone();
    key(&mut rt, rune::Key::Up);
    key(&mut rt, rune::Key::Up);
    let after = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .patch()
        .clone();
    assert_eq!(before, after, "stale session accepted a knob write");

    // Apply is disabled: it can never commit a draft against the wrong
    // document as a false undoable operation.
    let apply = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("forge-apply"))
        .expect("apply button present");
    assert!(apply.disabled, "stale session must disable Apply");

    // Cancel remains the honest exit: it discards the draft and closes.
    rt.click("forge-cancel");
    rt.frame(0.016);
    assert!(rt.state.forge.editor.is_none(), "stale cancel must close");
    Ok(())
}

/// Deep-edit handoff: the musician outgrows the performance surface and
/// opens the full patch editor — the same session, the same draft, every
/// edit intact, and Apply from the deep editor still lands as exactly one
/// undoable operation.
#[test]
fn playable_deep_edit_handoff() -> anyhow::Result<()> {
    let preset = rizz_dsp::forge::presets::ALL[0].name;
    let (_cleanup, source) = forge_project("handoff", &[preset])?;
    let mut rt = runtime(&source)?;
    open_playable(&mut rt);

    key(&mut rt, rune::Key::Up);
    let edited = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .patch()
        .clone();

    rt.click("forge-play-deep");
    rt.frame(0.016);

    // The session crosses over whole: same draft state, no new session, and
    // the deep editor's own landmarks render instead.
    assert!(
        rt.state.forge.editor.is_some(),
        "handoff must not close the session"
    );
    assert!(
        !rt.state.forge.playable,
        "deep editor is not the playable view"
    );
    assert_eq!(
        rt.state.forge.editor.as_ref().unwrap().draft.patch(),
        &edited,
        "handoff must carry the draft exactly"
    );
    assert!(
        rt.find("forge-tab-Sound").is_some(),
        "deep editor surface did not take over"
    );

    // Apply from the deep side is still the same single undoable operation.
    let undo_len = rt.state.song.ctl.undo_stack().undo_len();
    rt.click("forge-apply");
    await_deadline(&mut rt, "deep-side apply conversion", |s| {
        s.forge.editor.is_none() && !s.song.ctl.forge_edit_active()
    });
    rt.frame(0.016);
    assert_eq!(
        rt.state.song.ctl.undo_stack().undo_len(),
        undo_len + 1,
        "deep-side apply must be exactly one undoable operation"
    );
    let printed = rt.state.song.doc().tracks()[0]
        .native_instrument()
        .unwrap()
        .patch_json
        .clone();
    assert_eq!(
        patch_scalar(&printed, "filter1.cutoff"),
        patch_scalar(&serde_json::to_string(&edited)?, "filter1.cutoff"),
        "the printed patch must be the edited draft"
    );
    Ok(())
}

/// Exact entry on the performance surface: click the knob, type a value,
/// commit with Enter — the canonical parse writes the draft through the same
/// path as the deep editor.
#[test]
fn playable_exact_entry() -> anyhow::Result<()> {
    let preset = rizz_dsp::forge::presets::ALL[0].name;
    let (_cleanup, source) = forge_project("entry", &[preset])?;
    let mut rt = runtime(&source)?;
    open_playable(&mut rt);

    // Exact entry is a direct-focus interaction: on the full Devices page
    // each knob holds its own focus, exactly like the deep editor — the
    // docked ring deliberately reserves Enter for activation in both views.
    rt.state.switch(crate::Page::Devices);
    for _ in 0..3 {
        rt.frame(0.03);
    }

    rt.click("forge-play-filter1.cutoff");
    rt.frame(0.016);
    let enter = rune::KeyEvent::from(rune::Key::Enter);
    rt.key(enter.clone());
    rt.key_up(enter);
    rt.frame(0.016);
    assert!(
        rt.find("forge-entry-filter1.cutoff").is_some(),
        "Enter on the knob must open exact entry"
    );
    let typed = rune::KeyEvent::from(rune::Key::Text("995".into()));
    rt.key(typed.clone());
    rt.key_up(typed);
    rt.frame(0.016);
    let commit = rune::KeyEvent::from(rune::Key::Enter);
    rt.key(commit.clone());
    rt.key_up(commit);
    rt.frame(0.016);
    assert!(
        rt.find("forge-entry-filter1.cutoff").is_none(),
        "a committed entry closes"
    );
    // The musician-facing oracle: the readout presents the canonical physical
    // rendering of what was typed, and the draft is dirty for Apply.
    rt.frame(0.016);
    let readout = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("forge-play-readout-filter1.cutoff"))
        .and_then(|e| e.text.or(e.label))
        .unwrap_or_default();
    assert!(
        readout.contains("995"),
        "readout must present the typed value, got {readout:?}"
    );
    assert!(rt.state.forge.editor.as_ref().unwrap().draft.dirty());
    Ok(())
}

/// The docked ring's keyboard model: Left/Right choose the control, Up/Down
/// adjust the chosen one — the composite surface is one keyboard stop.
#[test]
fn playable_ring_navigation() -> anyhow::Result<()> {
    let preset = rizz_dsp::forge::presets::ALL[0].name;
    let (_cleanup, source) = forge_project("ring", &[preset])?;
    let mut rt = runtime(&source)?;
    open_playable(&mut rt);

    // The initial selection is the first control; Right moves to the second.
    let before = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .patch()
        .clone();
    key(&mut rt, rune::Key::Right);
    key(&mut rt, rune::Key::Up);
    let after = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .patch()
        .clone();
    let first_moved = patch_scalar(&serde_json::to_string(&before)?, "filter1.cutoff")
        != patch_scalar(&serde_json::to_string(&after)?, "filter1.cutoff");
    let second_moved = patch_scalar(&serde_json::to_string(&before)?, "filter2.cutoff")
        != patch_scalar(&serde_json::to_string(&after)?, "filter2.cutoff");
    assert!(
        !first_moved && second_moved,
        "Right then Up must adjust the second control only: first_moved={first_moved} second_moved={second_moved}"
    );
    Ok(())
}

/// Audition renders through the playable session: a settled edit queues a
/// speculative render against the genuine clip score and the worker finishes
/// it — the lifecycle contract behind "audition changes" (playback itself is
/// environmental and not asserted here).
#[test]
fn playable_audition_renders_settled_edits() -> anyhow::Result<()> {
    let preset = rizz_dsp::forge::presets::ALL[0].name;
    let (_cleanup, source) = forge_project("audition", &[preset])?;
    let mut rt = runtime(&source)?;
    open_playable(&mut rt);

    key(&mut rt, rune::Key::Up);
    assert!(rt.state.forge.editor.as_ref().unwrap().draft.dirty());

    // Settle and render are wall-clock; pump frames while real time passes.
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        rt.frame(0.016);
        let done = rt
            .state
            .forge
            .editor
            .as_ref()
            .is_some_and(|e| e.audition.generation >= 1 && e.audition.in_flight == 0);
        if done || Instant::now() > deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let e = rt.state.forge.editor.as_ref().unwrap();
    assert!(
        e.audition.generation >= 1,
        "a settled edit must queue a speculative render"
    );
    assert_eq!(e.audition.in_flight, 0, "the render completed");
    assert!(
        e.audition.status().is_none(),
        "the render finished clean: {:?}",
        e.audition.status()
    );
    Ok(())
}

/// WI-TRACK-02 alternation: draft sessions cycle between two distinct lanes
/// during preparation. Every session binds its own lane with its own preset
/// identity, every cancel is clean, and no sibling's content or history ever
/// changes.
#[test]
fn playable_two_track_alternation() -> anyhow::Result<()> {
    let first = rizz_dsp::forge::presets::ALL[0].name;
    let second = rizz_dsp::forge::presets::ALL[1].name;
    let (_cleanup, source) = forge_project("alternate", &[first, second])?;
    let mut rt = runtime(&source)?;
    let track_ids: Vec<_> = rt
        .state
        .song
        .doc()
        .tracks()
        .iter()
        .map(|t| t.id())
        .collect();
    let pristine: Vec<String> = rt
        .state
        .song
        .doc()
        .tracks()
        .iter()
        .map(|t| t.native_instrument().unwrap().patch_json.clone())
        .collect();
    let undo_len = rt.state.song.ctl.undo_stack().undo_len();

    for round in 0..2 {
        for (lane, track_id) in track_ids.iter().enumerate() {
            rt.state.track = lane;
            open_playable(&mut rt);
            let editor = rt.state.forge.editor.as_ref().unwrap();
            assert_eq!(
                editor.draft.target().track,
                *track_id,
                "round {round} lane {lane}: session bound the wrong track"
            );
            let expected = if lane == 0 { first } else { second };
            assert_eq!(
                editor.draft.name(),
                expected,
                "round {round} lane {lane}: session carries the wrong preset identity"
            );
            key(&mut rt, rune::Key::Up);
            rt.click("forge-cancel");
            rt.frame(0.016);
            assert!(rt.state.forge.editor.is_none());
        }
    }

    let after: Vec<String> = rt
        .state
        .song
        .doc()
        .tracks()
        .iter()
        .map(|t| t.native_instrument().unwrap().patch_json.clone())
        .collect();
    assert_eq!(
        after, pristine,
        "alternating cancel-only sessions mutated a lane"
    );
    assert_eq!(
        rt.state.song.ctl.undo_stack().undo_len(),
        undo_len,
        "alternation created document history"
    );
    Ok(())
}

/// WI-TRACK-02 rebind: the instrument is rebound underneath an open session.
/// The session turns visibly stale, audition playback ceases (no stale
/// play), writes and Apply are rejected (no wrong-slot edit), cancel still
/// exits cleanly, and reopening binds the new identity.
#[test]
fn playable_rebind_invalidation() -> anyhow::Result<()> {
    let preset = rizz_dsp::forge::presets::ALL[0].name;
    let other = rizz_dsp::forge::presets::ALL[1].name;
    let (_cleanup, source) = forge_project("rebind", &[preset, preset])?;
    let mut rt = runtime(&source)?;
    let sibling_patch = rt.state.song.doc().tracks()[1]
        .native_instrument()
        .unwrap()
        .patch_json
        .clone();
    let sibling_slot = rt.state.song.doc().tracks()[1]
        .native_instrument()
        .unwrap()
        .id;
    open_playable(&mut rt);

    key(&mut rt, rune::Key::Up);
    assert!(rt.state.forge.editor.as_ref().unwrap().audition.enabled());

    // The lane is rebound by an external conversion while the session is open.
    let track = rt.state.song.doc().tracks()[0].id();
    rt.update(|s, _tx| {
        s.run(|c| {
            c.start_forge_edit(
                track,
                ForgeEdit::ApplyPreset {
                    preset: other.into(),
                },
            )?;
            Ok(())
        });
    });
    await_deadline(&mut rt, "rebind conversion", |s| {
        !s.song.ctl.forge_edit_active()
    });
    rt.frame(0.016);
    rt.frame(0.016);

    assert!(
        rt.find("forge-play-stale").is_some(),
        "rebind must present the session as source-changed"
    );
    assert!(
        !rt.state.forge.editor.as_ref().unwrap().audition.enabled(),
        "stale play: audition kept running after the rebind"
    );
    let before = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .patch()
        .clone();
    key(&mut rt, rune::Key::Up);
    let after = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .patch()
        .clone();
    assert_eq!(
        before, after,
        "wrong-slot edit: stale session accepted a write"
    );
    let apply = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("forge-apply"))
        .expect("apply button present");
    assert!(apply.disabled, "wrong-slot edit: stale Apply still armed");

    let track1 = rt.state.song.doc().tracks()[1]
        .native_instrument()
        .unwrap()
        .clone();
    assert_eq!(
        track1.patch_json, sibling_patch,
        "rebinding lane 0 rewrote the sibling lane's patch"
    );
    assert_eq!(
        track1.id, sibling_slot,
        "rebinding lane 0 rebound the sibling lane's slot identity"
    );

    rt.click("forge-cancel");
    rt.frame(0.016);
    assert!(rt.state.forge.editor.is_none());

    // Reopening binds the rebound identity, not the ghost of the old one.
    open_playable(&mut rt);
    assert_eq!(
        rt.state.forge.editor.as_ref().unwrap().draft.name(),
        other,
        "reopened session must bind the rebound preset"
    );
    rt.click("forge-cancel");
    rt.frame(0.016);
    Ok(())
}

/// WI-TRACK-02 removal-class invalidation: the musician flips the lane
/// from LIVE to PRINT underneath an open session — the editable Forge
/// source is gone. Same contract as rebind: visible staleness, no stale
/// play, no wrong-slot edit, sibling untouched, cancel exits cleanly.
#[test]
fn playable_disable_invalidation() -> anyhow::Result<()> {
    let first = rizz_dsp::forge::presets::ALL[0].name;
    let second = rizz_dsp::forge::presets::ALL[1].name;
    let (_cleanup, source) = forge_project("disable", &[first, second])?;
    let mut rt = runtime(&source)?;
    let sibling_patch = rt.state.song.doc().tracks()[1]
        .native_instrument()
        .unwrap()
        .patch_json
        .clone();
    let sibling_slot = rt.state.song.doc().tracks()[1]
        .native_instrument()
        .unwrap()
        .id;
    open_playable(&mut rt);
    key(&mut rt, rune::Key::Up);
    assert!(rt.state.forge.editor.as_ref().unwrap().audition.enabled());

    // The lane's LIVE/PRINT switch drives this same controller operation
    // from the pedal; the pedal strip is not mounted while the docked
    // surface is open, so the test injects the gesture inside the update
    // pipeline — the harness-correct form of an external mutation, exactly
    // as the switch's own event handler runs it.
    let lane = rt.state.song.doc().tracks()[0].id();
    rt.update(|s, _tx| {
        s.run(|c| c.set_forge_enabled(lane, false));
    });
    rt.frame(0.016);
    rt.frame(0.016);

    assert!(
        rt.find("forge-play-stale").is_some(),
        "disable must present the session as source-changed"
    );
    assert!(
        !rt.state.forge.editor.as_ref().unwrap().audition.enabled(),
        "stale play: audition kept running after the lane went to print"
    );
    let before = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .patch()
        .clone();
    key(&mut rt, rune::Key::Up);
    let after = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .patch()
        .clone();
    assert_eq!(
        before, after,
        "wrong-slot edit: disabled lane accepted a write"
    );
    let apply = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("forge-apply"))
        .expect("apply button present");
    assert!(apply.disabled, "wrong-slot edit: stale Apply still armed");

    let track1 = rt.state.song.doc().tracks()[1]
        .native_instrument()
        .unwrap()
        .clone();
    assert_eq!(
        track1.patch_json, sibling_patch,
        "disabling lane 0 rewrote the sibling lane's patch"
    );
    assert_eq!(
        track1.id, sibling_slot,
        "disabling lane 0 rebound the sibling lane's slot identity"
    );

    rt.click("forge-cancel");
    rt.frame(0.016);
    assert!(
        rt.state.forge.editor.is_none(),
        "cancel must close a disabled session"
    );
    Ok(())
}

fn key_shift(rt: &mut Runtime<Studio>, key: rune::Key) {
    let event = rune::KeyEvent {
        key,
        mods: rune::Mods {
            shift: true,
            ..Default::default()
        },
    };
    rt.key(event.clone());
    rt.key_up(event);
    rt.frame(0.016);
}

/// WI-PICKER-12 core milestone: a real track, search, arrow previews, and
/// session Cancel leaving neither an edit nor history behind — no matter
/// how many rows were previewed.
#[test]
fn playable_picker_search_preview_cancel() -> anyhow::Result<()> {
    let preset = rizz_dsp::forge::presets::ALL[0].name;
    let (_cleanup, source) = forge_project("pickcancel", &[preset])?;
    let mut rt = runtime(&source)?;
    open_playable(&mut rt);
    let original_patch = rt.state.song.doc().tracks()[0]
        .native_instrument()
        .unwrap()
        .patch_json
        .clone();
    let undo_len = rt.state.song.ctl.undo_stack().undo_len();
    let original_name = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .name()
        .to_owned();

    rt.click("forge-play-browse");
    rt.frame(0.016);
    assert!(
        rt.find("forge-picker-search").is_some(),
        "picker did not open"
    );

    // Typing filters the list through the shared machine: "deep" matches
    // exactly the one factory preset with that token.
    key(&mut rt, rune::Key::Text("deep".into()));
    rt.frame(0.016);
    assert!(
        rt.find("forge-picker-row-0").is_some(),
        "query killed every factory row"
    );
    assert!(
        rt.find("forge-picker-row-1").is_none(),
        "loose query matched more than the deep preset"
    );

    // Clearing restores the full library and the cursor to the current
    // sound, without touching the draft.
    rt.click("forge-picker-clear");
    rt.frame(0.016);
    assert!(
        rt.find("forge-picker-row-1").is_some(),
        "clearing the query did not restore the full library"
    );
    assert_eq!(
        rt.state.forge.editor.as_ref().unwrap().draft.name(),
        original_name,
        "clearing search is navigation, not selection"
    );

    // Arrows preview into the audible draft: each press is an ordinary
    // draft edit and the draft name follows the cursor row.
    key(&mut rt, rune::Key::Down);
    let first = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .name()
        .to_owned();
    assert_ne!(
        first, original_name,
        "arrow preview did not reach the draft"
    );
    key(&mut rt, rune::Key::Down);
    let second = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .name()
        .to_owned();
    assert_ne!(second, first, "second arrow did not advance the preview");
    key(&mut rt, rune::Key::Up);
    assert_eq!(
        rt.state.forge.editor.as_ref().unwrap().draft.name(),
        first,
        "reverse arrow did not wrap back to the first preview"
    );

    // Escape egresses; cancel then restores the document exactly.
    key(&mut rt, rune::Key::Escape);
    rt.frame(0.016);
    assert!(
        rt.find("forge-picker").is_none(),
        "Escape did not close the picker"
    );
    rt.click("forge-cancel");
    rt.frame(0.016);
    assert!(rt.state.forge.editor.is_none());
    assert_eq!(
        rt.state.song.doc().tracks()[0]
            .native_instrument()
            .unwrap()
            .patch_json,
        original_patch,
        "cancel after previews mutated the document"
    );
    assert_eq!(
        rt.state.song.ctl.undo_stack().undo_len(),
        undo_len,
        "previews created document history"
    );
    Ok(())
}

/// WI-PICKER-12 activation path: row activation through Enter applies once,
/// undo/redo straddle exactly one edit, and save/reopen restores the chosen
/// sound.
#[test]
fn playable_picker_apply_undo_reopen() -> anyhow::Result<()> {
    let preset = rizz_dsp::forge::presets::ALL[0].name;
    let (_cleanup, source) = forge_project("pickapply", &[preset])?;
    let mut rt = runtime(&source)?;
    open_playable(&mut rt);
    let original_patch = rt.state.song.doc().tracks()[0]
        .native_instrument()
        .unwrap()
        .patch_json
        .clone();
    let undo_len = rt.state.song.ctl.undo_stack().undo_len();

    rt.click("forge-play-browse");
    rt.frame(0.016);
    key(&mut rt, rune::Key::Text("deep".into()));
    key(&mut rt, rune::Key::Down);
    let previewed = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .name()
        .to_owned();
    // Enter on the cursor row is explicit activation: the picker closes even
    // though the query still holds text, and the query machine resets.
    key(&mut rt, rune::Key::Enter);
    rt.frame(0.016);
    assert!(
        rt.find("forge-picker").is_none(),
        "successful row activation did not close the picker"
    );
    assert_eq!(
        rt.state.forge.editor.as_ref().unwrap().draft.name(),
        previewed,
        "activation changed the already-previewed sound"
    );

    rt.click("forge-apply");
    await_deadline(&mut rt, "verified print", |s| {
        !s.song.ctl.forge_edit_active() && s.forge.editor.is_none()
    });
    assert_eq!(
        rt.state.song.ctl.undo_stack().undo_len(),
        undo_len + 1,
        "Apply did not land as exactly one undoable edit"
    );
    let applied_patch = rt.state.song.doc().tracks()[0]
        .native_instrument()
        .unwrap()
        .patch_json
        .clone();
    assert_ne!(applied_patch, original_patch);

    assert!(rt.state.song.ctl.undo()?);
    rt.frame(0.016);
    assert_eq!(
        rt.state.song.doc().tracks()[0]
            .native_instrument()
            .unwrap()
            .patch_json,
        original_patch,
        "undo did not restore the pre-apply sound"
    );
    assert!(rt.state.song.ctl.redo()?);
    rt.frame(0.016);
    assert_eq!(
        rt.state.song.doc().tracks()[0]
            .native_instrument()
            .unwrap()
            .patch_json,
        applied_patch,
        "redo did not restore the applied sound"
    );

    // Save and reopen: the chosen sound survives the round trip, verified
    // through the same in-place save and Score::load oracle as the
    // milestone chain.
    rt.click("menu-file");
    rt.frame(0.016);
    rt.click("menu-save");
    rt.frame(0.1);
    assert!(
        !rt.state.song.ctl.undo_stack().is_dirty(),
        "in-place save must clear the dirty state"
    );
    drop(rt);
    let reopened = Score::load(&source, true)?;
    assert_eq!(
        reopened.doc().tracks()[0]
            .native_instrument()
            .expect("forge instrument after reopen")
            .patch_json,
        applied_patch,
        "reopened project lost the picker-chosen sound"
    );
    Ok(())
}

/// WI-PICKER-12 keyboard contract: Enter without a cursor row is inert —
/// no preview, no replacement, no close — even when the query has text.
#[test]
fn playable_picker_enter_inert_without_cursor() -> anyhow::Result<()> {
    let preset = rizz_dsp::forge::presets::ALL[0].name;
    let (_cleanup, source) = forge_project("pickinert", &[preset])?;
    let mut rt = runtime(&source)?;
    open_playable(&mut rt);
    let original_name = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .name()
        .to_owned();
    let original_patch = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .patch()
        .clone();

    rt.click("forge-play-browse");
    rt.frame(0.016);
    key(&mut rt, rune::Key::Enter);
    rt.frame(0.016);
    let editor = rt.state.forge.editor.as_ref().unwrap();
    assert_eq!(
        editor.draft.name(),
        original_name,
        "inert Enter replaced the sound"
    );
    assert_eq!(
        editor.draft.patch(),
        &original_patch,
        "inert Enter mutated the draft"
    );
    assert!(
        rt.find("forge-picker").is_some(),
        "inert Enter closed the picker"
    );

    // Typing a query keeps Enter inert: any real query edit clears the
    // cursor, so there is still no row to activate.
    key(&mut rt, rune::Key::Text("wobble".into()));
    key(&mut rt, rune::Key::Enter);
    rt.frame(0.016);
    let editor = rt.state.forge.editor.as_ref().unwrap();
    assert_eq!(
        editor.draft.name(),
        original_name,
        "Enter after typing previewed a row"
    );
    assert!(
        rt.find("forge-picker").is_some(),
        "inert Enter closed the picker"
    );
    rt.click("forge-cancel");
    rt.frame(0.016);
    Ok(())
}

/// WI-PICKER-12 focus contract: preview focus follows the cursor only when
/// the cursor moves, reverse Tab is not trapped, and arrows after leaving
/// the picker do not overwrite edits.
#[test]
fn playable_picker_focus_contract() -> anyhow::Result<()> {
    let preset = rizz_dsp::forge::presets::ALL[0].name;
    let (_cleanup, source) = forge_project("pickfocus", &[preset])?;
    let mut rt = runtime(&source)?;
    open_playable(&mut rt);
    rt.click("forge-play-browse");
    rt.frame(0.016);

    // Arrow previews move focus onto the cursor row.
    key(&mut rt, rune::Key::Down);
    let focused = rt
        .elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key.clone());
    assert_eq!(
        focused.as_deref(),
        Some("forge-picker-row-0"),
        "preview did not synchronize focus to the cursor row, got {focused:?}"
    );

    // Reverse Tab from the first row is not trapped: focus leaves the row.
    key_shift(&mut rt, rune::Key::Tab);
    let after_reverse = rt
        .elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key.clone());
    assert_ne!(
        after_reverse.as_deref(),
        Some("forge-picker-row-0"),
        "reverse Tab is trapped on the cursor row"
    );

    // The first reverse Tab lands on the search field, still inside the
    // overlay; the second leaves the picker entirely, and focus loss
    // cancels it without activation rather than trapping or lingering.
    key_shift(&mut rt, rune::Key::Tab);
    rt.frame(0.016);
    rt.frame(0.016);
    assert!(
        rt.find("forge-picker").is_none(),
        "focus leaving the picker did not cancel it"
    );

    // Escape egresses explicitly from inside: reopen, preview, Escape.
    rt.click("forge-play-browse");
    rt.frame(0.016);
    key(&mut rt, rune::Key::Down);
    key(&mut rt, rune::Key::Escape);
    rt.frame(0.016);
    assert!(
        rt.find("forge-picker").is_none(),
        "Escape inside the picker did not close it"
    );

    // Arrows afterwards belong to the surface again and must not overwrite
    // the previewed draft.
    let previewed = rt
        .state
        .forge
        .editor
        .as_ref()
        .unwrap()
        .draft
        .patch()
        .clone();
    key(&mut rt, rune::Key::Down);
    key(&mut rt, rune::Key::Up);
    assert_eq!(
        rt.state.forge.editor.as_ref().unwrap().draft.patch(),
        &previewed,
        "arrows outside the picker overwrote the draft"
    );
    rt.click("forge-cancel");
    rt.frame(0.016);
    Ok(())
}

/// The pointer keybed on the shared monitor: keys render from the contract
/// frame, presses and releases drive editor-local audition only — never the
/// draft, undo history or document revision — and the loss boundary at
/// session end retires every hold.
#[test]
fn keybed_plays_without_dirtying_and_retires_at_session_end() -> anyhow::Result<()> {
    let preset = rizz_dsp::forge::presets::ALL[0].name;
    let (_cleanup, source) = forge_project("keybed", &[preset])?;
    let mut rt = runtime(&source)?;
    open_playable(&mut rt);

    // The contract surface mounts with its controls and keys.
    assert!(rt.find("forge-keybed").is_some(), "keybed section missing");
    assert!(rt.find("forge-keybed-octave-up").is_some());
    assert!(rt.find("forge-keybed-velocity-down").is_some());
    assert!(rt.find("forge-keybed-pedal").is_some());
    // C4 at the default octave: the contract labels keys by absolute pitch.
    assert!(
        rt.find("forge-keybed-key-60").is_some(),
        "C4 key missing from the contract frame"
    );

    let revision_before = rt.state.song.ctl.document_revision();
    let undo_before = rt.state.song.ctl.undo_stack().undo_len();

    // Press and hold: the model reports the hold in the status line while
    // the pointer is down.
    let (x, y) = rt.find("forge-keybed-key-60").unwrap();
    rt.pointer_down(x, y);
    rt.frame(0.016);
    {
        let e = rt.state.forge.editor.as_ref().expect("session open");
        assert_eq!(
            e.keybed.model().held_count(),
            1,
            "pointer down must open exactly one hold"
        );
        assert!(!e.draft.dirty(), "keybed input never dirties the draft");
    }
    rt.frame(0.016);
    assert!(
        rt.find("forge-keybed-key-60").is_some(),
        "held key stays in the tree"
    );

    // Release: the hold retires exactly, still without touching the document.
    rt.pointer_up(x, y);
    rt.frame(0.016);
    {
        let e = rt.state.forge.editor.as_ref().expect("session open");
        assert_eq!(e.keybed.model().held_count(), 0, "release retires the hold");
    }
    assert_eq!(
        rt.state.song.ctl.document_revision(),
        revision_before,
        "keybed input is editor-local: no document edit"
    );
    assert_eq!(
        rt.state.song.ctl.undo_stack().undo_len(),
        undo_before,
        "keybed input never enters undo history"
    );
    assert!(
        !rt.state.song.ctl.undo_stack().can_undo()
            || rt.state.song.ctl.undo_stack().undo_len() == undo_before,
        "undo depth unchanged"
    );

    // Physical performance keys type through the same contract model: the
    // positional row opens host holds in the typing namespace, distinct from
    // the pointer's. A is C at the current octave — the same pitch the
    // pointer holds below — so the mixed release is exactly the row's
    // verification: two owners, one pitch, independent retirement.
    key(&mut rt, rune::Key::Text("a".into()));
    // key() is a down+up tap; hold the physical key manually instead.
    rt.key(rune::KeyEvent {
        key: rune::Key::Text("s".into()),
        mods: rune::Mods::default(),
    });
    rt.frame(0.016);
    rt.pointer_down(x, y);
    rt.frame(0.016);
    {
        let e = rt.state.forge.editor.as_ref().expect("session open");
        assert_eq!(
            e.keybed.model().held_count(),
            2,
            "physical S and pointer C4 overlap — S is D4, a semitone up,              but both count as independent holds"
        );
    }
    // Releasing the physical key must not disturb the pointer's hold.
    rt.key_up(rune::KeyEvent {
        key: rune::Key::Text("s".into()),
        mods: rune::Mods::default(),
    });
    rt.frame(0.016);
    {
        let e = rt.state.forge.editor.as_ref().expect("session open");
        assert_eq!(
            e.keybed.model().held_count(),
            1,
            "mixed release: the physical release retires only its own owner"
        );
    }
    rt.pointer_up(x, y);
    rt.frame(0.016);
    {
        let e = rt.state.forge.editor.as_ref().expect("session open");
        assert_eq!(e.keybed.model().held_count(), 0, "all holds retire");
        assert!(!e.draft.dirty(), "typing never dirties the draft either");
    }
    assert_eq!(
        rt.state.song.ctl.document_revision(),
        revision_before,
        "typed performance stays editor-local"
    );

    // Octave stepping is a contract-local selection, again without document
    // effects.
    rt.click("forge-keybed-octave-up");
    rt.frame(0.016);
    {
        let e = rt.state.forge.editor.as_ref().expect("session open");
        assert_eq!(e.keybed.model().octave(), 5, "octave steps up");
        assert!(!e.draft.dirty());
    }
    assert_eq!(rt.state.song.ctl.document_revision(), revision_before);
    rt.click("forge-keybed-octave-down");
    rt.frame(0.016);

    // Keyboard focus leaving the surface is the contract's blur boundary:
    // the trapped release problem never gets a chance to exist.
    rt.key(rune::KeyEvent {
        key: rune::Key::Text("d".into()),
        mods: rune::Mods::default(),
    });
    rt.frame(0.016);
    {
        let e = rt.state.forge.editor.as_ref().expect("session open");
        assert_eq!(e.keybed.model().held_count(), 1, "physical D is held");
    }
    rt.update(|_, tx| tx.focus("arrangement", false));
    for _ in 0..3 {
        rt.frame(0.03);
    }
    {
        let e = rt.state.forge.editor.as_ref().expect("session open");
        assert_eq!(
            e.keybed.model().held_count(),
            0,
            "focus leaving the panel retires the trapped hold at the blur boundary"
        );
    }
    // Focus returns to the surface for the remaining legs.
    rt.update(|_, tx| tx.focus("forge-play-filter1.cutoff", true));
    rt.frame(0.016);

    // Sustain pedal defers the release; cancelling the session retires the
    // sustained hold through the loss boundary.
    rt.click("forge-keybed-pedal");
    rt.frame(0.016);
    rt.pointer_down(x, y);
    rt.frame(0.016);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    {
        let e = rt.state.forge.editor.as_ref().expect("session open");
        assert_eq!(
            e.keybed.model().sustained_count(),
            1,
            "pedal sustains the released key"
        );
    }
    rt.click("forge-cancel");
    for _ in 0..3 {
        rt.frame(0.03);
    }
    assert!(
        rt.state.forge.editor.is_none(),
        "cancel closes the session — and with it every keybed hold"
    );
    assert_eq!(
        rt.state.song.ctl.document_revision(),
        revision_before,
        "a played-and-cancelled session never touches the document"
    );
    Ok(())
}

/// WI-RETRYFOCUS-104: a rejected exact entry keeps keyboard focus on the
/// playable surface - the correction types into the entry, never leaking
/// Space to transport - and the shared draft retires on blur.
#[test]
fn playable_retry_keeps_focus_and_never_leaks_to_transport() -> anyhow::Result<()> {
    let preset = rizz_dsp::forge::presets::ALL[0].name;
    let (_cleanup, source) = forge_project("retryfocus", &[preset])?;
    let mut rt = runtime(&source)?;
    open_playable(&mut rt);
    rt.state.switch(crate::Page::Devices);
    for _ in 0..3 {
        rt.frame(0.03);
    }
    let key = |rt: &mut Runtime<Studio>, k: rune::Key| {
        let event = rune::KeyEvent::from(k);
        rt.key(event.clone());
        rt.key_up(event);
        rt.frame(0.016);
    };
    rt.click("forge-play-filter1.cutoff");
    rt.frame(0.016);
    key(&mut rt, rune::Key::Enter);
    rt.frame(0.016);
    assert!(
        rt.find("forge-entry-filter1.cutoff").is_some(),
        "exact entry opens on the playable surface"
    );
    // The wrong-unit draft: refused, but focus must survive for the
    // immediate correction.
    key(&mut rt, rune::Key::Text("1.2 s".into()));
    rt.frame(0.016);
    key(&mut rt, rune::Key::Enter);
    rt.frame(0.016);
    assert!(
        rt.find("forge-entry-filter1.cutoff").is_some(),
        "a rejected parse keeps the entry open"
    );
    assert!(!rt.state.notice.is_empty(), "the rejection is announced");
    assert_eq!(
        rt.presented_focus_key(),
        Some("forge-entry-filter1.cutoff"),
        "focus stays on the entry for the immediate correction"
    );
    // Correct without re-clicking: clear the rejected text with backspaces
    // and type the right unit. Every keystroke must land in the entry -
    // the transport must never see the spaces.
    assert!(!rt.state.playing, "transport starts stopped");
    for _ in 0..5 {
        key(&mut rt, rune::Key::Backspace);
    }
    key(&mut rt, rune::Key::Text("1.5 kHz".into()));
    rt.frame(0.016);
    assert!(
        !rt.state.playing,
        "Space never leaked to transport during the correction"
    );
    let draft_text = rt
        .state
        .forge
        .controls
        .entry
        .as_ref()
        .map(|(_, edit)| edit.text.clone())
        .unwrap_or_default();
    assert_eq!(
        draft_text, "1.5 kHz",
        "the correction lands in the entry exactly"
    );
    key(&mut rt, rune::Key::Enter);
    rt.frame(0.016);
    assert!(
        rt.find("forge-entry-filter1.cutoff").is_none(),
        "the corrected entry commits and closes"
    );
    assert!(
        rt.state
            .forge
            .editor
            .as_ref()
            .is_some_and(|e| e.draft.dirty()),
        "the accepted correction reaches the draft"
    );
    // Blur retires the shared draft: reopen, then click another knob -
    // the entry is gone rather than orphaned.
    rt.click("forge-play-filter1.cutoff");
    rt.frame(0.016);
    key(&mut rt, rune::Key::Enter);
    rt.frame(0.016);
    key(&mut rt, rune::Key::Text("9".into()));
    rt.frame(0.016);
    assert!(rt.state.forge.controls.entry.is_some(), "the draft is open");
    rt.click("forge-play-osc1.level");
    rt.frame(0.016);
    assert!(
        rt.state.forge.controls.entry.is_none(),
        "blur retires the shared draft"
    );
    assert!(
        rt.find("forge-entry-filter1.cutoff").is_none(),
        "the entry field unmounts with its draft"
    );
    Ok(())
}
