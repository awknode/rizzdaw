use crate::project::*;
use rizz_core::{
    Clip, ClipId, DeviceId, MediaId, MediaRef, NativeInstrumentSlot, Passthrough, Rgb, Ticks,
    Track, TrackId, document::Blake3Hex,
};
use rizzdaw_cli::{Staging, forge::ProjectForge};
use serde_json::json;

#[test]
fn moved_forge_project_remains_editable_after_save_as_without_reopening() {
    edit_moved_project(SaveKind::Project);
}

#[test]
fn collected_forge_project_remains_editable_without_original_folder() {
    edit_moved_project(SaveKind::Collect);
}

fn edit_moved_project(kind: SaveKind) {
    use crate::{
        Session,
        media::PatchOutcome,
        windows::{forge_synth, settle_forge},
    };
    use rizz_ui::{
        model::UiModel,
        vm::forge::{Request, Target},
    };

    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let a = root.path().join("A");
    let b = root.path().join("B");
    let c = root.path().join("C");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&c).unwrap();
    let (mut seed, owner) = forge_synth(&a);
    let slot = DeviceId::new();
    let patch = |s: &mut Session, convert: bool, pos: f64| {
        let request = Request {
            target: Target {
                track: owner,
                slot,
                revision: s.edit_generation().unwrap(),
            },
            body: json!({"set":{"osc1.pos":pos}}),
            replace: false,
            last_touched: Some("osc1.pos"),
            grit: None,
        };
        let ticket = s.commit_forge_patch(request, convert).unwrap();
        settle_forge(s);
        match ticket.get() {
            Some(PatchOutcome::Published) => (),
            Some(PatchOutcome::Failed(message)) => {
                panic!("Forge publication at {pos} failed: {message}")
            }
            _ => panic!("Forge publication cancelled or incomplete"),
        }
    };
    patch(&mut seed, true, 0.25);
    seed.save_as(a.join("live.rizz")).unwrap();
    settle_forge(&mut seed);
    assert!(!seed.is_dirty());
    drop(seed);

    fs::rename(&a, &b).unwrap();
    let moved = b.join("live.rizz");
    let copy = c.join("copy.rizz");
    let wire = load(&moved).unwrap().document;
    let wrapper = &wire.track(owner).unwrap().clips()[0];
    let backing = &wire.media()[&wrapper.media()];
    let relative = backing.path_relative().unwrap();
    assert!(!a.exists());
    assert!(!Path::new(backing.path_absolute()).exists());
    assert!(b.join(relative).is_file());
    assert!(!c.join(relative).exists());
    assert!(matches!(
        resolve_media(backing, Some(&copy)),
        MediaLocation::Missing
    ));

    let mut s = Session::new(&crate::AppOptions {
        null_audio: true,
        paths: Some(AppPaths::under(root.path())),
        ..Default::default()
    })
    .unwrap();
    let trusted_open = |s: &mut Session, path: &Path| {
        let request = trusted::Pending::start(s, path.to_owned()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while !s.poll_trusted_open(&request).unwrap() {
            assert!(std::time::Instant::now() < deadline);
            thread::yield_now();
        }
        settle_forge(s);
        assert_eq!(
            s.project_path(),
            Some(canonical_path(path).unwrap().as_path())
        );
        assert!(!s.is_dirty());
    };
    trusted_open(&mut s, &moved);
    let before = s.document().clone();
    let score = |doc: &Document| {
        let track = doc.track(owner).unwrap();
        assert_eq!(track.native_instrument().unwrap().id, slot);
        assert_eq!(track.clips()[0].id(), wrapper.id());
        let rate = doc.media()[&track.clips()[0].media()].native_rate();
        let map = rizz_core::ConstantTempoMap::new(doc.tempo(), rate).unwrap();
        rizz_engine::forge_score::read(doc, track, slot, &map, &mut Default::default())
            .unwrap()
            .clips
    };
    let original = score(&before);
    assert_eq!(original.len(), 1);
    s.save(kind, &copy).unwrap();
    settle_forge(&mut s);
    assert_eq!(
        s.project_path(),
        Some(canonical_path(&copy).unwrap().as_path())
    );
    assert!(!s.is_dirty());
    assert!(Arc::ptr_eq(s.document(), &before));
    if kind == SaveKind::Collect {
        fs::rename(&b, root.path().join("Offline")).unwrap();
    } else {
        // Save As must not require Collect or a reopen to find the print in B.
        assert!(!c.join(relative).exists());
        assert!(b.join(relative).is_file());
    }
    let history = s.undo_len();
    patch(&mut s, false, 0.75);
    assert!(s.is_dirty());
    assert_eq!(s.undo_len(), history + 1);
    let edited = s.document().clone();
    let track = edited.track(owner).unwrap();
    let updated = track.native_instrument().unwrap();
    let body: serde_json::Value = serde_json::from_str(&updated.patch_json).unwrap();
    assert_eq!(body["set"]["osc1.pos"], 0.75);
    assert_ne!(track.clips()[0].media(), wrapper.media());
    assert_eq!(score(&edited), original);
    s.save_as(&copy).unwrap();
    settle_forge(&mut s);
    assert!(!s.is_dirty());
    // Undo after saving needs the older print, even though it is no longer
    // the active wrapper in the saved project.
    s.apply(rizz_ui::model::ModelAction::Undo).unwrap();
    settle_forge(&mut s);
    assert!(Arc::ptr_eq(s.document(), &before));
    patch(&mut s, false, 0.5);
    assert_eq!(s.undo_len(), history + 1);
    assert_eq!(score(s.document()), original);
    assert_ne!(
        s.document().track(owner).unwrap().native_instrument(),
        Some(updated)
    );
    let last = s.document().clone();
    let expected = last.track(owner).unwrap();
    let patch_json = &expected.native_instrument().unwrap().patch_json;
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(patch_json).unwrap()["set"]["osc1.pos"],
        0.5
    );
    // Collect the latest edit elsewhere, then save the preceding revision.
    // The print reachable by Redo is absent from that saved inventory.
    let bundle = root.path().join("bundle.rizz");
    s.save(SaveKind::Collect, &bundle).unwrap();
    settle_forge(&mut s);
    fs::rename(&c, root.path().join("OldCopy")).unwrap();
    s.apply(rizz_ui::model::ModelAction::Undo).unwrap();
    settle_forge(&mut s);
    assert!(Arc::ptr_eq(s.document(), &before));
    s.save_as(&bundle).unwrap();
    settle_forge(&mut s);
    s.apply(rizz_ui::model::ModelAction::Redo).unwrap();
    settle_forge(&mut s);
    assert!(Arc::ptr_eq(s.document(), &last));
    assert_eq!(
        s.audio.plan.as_ref().unwrap().device_available(slot),
        Some(true)
    );
    s.save_as(&bundle).unwrap();
    settle_forge(&mut s);
    assert!(!s.is_dirty());
    trusted_open(&mut s, &bundle);
    let reopened = s.document().track(owner).unwrap();
    assert_eq!(reopened.native_instrument(), expected.native_instrument());
    assert_eq!(reopened.clips()[0].media(), expected.clips()[0].media());
    assert_eq!(score(s.document()), original);
    assert_eq!(
        s.audio.plan.as_ref().unwrap().device_available(slot),
        Some(true)
    );
}

#[test]
fn snapshot_native_round_trips_and_rejects_stale_print_before_replace() {
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let paths = AppPaths::under(root.path());
    let source = root.path().join("song.rizz");
    let original = root.path().join("original.wav");
    fs::write(&original, b"pattern reference").unwrap();
    let media = MediaId::new();
    let file = MediaRef::new(
        media,
        original.to_str().unwrap(),
        Blake3Hex::new(rizz_persist::paths::hash_file(&original).unwrap()).unwrap(),
        1,
        48000,
        96000,
    )
    .unwrap();
    let recipe = json!({"vendor.source":42,"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{"version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":[{"start":0,"duration":480,"key":48,"velocity":100}]}}});
    let clip = Clip::new(ClipId::new(), media, Ticks(0), Ticks(3840))
        .unwrap()
        .with_passthrough(Passthrough::from_json(recipe.to_string()));
    let id = TrackId::new();
    let track = Track::new(id, "Forge", Rgb::new(10, 20, 30))
        .with_clip(clip.into())
        .with_passthrough(Passthrough::from_json(r#"{"vendor.future":17}"#));
    let doc = (*untitled())
        .clone()
        .with_media(file.into())
        .with_tracks(vec![track.into()]);
    let slot = NativeInstrumentSlot {
        id: DeviceId::new(),
        enabled: true,
        patch_json: json!({"version":1,"set":{"osc1.table":"Basic"}}).to_string(),
    };
    let dsp = rizz_engine::DspProcessorFactory::new();
    let host = ProjectForge::new(&source, &DspCodec, &dsp);
    let live = Arc::new(host.convert(&doc, id, slot.clone(), 48000).unwrap());
    let backing = live.tracks()[0].clips()[0].media();
    let snapshot = |doc: Arc<Document>| Snapshot {
        doc,
        locations: Default::default(),
        ext: Default::default(),
        source: Some(source.clone()),
    };
    let save = |doc, kind, path: &Path| {
        snapshot(doc).write(
            kind,
            path.to_owned(),
            Settings::default().policy(),
            Recovery::new(&paths, live.meta().id),
        )
    };
    let dest = Staging::new(root.path()).unwrap();
    let check = |path: &Path| {
        assert!(
            load(path)
                .unwrap()
                .document
                .track(id)
                .unwrap()
                .native_instrument()
                .is_none()
        );
        let reader = ProjectForge::new(path, &DspCodec, &dsp);
        let reopened = open_project(path, &reader).unwrap().document;
        let t = reopened.track(id).unwrap();
        assert_eq!(t.native_instrument(), Some(&slot));
        assert!(t.passthrough().as_json().unwrap().contains("vendor.future"));
        assert_eq!(t.clips()[0].media(), backing);
        assert!(reopened.media().contains_key(&media));
    };
    let saved = dest.path().join("copy.rizz");
    for (kind, name) in [
        (SaveKind::Project, "copy.rizz"),
        (SaveKind::Json, "copy.json"),
        (SaveKind::Collect, "bundle.rizz"),
        (SaveKind::Autosave, "ignored.rizz"),
    ] {
        let result = save(live.clone(), kind, &dest.path().join(name)).unwrap();
        check(&result.path);
    }
    let offers = paths.scan().unwrap();
    let (restored, _) = offers.last().unwrap().restore(&DspCodec).unwrap();
    assert!(
        restored
            .document
            .track(id)
            .unwrap()
            .native_instrument()
            .is_none()
    );
    let export = dest.path().join("export.rizz");
    snapshot(live.clone()).write_export(&export).unwrap();
    check(&export);
    let previous = fs::read(&saved).unwrap();
    let mut session = crate::Session::new(&crate::AppOptions {
        null_audio: true,
        paths: Some(AppPaths::under(dest.path())),
        ..Default::default()
    })
    .unwrap();
    let receive = |request: &trusted::Pending, session: &crate::Session| {
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        loop {
            match request.poll(session) {
                Ok(None) => {
                    assert!(std::time::Instant::now() < deadline);
                    std::thread::yield_now();
                }
                other => break other,
            }
        }
    };
    let request = trusted::Pending::start(&session, saved.clone()).unwrap();
    let ready = receive(&request, &session).unwrap().unwrap();
    assert_eq!(ready.path, canonical_path(&saved).unwrap());
    assert_eq!(
        ready.origin_hash,
        rizz_persist::paths::hash_file(&saved).unwrap()
    );
    assert_eq!(
        ready.loaded.document.track(id).unwrap().native_instrument(),
        Some(&slot)
    );
    let old = trusted::Pending::start(&session, saved.clone()).unwrap();
    session.new_confirmed().unwrap();
    let epoch = session.studio_epoch();
    assert!(session.poll_trusted_open(&old).is_err());
    assert_eq!(session.studio_epoch(), epoch);
    assert!(session.project_path().is_none());
    // Use a real verified receipt, but replace its on-disk source between
    // the worker's last hash and the UI consuming the result. The session
    // must open only the captured document and preserve the newer file.
    let replaced = dest.path().join("replaced.rizz");
    fs::copy(&saved, &replaced).unwrap();
    let pending = trusted::Pending::start(&session, replaced.clone()).unwrap();
    let receipt = receive(&pending, &session).unwrap().unwrap();
    let captured = Arc::clone(&receipt.loaded.document);
    let replacement = b"newer external revision";
    fs::write(&replaced, replacement).unwrap();
    let delayed = trusted::Pending::start_with(&session, move || Ok(receipt)).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while !session.poll_trusted_open(&delayed).unwrap() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(session.document().track(id), captured.track(id));
    assert_eq!(
        session.save_target(),
        Some(canonical_path(&replaced).unwrap().as_path())
    );
    session.save_as(&replaced).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    let refusal = loop {
        assert!(session.is_saving());
        assert!(std::time::Instant::now() < deadline);
        if let Err(message) = session.tick() {
            break message;
        }
        std::thread::yield_now();
    };
    assert!(refusal.contains("original project changed"), "{refusal}");
    assert_eq!(fs::read(&replaced).unwrap(), replacement);
    let epoch = session.studio_epoch();
    let request = trusted::Pending::start(&session, saved.clone()).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while !session.poll_trusted_open(&request).unwrap() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(session.studio_epoch(), epoch + 1);
    assert_eq!(session.project_path(), Some(ready.path.as_path()));
    assert_eq!(session.settings.recent.first(), Some(&ready.path));
    assert_eq!(
        session.document().track(id).unwrap().native_instrument(),
        Some(&slot)
    );
    assert!(!session.is_dirty());
    // Trust is scoped to one explicit open. Reopening the very same file
    // normally must use the old backing audio, even from the recent list.
    session.open(&saved).unwrap();
    assert!(
        session
            .document()
            .track(id)
            .unwrap()
            .native_instrument()
            .is_none()
    );
    let stale = Arc::new(
        (*live)
            .clone()
            .with_tempo(rizz_core::TempoBpm::new(157.).unwrap()),
    );
    assert!(save(stale, SaveKind::Project, &saved).is_err());
    fs::write(live.media()[&backing].path_absolute(), b"damaged").unwrap();
    let damaged = trusted::Pending::start(&session, saved.clone()).unwrap();
    assert!(receive(&damaged, &session).is_err());
    use rizz_ui::model::{ModelAction, UiModel};
    session
        .apply(ModelAction::Edit(rizz_core::edit::EditCommand::AddTrack {
            id: TrackId::new(),
            name: "Unsaved".into(),
            color: Rgb::new(10, 20, 30),
            index: None,
        }))
        .unwrap();
    assert!(trusted::Pending::start(&session, saved.clone()).is_err());
    assert!(
        load(&saved)
            .unwrap()
            .document
            .track(id)
            .unwrap()
            .native_instrument()
            .is_none()
    );
    assert!(save(live.clone(), SaveKind::Project, &saved).is_err());
    assert!(save(live.clone(), SaveKind::Autosave, &saved).is_err());
    assert_eq!(fs::read(&saved).unwrap(), previous);
}
