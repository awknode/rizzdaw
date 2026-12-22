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
fn keyed_clap_requires_current_production_probe_and_explicit_opt_in() {
    let Some(root) = env::var_os("RIZZ_KEY_CACHE_TEST_ROOT") else {
        let root = env::temp_dir().join(format!("rizz-key-cache-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for (key, main) in [
            (Some("1"), None),
            (None, None),
            (Some("true"), None),
            (Some("1"), Some("0")),
            (Some("1"), Some("1")),
            (Some("1"), Some("true")),
        ] {
            let mut child = Command::new(env::current_exe().unwrap());
            child
                .args([
                    "--exact",
                    "keyed_clap_requires_current_production_probe_and_explicit_opt_in",
                ])
                .env("RIZZ_KEY_CACHE_TEST_ROOT", &root)
                .env_remove("RIZZ_CLAP_KEY")
                .env_remove("RIZZ_MAIN_ONLY");
            if let Some(value) = key {
                child.env("RIZZ_CLAP_KEY", value);
            }
            if let Some(value) = main {
                child.env("RIZZ_MAIN_ONLY", value);
            }
            assert!(child.status().unwrap().success());
        }
        fs::remove_dir_all(root).unwrap();
        return;
    };
    let root = Path::new(&root);
    let path = root.join("effect.clap");
    let vst = root.join("other.vst3");
    fs::write(&path, b"metadata only").unwrap();
    fs::write(&vst, b"metadata only").unwrap();
    let allowed =
        env::var("RIZZ_CLAP_KEY").as_deref() == Ok("1") && env::var_os("RIZZ_MAIN_ONLY").is_none();
    let mut d = descriptor(&path, "org.example.compressor");
    d.features.push("rizz:clap-key".into());
    for width in [1, 2] {
        d.audio_ports.as_mut().unwrap().inputs = vec![2, width];
        let entry = success(&path, vec![d.clone()]);
        let mut unstamped = ScanCache::new();
        unstamped.entries.push(entry.clone());
        assert!(unstamped.plugins().next().is_none());
        let mut cache = ScanCache::new();
        cache.upsert(entry.clone());
        assert_eq!(cache.plugins().next().unwrap().is_supported(), allowed);
        for generation in [None, Some(3), Some(4), Some(5), Some(6)] {
            let mut json = serde_json::json!({"format_version": 2, "entries": [entry]});
            if let Some(generation) = generation {
                json["probe_generations"][path.to_str().unwrap()] = generation.into();
            }
            let cache = ScanCache::from_json(&json.to_string(), &path).unwrap();
            let projected = cache.plugins().next().unwrap();
            let current = allowed && generation == Some(5);
            assert_eq!(projected.is_supported(), current);
            assert!(!projected.is_supported_phase1());
            assert_eq!(
                layout_status(projected) == LayoutStatus::FullyRouted,
                current
            );
            assert_eq!(cache.needs_probe(&entry.key), !current);
            if current {
                assert_eq!(projected, &d);
                let mut legacy = json.clone();
                legacy["format_version"] = 1.into();
                let legacy = ScanCache::from_json(&legacy.to_string(), &path).unwrap();
                assert!(!legacy.plugins().next().unwrap().is_supported());
                assert!(legacy.needs_probe(&entry.key));
            } else {
                assert!(projected.audio_ports.is_none());
                assert!(!projected.features.iter().any(|tag| tag == "rizz:clap-key"));
            }
        }
    }
    if !allowed {
        return;
    }
    // An older production scanner had to reject even a valid mono key.
    // Revisit that verdict once, without repeatedly retrying a genuine denial.
    let mut denied = descriptor(&path, "org.example.extra");
    denied.audio_ports = Some(AudioPortLayout::default());
    denied
        .features
        .push("rizz:unsupported:CLAP layout: Extra(Input, 1)".into());
    let old = success(&path, vec![denied]);
    let mut json = serde_json::json!({"format_version": 2, "entries": [old]});
    json["probe_generations"][path.to_str().unwrap()] = 5.into();
    let mut cache = ScanCache::from_json(&json.to_string(), &path).unwrap();
    assert!(cache.needs_probe(&old.key));
    cache.upsert(old.clone());
    let warm = ScanCache::from_json(&serde_json::to_string(&cache).unwrap(), &path).unwrap();
    assert!(!warm.needs_probe(&old.key));
    assert!(!warm.plugins().next().unwrap().is_supported());

    let rejected = |bad: PluginDescriptor| {
        let entry = success(&bad.path, vec![bad.clone()]);
        let mut cache = ScanCache::new();
        cache.upsert(entry.clone());
        let projected = cache.plugins().next().unwrap();
        assert!(!projected.is_supported(), "{bad:?}");
        assert!(projected.audio_ports.is_none());
        assert!(cache.needs_probe(&entry.key));
    };
    for tag in [
        "rizz:main-only",
        "rizz:clap-key",
        "rizz:unsupported:bad",
        "rizz:probe-failed:bad",
        "instrument",
    ] {
        let mut bad = d.clone();
        bad.features.push(tag.into());
        rejected(bad);
    }
    for tag in [
        "RIZZ:CLAP-KEY",
        "rizz:clap-key:2",
        "rizz:clap-key ",
        "no-tag",
    ] {
        let mut bad = d.clone();
        bad.features[1] = tag.into();
        rejected(bad);
    }
    for inputs in [vec![2], vec![2, 0], vec![2, 3], vec![2, 1, 1], vec![1, 2]] {
        let mut bad = d.clone();
        bad.audio_ports.as_mut().unwrap().inputs = inputs;
        rejected(bad);
    }
    let mut bad = d.clone();
    bad.audio_ports.as_mut().unwrap().outputs.push(2);
    rejected(bad);
    let mut bad = d.clone();
    bad.features.remove(0);
    rejected(bad);
    let mut bad = d.clone();
    bad.id.clear();
    rejected(bad);
    d.is_instrument = true;
    rejected(d);
    let mut other = descriptor(&vst, "vst3:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    other.audio_ports.as_mut().unwrap().inputs.push(1);
    let entry = success(&vst, vec![other.clone()]);
    let mut json = serde_json::json!({"format_version": 2, "entries": [entry]});
    json["probe_generations"][vst.to_str().unwrap()] = 5.into();
    let cache = ScanCache::from_json(&json.to_string(), &vst).unwrap();
    assert!(!cache.needs_probe(&entry.key));
    assert_eq!(cache.plugins().next(), Some(&other));
    other.features.push("rizz:clap-key".into());
    rejected(other);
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
