use super::*;
use rizz_core::{ClipId, Passthrough, Samples, Ticks, edit::EditCommand};
use rizz_engine::rack::Rack;
use rizz_ui::model::{ModelAction, Selection};
use std::time::{Duration, Instant};

fn settle(session: &mut Session, studio: &mut Studio) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        session.tick().unwrap();
        studio.poll(session);
        if !session.busy() && !studio.busy() && !studio.sampler.clip_pending() {
            break;
        }
        assert!(Instant::now() < deadline, "{}", studio.status);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn note(key: u8) -> Value {
    let mut pattern = MidiStudio::default().save();
    pattern["notes"] = json!([{"start":0,"duration":240,"key":key,"velocity":110}]);
    pattern
}

fn fixture() -> (rizzdaw_cli::Staging, Session, Studio, [ClipId; 4]) {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut session = Session::new(&crate::AppOptions {
        paths: Some(crate::AppPaths::under(dir.path())),
        null_audio: true,
        ..Default::default()
    })
    .unwrap();
    let mut studio = Studio::default();
    session.apply(ModelAction::SetTempo(120.)).unwrap();
    session
        .apply(ModelAction::ImportFiles {
            paths: vec![
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../examples/afterglow/break.wav"),
            ],
            track: None,
            at_ticks: 0,
        })
        .unwrap();
    settle(&mut session, &mut studio);
    let track = session.selection().track.unwrap();
    let media = session.document().tracks()[0].clips()[0].media();
    let ids = [60, 64, 0, 1].map(|key| {
        let id = ClipId::new();
        let data = match key {
            0 => json!({"org.rizzdaw.rack":Rack::preset("house").unwrap()}),
            1 => json!({}),
            _ => json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":note(key)}}),
        };
        let clip = Clip::new(id, media, Ticks(0), Ticks(480))
            .unwrap()
            .with_source_offset(Samples(1000))
            .unwrap()
            .with_passthrough(Passthrough::from_json(data.to_string()));
        session
            .apply(ModelAction::Edit(EditCommand::AddClip { track, clip }))
            .unwrap();
        id
    });
    session.save_as(dir.path().join("follow.rizz")).unwrap();
    settle(&mut session, &mut studio);
    assert!(!session.is_dirty());
    (dir, session, studio, ids)
}

fn click(session: &mut Session, studio: &mut Studio, id: ClipId) {
    let track = session.document().tracks()[0].id();
    session
        .apply(ModelAction::Select(Selection::single(id, track)))
        .unwrap();
    studio.follow_clip(session);
}

#[test]
fn browsing_clean_panes_including_async_install_does_not_create_a_draft() {
    let (_dir, mut session, mut studio, [a, b, drums, audio]) = fixture();
    let original = studio.midi.save();
    let sampler = studio.sampler.save();
    let undo = session.undo_len();
    click(&mut session, &mut studio, a);
    assert!(studio.tab == Some(Tab::Midi) && studio.can_update(&session));
    assert_eq!(studio.midi.save(), note(60));
    click(&mut session, &mut studio, b);
    assert_eq!(studio.midi.save(), note(64));
    assert!(studio.replace_draft.is_none());
    click(&mut session, &mut studio, drums);
    assert!(studio.tab == Some(Tab::Drums));
    assert_eq!(studio.drums.rack, Rack::preset("house").unwrap());
    click(&mut session, &mut studio, audio);
    assert!(studio.tab == Some(Tab::Sampler), "{}", studio.status);
    studio.switch(None);
    click(&mut session, &mut studio, audio);
    assert!(studio.visible());
    settle(&mut session, &mut studio);
    assert_eq!(studio.sampler.save()["edges"], json!([1000, 13000]));
    assert!(session.studio_data().is_none());
    assert!(!session.is_dirty());
    assert_eq!(session.undo_len(), undo);

    // A first edit to another pane must not persist either borrowed editor.
    studio.switch(Some(Tab::Drums));
    studio.drums.rack.swing = 23;
    studio.drums.revision += 1;
    studio.sync(&mut session);
    let data = session.studio_data().unwrap();
    assert_eq!(data["rack"]["swing"], 23);
    assert_eq!(data["midi"], original);
    assert_eq!(data["sampler"], sampler);
    assert!(session.is_dirty());
}

#[test]
fn returning_recovers_saved_and_unsaved_roll_and_update_keeps_stale_guard() {
    let (dir, mut session, mut studio, [a, b, _, _]) = fixture();
    studio.midi.restore(&note(72)).unwrap();
    studio.sampled = true;
    studio.sync(&mut session);
    let saved = session.studio_data().cloned();
    session.save_as(dir.path().join("draft.rizz")).unwrap();
    settle(&mut session, &mut studio);
    click(&mut session, &mut studio, a);
    assert!(!studio.sampled);
    studio.return_to_draft();
    studio.poll(&mut session);
    assert_eq!(studio.midi.save(), note(72));
    assert!(studio.sampled);
    assert_eq!(session.studio_data(), saved.as_ref());
    assert!(!session.is_dirty());
    click(&mut session, &mut studio, a);
    studio.midi.restore(&note(67)).unwrap();
    click(&mut session, &mut studio, a);
    assert_eq!(studio.midi.save(), note(67));
    click(&mut session, &mut studio, b);
    click(&mut session, &mut studio, a);
    assert_eq!(studio.midi.save(), note(67));
    assert!(studio.can_update(&session));
    click(&mut session, &mut studio, b);
    assert_eq!(session.studio_data().unwrap()["midi"], note(67));
    assert_eq!(session.studio_data().unwrap()["instrument"], "synth");
    studio.return_to_draft();
    assert_eq!(studio.midi.save(), note(67));
    assert!(!studio.can_update(&session));
    let track = session.document().tracks()[0].id();
    session
        .apply(ModelAction::Select(Selection::single(a, track)))
        .unwrap();
    studio.submit_midi(&mut session, true).unwrap();
    studio.follow_clip(&mut session);
    assert_eq!(studio.midi.save(), note(67));
    settle(&mut session, &mut studio);
    assert!(studio.can_update(&session), "{}", studio.status);
    session.apply(ModelAction::Undo).unwrap();
    assert!(studio.submit_midi(&mut session, true).is_err());
}

#[test]
fn never_fall_back_to_document_path_and_reject_unsupported_recipes() {
    let (_dir, mut session, mut studio, [a, b, _, audio]) = fixture();
    let track = session.document().tracks()[0].id();
    let mut selection = Selection::single(a, track);
    selection.clips.push(b);
    session.apply(ModelAction::Select(selection)).unwrap();
    studio.follow_clip(&mut session);
    assert!(!studio.visible());
    let draft = studio.sampler.save();
    click(&mut session, &mut studio, audio);
    assert!(studio.sampler.clip_pending());
    session.media.loaded_paths.clear();
    click(&mut session, &mut studio, audio);
    assert!(studio.status.contains("Audio unavailable"));
    assert!(!studio.sampler.clip_pending());
    assert_eq!(studio.sampler.save(), draft);
    assert!(studio.follow.sampler.is_none());
    studio.switch(None);
    assert!(!studio.visible());
    for fields in [
        json!({"org.rizzdaw.pattern":{"version":2}}),
        json!({"org.rizzdaw.rack":{"version":2}}),
    ] {
        let id = ClipId::new();
        let media = session.document().tracks()[0].clips()[0].media();
        let clip = Clip::new(id, media, Ticks(0), Ticks(480))
            .unwrap()
            .with_passthrough(Passthrough::from_json(fields.to_string()));
        session
            .apply(ModelAction::Edit(EditCommand::AddClip { track, clip }))
            .unwrap();
        click(&mut session, &mut studio, id);
        assert!(studio.status.contains("Not loaded"));
        assert!(!studio.status.contains("Audio unavailable"));
        assert!(!studio.visible());
    }
}
