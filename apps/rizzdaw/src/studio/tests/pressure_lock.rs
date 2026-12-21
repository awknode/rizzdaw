//! J2: exercise the desktop edit path on the actual generated starter.
use super::*;
use crate::{media::PatchOutcome, project::trusted, starter::Starter};
use rizz_core::{Document, Track, TrackId};
use rizz_engine::{forge_node::lanes::Lanes, forge_score};
use rizz_ui::vm::forge::{Draft, Target};
use std::{fs, path::Path, process::Command};

fn open_trusted(s: &mut Session, studio: &mut Studio, path: &Path) {
    let pending = trusted::Pending::start(s, path.to_owned()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(90);
    while !s.poll_trusted_open(&pending).unwrap() {
        assert!(Instant::now() < deadline, "verifying {}", path.display());
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(s, studio);
    assert!(!s.is_dirty() && !s.read_only());
    assert!(s.media.missing.is_empty());
    let live: Vec<_> = s
        .document()
        .tracks()
        .iter()
        .filter(|t| t.native_instrument().is_some_and(|slot| slot.enabled))
        .map(|t| t.name())
        .collect();
    assert_eq!(live, ["sub", "bass", "fx"]);
}

fn role<'a>(doc: &'a Document, name: &str) -> &'a Track {
    doc.tracks().iter().find(|t| t.name() == name).unwrap()
}

fn bass_score(doc: &Document, id: TrackId) -> Vec<Clip> {
    let bass = doc.track(id).unwrap();
    let slot = bass.native_instrument().unwrap();
    let map = ConstantTempoMap::new(doc.tempo(), 48_000).unwrap();
    forge_score::read(doc, bass, slot.id, &map, &mut Default::default())
        .unwrap()
        .clips
}

fn edit_bass(s: &mut Session, studio: &mut Studio, id: TrackId) -> Value {
    let before = s.document().clone();
    let bass = before.track(id).unwrap();
    let slot = bass.native_instrument().unwrap();
    let target = Target {
        track: id,
        slot: slot.id,
        revision: s.edit_generation().unwrap(),
    };
    let mut draft = Draft::new(target, serde_json::from_str(&slot.patch_json).unwrap()).unwrap();
    assert_eq!(draft.name(), "Crosswalk");
    let mut pattern = draft.patch()["set"]["lfo1.pattern"].clone();
    let steps = pattern["steps"].as_array_mut().unwrap();
    assert_eq!(steps.len(), 24);
    steps.rotate_left(4);
    assert_eq!(steps[0]["rate"], "1/8");
    draft.pattern("lfo1.pattern", Some(pattern)).unwrap();
    draft.set_plain("osc1.pos", 0.25).unwrap();
    draft.set_plain("matrix.1.depth", 0.5).unwrap();
    assert_eq!(draft.patch()["set"]["osc1.pos"], 0.25);
    // The bipolar depth of +0.5 has a normalized wire value of 0.75.
    assert_eq!(draft.patch()["set"]["matrix.1.depth"], 0.75);
    let ticket = s
        .commit_forge_patch(draft.request().unwrap(), false)
        .unwrap();
    settle(s, studio);
    match ticket.get() {
        Some(PatchOutcome::Published) => {}
        Some(PatchOutcome::Failed(reason)) => panic!("{reason}"),
        _ => panic!("bass print was not published"),
    }
    let edited = s.document().clone();
    let updated = edited.track(id).unwrap();
    assert_eq!(updated.clips()[0].id(), bass.clips()[0].id());
    assert_ne!(updated.clips()[0].media(), bass.clips()[0].media());
    assert_ne!(
        before.media()[&bass.clips()[0].media()].content_hash(),
        edited.media()[&updated.clips()[0].media()].content_hash()
    );
    assert_eq!(updated.devices(), bass.devices());
    let score = bass_score(&before, id);
    assert!(!score.is_empty());
    assert_eq!(bass_score(&edited, id), score);
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(&before, s.document()));
    s.apply(ModelAction::Redo).unwrap();
    assert!(Arc::ptr_eq(&edited, s.document()));
    settle(s, studio);
    draft.patch().clone()
}

#[test]
#[ignore = "release companion: generates, verifies, edits and reopens the 64-bar project"]
fn pressure_lock_native_edits_survive_save_as() {
    let cli = PathBuf::from(std::env::var_os("RIZZ_TEST_CLI").expect("set the release companion"));
    assert!(cli.is_absolute() && cli.is_file());
    let case = Case::new();
    // new-song creates just the final folder; the user-selected parent exists.
    fs::create_dir(&case.0).unwrap();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    let folder = case.0.join("Pressure Lock");
    let output = Command::new(cli)
        .args(Starter::PressureLock.command())
        .arg(&folder)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "new-song exited with {}: stdout: {} stderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let made: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(made["bars"], 64);
    let song = folder.join("Song.rizz");
    let source = fs::read(&song).unwrap();
    open_trusted(&mut s, &mut studio, &song);
    let original = s.document().clone();
    assert_eq!(original.tempo().get(), 140.);
    assert_eq!(original.tracks().len(), 8);
    let sweep = Lanes::read(role(&original, "fx")).unwrap();
    assert_eq!(sweep.lanes.len(), 1);
    assert_eq!(sweep.lanes[0].target, "forge.filter1.cutoff");

    let roll = role(&original, "perc").clips()[0].id();
    select(&mut s, roll);
    studio.follow_clip(&mut s);
    assert!(studio.drum_target(&s).is_ok(), "{}", studio.status);
    assert_eq!(studio.drums.rack.pads[0].steps[0], 48);
    studio.drums.rack.pads[0].steps[0] = 72;
    studio.drums.revision += 1;
    studio.update_drums(&mut s).unwrap();
    settle(&mut s, &mut studio);
    assert_eq!(s.undo_len(), 1, "{}", studio.status);

    let lead = role(&original, "lead").clips()[0].id();
    select(&mut s, lead);
    studio.follow_clip(&mut s);
    assert!(studio.can_update(&s), "{}", studio.status);
    let mut midi = studio.midi.save();
    assert_eq!(midi["notes"][0]["velocity"], 104);
    midi["notes"][0]["velocity"] = json!(83);
    studio.midi.restore(&midi).unwrap();
    studio.submit_midi(&mut s, true).unwrap();
    settle(&mut s, &mut studio);
    assert_eq!(s.undo_len(), 2, "{}", studio.status);

    let bass = role(&original, "bass");
    let expected = edit_bass(&mut s, &mut studio, bass.id());
    assert_eq!(s.undo_len(), 3);
    let index = original
        .tracks()
        .iter()
        .position(|t| t.id() == bass.id())
        .unwrap();
    s.apply(ModelAction::SetTrackVolume(index, -3.)).unwrap();
    assert_eq!(s.undo_len(), 4);
    let backing = s.document().track(bass.id()).unwrap().clips()[0].media();
    let printed = s.document().media()[&backing].content_hash().clone();

    let copy = folder.join("Edited.rizz");
    s.save_as(&copy).unwrap();
    settle(&mut s, &mut studio);
    assert_eq!(fs::read(&song).unwrap(), source);

    s.open(&copy).unwrap();
    settle(&mut s, &mut studio);
    assert!(s.media.missing.is_empty());
    assert!(
        s.document()
            .tracks()
            .iter()
            .all(|t| t.native_instrument().is_none())
    );
    let track = s.document().track(bass.id()).unwrap();
    assert_eq!(track.clips()[0].media(), backing);
    let bytes = rizz_media::hash_file(&s.media.loaded_paths[&backing]).unwrap();
    assert_eq!(rizz_media::to_hex(&bytes), printed);
    open_trusted(&mut s, &mut studio, &copy);
    let doc = s.document();
    let current = doc.track(bass.id()).unwrap();
    let slot = current.native_instrument().unwrap();
    assert_eq!(slot.id, bass.native_instrument().unwrap().id);
    assert_eq!(
        serde_json::from_str::<Value>(&slot.patch_json).unwrap(),
        expected
    );
    assert_eq!(bass_score(doc, bass.id()), bass_score(&original, bass.id()));
    assert_eq!(current.volume_db().get(), -3.);
    assert_eq!(Lanes::read(role(doc, "fx")).unwrap(), sweep);
    select(&mut s, roll);
    studio.follow_clip(&mut s);
    assert!(studio.drum_target(&s).is_ok());
    assert_eq!(studio.drums.rack.pads[0].steps[0], 72);
    select(&mut s, lead);
    studio.follow_clip(&mut s);
    assert!(studio.can_update(&s));
    assert_eq!(studio.midi.save(), midi);
}
