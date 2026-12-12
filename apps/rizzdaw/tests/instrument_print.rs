//! Real GUI executable + isolated profile (XDG_DATA_HOME) + native fixture.
#![cfg(target_os = "linux")]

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
    fs::copy(target.join("debug/librizz_test_plugin.so"), path).unwrap();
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
    let run = |dir: &Path, selected: &str, canonical: &Path| {
        let job = json!([{"key": key,"id": selected,"notes":[[1,3,60,127]],"ticks":4,"bpm":120.0,"rate":48000},canonical]);
        fs::write(dir.join("job.json"), serde_json::to_vec(&job).unwrap()).unwrap();
        Command::new(env!("CARGO_BIN_EXE_rizzdaw"))
            .env("XDG_DATA_HOME", profile.path())
            .arg(rizzdaw::instrument::CHILD)
            .arg(dir)
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    let stage = Staging::new(&prints).unwrap();
    assert!(run(stage.path(), &id, &plugin));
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
    assert!(!run(stage.path(), &id, &plugin));
    assert_eq!(fs::metadata(path).unwrap().len(), 4);
    for (selected, snapshot) in [("wrong", &plugin), (id.as_str(), &root)] {
        let stage = Staging::new(&prints).unwrap();
        assert!(!run(stage.path(), selected, snapshot));
        assert!(!stage.path().join("audio.f32").exists());
    }
    File::options()
        .append(true)
        .open(&plugin)
        .unwrap()
        .write_all(b"changed")
        .unwrap();
    let stale = Staging::new(&prints).unwrap();
    assert!(!run(stale.path(), &id, &plugin));
    assert!(!stale.path().join("audio.f32").exists());
}
