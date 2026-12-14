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
