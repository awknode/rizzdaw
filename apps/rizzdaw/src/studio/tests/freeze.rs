use super::*;
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer, compile,
    freeze::is_frozen,
};

fn setup() -> (Case, Session, Studio) {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    settle(&mut s, &mut studio);
    studio.switch(Some(Tab::Midi));
    note(&mut studio, 60);
    studio.submit_midi(&mut s, false).unwrap();
    settle(&mut s, &mut studio);
    (case, s, studio)
}

fn render(s: &Session) -> Vec<f32> {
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
        .render(120_000)
        .0
}

#[test]
fn arm_meter_releases_when_selection_changes_without_retargeting() {
    let (_case, mut s, mut studio) = setup();
    let track = s.selection().track.unwrap();
    studio.toggle_arm(&mut s, track);
    // Exercise only the guard. The null driver stays installed and no stream opens.
    s.audio.null = false;
    studio.recorder.simulate_meter();
    studio.meter_selection = Some(s.selection());
    studio.guard_meter(&s, true);
    assert!(studio.recorder.metering());
    s.apply(ModelAction::Select(Default::default())).unwrap();
    studio.guard_meter(&s, true);
    assert!(!studio.recorder.metering());
    assert_eq!(studio.take_target(&s).track, Some(track));
    s.audio.null = true;
}

#[test]
fn browser_midi_refuses_score_only_wrapper_outside_placement_range() {
    let (_case, mut s, studio) = setup();
    let track = s.selection().track.unwrap();
    let source = &s.document().track(track).unwrap().clips()[0];
    let clip = (**source)
        .clone()
        .with_id(ClipId::new())
        .with_passthrough(Passthrough::from_json(
            json!({(rizz_engine::forge_score::KEY): {}}).to_string(),
        ));
    let at = clip.end();
    s.apply(ModelAction::Edit(EditCommand::AddClip { track, clip }))
        .unwrap();
    let before = s.document().clone();
    let selection = s.selection();
    let depth = s.undo_len();
    let result = pattern::Edit::browser(&s, at, &studio.midi, Some(track), &Arc::new(()));
    assert!(matches!(result, Err(e) if e.contains("without a rack or Forge")));
    assert!(!s.media.importing());
    assert!(Arc::ptr_eq(s.document(), &before));
    assert_eq!(s.selection(), selection);
    assert_eq!(s.undo_len(), depth);
}

#[test]
fn browser_midi_keeps_private_roll_and_declines_frozen_lane() {
    let (_case, mut s, mut studio) = setup();
    let id = s.selection().track.unwrap();
    let draft = note(&mut studio, 73);
    let mut imported = Studio::default();
    note(&mut imported, 50);
    let permit = Arc::new(());
    let edit = pattern::Edit::browser(&s, Ticks(3840), &imported.midi, Some(id), &permit).unwrap();
    let reply = s.import_pattern(edit).unwrap();
    settle(&mut s, &mut studio);
    reply.try_recv().unwrap().unwrap();
    assert_eq!(studio.midi.save(), draft);
    s.set_frozen(id, true).unwrap();
    settle(&mut s, &mut studio);
    assert!(is_frozen(s.document().track(id).unwrap()));
    assert!(
        matches!(pattern::Edit::browser(&s, Ticks(7680), &imported.midi, Some(id), &permit), Err(e) if e.contains("Frozen"))
    );
    assert_eq!(studio.midi.save(), draft);
}

#[test]
fn arm_rejects_removed_and_frozen_tracks_and_drops_invalidated_destination() {
    let (_case, mut s, mut studio) = setup();
    let track = s.selection().track.unwrap();
    studio.toggle_arm(&mut s, rizz_core::TrackId::new());
    assert!(!studio.record_panel_open());
    studio.toggle_arm(&mut s, track);
    assert_eq!(studio.take_target(&s).track, Some(track));
    s.set_frozen(track, true).unwrap();
    settle(&mut s, &mut studio);
    assert!(is_frozen(s.document().track(track).unwrap()));
    assert_eq!(studio.take_target(&s).track, None);
    studio.toggle_arm(&mut s, track);
    assert_eq!(studio.take_target(&s).track, None);
    assert!(studio.input_peaks().is_none());
}

#[test]
fn freeze_multiple_clips_history_collect_and_offline_recovery() {
    let (case, mut s, mut studio) = setup();
    let id = s.selection().clips[0];
    let track = s.selection().track.unwrap();
    let original = clip(&s, id);
    s.apply(ModelAction::SetTempo(156.)).unwrap(); // backing no longer current
    s.apply(ModelAction::Edit(EditCommand::split(id, Ticks(480))))
        .unwrap();
    let before = s.document().clone();
    let live = render(&s);
    assert!(live.iter().any(|x| x.abs() > 0.01));
    let n = s.undo_len();
    s.set_frozen(track, true).unwrap();
    settle(&mut s, &mut studio);
    let frozen = s.document().clone();
    assert!(is_frozen(frozen.track(track).unwrap()), "{:?}", s.notices);
    assert_eq!(s.undo_len(), n + 1);
    assert_eq!(s.undo_label().as_deref(), Some("Freeze Track"));
    assert_eq!(s.selection().clips, [id]);
    assert_eq!(render(&s), live);
    assert!(!studio.can_update(&s));
    for action in [
        ModelAction::Command(CommandId::Cut),
        ModelAction::Command(CommandId::Duplicate),
        ModelAction::SetTempo(120.),
        ModelAction::Edit(EditCommand::MoveClip {
            clip: id,
            dx: Ticks(1),
            to_track: None,
        }),
    ] {
        assert!(s.apply(action).unwrap_err().contains("Unfreeze"));
    }
    assert!(Arc::ptr_eq(&frozen, s.document()));
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(&before, s.document()));
    s.apply(ModelAction::Redo).unwrap();
    assert!(Arc::ptr_eq(&frozen, s.document()));
    let path = case.0.join("portable.rizz");
    s.save(crate::SaveKind::Collect, &path).unwrap();
    settle(&mut s, &mut studio);
    std::fs::remove_dir_all(s.paths.local.join("Prints")).unwrap();
    s.open(&path).unwrap();
    settle(&mut s, &mut studio);
    assert!(s.media.missing.is_empty());
    assert_eq!(render(&s), live);
    for c in s.document().track(track).unwrap().clips() {
        std::fs::remove_file(&s.media.loaded_paths[&c.media()]).unwrap();
    }
    s.open(&path).unwrap();
    settle(&mut s, &mut studio);
    assert!(render(&s).iter().all(|&x| x == 0.));
    s.set_frozen(track, false).unwrap();
    assert_eq!(s.undo_label().as_deref(), Some("Unfreeze Track"));
    assert_eq!(render(&s), live);
    for (old, new) in before
        .track(track)
        .unwrap()
        .clips()
        .iter()
        .zip(s.document().track(track).unwrap().clips())
    {
        assert_eq!(new.passthrough(), original.passthrough());
        assert_eq!(new.id(), old.id());
        assert_eq!(new.source_offset(), old.source_offset());
    }
    s.apply(ModelAction::Undo).unwrap();
    assert!(is_frozen(s.document().track(track).unwrap()));
    s.apply(ModelAction::Redo).unwrap();
    assert!(!is_frozen(s.document().track(track).unwrap()));
}

#[test]
fn freeze_button_rejects_stale_worker_and_reenables_editing() {
    let (_case, mut s, mut studio) = setup();
    let track = s.selection().track.unwrap();
    s.set_frozen(track, true).unwrap();
    s.apply(ModelAction::SetTempo(133.)).unwrap();
    let changed = s.document().clone();
    settle(&mut s, &mut studio);
    assert!(Arc::ptr_eq(&changed, s.document()));
    for label in ["Freeze track", "Unfreeze track"] {
        let mut h = Harness::builder()
            .with_context_setup(rizz_ui::theme::install)
            .with_size(egui::vec2(1400., 720.))
            .build_ui(|ui| studio.ui(ui, &mut s));
        h.run_steps(2);
        h.get_by_label(label).click();
        h.run_steps(2);
        drop(h);
        settle(&mut s, &mut studio);
        assert_eq!(
            is_frozen(s.document().track(track).unwrap()),
            label == "Freeze track"
        );
        s.apply(ModelAction::SetMute(0, true)).unwrap();
    }
    studio.load_midi(&s).unwrap();
    assert!(studio.can_update(&s));
    let pool = s.document().media().len();
    s.set_frozen(track, true).unwrap();
    settle(&mut s, &mut studio);
    assert!(is_frozen(s.document().track(track).unwrap()));
    assert_eq!(s.document().media().len(), pool);
}
