use crate::project::*;
use rizz_core::{
    Clip, ClipId, DeviceId, MediaId, MediaRef, NativeInstrumentSlot, Passthrough, Rgb, Ticks,
    Track, TrackId, document::Blake3Hex,
};
use rizzdaw_cli::{Staging, forge::ProjectForge};
use serde_json::json;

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
