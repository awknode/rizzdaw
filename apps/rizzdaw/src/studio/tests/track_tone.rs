use super::*;
use crate::{midi::Tone, session::track_tone::assigned};
use rizz_core::TrackId;

fn start(case: &Case) -> (Session, Studio, TrackId, ClipId) {
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    settle(&mut s, &mut studio);
    studio.switch(Some(Tab::Midi));
    note(&mut studio, 60);
    studio.submit_midi(&mut s, false).unwrap();
    settle(&mut s, &mut studio);
    let sel = s.selection();
    (s, studio, sel.track.unwrap(), sel.clips[0])
}

fn data(c: &Clip) -> Value {
    serde_json::from_str(c.passthrough().as_json().unwrap()).unwrap()
}

fn render(s: &Session) -> Vec<f32> {
    use rizz_engine::{
        DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer, compile,
    };
    let plan = compile(
        s.document(),
        &MediaCacheProvider::new(s.audio.cache.clone()),
        &DspProcessorFactory::new(),
        &NoPlugins,
        EngineConfig::new(s.engine().sample_rate, 512),
    )
    .unwrap();
    OfflineRenderer::new(Arc::new(plan), 512)
        .unwrap()
        .render(4096)
        .0
}

#[test]
fn shared_voice_changes_playback_and_survives_undo_collect_reopen_and_update() {
    let case = Case::new();
    let (mut s, mut studio, track, first) = start(&case);
    let duplicate = ClipId::new();
    s.apply(ModelAction::Edit(EditCommand::DuplicateClips {
        clips: vec![first],
        new_ids: vec![duplicate],
    }))
    .unwrap();
    let original = s.document().clone();
    let silk = render(&s);
    s.set_track_tone(track, Some(Tone::PRISM)).unwrap();
    let prism = render(&s);
    assert_ne!(prism, silk);
    assert_eq!(s.undo_label().as_deref(), Some("Set track tone"));
    let after = s.document().clone();
    s.set_track_tone(track, Some(Tone::PRISM)).unwrap();
    assert!(Arc::ptr_eq(&after, s.document()));
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(&original, s.document()));
    s.apply(ModelAction::Redo).unwrap();
    for id in [first, duplicate] {
        let c = clip(&s, id);
        let old = original.track(track).unwrap().clip(id).unwrap();
        let mut expected = data(old);
        expected[pattern::KEY]["midi"]["tone"] = json!("Prism");
        assert_eq!(data(&c), expected);
        assert_eq!(old.media(), c.media());
    }
    let path = case.0.join("instrument.rizz");
    s.save(crate::SaveKind::Collect, &path).unwrap();
    settle(&mut s, &mut studio);
    s.open(&path).unwrap();
    settle(&mut s, &mut studio);
    assert_eq!(render(&s), prism);
    assert_eq!(assigned(s.document(), track), Ok(Some(Tone::PRISM)));
    studio.switch(Some(Tab::Midi));
    let mut draft = note(&mut studio, 72);
    let before = s.document().clone();
    studio.add_midi_to_track(&mut s, track).unwrap();
    settle(&mut s, &mut studio);
    let added = s.selection().clips[0];
    assert_eq!(s.document().tracks().len(), 1);
    assert_eq!(s.document().track(track).unwrap().clips().len(), 3);
    assert_eq!(s.selection().track, Some(track));
    assert_eq!(studio.midi.save(), draft);
    draft["tone"] = json!("Prism");
    assert_eq!(data(&clip(&s, added))[pattern::KEY]["midi"], draft);
    note(&mut studio, 67);
    studio.submit_midi(&mut s, true).unwrap();
    settle(&mut s, &mut studio);
    let updated = data(&clip(&s, added));
    assert_eq!(updated[pattern::KEY]["midi"]["tone"], "Prism");
    assert_eq!(updated[pattern::KEY]["midi"]["notes"][0]["key"], 67);
    s.apply(ModelAction::Undo).unwrap();
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(s.document(), &before));
    s.set_track_tone(track, None).unwrap();
    s.save_as(&path).unwrap();
    settle(&mut s, &mut studio);
    s.open(&path).unwrap();
    settle(&mut s, &mut studio);
    assert_eq!(assigned(s.document(), track), Ok(None));
    assert_eq!(render(&s), prism);
}

#[test]
fn mixed_content_preserves_metadata_and_future_recipe_rejects_whole_edit() {
    let case = Case::new();
    let (mut s, _studio, track, first) = start(&case);
    let source = clip(&s, first);
    let mut custom = data(&source);
    custom["other"] = json!({"nested":[true,34]});
    let audio = json!({"org.rizzdaw.rack":{"unchanged":true}});
    let mut future = custom.clone();
    future[pattern::KEY]["version"] = json!(2);
    for value in [&audio, &custom, &future] {
        let copy = (*source)
            .clone()
            .with_id(ClipId::new())
            .with_passthrough(Passthrough::from_json(value.to_string()));
        s.apply(ModelAction::Edit(EditCommand::AddClip {
            track,
            clip: copy,
        }))
        .unwrap();
    }
    let before = s.document().clone();
    assert!(s.set_track_tone(track, Some(Tone::HOLLOW)).is_err());
    assert!(Arc::ptr_eq(s.document(), &before));
    s.apply(ModelAction::Undo).unwrap();
    let ids: Vec<_> = s
        .document()
        .track(track)
        .unwrap()
        .clips()
        .iter()
        .map(|c| c.id())
        .collect();
    s.set_track_tone(track, Some(Tone::HOLLOW)).unwrap();
    let clips = s.document().track(track).unwrap().clips();
    assert!(clips.iter().map(|c| c.id()).eq(ids));
    assert_eq!(data(&clips[1]), audio);
    custom[pattern::KEY]["midi"]["tone"] = json!("Hollow");
    assert_eq!(data(&clips[2]), custom);
    s.set_track_tone(track, None).unwrap();
    assert_eq!(assigned(s.document(), track), Ok(None));
    assert_eq!(
        data(&clip(&s, first))[pattern::KEY]["midi"]["tone"],
        "Hollow"
    );
}

#[test]
fn move_and_paste_inherit_with_one_history_step_and_missing_target_never_redirects() {
    let case = Case::new();
    let (mut s, mut studio, track, first) = start(&case);
    s.set_track_tone(track, Some(Tone::HOLLOW)).unwrap();
    studio.submit_midi(&mut s, false).unwrap();
    settle(&mut s, &mut studio);
    let other = s.selection().clips[0];
    s.apply(ModelAction::CopySelection).unwrap();
    select(&mut s, first);
    let before = s.document().clone();
    for action in [
        ModelAction::Paste { at_ticks: 7680 },
        ModelAction::Edit(EditCommand::MoveClip {
            clip: other,
            dx: Ticks(7680),
            to_track: Some(track),
        }),
    ] {
        s.apply(action).unwrap();
        let added = &s.document().track(track).unwrap().clips()[1];
        assert_eq!(added.start(), Ticks(7680));
        assert_eq!(data(added)[pattern::KEY]["midi"]["tone"], "Hollow");
        s.apply(ModelAction::Undo).unwrap();
        assert!(Arc::ptr_eq(s.document(), &before));
        assert_eq!(data(&clip(&s, other))[pattern::KEY]["midi"]["tone"], "Silk");
    }
    studio.add_midi_to_track(&mut s, track).unwrap();
    s.apply(ModelAction::Edit(EditCommand::RemoveTrack { track }))
        .unwrap();
    let removed = s.document().clone();
    settle(&mut s, &mut studio);
    assert!(Arc::ptr_eq(s.document(), &removed));
    assert!(studio.add_midi_to_track(&mut s, track).is_err());
}

#[test]
fn browser_auditions_without_edits_then_applies_and_adds() {
    let case = Case::new();
    let (s, studio, track, first) = start(&case);
    let before = s.document().clone();
    let draft = studio.midi.save();
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            |ui, (studio, s): &mut (Studio, Session)| studio.ui(ui, s),
            (studio, s),
        );
    h.run_steps(4);
    h.get_by_label("Track tone…").click();
    h.run_steps(4);
    h.get_by_label("Prism").click();
    h.run_steps(4);
    h.get_by_label("Null audio · audition muted");
    assert!(Arc::ptr_eq(h.state().1.document(), &before));
    h.get_by_label("Apply track tone").click();
    h.run_steps(4);
    assert_eq!(
        data(&clip(&h.state().1, first))[pattern::KEY]["midi"]["tone"],
        "Prism"
    );
    assert!(h.state().0.can_update(&h.state().1));
    let add = h.get_by_label("Add MIDI to this track");
    let rect = add.rect();
    add.click();
    h.run_steps(4);
    let (studio, s) = h.state_mut();
    assert!(
        studio.track_tone.is_none(),
        "{rect:?} {:?}",
        studio.track_tone.as_ref().map(|t| &t.notice)
    );
    settle(s, studio);
    assert_eq!(s.document().track(track).unwrap().clips().len(), 2);
    assert_eq!(studio.midi.save(), draft);
}

#[test]
fn inspire_bank_to_draft_and_native_print() {
    let case = Case::new();
    let (s, studio, _, _) = start(&case);
    let before = s.document().clone();
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            |ui, (studio, s): &mut (Studio, Session)| studio.ui(ui, s),
            (studio, s),
        );
    h.run_steps(4);
    for label in [
        "Track tone…",
        "Mosaic",
        "Mod matrix",
        "Oscillators",
        "Use in piano roll",
    ] {
        h.get_by_label(label).click();
        h.run_steps(5);
    }
    let (studio, s) = h.state_mut();
    assert!(Arc::ptr_eq(&before, s.document()));
    assert_eq!(studio.midi.save()["tone"], "Mosaic");
    let audio = studio.midi.render(120., 48000).unwrap();
    assert!(audio.iter().any(|s| s[0].abs() > 0.01));
}
