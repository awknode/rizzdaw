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
    render_stereo(s, 120_000).0
}

fn render_stereo(s: &Session, frames: usize) -> (Vec<f32>, Vec<f32>) {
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
        .render(frames)
}

// At 140 BPM, seven bars align exactly to frame 576000. Each three-bar
// occurrence rounds independently to 246857 frames at 48 kHz.
fn linked_audio(s: &Session) -> (Vec<f32>, Vec<f32>) {
    const START: usize = 576_000;
    const LENGTH: usize = 246_857;
    assert_eq!(s.engine().sample_rate, 48_000);
    let audio = render_stereo(s, START + LENGTH);
    for channel in [&audio.0, &audio.1] {
        assert!(channel[..LENGTH].iter().any(|x| x.abs() > 0.01));
        assert!(channel[LENGTH..START].iter().all(|&x| x == 0.));
        assert!(
            channel[..LENGTH] == channel[START..],
            "linked placement differs"
        );
    }
    audio
}

// Start with an actual dry backing outside Prints. The first freeze must
// account for the track ratchet, even when the dry media is still current.
fn linked_ratchet(peer_tick: i64) -> (Case, Session, Studio, ClipId, ClipId) {
    use rizz_core::{MediaId, Rgb, TempoBpm, Track, TrackId};
    use rizz_engine::midi_fx::{Chain, Effect};

    let case = Case::new();
    std::fs::create_dir_all(&case.0).unwrap();
    let tempo = TempoBpm::new(140.).unwrap();
    let map = ConstantTempoMap::new(tempo, 48_000).unwrap();
    let id = ClipId::new();
    let media = MediaId::new();
    let owner = TrackId::new();
    let mut studio = Studio::default();
    let mut midi = note(&mut studio, 60);
    midi["bars"] = json!(3);
    midi["notes"][0]["duration"] = json!(960);
    let data = json!({(pattern::KEY):{"version":1,"instrument":"synth","midi":midi}});
    let source = Clip::new(id, media, Ticks(0), Ticks(11520))
        .unwrap()
        .with_passthrough(Passthrough::from_json(data.to_string()));
    let dry = rizz_engine::freeze::render_native(&source, &map, 246857).unwrap();
    let path = case.0.join("dry.wav");
    write_print(&path, &dry, 48_000).unwrap();
    let file = rizz_media::import_blocking(
        &path,
        &rizz_media::ImportOptions {
            media_id: Some(media),
            ..Default::default()
        },
    )
    .unwrap()
    .media_ref()
    .unwrap();
    let track = Track::new(owner, "Ratchet", Rgb::new(1, 2, 3)).with_clip(Arc::new(source));
    let chain = Chain::new(vec![Effect::Ratchet {
        division: "1/16".into(),
        count: 4,
        ramp: 30,
    }])
    .unwrap();
    let doc = (*crate::project::untitled())
        .clone()
        .with_tempo(tempo)
        .with_media(Arc::new(file))
        .with_tracks(vec![Arc::new(chain.apply(&track).unwrap())]);
    let project = case.0.join("ratchet.rizz");
    rizz_persist::save_atomic(
        &project,
        &doc,
        &Default::default(),
        &rizz_persist::NoCodec,
        &Default::default(),
    )
    .unwrap();
    let mut s = Session::new(&AppOptions {
        scanner: Some(case.0.join("no-scanner")),
        ..case.options()
    })
    .unwrap();
    s.open(&project).unwrap();
    settle(&mut s, &mut studio);
    assert!(s.media.missing.is_empty());
    s.apply(ModelAction::RepeatLinked {
        clip: id,
        copies: 1,
    })
    .unwrap();
    let peer = s.document().track(owner).unwrap().clips()[1].id();
    s.apply(ModelAction::Edit(EditCommand::MoveClip {
        clip: peer,
        dx: Ticks(peer_tick - 11520),
        to_track: None,
    }))
    .unwrap();
    select(&mut s, id);
    assert_eq!(clip(&s, peer).start(), Ticks(peer_tick));
    assert!(s.is_linked(id) && s.is_linked(peer));
    assert_eq!(clip(&s, peer).media(), media);
    (case, s, studio, id, peer)
}

#[test]
fn linked_ratchet_worker_refuses_different_edges_before_writing() {
    let (_case, mut s, mut studio, id, peer) = linked_ratchet(19200);
    let track = s.selection().track.unwrap();
    let before = s.document().clone();
    let map = ConstantTempoMap::new(before.tempo(), 48_000).unwrap();
    let a = clip(&s, id);
    let b = clip(&s, peer);
    rizz_engine::freeze::ensure_linked_print(&[&a, &b], &map, &Default::default()).unwrap();
    let attack = |c: &Clip| {
        map.ticks_to_samples(Ticks(c.start().get() + 240)).get()
            - map.ticks_to_samples(c.start()).get()
    };
    assert_eq!((attack(&a), attack(&b)), (5143, 5142));

    let selection = s.selection();
    let history = (s.undo_len(), s.undo_label(), s.redo_label());
    let files = s.media.loaded_paths.clone();
    let dry = &files[&a.media()];
    let hash = rizz_media::hash_file(dry).unwrap();
    let prints = s.paths.local.join("Prints");
    assert!(!prints.try_exists().unwrap());
    s.set_frozen(track, true).unwrap();
    assert!(s.media.importing());
    settle(&mut s, &mut studio);
    assert!(
        s.notices
            .iter()
            .any(|n| n.contains("Linked MIDI copies need different audio. Unlink")),
        "{:?}",
        s.notices
    );
    // Even a subsequently discarded WAV would have created this directory.
    assert!(!prints.try_exists().unwrap());
    assert_eq!(s.media.loaded_paths, files);
    assert_eq!(rizz_media::hash_file(dry).unwrap(), hash);
    assert!(Arc::ptr_eq(&before, s.document()));
    assert_eq!(s.selection(), selection);
    assert_eq!((s.undo_len(), s.undo_label(), s.redo_label()), history);
}

#[test]
fn linked_ratchet_worker_publishes_one_wav_then_reuses_it_after_thaw() {
    let (_case, mut s, mut studio, id, peer) = linked_ratchet(26880);
    let track = s.selection().track.unwrap();
    let before = s.document().clone();
    let source = clip(&s, id);
    let depth = s.undo_len();
    let live = linked_audio(&s);
    let prints = s.paths.local.join("Prints");
    let only_print = || {
        let mut entries = std::fs::read_dir(&prints).unwrap();
        let path = entries.next().unwrap().unwrap().path();
        assert!(entries.next().is_none());
        path
    };
    s.set_frozen(track, true).unwrap();
    settle(&mut s, &mut studio);
    let frozen = s.document().clone();
    assert!(is_frozen(frozen.track(track).unwrap()), "{:?}", s.notices);
    assert_eq!(s.undo_len(), depth + 1);
    let shared = clip(&s, id).media();
    assert_ne!(shared, source.media());
    assert_eq!(clip(&s, peer).media(), shared);
    assert_eq!(clip(&s, peer).start(), Ticks(26_880));
    assert_eq!(clip(&s, peer).source_offset().get(), 0);
    assert_eq!(frozen.media()[&shared].native_rate(), 48_000);
    assert_eq!(frozen.media().len(), before.media().len() + 1);
    let path = only_print();
    assert_eq!(s.media.loaded_paths[&shared], path);
    let hash = rizz_media::hash_file(&path).unwrap();
    assert_eq!(
        &rizz_media::to_hex(&hash),
        frozen.media()[&shared].content_hash()
    );
    assert_ne!(
        frozen.media()[&shared].content_hash(),
        before.media()[&source.media()].content_hash()
    );
    assert!(linked_audio(&s) == live, "freeze changed linked audio");

    s.set_frozen(track, false).unwrap();
    let thawed = s.document().clone();
    assert!(!is_frozen(thawed.track(track).unwrap()));
    for member in [id, peer] {
        let restored = clip(&s, member);
        assert!(s.is_linked(member));
        assert_eq!(restored.passthrough(), source.passthrough());
        assert_eq!(restored.media(), shared);
    }
    assert!(linked_audio(&s) == live, "thaw changed linked audio");
    s.set_frozen(track, true).unwrap();
    settle(&mut s, &mut studio);
    assert!(
        is_frozen(s.document().track(track).unwrap()),
        "{:?}",
        s.notices
    );
    assert_eq!(s.undo_len(), depth + 3);
    assert_eq!(s.document().media(), frozen.media());
    assert_eq!(only_print(), path);
    assert_eq!(rizz_media::hash_file(&path).unwrap(), hash);
    for member in [id, peer] {
        assert!(s.is_linked(member));
        assert_eq!(clip(&s, member).media(), shared);
    }
    let refrozen = s.document().clone();
    assert!(
        linked_audio(&s) == live,
        "cached print changed linked audio"
    );
    for expected in [&thawed, &frozen, &before] {
        s.apply(ModelAction::Undo).unwrap();
        assert!(Arc::ptr_eq(s.document(), expected));
    }
    for expected in [&frozen, &thawed, &refrozen] {
        s.apply(ModelAction::Redo).unwrap();
        assert!(Arc::ptr_eq(s.document(), expected));
    }
    assert!(linked_audio(&s) == live, "redo changed linked audio");
}

#[test]
fn linked_ratchet_worker_rejects_replaced_backing_during_reuse() {
    let (case, mut s, mut studio, id, peer) = linked_ratchet(26_880);
    let track = s.selection().track.unwrap();
    s.set_frozen(track, true).unwrap();
    settle(&mut s, &mut studio);
    assert!(is_frozen(s.document().track(track).unwrap()));
    let old = clip(&s, id).media();
    let path = s.media.loaded_paths[&old].clone();
    let expected = rizz_media::hash_file(&path).unwrap();
    s.set_frozen(track, false).unwrap();
    assert_eq!(clip(&s, id).media(), old);
    // Substitute a valid WAV of the same duration without changing the
    // loaded media ID or metadata. A metadata-only cache hit is unsafe.
    std::fs::copy(case.0.join("dry.wav"), &path).unwrap();
    let replacement = rizz_media::hash_file(&path).unwrap();
    assert_ne!(expected, replacement);
    assert_eq!(
        s.document().media()[&old].content_hash(),
        &rizz_media::to_hex(&expected)
    );
    s.set_frozen(track, true).unwrap();
    settle(&mut s, &mut studio);
    assert!(
        is_frozen(s.document().track(track).unwrap()),
        "{:?}",
        s.notices
    );
    let fresh = clip(&s, id).media();
    assert_ne!(fresh, old);
    assert_eq!(clip(&s, peer).media(), fresh);
    let rebuilt = &s.media.loaded_paths[&fresh];
    assert_ne!(*rebuilt, path);
    assert_eq!(rizz_media::hash_file(rebuilt).unwrap(), expected);
    assert_eq!(rizz_media::hash_file(&path).unwrap(), replacement);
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
