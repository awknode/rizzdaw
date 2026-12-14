//! Real GUI executable + isolated profile (XDG_DATA_HOME on Linux, LOCALAPPDATA
//! on Windows) + native fixture.
#![cfg(any(target_os = "linux", windows))]

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use rizz_plugin::{CacheEntry, EntryStatus, FileKey, ScanCache};
use rizzdaw_cli::Staging;
use serde_json::json;

fn build_pulse(path: &Path) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(|dir| root.join(dir))
        .unwrap_or_else(|| root.join("target"))
        .join("instrument-print-test");
    let status = Command::new(env!("CARGO"))
        .current_dir(root)
        .args([
            "build",
            "--quiet",
            "-p",
            "rizz-test-plugin",
            "--features",
            "instrument",
            "--target-dir",
        ])
        .arg(&target)
        .status()
        .unwrap();
    assert!(status.success());
    let library = format!(
        "{}rizz_test_plugin{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    fs::copy(target.join("debug").join(library), path).unwrap();
}

#[cfg(any(windows, target_os = "linux"))]
#[path = "../../../crates/rizz-plugin-clap/tests/common/vst_fixture.rs"]
mod vst_fixture;

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn vst3_print_worker_checks_class_and_prints_automation() {
    use vst_fixture::{FX, SYNTH, fixture};
    let profile = Staging::new(&std::env::temp_dir()).unwrap();
    let root = profile.path().join("RizzDAW");
    let prints = root.join("Prints");
    fs::create_dir_all(&prints).unwrap();
    fs::create_dir_all(root.join("plugins")).unwrap();
    let path = fixture();
    let key = FileKey::from_file(path).unwrap();
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: key.clone(),
        status: EntryStatus::Ok {
            plugins: rizz_plugin_clap::scan_one(path).unwrap(),
        },
    });
    cache.save(&root.join("plugins/clap-cache.json")).unwrap();
    for selected in [FX, SYNTH] {
        let stage = Staging::new(&prints).unwrap();
        let job = json!([{"key":key,"id":selected,"notes":[[1,3,60,127]],"ticks":4,"bpm":120.0,"rate":48000},path.canonicalize().unwrap(),"Capture",[[0,2,0.25]]]);
        fs::write(
            stage.path().join("job.json"),
            serde_json::to_vec(&job).unwrap(),
        )
        .unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_rizzdaw"))
            .env("XDG_DATA_HOME", profile.path())
            .env("LOCALAPPDATA", profile.path())
            .arg(rizzdaw::instrument::CHILD)
            .arg(stage.path())
            .output()
            .unwrap();
        let printed = stage.path().join("audio.f32");
        if selected == FX {
            assert!(!output.status.success());
            assert!(!printed.exists());
            continue;
        }
        assert!(output.status.success(), "{output:?}");
        assert!(stage.path().join("state.out").is_file());
        let bytes = fs::read(printed).unwrap();
        assert_eq!(bytes.len(), 800);
        for (sample, value) in bytes.as_chunks::<4>().0.iter().enumerate() {
            assert_eq!(
                f32::from_le_bytes(*value),
                if sample < 50 { 0. } else { 0.25 }
            );
        }
    }
}

#[test]
fn child_prints_verified_notes_and_refuses_stale_or_mismatched_jobs() {
    let profile = Staging::new(&std::env::temp_dir()).unwrap();
    let root = profile.path().join("RizzDAW");
    let prints = root.join("Prints");
    fs::create_dir_all(&prints).unwrap();
    fs::create_dir_all(root.join("plugins")).unwrap();
    let plugin = root.join("test pulse.clap");
    build_pulse(&plugin);
    let key = FileKey::from_file(&plugin).unwrap();
    let plugins = rizz_plugin_clap::scan_one(&plugin).unwrap();
    let id = plugins[0].id.clone();
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: key.clone(),
        status: EntryStatus::Ok { plugins },
    });
    cache.save(&root.join("plugins/clap-cache.json")).unwrap();
    let request = |dir: &Path, selected: &str, canonical: &Path, extra: &[serde_json::Value]| {
        let mut job = json!([{"key": key,"id": selected,"notes":[[1,3,60,127]],"ticks":4,"bpm":120.0,"rate":48000},canonical]);
        job.as_array_mut().unwrap().extend_from_slice(extra);
        fs::write(dir.join("job.json"), serde_json::to_vec(&job).unwrap()).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_rizzdaw"));
        #[cfg(target_os = "linux")]
        child.env("XDG_DATA_HOME", profile.path());
        #[cfg(windows)]
        child.env("LOCALAPPDATA", profile.path());
        child
            .arg(rizzdaw::instrument::CHILD)
            .arg(dir)
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    let run = |dir: &Path, selected: &str, canonical: &Path| request(dir, selected, canonical, &[]);
    // The child compares the snapshot against its own canonicalized path.
    // On Windows canonicalize always produces a \\?\ verbatim path, so the
    // snapshot must be canonicalized too (on Linux the strings often match
    // either way, which is why the un-canonicalized form passed there).
    let plugin_canonical = plugin.canonicalize().unwrap();
    let stage = Staging::new(&prints).unwrap();
    assert!(run(stage.path(), &id, &plugin_canonical));
    let path = stage.path().join("audio.f32");
    let mut audio = [0u8; 105 * 8];
    assert_eq!(fs::metadata(&path).unwrap().len(), audio.len() as u64);
    File::open(&path).unwrap().read_exact(&mut audio).unwrap();
    for (i, pair) in audio.as_chunks::<8>().0.iter().enumerate() {
        let expected: f32 = match i {
            0..25 => 0.,
            25..100 => 1.,
            _ => 0.125,
        };
        assert_eq!(f32::from_le_bytes(pair[..4].try_into().unwrap()), expected);
        assert_eq!(f32::from_le_bytes(pair[4..].try_into().unwrap()), -expected);
    }
    // Even a repeat using the same staging location must not replace data.
    fs::write(&path, b"keep").unwrap();
    assert!(!run(stage.path(), &id, &plugin_canonical));
    assert_eq!(fs::metadata(path).unwrap().len(), 4);
    for (selected, snapshot) in [("wrong", &plugin_canonical), (id.as_str(), &root)] {
        let stage = Staging::new(&prints).unwrap();
        assert!(!run(stage.path(), selected, snapshot));
        assert!(!stage.path().join("audio.f32").exists());
    }
    let query = [json!({"Parameters":5}), json!([])];
    let restore = |dir: &Path| fs::write(dir.join("state.in"), b"RZP1\x40").unwrap();
    let lookup = Staging::new(&prints).unwrap();
    restore(lookup.path());
    assert!(request(lookup.path(), &id, &plugin_canonical, &query));
    let params: Vec<rizzdaw::instrument::Parameter> =
        serde_json::from_slice(&fs::read(lookup.path().join("parameters.json")).unwrap()).unwrap();
    assert_eq!(
        params,
        [rizzdaw::instrument::Parameter {
            id: 73,
            name: "Level".into(),
            min: 0.,
            max: 128.,
            current: 0.5,
        }]
    );
    assert!(!lookup.path().join("audio.f32").exists());
    assert!(!lookup.path().join("state.out").exists());

    let automated = Staging::new(&prints).unwrap();
    restore(automated.path());
    assert!(request(
        automated.path(),
        &id,
        &plugin_canonical,
        &[json!({"Restore":5}), json!([[3, 73, 0.25], [2, 73, 0.75]]),]
    ));
    assert_eq!(
        fs::read(automated.path().join("state.out")).unwrap(),
        b"RZP1\x20"
    );
    let printed = fs::read(automated.path().join("audio.f32")).unwrap();
    assert_eq!(printed.len(), 105 * 8);
    for (i, pair) in printed.as_chunks::<8>().0.iter().enumerate() {
        let expected: f32 = match i {
            0..25 => 0.,
            25..50 => 0.5,
            50..75 => 0.75,
            75..100 => 0.25,
            _ => 0.03125,
        };
        assert_eq!(f32::from_le_bytes(pair[..4].try_into().unwrap()), expected);
        assert_eq!(f32::from_le_bytes(pair[4..].try_into().unwrap()), -expected);
    }
    for bad in [
        json!([[1, 74, 0.5]]),
        json!([[4, 73, 0.]]),
        json!([[1, 73, 1.2]]),
    ] {
        let failed = Staging::new(&prints).unwrap();
        assert!(!request(
            failed.path(),
            &id,
            &plugin_canonical,
            &[json!("Capture"), bad]
        ));
        assert!(!failed.path().join("audio.f32").exists());
        assert!(!failed.path().join("state.out").exists());
    }
    File::options()
        .append(true)
        .open(&plugin)
        .unwrap()
        .write_all(b"changed")
        .unwrap();
    let stale = Staging::new(&prints).unwrap();
    assert!(!run(stale.path(), &id, &plugin_canonical));
    assert!(!stale.path().join("audio.f32").exists());
    let stale_lookup = Staging::new(&prints).unwrap();
    restore(stale_lookup.path());
    assert!(!request(
        stale_lookup.path(),
        &id,
        &plugin_canonical,
        &query
    ));
    assert!(!stale_lookup.path().join("parameters.json").exists());
}
