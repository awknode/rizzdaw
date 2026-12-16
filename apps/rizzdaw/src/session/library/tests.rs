use super::*;
use rizz_core::document::Blob;
use rizz_plugin::{AudioPortLayout, CacheEntry, EntryStatus, FileKey, PluginFormatId, ScanCache};
use std::fs;

fn setup() -> (rizzdaw_cli::Staging, Session) {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = Session::new(&AppOptions {
        paths: Some(AppPaths::under(root.path())),
        null_audio: true,
        scanner: Some(root.path().join("no-scanner")),
        ..Default::default()
    })
    .unwrap();
    settle(&mut s);
    (root, s)
}

fn settle(s: &mut Session) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        s.tick().unwrap();
        if !s.busy() && !s.plugins.dirty() {
            return;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(4));
    }
}

fn descriptor(id: &str, path: PathBuf) -> PluginDescriptor {
    PluginDescriptor {
        format: PluginFormatId::Clap,
        id: id.into(),
        name: "Mirror".into(),
        vendor: "River".into(),
        version: "1".into(),
        path,
        features: vec!["audio-effect".into(), "compressor".into()],
        is_effect: true,
        is_instrument: false,
        audio_ports: Some(AudioPortLayout {
            inputs: vec![2],
            outputs: vec![2],
        }),
    }
}

fn install(s: &mut Session, d: &PluginDescriptor) {
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(&d.path).unwrap(),
        status: EntryStatus::Ok {
            plugins: vec![d.clone()],
        },
    });
    s.plugins.host.adopt_cache(cache);
}

#[test]
fn isolated_registry_excludes_cached_foreign_descriptors_before_restore_and_rescan() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let dir = root.path();
    let other = dir.join("outside.clap");
    fs::write(&other, b"not a module").unwrap();
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(&other).unwrap(),
        status: EntryStatus::Ok {
            plugins: vec![descriptor("outside", other)],
        },
    });
    let private = dir.join("plugins/isolated-clap-cache.json");
    cache.save(&private).unwrap();
    let options = AppOptions {
        paths: Some(AppPaths::under(dir)),
        null_audio: true,
        // Empty allowlist: no scanner process should be invoked.
        scanner: Some(std::env::current_exe().unwrap()),
        isolated_clap_files: Some(vec![]),
        ..Default::default()
    };
    let mut s = Session::new(&options).unwrap();
    assert!(s.host().registry().plugins().is_empty());
    for manual in [false, true] {
        if manual {
            s.plugins.scan(&[dir.to_owned()]);
        }
        assert!(s.host().scan_running());
        let deadline = Instant::now() + Duration::from_secs(10);
        while s.host().scan_running() {
            s.tick().unwrap();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(4));
        }
        assert!(s.host().cache().entries.is_empty());
        assert!(private.is_file());
        assert!(ScanCache::load(&private).unwrap().entries.is_empty());
    }
    drop(s);
    fs::write(private, b"corrupt").unwrap();
    assert!(Session::new(&options).is_err());
}

#[test]
fn isolated_warm_cache_and_manual_rescan_keep_the_allowed_binary_for_a_shared_id() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let dir = root.path();
    let allowed = dir.join("allowed.clap");
    let other = dir.join("other.clap");
    let private = dir.join("plugins/isolated-clap-cache.json");
    let mut cache = ScanCache::new();
    for path in [&other, &allowed] {
        fs::write(path, b"cached module").unwrap();
        cache.upsert(CacheEntry {
            key: FileKey::from_file(path).unwrap(),
            status: EntryStatus::Ok {
                plugins: vec![descriptor("fx.same", path.clone())],
            },
        });
    }
    cache.save(&private).unwrap();
    // Both modules are current. A cache hit needs no child process, even
    // when Settings points the manual scan at the other binary.
    let mut s = Session::new(&AppOptions {
        paths: Some(AppPaths::under(dir)),
        null_audio: true,
        scanner: Some(std::env::current_exe().unwrap()),
        isolated_clap_files: Some(vec![allowed.clone()]),
        ..Default::default()
    })
    .unwrap();
    let verify = |s: &Session| {
        let plugins = s.host().registry().plugins();
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].id, "fx.same");
        assert_eq!(plugins[0].path, allowed);
        assert_eq!(s.host().cache().entries.len(), 1);
    };
    verify(&s);
    for manual in [false, true] {
        if manual {
            s.plugins.scan(std::slice::from_ref(&other));
        }
        assert!(s.host().scan_running());
        let deadline = Instant::now() + Duration::from_secs(10);
        while s.host().scan_running() {
            s.tick().unwrap();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(4));
        }
        verify(&s);
        let disk = ScanCache::load(&private).unwrap();
        assert_eq!(disk.entries.len(), 1);
        assert!(disk.entries[0].is_current());
        assert_eq!(disk.entries[0].key.path, allowed);
    }
}

#[test]
fn filters_intersect_and_favourites_survive_renames_without_granting_trust() {
    let (_root, s) = setup();
    let mut a = descriptor("fx.a", "one.clap".into());
    let mut b = descriptor("fx.b", "two.clap".into());
    b.vendor = "Delta".into();
    let mut fav = Favourites::default();
    fav.toggle(&s, "plugin:fx.a").unwrap();
    let mut fresh = Favourites::default();
    fresh.load(&s).unwrap();
    let mut filter = Filter {
        format: "CLAP".into(),
        category: "dynamics".into(),
        sort: "Vendor",
        ..Default::default()
    };
    let plugins = [a.clone(), b.clone()];
    let rows = filter.rows(&plugins, &fresh);
    assert_eq!(rows.len(), 2);
    assert!(matches!(rows[0].source, Source::Plugin(d) if d.id == "fx.b"));
    a.name = "Moon".into();
    filter.favourites = true;
    filter.search = "MOON compRessor river".into();
    filter.vendor = "River".into();
    let rows = filter.rows(std::slice::from_ref(&a), &fresh);
    assert_eq!(rows.len(), 1);
    assert!(Plan::insert(&s, rows[0].source).is_err());
    filter.vendor = "Delta".into();
    assert!(filter.rows(&[a, b], &fresh).is_empty());
    assert!(!s.is_dirty());
}

#[test]
fn catalog_distinguishes_class_verdicts_without_hiding_same_name_or_enabling_duplicates() {
    let full = descriptor("fx.full", "a.clap".into());
    let mut key = descriptor("fx.key", "b.clap".into());
    key.features.push("rizz:main-only".into());
    let mut failed = descriptor("fx.failed", "c.clap".into());
    failed.audio_ports = None;
    let mut mandatory = descriptor("fx.mandatory", "d.clap".into());
    mandatory.audio_ports = Some(AudioPortLayout::default());
    mandatory
        .features
        .push("rizz:unsupported:Mandatory port".into());
    assert_eq!(catalog::verdict(&full), "Fully routed");
    assert!(catalog::verdict(&key).contains("Extra ports not routed"));
    assert!(catalog::verdict(&failed).contains("Probe failed"));
    assert_eq!(catalog::verdict(&mandatory), "Unsupported · Mandatory port");
    let mut plugins = vec![full, key.clone(), failed, mandatory];
    let mut filter = Filter {
        format: "CLAP".into(),
        ..Default::default()
    };
    let fav = Favourites::default();
    assert_eq!(filter.rows(&plugins, &fav).len(), 4);
    filter.insertable = true;
    assert_eq!(filter.rows(&plugins, &fav).len(), 2);
    plugins.push(key);
    assert_eq!(filter.rows(&plugins, &fav).len(), 1);
}

#[test]
fn adopting_a_newly_usable_instrument_requires_explicit_file_bound_consent() {
    let (root, mut s) = setup();
    let mut d = descriptor("instrument.poly", root.path().join("poly.clap"));
    d.is_instrument = true;
    d.is_effect = false;
    d.features = vec!["instrument".into()];
    d.audio_ports = None;
    fs::write(&d.path, b"module").unwrap();
    install(&mut s, &d);
    let instance = PluginInstanceId::new();
    assert!(
        s.plugins
            .host
            .authorize_instrument(instance, &d.id)
            .is_err()
    );
    d.audio_ports = Some(AudioPortLayout {
        inputs: vec![],
        outputs: vec![2],
    });
    install(&mut s, &d);
    assert!(!s.host().instrument_authorized(instance, &d.id));
    s.plugins
        .host
        .authorize_instrument(instance, &d.id)
        .unwrap();
    install(&mut s, &d);
    assert!(s.host().instrument_authorized(instance, &d.id));
    assert!(
        !s.host()
            .instrument_authorized(PluginInstanceId::new(), &d.id)
    );
    let moved = root.path().join("moved.clap");
    fs::rename(&d.path, &moved).unwrap();
    assert!(!s.host().instrument_authorized(instance, &d.id));
    d.path = moved;
    install(&mut s, &d);
    assert!(!s.host().instrument_authorized(instance, &d.id));
    s.plugins
        .host
        .authorize_instrument(instance, &d.id)
        .unwrap();
    s.plugins.host.clear_instrument_authorizations();
    assert!(!s.host().instrument_authorized(instance, &d.id));
}

#[test]
fn approval_is_bound_to_the_module_and_duplicate_or_instrument_is_not_an_effect() {
    let (root, mut s) = setup();
    let mut d = descriptor("fx.test", root.path().join("a.clap"));
    fs::write(&d.path, b"test").unwrap();
    install(&mut s, &d);
    let plan = Plan::insert(&s, Source::Plugin(&d)).unwrap();
    assert_eq!(plan.modules.len(), 1);
    assert_eq!(s.undo_len(), 0);
    fs::write(&d.path, b"changed length").unwrap();
    assert!(plan.commit(&mut s).is_err());
    assert!(Plan::insert(&s, Source::Plugin(&d)).is_err());
    install(&mut s, &d);
    s.plugins
        .host
        .registry_mut()
        .set_plugins(vec![d.clone(), d.clone()]);
    assert!(Plan::insert(&s, Source::Plugin(&d)).is_err());
    assert!(
        Filter::default()
            .rows(s.host().registry().plugins(), &Favourites::default())
            .iter()
            .filter(|r| matches!(r.source, Source::Plugin(_)))
            .all(|r| r.blocked.is_some())
    );
    d.is_instrument = true;
    install(&mut s, &d);
    assert!(Plan::insert(&s, Source::Plugin(&d)).is_err());
    assert!(s.document().master().devices().is_empty());
}

#[test]
fn preset_and_compare_restore_sparse_defaults_with_one_undo_and_new_chain_ids() {
    let (root, mut s) = setup();
    Plan::insert(&s, Source::Builtin(BuiltinKind::GainPan))
        .unwrap()
        .commit(&mut s)
        .unwrap();
    settle(&mut s);
    let first = slots(&s).unwrap()[0].clone();
    let a = Snapshot::capture(&s, &first).unwrap();
    let path = root.path().join("a.rizzpreset");
    a.save(&path).unwrap();
    assert!(a.save(&path).is_err());
    let saved = Snapshot::read(&path).unwrap();
    for (key, value) in [("gain_db", -4.), ("pan", 0.5)] {
        s.apply(ModelAction::Edit(EditCommand::SetParam {
            device: first.id(),
            key: key.into(),
            value,
        }))
        .unwrap();
    }
    settle(&mut s);
    let b = Snapshot::capture(&s, &slots(&s).unwrap()[0]).unwrap();
    assert!(Plan::recall(&s, &first, &saved, "old slot").is_err());
    let count = s.undo_len();
    Plan::recall(&s, &slots(&s).unwrap()[0], &saved, "file")
        .unwrap()
        .commit(&mut s)
        .unwrap();
    settle(&mut s);
    assert_eq!(s.undo_len(), count + 1);
    assert_eq!(slots(&s).unwrap()[0].params().get("gain_db"), Some(0.));
    assert_eq!(slots(&s).unwrap()[0].params().get("pan"), Some(0.));
    s.apply(ModelAction::Undo).unwrap();
    settle(&mut s);
    assert_eq!(slots(&s).unwrap()[0].params().get("gain_db"), Some(-4.));
    let copy = state::copy_chain(&s).unwrap();
    Plan::append(&s, &copy).unwrap().commit(&mut s).unwrap();
    settle(&mut s);
    assert_ne!(slots(&s).unwrap()[1].id(), first.id());
    assert_eq!(slots(&s).unwrap()[1].params().get("pan"), Some(0.5));
    s.apply(ModelAction::Undo).unwrap();
    settle(&mut s);
    assert_eq!(slots(&s).unwrap().len(), 1);
    s.library.ab = [Some(a), Some(b)];
    s.library.copied = copy;
    s.new_confirmed().unwrap();
    assert!(s.library.ab.iter().all(Option::is_none));
    assert!(s.library.copied.is_empty());
}

#[test]
fn wrong_or_unsupported_presets_and_locked_targets_do_not_create_edits() {
    let (root, mut s) = setup();
    Plan::insert(&s, Source::Builtin(BuiltinKind::GainPan))
        .unwrap()
        .commit(&mut s)
        .unwrap();
    settle(&mut s);
    let file = root.path().join("bad.rizzpreset");
    for (ty, params) in [
        ("builtin.filter", "{}"),
        ("builtin.gain_pan", r#"{"pan":15}"#),
        ("builtin.gain_pan", r#"{"unknown":true}"#),
    ] {
        fs::write(&file, format!(r#"{{"rizz":"preset","schema_version":1,"device_type":"{ty}","name":"test","params":{params}}}"#)).unwrap();
        assert!(
            Snapshot::read(&file)
                .and_then(|snap| Plan::recall(&s, &slots(&s)?[0], &snap, "bad"))
                .is_err()
        );
    }
    let plan = Plan::insert(&s, Source::Builtin(BuiltinKind::Delay)).unwrap();
    s.read_only = true;
    assert!(plan.commit(&mut s).is_err());
    assert_eq!(s.undo_len(), 1);
}

#[test]
fn missing_state_survives_failed_capture_copy_and_retry() {
    let (_root, mut s) = setup();
    let kind = DeviceKind::Clap {
        plugin_id: "absent".into(),
        plugin_name: "Missing".into(),
        instance: PluginInstanceId::new(),
        state: Some(Blob::new(vec![0, 255, 23])),
    };
    s.apply(ModelAction::Edit(EditCommand::AddDevice {
        target: DeviceTarget::Master,
        index: 0,
        id: DeviceId::new(),
        kind: kind.clone(),
    }))
    .unwrap();
    settle(&mut s);
    let slot = &slots(&s).unwrap()[0];
    assert!(Snapshot::capture(&s, slot).is_err());
    assert!(state::copy_chain(&s).is_err());
    assert!(Plan::retry(&s, slot).is_err());
    assert_eq!(slot.kind(), &kind);
    assert_eq!(s.undo_len(), 1);
}

#[test]
#[ignore = "set RIZZ_LIBRARY_FIXTURE to the built rizz-test-plugin library"]
fn live_effect_snapshot_recall_and_chain_copy_keep_distinct_instances() {
    let (root, mut s) = setup();
    let path = root.path().join("test.clap");
    fs::copy(std::env::var_os("RIZZ_LIBRARY_FIXTURE").unwrap(), &path).unwrap();
    let d = rizz_plugin_clap::scan_one(&path).unwrap().remove(0);
    install(&mut s, &d);
    Plan::insert(&s, Source::Plugin(&d))
        .unwrap()
        .commit(&mut s)
        .unwrap();
    settle(&mut s);
    let DeviceKind::Clap { instance, .. } = *slots(&s).unwrap()[0].kind() else {
        unreachable!()
    };
    s.set_plugin_param(instance, 1, 0.5).unwrap();
    settle(&mut s);
    let snap = Snapshot::capture(&s, &slots(&s).unwrap()[0]).unwrap();
    let file = root.path().join("half.rizzpreset");
    snap.save(&file).unwrap();
    s.set_plugin_param(instance, 1, 0.25).unwrap();
    settle(&mut s);
    let count = s.undo_len();
    Plan::recall(
        &s,
        &slots(&s).unwrap()[0],
        &Snapshot::read(&file).unwrap(),
        "file",
    )
    .unwrap()
    .commit(&mut s)
    .unwrap();
    settle(&mut s);
    assert_eq!(s.undo_len(), count + 1);
    assert_eq!(
        s.host().generic_params(instance).unwrap()[0].value,
        Some(0.5)
    );
    let chain = state::copy_chain(&s).unwrap();
    Plan::append(&s, &chain).unwrap().commit(&mut s).unwrap();
    settle(&mut s);
    let DeviceKind::Clap {
        instance: other, ..
    } = *slots(&s).unwrap()[1].kind()
    else {
        unreachable!()
    };
    assert_ne!(instance, other);
    assert_eq!(s.host().generic_params(other).unwrap()[0].value, Some(0.5));
}
