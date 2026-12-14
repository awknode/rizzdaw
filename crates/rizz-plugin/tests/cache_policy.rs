//! Control-side policy transitions. No native modules, no global env mutation.
use std::path::Path;
use std::process::Command;
use std::{env, fs};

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
fn legacy_success_is_revisited_once_without_reprobing_stereo_or_quarantine() {
    let root = env::temp_dir().join(format!("rizz-legacy-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let files = ["extra.clap", "poly.vst3", "simple.clap", "bad.clap"].map(|f| root.join(f));
    for file in &files {
        fs::write(file, b"data").unwrap();
    }
    let [key, poly, simple, bad] = &files;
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
    let mut visited = Vec::new();
    scan_with_cache(
        &files,
        &mut cache,
        |p| {
            visited.push(p.to_owned());
            let mut d = descriptor(p, if p == poly { SYNTH } else { "extra" });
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
    assert_eq!(visited, files[..2]);
    assert_eq!((warm.cached, warm.failed, warm.plugins), (4, 1, 3));
    assert_eq!(cache.entry_for_path(bad), Some(&entries[3]));
}

#[test]
fn policy_transition() {
    let Some(root) = env::var_os("RIZZ_P4_TEST_ROOT") else {
        let root = env::temp_dir().join(format!("rizz-policy-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for policy in ["0", "1", "true"] {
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
    let files = [root.join("poly.vst3"), root.join("bad.clap")];
    let path = root.join("cache.json");
    let mut cache = ScanCache::load(&path).unwrap();
    if mode == "0" {
        for file in &files {
            fs::write(file, b"data").unwrap();
        }
    } else {
        assert!(cache.trusted_instrument(SYNTH).is_err());
        let mut registry = PluginRegistry::new();
        registry.load_from_cache(&cache);
        assert_eq!(registry.failed()[0].reason, "crash");
        assert_eq!(registry.plugins().len(), 2);
        assert!(registry.plugins()[0].is_supported_phase1());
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
            if p == files[1] {
                assert_eq!(mode, "0");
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
    assert_eq!(scan.probed, if mode == "0" { 2 } else { 1 });
    assert_eq!(cache.trusted_instrument(SYNTH).is_ok(), main);
    cache.save(&path).unwrap();
    let mut warm = ScanCache::load(&path).unwrap();
    assert_eq!(
        scan_with_cache(&files, &mut warm, |_| panic!("repeat"), |_, _, _| {}).cached,
        2
    );
}
