mod consolidate;
mod freeze;
mod pressure_lock;
mod track_tone;

use super::*;
use crate::{AppOptions, AppPaths, RizzApp};
use egui_kittest::{Harness, kittest::Queryable};
use rizz_core::{
    Clip, ClipId, Passthrough, Ticks,
    edit::{EditCommand, TrimEdge},
};
use rizz_ui::keymap::CommandId;
use std::sync::Arc;
use std::time::Duration;

struct Case(PathBuf);
impl Case {
    fn new() -> Self {
        Self(std::env::temp_dir().join(uuid::Uuid::new_v4().to_string()))
    }
    fn options(&self) -> AppOptions {
        AppOptions {
            paths: Some(AppPaths::under(&self.0)),
            null_audio: true,
            ..Default::default()
        }
    }
}
impl Drop for Case {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn settle(s: &mut Session, studio: &mut Studio) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        s.tick().unwrap();
        studio.poll(s);
        if !studio.busy() && !s.busy() {
            return;
        }
        assert!(Instant::now() < deadline, "{}", studio.status);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn note(studio: &mut Studio, key: u8) -> Value {
    let mut data = studio.midi.save();
    data["bars"] = json!(1);
    data["notes"] = json!([{"start":0,"duration":1440,"key":key,"velocity":112}]);
    studio.midi.restore(&data).unwrap();
    data
}

fn clip(s: &Session, id: ClipId) -> Arc<Clip> {
    s.document()
        .tracks()
        .iter()
        .find_map(|t| t.clip(id))
        .unwrap()
        .clone()
}

fn select(s: &mut Session, id: ClipId) {
    let track = s
        .document()
        .tracks()
        .iter()
        .find(|t| t.clip(id).is_some())
        .unwrap()
        .id();
    s.apply(ModelAction::Select(rizz_ui::model::Selection::single(
        id, track,
    )))
    .unwrap();
}

#[test]
fn midi_clip_collect_reopen_playback_and_independent_draft() {
    use rizz_engine::{
        DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer, compile,
    };
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    settle(&mut s, &mut studio);
    studio.switch(Some(Tab::Midi));
    let first = note(&mut studio, 60);
    let empty = s.document().clone();
    studio.submit_midi(&mut s, false).unwrap();
    assert!(studio.submit_midi(&mut s, false).is_err());
    let second = note(&mut studio, 72); // while the first snapshot is in flight
    settle(&mut s, &mut studio);
    assert_eq!(
        s.doc().tracks.len(),
        empty.tracks().len() + 1,
        "{}",
        studio.status
    );
    assert_eq!(s.undo_label().as_deref(), Some("Add MIDI clip"));
    let id = s.selection().clips[0];
    let source = clip(&s, id);
    assert_eq!(source.length(), Ticks(3840));
    assert!(source.name().contains("MIDI"));
    let data: Value = serde_json::from_str(source.passthrough().as_json().unwrap()).unwrap();
    assert_eq!(
        data,
        json!({"org.rizzdaw.pattern":{"version":1,"midi":first,"instrument":"synth"}})
    );
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(&empty, s.document()));
    s.apply(ModelAction::Redo).unwrap();
    studio.submit_midi(&mut s, false).unwrap();
    settle(&mut s, &mut studio);
    let other = s.selection().clips[0];
    assert_ne!(other, id);
    assert_ne!(source.media(), clip(&s, other).media());
    let path = case.0.join("portable.rizz");
    s.save(crate::SaveKind::Collect, &path).unwrap();
    settle(&mut s, &mut studio);
    std::fs::remove_dir_all(s.paths.local.join("Prints")).unwrap();
    s.open(&path).unwrap();
    settle(&mut s, &mut studio);
    assert!(!s.is_dirty());
    assert!(s.media.missing.is_empty());
    assert_eq!(studio.midi.save(), second);
    assert_eq!(clip(&s, id).passthrough(), source.passthrough());
    let rate = s.engine().sample_rate;
    let backing = s.audio.cache.get(source.media(), rate).unwrap();
    assert!(backing.channel(0).iter().any(|x| x.abs() > 0.05));
    let plan = compile(
        s.document(),
        &MediaCacheProvider::new(s.audio.cache.clone()),
        &DspProcessorFactory::new(),
        &NoPlugins,
        EngineConfig::new(rate, 512),
    )
    .unwrap();
    let (left, _) = OfflineRenderer::new(Arc::new(plan), 512)
        .unwrap()
        .render(4096);
    assert!(left.iter().any(|x| x.abs() > 0.01));
    studio.switch(Some(Tab::Midi));
    select(&mut s, id);
    assert!(!studio.can_update(&s));
    studio.load_midi(&s).unwrap();
    assert_eq!(studio.midi.save(), second);
    assert!(!studio.can_update(&s));
    studio.confirm_load(&s).unwrap();
    assert_eq!(studio.midi.save(), first);
    select(&mut s, other);
    assert!(studio.submit_midi(&mut s, true).is_err());
    studio.load_midi(&s).unwrap();
    studio.confirm_load(&s).unwrap();
    assert_eq!(studio.midi.save(), second);
}

#[test]
fn midi_linked_update_is_atomic_and_unlink_survives_reopen() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    settle(&mut s, &mut studio);
    studio.switch(Some(Tab::Midi));
    note(&mut studio, 60);
    studio.submit_midi(&mut s, false).unwrap();
    settle(&mut s, &mut studio);
    let id = s.selection().clips[0];
    let track = s.selection().track.unwrap();
    let original = clip(&s, id);
    s.apply(ModelAction::RepeatLinked {
        clip: id,
        copies: 1,
    })
    .unwrap();
    let peer = s.document().track(track).unwrap().clips()[1].id();
    let independent = ClipId::new();
    s.apply(ModelAction::Edit(EditCommand::DuplicateClips {
        clips: vec![peer],
        new_ids: vec![independent],
    }))
    .unwrap();
    assert!(!s.is_linked(independent));
    assert!(studio.can_update(&s));
    let revision = note(&mut studio, 69);
    studio.submit_midi(&mut s, true).unwrap();
    s.apply(ModelAction::Edit(EditCommand::TrimClip {
        clip: peer,
        edge: TrimEdge::Start,
        delta: Ticks(480),
    }))
    .unwrap();
    let before = s.document().clone();
    settle(&mut s, &mut studio);
    let updated = clip(&s, peer);
    assert_eq!(updated.start(), Ticks(4320));
    assert_eq!(updated.length(), Ticks(3360));
    assert_eq!(
        updated.source_offset(),
        before
            .track(track)
            .unwrap()
            .clip(peer)
            .unwrap()
            .source_offset()
    );
    assert_ne!(updated.media(), original.media());
    assert_eq!(updated.media(), clip(&s, id).media());
    assert_eq!(clip(&s, independent).media(), original.media());
    assert_eq!(s.document().media().len(), before.media().len() + 1);
    let data: Value = serde_json::from_str(updated.passthrough().as_json().unwrap()).unwrap();
    assert_eq!(data[pattern::KEY]["midi"], revision);
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(&before, s.document()));
    s.apply(ModelAction::Redo).unwrap();
    let path = case.0.join("linked.rizz");
    s.save_as(&path).unwrap();
    settle(&mut s, &mut studio);
    s.open(&path).unwrap();
    settle(&mut s, &mut studio);
    assert!(s.is_linked(id) && s.is_linked(peer));
    s.apply(ModelAction::UnlinkClip(peer)).unwrap();
    s.save_as(&path).unwrap();
    settle(&mut s, &mut studio);
    s.open(&path).unwrap();
    assert!(!s.is_linked(id) && !s.is_linked(peer));
    assert_eq!(clip(&s, peer).media(), updated.media());
}

#[test]
fn linked_midi_keeps_one_source_after_freezing_at_a_new_tempo() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    settle(&mut s, &mut studio);
    studio.switch(Some(Tab::Midi));
    note(&mut studio, 60);
    studio.submit_midi(&mut s, false).unwrap();
    settle(&mut s, &mut studio);
    let id = s.selection().clips[0];
    let track = s.selection().track.unwrap();
    s.apply(ModelAction::RepeatLinked {
        clip: id,
        copies: 1,
    })
    .unwrap();
    let peer = s.document().track(track).unwrap().clips()[1].id();
    s.apply(ModelAction::SetTempo(150.)).unwrap();
    s.set_frozen(track, true).unwrap();
    settle(&mut s, &mut studio);
    assert!(studio.add_midi_to_track(&mut s, track).is_err());
    s.set_frozen(track, false).unwrap();
    select(&mut s, id);
    let thawed = clip(&s, id).media();
    assert_eq!(clip(&s, peer).media(), thawed);
    studio.follow_clip(&mut s);
    note(&mut studio, 67);
    studio.submit_midi(&mut s, true).unwrap();
    settle(&mut s, &mut studio);
    assert_ne!(clip(&s, peer).media(), thawed, "{}", studio.status);
    assert_eq!(clip(&s, id).media(), clip(&s, peer).media());
}

#[test]
fn drum_linked_update_keeps_peer_trim_and_undo_restores_both() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    settle(&mut s, &mut studio);
    studio.switch(Some(Tab::Drums));
    studio.drums.rack = rizz_engine::rack::Rack::preset("house").unwrap();
    studio.drums.revision += 1;
    studio.print(&s).unwrap();
    settle(&mut s, &mut studio);
    let id = s.selection().clips[0];
    let track = s.selection().track.unwrap();
    studio.follow_clip(&mut s);
    s.apply(ModelAction::RepeatLinked {
        clip: id,
        copies: 1,
    })
    .unwrap();
    let peer = s.document().track(track).unwrap().clips()[1].id();
    s.apply(ModelAction::Edit(EditCommand::TrimClip {
        clip: peer,
        edge: TrimEdge::Start,
        delta: Ticks(480),
    }))
    .unwrap();
    select(&mut s, id);
    let old = clip(&s, peer);
    let before = s.document().clone();
    let rack = rizz_engine::rack::Rack::preset("breaks").unwrap();
    studio.drums.rack = rack.clone();
    studio.drums.revision += 1;
    studio.update_drums(&mut s).unwrap();
    settle(&mut s, &mut studio);
    let updated = clip(&s, peer);
    assert_ne!(updated.media(), old.media(), "{}", studio.status);
    assert_eq!(updated.media(), clip(&s, id).media());
    assert_eq!(updated.length(), Ticks(3360));
    assert_eq!(updated.source_offset(), old.source_offset());
    assert!(s.media.loaded_paths[&updated.media()].is_file());
    let data: Value = serde_json::from_str(updated.passthrough().as_json().unwrap()).unwrap();
    assert_eq!(data["org.rizzdaw.rack"], json!(rack));
    assert!(studio.drum_target(&s).is_ok());
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(s.document(), &before));
}

#[test]
fn midi_duplicate_trim_revise_and_undo_in_place() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    settle(&mut s, &mut studio);
    studio.switch(Some(Tab::Midi));
    let first = note(&mut studio, 60);
    studio.submit_midi(&mut s, false).unwrap();
    settle(&mut s, &mut studio);
    let original = clip(&s, s.selection().clips[0]);
    let path = selected_source(&s).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let id = ClipId::new();
    s.apply(ModelAction::Edit(EditCommand::DuplicateClips {
        clips: vec![original.id()],
        new_ids: vec![id],
    }))
    .unwrap();
    select(&mut s, id);
    s.apply(ModelAction::Edit(EditCommand::TrimClip {
        clip: id,
        edge: TrimEdge::Start,
        delta: Ticks(480),
    }))
    .unwrap();
    assert_eq!(clip(&s, id).passthrough(), original.passthrough());
    studio.load_midi(&s).unwrap();
    assert_eq!(studio.midi.save(), first);
    let revision = note(&mut studio, 69);
    studio.submit_midi(&mut s, true).unwrap();
    s.apply(ModelAction::Edit(EditCommand::MoveClip {
        clip: id,
        dx: Ticks(960),
        to_track: None,
    }))
    .unwrap();
    let before = s.document().clone();
    let old = clip(&s, id);
    settle(&mut s, &mut studio);
    assert_eq!(s.undo_label().as_deref(), Some("Update MIDI clip"));
    let updated = clip(&s, id);
    assert_eq!(updated.start(), Ticks(5280));
    assert_eq!(updated.length(), Ticks(3360));
    assert_eq!(updated.source_offset(), old.source_offset());
    assert!(updated.source_offset().get() > 0);
    assert_ne!(updated.media(), original.media());
    assert_ne!(selected_source(&s).unwrap(), path);
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    assert_eq!(clip(&s, original.id()), original);
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(&before, s.document()));
    select(&mut s, id);
    assert!(studio.submit_midi(&mut s, true).is_err());
    studio.load_midi(&s).unwrap();
    assert_eq!(studio.midi.save(), revision);
    assert!(!studio.can_update(&s));
    s.apply(ModelAction::Redo).unwrap();
    select(&mut s, id);
    assert!(studio.confirm_load(&s).is_err()); // prompt referred to the pre-Redo clip
    studio.load_midi(&s).unwrap();
    assert_eq!(studio.midi.save(), revision);
    studio.submit_midi(&mut s, true).unwrap();
    s.apply(ModelAction::Edit(EditCommand::DeleteClips {
        clips: vec![id],
    }))
    .unwrap();
    let deleted = s.document().clone();
    settle(&mut s, &mut studio);
    assert!(Arc::ptr_eq(&deleted, s.document()));
    assert!(studio.status.contains("removed"), "{}", studio.status);
}

#[test]
fn midi_unknown_fields_round_trip_and_future_clip_is_protected() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    settle(&mut s, &mut studio);
    studio.switch(Some(Tab::Midi));
    note(&mut studio, 60);
    studio.submit_midi(&mut s, false).unwrap();
    settle(&mut s, &mut studio);
    let track = s.selection().track.unwrap();
    let original = clip(&s, s.selection().clips[0]);
    let mut data: Value = serde_json::from_str(original.passthrough().as_json().unwrap()).unwrap();
    data["custom"] = json!({"nested":[1,true,"other"]});
    for version in [1, 2] {
        data["org.rizzdaw.pattern"]["version"] = json!(version);
        let id = ClipId::new();
        let copy = (*original)
            .clone()
            .with_id(id)
            .with_passthrough(Passthrough::from_json(data.to_string()));
        s.apply(ModelAction::Edit(EditCommand::AddClip {
            track,
            clip: copy,
        }))
        .unwrap();
        select(&mut s, id);
        if version == 1 {
            studio.load_midi(&s).unwrap();
            note(&mut studio, 65);
            studio.submit_midi(&mut s, true).unwrap();
            settle(&mut s, &mut studio);
            let updated: Value =
                serde_json::from_str(clip(&s, id).passthrough().as_json().unwrap()).unwrap();
            assert_eq!(updated["custom"], data["custom"]);
            assert_ne!(updated["org.rizzdaw.pattern"], data["org.rizzdaw.pattern"]);
        } else {
            let draft = studio.midi.save();
            let before = s.document().clone();
            assert!(studio.load_midi(&s).is_err());
            assert!(studio.submit_midi(&mut s, true).is_err());
            assert_eq!(studio.midi.save(), draft);
            assert!(Arc::ptr_eq(&before, s.document()));
        }
    }
}

#[test]
fn starter_print_undo_and_project_draft() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    let starter = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/afterglow/Afterglow.rizz.json");
    s.open(starter).unwrap();
    settle(&mut s, &mut studio);
    assert!(!s.is_dirty());
    let track = &s.doc().tracks[0];
    s.apply(ModelAction::Select(rizz_ui::model::Selection::single(
        track.clips[0].id,
        track.id,
    )))
    .unwrap();
    assert!(selected_source(&s).unwrap().is_file());
    let n = s.doc().tracks.len();
    studio.switch(Some(Tab::Sampler));
    studio.preview(&s).unwrap();
    assert!(studio.head().is_some());
    assert!(studio.preview.position().is_none());
    assert!(!s.is_dirty());
    studio.print(&s).unwrap();
    studio.switch(None);
    assert!(studio.visible());
    settle(&mut s, &mut studio);
    assert_eq!(s.doc().tracks.len(), n + 1, "{}", studio.status);
    assert_eq!(s.doc().tracks[n].clips[0].length, 3840);
    assert!(selected_source(&s).unwrap().starts_with(&case.0));
    s.apply(ModelAction::Undo).unwrap();
    settle(&mut s, &mut studio);
    assert_eq!(s.doc().tracks.len(), n);
    studio.switch(Some(Tab::Midi));
    assert!(studio.head().is_none());
    let mut pattern = studio.midi.save();
    pattern["notes"] = json!([{"start":0,"duration":480,"key":60,"velocity":112}]);
    studio.midi.restore(&pattern).unwrap();
    let synth = studio.render(120., 48000).unwrap();
    studio.sampled = true;
    let sampled = studio.render(120., 48000).unwrap();
    assert_ne!(sampled, synth);
    assert!(sampled.iter().any(|f| f[0].abs() > 0.05));
    studio.sync(&mut s);
    let draft = s.studio_data().unwrap().clone();
    let path = case.0.join("session.rizz");
    s.save_as(&path).unwrap();
    settle(&mut s, &mut studio);
    s.open(&path).unwrap();
    settle(&mut s, &mut studio);
    assert!(!s.is_dirty());
    assert!(!studio.visible());
    assert_eq!(s.studio_data(), Some(&draft));
    assert_eq!(studio.midi.save(), pattern);
    assert!(studio.sampled);
}

#[test]
fn failed_midi_render_keeps_the_draft_and_allows_retry() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    settle(&mut s, &mut studio);
    studio.switch(Some(Tab::Midi));
    let draft = note(&mut studio, 65);
    let before = s.document().clone();
    std::fs::create_dir_all(&s.paths.local).unwrap();
    let obstacle = s.paths.local.join("Prints");
    std::fs::write(&obstacle, b"keep this file").unwrap();
    studio.submit_midi(&mut s, false).unwrap();
    settle(&mut s, &mut studio);
    assert!(studio.status.contains("unchanged"), "{}", studio.status);
    assert!(Arc::ptr_eq(&before, s.document()));
    assert_eq!(studio.midi.save(), draft);
    assert_eq!(std::fs::read(&obstacle).unwrap(), b"keep this file");
    std::fs::remove_file(obstacle).unwrap();
    studio.submit_midi(&mut s, false).unwrap();
    settle(&mut s, &mut studio);
    assert!(studio.can_update(&s));
}

#[test]
fn sampler_handoff_guards_drafts_and_leaves_arrangement_intact() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    settle(&mut s, &mut studio);
    let before = s.document().clone();
    let path = case.0.join("source.wav");
    std::fs::create_dir_all(&case.0).unwrap();
    print::write(&path, &[[0.1; 2]; 4800], 48000).unwrap();
    let mut patch = studio.sampler.save();
    patch["reverse"] = json!(true);
    studio.sampler.restore(&patch).unwrap();
    studio.open_sample_from(path.clone(), &s, true);
    assert!(studio.dialog_open() && studio.exclusive());
    studio.switch(None);
    studio.open_selected_midi(&s);
    assert_eq!(studio.tab, Some(Tab::Sampler));
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(egui::vec2(960., 320.))
        .build_ui_state(
            |ui, (studio, s): &mut (Studio, Session)| {
                studio.poll(s);
                studio.ui(ui, s);
            },
            (studio, s),
        );
    h.run_steps(4);
    h.get_by_label("Cancel").click();
    h.run_steps(4);
    let (studio, s) = h.state_mut();
    assert!(!studio.exclusive());
    assert_eq!(studio.sampler.save(), patch);
    assert_eq!(studio.take_browser_loads(), [None, None]);
    studio.open_sample_from(path.clone(), s, true);
    studio.sampler.restore(&patch).unwrap();
    studio.confirm_sample(s);
    assert!(studio.status.contains("changed"));
    assert_eq!(studio.take_browser_loads(), [None, None]);
    studio.open_sample_from(path.clone(), s, true);
    h.run_steps(4);
    h.get_by_label("Replace sample").click();
    h.run_steps(4);
    let (studio, s) = h.state_mut();
    let deadline = Instant::now() + Duration::from_secs(5);
    while studio.sampler.source_path() != Some(path.as_path()) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
        studio.poll(s);
    }
    assert_eq!(studio.take_browser_loads(), [Some(path), None]);
    assert_eq!(studio.take_browser_loads(), [None, None]);
    assert!(Arc::ptr_eq(&before, s.document()));
    assert_eq!(s.undo_len(), 0);
    assert!(!studio.exclusive());
}

#[test]
fn browser_pad_acknowledgement_requires_successful_current_assignment() {
    let case = Case::new();
    let path = case.0.join("hit.wav");
    std::fs::create_dir_all(&case.0).unwrap();
    print::write(&path, &[[0.1; 2]; 4800], 48000).unwrap();
    let mut studio = Studio::default();
    let finish = |studio: &mut Studio| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while studio.pad_loading() {
            assert!(Instant::now() < deadline);
            studio.drums.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        studio.take_browser_loads()
    };
    studio.load_pad(case.0.join("missing.wav"), 48000, 0, true);
    assert_eq!(finish(&mut studio), [None, None]);
    studio.load_pad(path.clone(), 48000, 0, true);
    studio.drums.revision += 1;
    assert_eq!(finish(&mut studio), [None, None]);
    studio.load_pad(path.clone(), 48000, 0, false);
    assert_eq!(finish(&mut studio), [None, None]);
    studio.load_pad(path.clone(), 48000, 0, true);
    assert_eq!(studio.take_browser_loads(), [None, None]);
    assert_eq!(finish(&mut studio), [None, Some(path)]);
}

#[test]
fn midi_load_cancel_preserves_draft_binding_and_roll_history() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    settle(&mut s, &mut studio);
    studio.switch(Some(Tab::Midi));
    let original = note(&mut studio, 60);
    studio.submit_midi(&mut s, false).unwrap();
    settle(&mut s, &mut studio);
    let before = s.document().clone();
    studio.switch(None);
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            |ui, (studio, s): &mut (Studio, Session)| {
                if studio.visible() {
                    studio.ui(ui, s);
                }
            },
            (studio, s),
        );
    h.state_mut().0.switch(Some(Tab::Midi));
    h.run_steps(5);
    h.get_by_label("+1").click();
    h.run_steps(3);
    let edited = h.state().0.midi.save();
    assert_eq!(edited["notes"][0]["key"], 61);
    let (studio, s) = h.state_mut();
    studio.switch(None);
    studio.open_selected_midi(s);
    assert!(studio.dialog_open() && studio.exclusive());
    h.run_steps(4);
    h.get_by_label("Cancel").click();
    h.run_steps(4);
    let (studio, s) = h.state();
    assert_eq!(studio.midi.save(), edited);
    assert_eq!(s.studio_data().unwrap()["midi"], edited);
    assert!(studio.can_update(s));
    assert!(Arc::ptr_eq(&before, s.document()));
    h.get_by_label("Undo").click();
    h.run_steps(3);
    assert_eq!(h.state().0.midi.save(), original);
    // An identical load rebinds without losing Redo.
    h.get_by_label("Load selected MIDI").click();
    h.run_steps(3);
    h.get_by_label("Redo").click();
    h.run_steps(3);
    assert_eq!(h.state().0.midi.save(), edited);
    h.get_by_label("Load selected MIDI").click();
    h.run_steps(4);
    h.get_by_label("Replace draft").click();
    h.run_steps(4);
    let (studio, s) = h.state();
    assert_eq!(studio.midi.save(), original);
    assert!(studio.can_update(s));
    assert!(Arc::ptr_eq(&before, s.document()));
    h.get_by_label("Clear").click();
    h.run_steps(3);
    assert!(h.state().0.midi.notes().is_empty());
    h.get_by_label("Load selected MIDI").click();
    h.run_steps(3);
    assert_eq!(h.state().0.midi.save(), original);
    h.state_mut().0.switch(None);
    h.run_steps(3);
}

#[test]
fn midi_clip_buttons_commit_to_arrange() {
    let case = Case::new();
    let options = case.options();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            move |ui, app: &mut Option<RizzApp>| {
                app.get_or_insert_with(|| RizzApp::new(ui.ctx(), options.clone()).unwrap())
                    .ui(ui);
            },
            None,
        );
    h.state_mut()
        .as_mut()
        .unwrap()
        .command(CommandId::MidiStudio);
    h.run_steps(5);
    h.get_by_label("Print audio");
    h.get_by_label("Print CLAP…");
    h.get_by_label("Add MIDI clip").click();
    h.run_steps(3);
    let deadline = Instant::now() + Duration::from_secs(20);
    while h.state().as_ref().unwrap().session.undo_len() < 1 {
        assert!(Instant::now() < deadline);
        h.run_steps(2);
    }
    let id = h.state().as_ref().unwrap().session.selection().clips[0];
    h.get_by_label("Load selected MIDI").click();
    h.run_steps(3);
    h.get_by_label("Update MIDI clip").click();
    h.run_steps(3);
    while h.state().as_ref().unwrap().session.undo_len() < 2 {
        assert!(Instant::now() < deadline);
        h.run_steps(2);
    }
    h.get_by_label("Close Studio").click();
    h.run_steps(3);
    let s = &h.state().as_ref().unwrap().session;
    assert_eq!(s.selection().clips, [id]);
    assert_eq!(s.undo_label().as_deref(), Some("Update MIDI clip"));
}

#[test]
fn inline_dispatch_isolated_from_shell_and_null_audio() {
    let case = Case::new();
    let options = case.options();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            move |ui, app: &mut Option<RizzApp>| {
                app.get_or_insert_with(|| RizzApp::new(ui.ctx(), options.clone()).unwrap())
                    .ui(ui);
            },
            None,
        );
    h.state_mut().as_mut().unwrap().command(CommandId::Sampler);
    h.run_steps(5);
    h.get_by_label("Preview").click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);
    h.get_by_label("Record audio").click();
    h.run_steps(3);
    h.get_by_label("Input disabled under null audio. Restart with an audio device to record.");
    h.get_by_label("Piano roll").click();
    h.run_steps(3);
    h.get_by_label("Use sampler");
    // AccessKit labels can still be present behind a clip. Check the painted
    // lane and pitch header, including the actual viewport clipping rectangle.
    let painted_y = |label: &str| {
        h.output()
            .shapes
            .iter()
            .find_map(|item| {
                if let egui::Shape::Text(text) = &item.shape
                    && text.galley.text() == label
                    && item.clip_rect.contains_rect(text.visual_bounding_rect())
                {
                    Some(text.pos.y)
                } else {
                    None
                }
            })
            .unwrap_or_else(|| panic!("hidden roll label: {label}"))
    };
    assert!(painted_y("VEL") > painted_y("PITCH"));
    h.get_by_label("Close Studio").click();
    h.run_steps(3);
    let app = h.state().as_ref().unwrap();
    assert!(!app.session.is_dirty());
    assert_eq!(app.session.undo_len(), 0);
    assert!(app.session.studio_data().is_none());
}

#[test]
#[ignore = "starts the platform audio backend and enumerates input devices"]
fn input_preferences_are_visible_at_720p() {
    let case = Case::new();
    let mut options = case.options();
    options.null_audio = false;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            move |ui, app: &mut Option<RizzApp>| {
                app.get_or_insert_with(|| RizzApp::new(ui.ctx(), options.clone()).unwrap())
                    .ui(ui);
            },
            None,
        );
    h.state_mut().as_mut().unwrap().command(CommandId::Record);
    h.run_steps(5);
    assert!(h.output().shapes.iter().any(|item| {
        matches!(&item.shape,egui::Shape::Text(text)
            if text.galley.text()=="Save input preferences" && item.clip_rect.contains_rect(text.visual_bounding_rect()))
    }));
}

#[test]
fn take_placement_import_failure_and_epoch_guard() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    settle(&mut s, &mut studio);
    let tracks = s.doc().tracks.len();
    let folder = case.0.join("Takes");
    let take = print::spawn(
        folder.clone(),
        "Test take",
        print::Source::Frames(vec![[0.1, -0.1]; 4800]),
        48000,
        1920,
    )
    .unwrap()
    .join()
    .unwrap()
    .unwrap();
    studio.finished(&mut s, Ok(take.clone()), true);
    settle(&mut s, &mut studio);
    assert_eq!(s.doc().tracks[tracks].clips[0].start, 1920);
    assert_eq!(studio.last_take, Some(take.0));
    let broken = folder.join("damaged.wav");
    std::fs::write(&broken, b"bad audio").unwrap();
    studio.finished(&mut s, Ok((broken.clone(), 0)), true);
    settle(&mut s, &mut studio);
    assert!(studio.status.contains("Import failed"));
    assert_eq!(studio.last_take, Some(broken.clone()));
    assert!(broken.is_file());
    studio.switch(Some(Tab::Sampler));
    studio.print(&s).unwrap();
    assert!(studio.exclusive() && !studio.dialog_open());
    studio.open_selected_midi(&s);
    studio.switch(None);
    assert_eq!(studio.tab, Some(Tab::Sampler));
    s.new_confirmed().unwrap();
    settle(&mut s, &mut studio);
    assert_eq!(s.doc().tracks.len(), tracks);
    assert!(!studio.visible());
    assert!(studio.last_take.is_none());
}

#[test]
fn future_data_stays_intact_and_known_drafts_keep_sibling_keys() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let future = json!({"version":22,"future":{"foo":1}});
    s.set_studio_data(future.clone()).unwrap();
    let mut studio = Studio::default();
    studio.poll(&mut s);
    assert!(studio.protected.is_some());
    studio.open_sample(case.0.join("sample.wav"), &s);
    assert!(!studio.dialog_open());
    assert_eq!(studio.sampler.revision(), 0);
    studio.sampled = true;
    studio.sync(&mut s);
    assert_eq!(s.studio_data(), Some(&future));
    let known = json!({"version":1,"instrument":"synth","midi":studio.midi.save(),"sampler":studio.sampler.save(),"extra":[1,2]});
    s.set_studio_data(known).unwrap();
    let mut reopened = Studio::default();
    reopened.poll(&mut s);
    reopened.sampled = true;
    reopened.sync(&mut s);
    let draft = s.studio_data().unwrap();
    assert_eq!(draft["extra"], json!([1, 2]));
    assert_eq!(draft["instrument"], "sampler");
}

#[test]
fn comparison_stops_docked_loop_and_monitor_then_yields_before_new_studio_audio() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    studio.poll(&mut s);
    studio.switch(Some(Tab::Drums));
    studio.repeating = true;
    studio.preview(&s).unwrap();
    studio.midi.use_instrument();
    assert!(studio.head().is_some() && studio.midi.monitoring());
    studio.stop_for_comparison();
    assert!(studio.head().is_none() && !studio.midi.monitoring());
    assert_eq!(studio.active_tab(), Some(Tab::Drums));
    studio.preview(&s).unwrap();
    assert!(studio.head().is_none());
    let mut cancelled = 0;
    studio.resume_audition(&mut s, || cancelled += 1);
    assert_eq!(cancelled, 1);
    assert!(studio.head().is_some());
    studio.stop_for_comparison();
    studio.play_keys(vec![[0.25; 2]; 64], 48000, true).unwrap();
    studio.resume_audition(&mut s, || cancelled += 1);
    studio.resume_audition(&mut s, || cancelled += 1);
    assert_eq!(cancelled, 2);
    assert!(!s.is_dirty());
}

#[test]
fn drums_null_preview_print_and_reopen() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    studio.poll(&mut s);
    studio.switch(Some(Tab::Drums));
    studio.repeating = true;
    studio.preview(&s).unwrap();
    assert!(studio.head().is_some());
    assert!(!s.is_dirty());
    studio.stop();
    let mut draft = json!({"version":1,"instrument":"synth","midi":studio.midi.save(),"sampler":studio.sampler.save(),"extra":42});
    s.set_studio_data(draft.clone()).unwrap();
    studio.drums.rack = rizz_engine::rack::Rack::preset("house").unwrap();
    studio.drums.revision += 1;
    studio.sync(&mut s);
    draft["rack"] = json!(studio.drums.rack);
    assert_eq!(s.studio_data(), Some(&draft));
    studio.print(&s).unwrap();
    // The print must carry its original recipe, even if the editor moves on.
    studio.drums.rack = rizz_engine::rack::Rack::preset("breaks").unwrap();
    settle(&mut s, &mut studio);
    assert_eq!(s.doc().tracks[0].clips[0].length, 3840);
    let path = case.0.join("beat.rizz");
    s.save_as(&path).unwrap();
    settle(&mut s, &mut studio);
    s.open(&path).unwrap();
    settle(&mut s, &mut studio);
    assert!(studio.protected.is_none());
    assert!(!s.is_dirty());
    assert_eq!(json!(studio.drums.rack), draft["rack"]);
    let printed = &s.document().tracks()[0].clips()[0];
    let metadata: Value = serde_json::from_str(printed.passthrough().as_json().unwrap()).unwrap();
    assert_eq!(metadata["org.rizzdaw.rack"], draft["rack"]);
    assert_eq!(s.studio_data(), Some(&draft));
}

#[test]
fn unsupported_rack_protects_only_drums() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    let mut rack = json!(studio.drums.rack);
    rack["pads"][1]["future"] = json!({"custom": true});
    s.set_studio_data(json!({"version":1,"instrument":"synth","midi":studio.midi.save(),"sampler":studio.sampler.save(),"rack":rack})).unwrap();
    studio.poll(&mut s);
    assert!(studio.protected.is_none());
    assert!(studio.drums.protected.is_some());
    studio.switch(Some(Tab::Drums));
    assert!(studio.print(&s).is_err());
    studio.sampled = true;
    studio.sync(&mut s);
    let draft = s.studio_data().unwrap();
    assert_eq!(draft["instrument"], "sampler");
    assert_eq!(draft["rack"], rack);
}

#[test]
fn drums_grid_pointer_then_keyboard_at_720p() {
    let case = Case::new();
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            |ui, (studio, s): &mut (Studio, Session)| {
                studio.poll(s);
                studio.ui(ui, s);
            },
            (Studio::default(), Session::new(&case.options()).unwrap()),
        );
    h.state_mut().0.switch(Some(Tab::Drums));
    h.run_steps(4);
    for label in [
        "Build a beat",
        "Undo beat",
        "Load slice audio…",
        "Export JSON…",
    ] {
        assert!(h.output().shapes.iter().any(|item| matches!(&item.shape, egui::Shape::Text(text) if text.galley.text() == label && item.clip_rect.contains_rect(text.visual_bounding_rect()))), "hidden: {label}");
    }
    h.get_by_label("Clear steps").click();
    h.run_steps(3);
    let grid = h.get_by_label("Pad 1 step 1 velocity 0").rect();
    let pos = grid.min + egui::vec2(grid.width() * 2.5 / 16., grid.height() * 1.5 / 4.);
    h.hover_at(pos);
    h.drag_at(pos);
    h.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(4);
    for key in [egui::Key::ArrowRight, egui::Key::Space, egui::Key::Minus] {
        h.key_press(key);
        h.run_steps(3);
    }
    assert_eq!(&h.state().0.drums.rack.pads[1].steps[2..4], &[100, 92]);
    h.state_mut().0.set_editor_focus(false);
    h.key_press(egui::Key::Space);
    h.key_press(egui::Key::Minus);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(3);
    assert_eq!(h.state().0.drums.rack.pads[1].steps[3], 92);
    h.state_mut().0.set_editor_focus(true);
    h.get_by_label("Undo beat").click();
    h.run_steps(3);
    assert_eq!(
        h.state().1.studio_data().unwrap()["rack"]["pads"][1]["steps"][3],
        100
    );
}

#[test]
fn compact_studio_keeps_tabs_and_grid_controls_in_view() {
    let case = Case::new();
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(egui::vec2(960., 300.))
        .build_ui_state(
            |ui, (studio, s): &mut (Studio, Session)| {
                studio.poll(s);
                studio.ui(ui, s);
            },
            (Studio::default(), Session::new(&case.options()).unwrap()),
        );
    h.state_mut().0.switch(Some(Tab::Drums));
    h.run_steps(4);
    for label in ["Drums", "Print audio", "Clear steps", "Velocity", "Accent"] {
        assert!(h.output().shapes.iter().any(|item| matches!(&item.shape, egui::Shape::Text(text) if text.galley.text() == label && item.clip_rect.contains_rect(text.visual_bounding_rect()))), "hidden: {label}");
    }
    h.get_by_label("Piano roll").click();
    h.run_steps(3);
    let end = h.get_by_label("Print CLAP…").rect();
    let start = h.get_by_label("Synth").rect();
    assert!(
        end.right() <= 960.
            && end.intersects(egui::Rect::from_x_y_ranges(0.0..=960., start.y_range())),
        "{start:?} to {end:?}"
    );
}
