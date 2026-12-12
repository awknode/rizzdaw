//! Scanning tests (R-PLUG-01, R-PLUG-02 layout probing).

mod common;

use common::{Variant, plugin_path, temp_dir};
use rizz_core::plugin_api::{AudioPortLayout, PluginFormat, PluginFormatId};
use rizz_plugin::cache::{EntryStatus, ScanCache};
use rizz_plugin::{ChildScanner, ProbeOutcome, find_plugin_files, scan_with_cache};
use rizz_plugin_clap::{ClapFormat, scan_one};
use rizz_test_plugin::{PLUGIN_ID, PLUGIN_NAME, PLUGIN_VENDOR};

#[global_allocator]
static ALLOC: common::alloc_guard::CountingAlloc = common::alloc_guard::CountingAlloc;

fn helper() -> ChildScanner {
    ChildScanner::new(env!("CARGO_BIN_EXE_rizz-scan-helper"))
}

#[test]
fn scan_one_finds_the_test_plugin() {
    let path = plugin_path(Variant::Normal);
    let plugins = scan_one(&path).expect("scan");
    assert_eq!(plugins.len(), 1);
    let d = &plugins[0];
    assert_eq!(d.format, PluginFormatId::Clap);
    assert_eq!(d.id, PLUGIN_ID);
    assert_eq!(d.name, PLUGIN_NAME);
    assert_eq!(d.vendor, PLUGIN_VENDOR);
    assert_eq!(d.path, path);
    assert!(d.features.iter().any(|f| f == "audio-effect"));
    assert!(d.is_effect);
    assert!(!d.is_instrument);
    assert_eq!(
        d.audio_ports,
        Some(AudioPortLayout {
            inputs: vec![2],
            outputs: vec![2]
        })
    );
    assert!(d.is_supported_phase1());
}

#[test]
fn scan_one_rejects_non_plugins() {
    let dir = temp_dir("bogus");
    let bogus = dir.join("bogus.clap");
    std::fs::write(&bogus, b"not a dll").unwrap();
    assert!(scan_one(&bogus).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn format_scan_searches_folders_recursively() {
    let path = plugin_path(Variant::Normal);
    let folder = path.parent().unwrap().to_path_buf();
    let found = ClapFormat::new().scan(std::slice::from_ref(&folder));
    assert!(found.iter().any(|d| d.id == PLUGIN_ID));
    assert!(find_plugin_files(&[folder], "clap").contains(&path));
}

#[test]
fn child_scan_finds_the_test_plugin() {
    let path = plugin_path(Variant::Normal);
    match helper().probe(&path) {
        ProbeOutcome::Ok(plugins) => {
            assert_eq!(plugins.len(), 1);
            assert_eq!(plugins[0].id, PLUGIN_ID);
            assert!(plugins[0].is_supported_phase1());
        }
        ProbeOutcome::Failed(r) => panic!("child scan failed: {r}"),
    }
}

#[test]
fn crash_on_scan_is_isolated_and_marked_failed() {
    let good = plugin_path(Variant::Normal);
    let bad = plugin_path(Variant::CrashOnScan);

    // The crash happens in the child; this process survives and records it.
    let outcome = helper().probe(&bad);
    let ProbeOutcome::Failed(reason) = &outcome else {
        panic!("expected a failure, got {outcome:?}");
    };
    assert!(reason.starts_with("crashed"), "{reason}");

    // A full cached pass: the good file is listed, the bad one is failed and
    // skipped on the next pass until retried.
    let files = vec![good.clone(), bad.clone()];
    let mut cache = ScanCache::new();
    let scanner = helper();
    let s1 = scan_with_cache(&files, &mut cache, |p| scanner.probe(p), |_, _, _| {});
    assert_eq!((s1.probed, s1.failed, s1.plugins), (2, 1, 1));
    let entry = cache.entry_for_path(&bad).unwrap();
    assert!(matches!(
        &entry.status,
        EntryStatus::Failed { reason, retry: false } if reason.starts_with("crashed")
    ));
    let s2 = scan_with_cache(&files, &mut cache, |p| scanner.probe(p), |_, _, _| {});
    assert_eq!((s2.probed, s2.cached), (0, 2));

    // The cache survives a save/load round trip.
    let dir = temp_dir("cache");
    let cache_file = dir.join("clap-cache.json");
    cache.save(&cache_file).unwrap();
    let loaded = ScanCache::load(&cache_file).unwrap();
    assert_eq!(loaded, cache);
    assert_eq!(loaded.plugins().next().unwrap().id, PLUGIN_ID);
    let _ = std::fs::remove_dir_all(&dir);
}
