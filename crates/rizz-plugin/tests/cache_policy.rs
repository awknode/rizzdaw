//! Control-side policy transitions. No native modules, no global env mutation.
use std::path::Path;
use std::process::Command;
use std::{env, fs};

use rizz_plugin::cache::{LayoutStatus, layout_status};
use rizz_plugin::{
    AudioPortLayout, CacheEntry, EntryStatus, FileKey, PluginDescriptor, PluginFormatId,
    PluginRegistry, ProbeOutcome, ScanCache, scan_with_cache,
};

const SYNTH: &str = "vst3:0123456789abcdef0123456789abcdef";

fn descriptor(path: &Path, id: &str) -> PluginDescriptor {
    let instrument = id == SYNTH;
    let mut features = vec![
        if instrument {
            "instrument"
        } else {
            "audio-effect"
        }
        .into(),
    ];
    if path.extension().unwrap() == "vst3" {
        features.push("vst3".into());
    }
    PluginDescriptor {
        format: PluginFormatId::Clap,
        id: id.into(),
        name: "Same name".into(),
        vendor: "Test".into(),
        version: "1".into(),
        path: path.into(),
        features,
        is_instrument: instrument,
        is_effect: !instrument,
        audio_ports: Some(AudioPortLayout {
            inputs: if instrument { vec![] } else { vec![2] },
            outputs: vec![2],
        }),
    }
}

fn success(path: &Path, plugins: Vec<PluginDescriptor>) -> CacheEntry {
    CacheEntry {
        key: FileKey::from_file(path).unwrap(),
        status: EntryStatus::Ok { plugins },
    }
}

#[test]
fn legacy_success_including_stereo_is_revisited_once_but_current_and_quarantine_are_skipped() {
    let root = env::temp_dir().join(format!("rizz-legacy-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let files = [
        "extra.clap",
        "poly.vst3",
        "simple.clap",
        "current.clap",
        "bad.clap",
    ]
    .map(|f| root.join(f));
    for file in &files {
        fs::write(file, b"data").unwrap();
    }
    let [key, poly, simple, current, bad] = &files;
    let mut extra = descriptor(key, "extra");
    extra.audio_ports.as_mut().unwrap().inputs.push(2);
    let mut synth = descriptor(poly, SYNTH);
    synth.audio_ports = None; // Previously ambiguous VST3 class result.
    let entries = [
        success(key, vec![extra]),
        success(poly, vec![synth]),
        success(simple, vec![descriptor(simple, "simple")]),
        CacheEntry {
            key: FileKey::from_file(bad).unwrap(),
            status: EntryStatus::Failed {
                reason: "timeout".into(),
                retry: false,
            },
        },
    ];
    let path = root.join("cache.json");
    let json = serde_json::json!({"format_version": 1, "entries": entries});
    let mut cache = ScanCache::from_json(&json.to_string(), &path).unwrap();
    // Simulate saving after a canceled worker updated only one entry.
    cache.upsert(success(current, vec![descriptor(current, "current")]));
    cache.save(&path).unwrap();
    let mut cache = ScanCache::load(&path).unwrap();
    let mut visited = Vec::new();
    scan_with_cache(
        &files,
        &mut cache,
        |p| {
            visited.push(p.to_owned());
            let mut d = descriptor(
                p,
                if p == poly {
                    SYNTH
                } else if p == simple {
                    "simple"
                } else {
                    "extra"
                },
            );
            d.audio_ports = None;
            d.features.push("rizz:unsupported:mandatory bus".into());
            ProbeOutcome::Ok(vec![d])
        },
        |_, _, _| {},
    );
    cache.save(&path).unwrap();
    let mut cache = ScanCache::load(&path).unwrap();
    let warm = scan_with_cache(&files, &mut cache, |_| panic!("not warm"), |_, _, _| {});
    fs::remove_dir_all(root).unwrap();
    assert_eq!(visited, files[..3]);
    assert_eq!((warm.cached, warm.failed, warm.plugins), (5, 1, 4));
    assert!(
        !cache
            .plugins()
            .find(|d| d.id == "simple")
            .unwrap()
            .is_supported_phase1()
    );
    assert_eq!(cache.entry_for_path(bad), Some(&entries[3]));
}

#[test]
fn released_cache_migrates_without_reauthorizing_quarantined_modules() {
    let root = env::temp_dir().join(format!("rizz-version-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let files = ["mixed.vst3", "quarantine.vst3", "mono.clap"].map(|f| root.join(f));
    for path in &files {
        fs::write(path, b"module").unwrap();
    }
    let [mixed, bad, mono] = &files;
    let mut synth = descriptor(mixed, SYNTH);
    synth.audio_ports = Some(AudioPortLayout {
        inputs: vec![2, 1],
        outputs: vec![2, 2],
    });
    let mut fx = descriptor(mixed, "vst3:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    fx.audio_ports.as_mut().unwrap().inputs.push(2);
    let entries = [
        success(mixed, vec![synth, fx]),
        CacheEntry {
            key: FileKey::from_file(bad).unwrap(),
            status: EntryStatus::Failed {
                reason: "timeout".into(),
                retry: false,
            },
        },
        success(mono, vec![descriptor(mono, "legacy")]),
    ];
    let read = |version| {
        let json = serde_json::json!({"format_version": version, "entries": entries});
        ScanCache::from_json(&json.to_string(), &root.join("cache.json")).unwrap()
    };
    let old = read(1);
    assert_eq!(old.format_version, 2);
    assert!(old.entry_for_path(mixed).is_none());
    let current = read(2);
    for cache in [&old, &current] {
        assert_eq!(cache.entry_for_path(bad), Some(&entries[1]));
        assert!(!cache.needs_probe(&entries[1].key));
        assert_eq!(cache.entry_for_path(mono), Some(&entries[2]));
    }
    if matches!(env::var("RIZZ_MAIN_ONLY").as_deref(), Ok("0" | "1")) {
        assert!(current.trusted_instrument(SYNTH).is_err());
    } else {
        assert!(current.trusted_instrument(SYNTH).is_ok());
        for d in current.plugins().take(2) {
            assert!(d.is_supported());
            assert_eq!(layout_status(d), LayoutStatus::MainOnly);
        }
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn policy_transition() {
    let Some(root) = env::var_os("RIZZ_P4_TEST_ROOT") else {
        let root = env::temp_dir().join(format!("rizz-policy-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for policy in ["0", "1", "true", "0", "1", "true"] {
            let status = Command::new(env::current_exe().unwrap())
                .args(["--exact", "policy_transition"])
                .env("RIZZ_MAIN_ONLY", policy)
                .env("RIZZ_P4_TEST_ROOT", &root)
                .status()
                .unwrap();
            if !status.success() {
                fs::remove_dir_all(root).unwrap();
                panic!("policy transition failed for {policy}");
            }
        }
        fs::remove_dir_all(root).unwrap();
        return;
    };
    let root = Path::new(&root);
    let mode = env::var("RIZZ_MAIN_ONLY").unwrap();
    let main = mode == "1";
    let files = [
        root.join("poly.vst3"),
        root.join("bad.clap"),
        root.join("negotiated.vst3"),
    ];
    let path = root.join("cache.json");
    let mut cache = ScanCache::load(&path).unwrap();
    let initial = !path.exists();
    if initial {
        for file in &files {
            fs::write(file, b"data").unwrap();
        }
    } else {
        assert!(cache.trusted_instrument(SYNTH).is_err());
        let mut registry = PluginRegistry::new();
        registry.load_from_cache(&cache);
        assert_eq!(registry.failed()[0].reason, "crash");
        assert_eq!(registry.plugins().len(), 3);
        if !main {
            // A main-only negotiation can produce untagged stereo. Its
            // previous verdict cannot permit strict use before revalidation.
            assert!(!registry.plugins()[2].is_supported_phase1());
        }
        assert!(matches!(
            layout_status(&registry.plugins()[1]),
            LayoutStatus::Unsupported(_)
        ));
        assert_ne!(
            registry.plugins()[1]
                .audio_ports
                .as_ref()
                .map(|p| &p.outputs[..]),
            Some(&[2][..])
        );
    }
    let scan = scan_with_cache(
        &files,
        &mut cache,
        |p| {
            if p == files[2] {
                return ProbeOutcome::Ok(vec![descriptor(
                    p,
                    "vst3:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                )]);
            }
            if p == files[1] {
                assert!(initial);
                return ProbeOutcome::Failed("crash".into());
            }
            let mut d = descriptor(p, SYNTH);
            if main {
                d.features.push("rizz:main-only".into());
            } else {
                d.audio_ports = None;
                d.features.push("rizz:unsupported:extra outputs".into());
            }
            ProbeOutcome::Ok(vec![
                descriptor(p, "vst3:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
                d,
            ])
        },
        |_, _, _| {},
    );
    assert_eq!(scan.probed, if initial { 3 } else { 2 });
    assert_eq!(
        layout_status(cache.plugins().nth(2).unwrap()),
        LayoutStatus::FullyRouted
    );
    assert_eq!(cache.trusted_instrument(SYNTH).is_ok(), main);
    if main {
        assert_eq!(
            layout_status(cache.plugins().nth(1).unwrap()),
            LayoutStatus::MainOnly
        );
    }
    cache.save(&path).unwrap();
    let mut warm = ScanCache::load(&path).unwrap();
    assert_eq!(
        scan_with_cache(&files, &mut warm, |_| panic!("repeat"), |_, _, _| {}).cached,
        3
    );
}

#[test]
fn file_failure_stays_quarantined_after_a_stale_success_is_reprobed() {
    let root = env::temp_dir().join(format!("rizz-retry-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let file = root.join("multi.clap");
    fs::write(&file, b"module").unwrap();
    let mut d = descriptor(&file, "multi");
    d.audio_ports.as_mut().unwrap().outputs.push(2);
    let json = serde_json::json!({"format_version": 1, "entries": [success(&file, vec![d])]});
    let path = root.join("cache.json");
    let mut cache = ScanCache::from_json(&json.to_string(), &path).unwrap();
    let files = std::slice::from_ref(&file);
    let result = scan_with_cache(
        files,
        &mut cache,
        |_| ProbeOutcome::Failed("timeout".into()),
        |_, _, _| {},
    );
    assert_eq!((result.probed, result.failed, result.plugins), (1, 1, 0));
    cache.save(&path).unwrap();
    let mut cache = ScanCache::load(&path).unwrap();
    assert_eq!(
        scan_with_cache(files, &mut cache, |_| panic!("quarantined"), |_, _, _| {}).cached,
        1
    );
    assert!(cache.mark_retry(&file));
    let result = scan_with_cache(
        files,
        &mut cache,
        |p| ProbeOutcome::Ok(vec![descriptor(p, "multi")]),
        |_, _, _| {},
    );
    assert_eq!((result.probed, result.failed, result.plugins), (1, 0, 1));
    fs::remove_file(&file).unwrap();
    scan_with_cache(&[], &mut cache, |_| unreachable!(), |_, _, _| {});
    assert_eq!(cache, ScanCache::new());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn explicit_class_failure_cannot_supply_an_effective_layout_in_a_successful_module() {
    let file = env::temp_dir().join(format!("rizz-failed-{}.vst3", std::process::id()));
    fs::write(&file, b"multiclass").unwrap();
    let mut d = descriptor(&file, SYNTH);
    d.features.push("rizz:probe-failed:query failed".into());
    let json = serde_json::json!({"format_version": 2, "entries": [success(&file, vec![d])]});
    let mut old = json.clone();
    old["format_version"] = 1.into();
    let migrated = ScanCache::from_json(&old.to_string(), &file).unwrap();
    assert!(migrated.plugins().next().is_none());
    assert!(migrated.needs_probe(&FileKey::from_file(&file).unwrap()));
    let cache = ScanCache::from_json(&json.to_string(), &file).unwrap();
    let d = cache.plugins().next().unwrap();
    assert_eq!(layout_status(d), LayoutStatus::ProbeFailed("query failed"));
    assert!(d.audio_ports.is_none());
    assert!(cache.trusted_instrument(SYNTH).is_err());
    // File scan succeeded, so class results are subject to revalidation.
    assert!(cache.needs_probe(&FileKey::from_file(&file).unwrap()));
    fs::remove_file(file).unwrap();
}

#[test]
fn startup_discovers_new_files_but_defers_policy_refresh_to_requested_worker_scan() {
    use rizz_plugin::{ChildScanner, ScanService, ScanServiceEvent};
    use std::time::{Duration, Instant};

    let root = env::temp_dir().join(format!("rizz-startup-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let file = root.join("key.clap");
    let new = root.join("new.clap");
    fs::write(&file, b"old").unwrap();
    fs::write(&new, b"new").unwrap();
    let mut d = descriptor(&file, "key");
    d.audio_ports.as_mut().unwrap().inputs.push(2);
    let json = serde_json::json!({"format_version": 1, "entries": [success(&file, vec![d])]});
    let path = root.join("cache.json");
    fs::write(&path, json.to_string()).unwrap();
    // No executable: every attempted probe lands in quarantine.
    for (startup, expected) in [(true, (1, 1, 1)), (false, (1, 2, 0)), (false, (0, 2, 0))] {
        let scanner = ChildScanner::new(root.join("missing"));
        let mut worker = ScanService::for_hosted_plugins(if startup {
            scanner.for_startup()
        } else {
            scanner
        })
        .with_cache_path(&path);
        worker
            .start(std::slice::from_ref(&root), ScanCache::load(&path).unwrap())
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(ScanServiceEvent::Finished {
                summary,
                cache_save_error,
                ..
            }) = worker.poll().pop()
            {
                assert_eq!(cache_save_error, None);
                assert_eq!((summary.probed, summary.failed, summary.plugins), expected);
                break;
            }
            assert!(worker.is_running() && Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fs::remove_dir_all(root).unwrap();
}
