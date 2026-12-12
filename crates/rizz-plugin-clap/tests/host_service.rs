//! App-facing host-service integration tests (R-PLUG-01..04, R-PLUG-06).

mod common;

use std::time::{Duration, Instant};

use common::{Variant, plugin_path, temp_dir};
use rizz_core::plugin_api::PluginProcessor;
use rizz_plugin::{CacheEntry, ChildScanner, EntryStatus, FileKey, ScanCache, ScanProgress};
use rizz_plugin_clap::host_service::{
    PluginHostError, PluginHostEvent, PluginHostService, RemoveInstanceResult,
    RestartRequestResult, RestoreOutcome,
};
use rizz_plugin_clap::scan_one;
use rizz_test_plugin::{PARAM_GAIN, PLUGIN_ID};

fn cache_with_test_plugin() -> ScanCache {
    let path = plugin_path(Variant::Normal);
    let plugins = scan_one(&path).expect("scan test plugin");
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(&path).unwrap(),
        status: EntryStatus::Ok { plugins },
    });
    cache
}

fn service() -> PluginHostService {
    PluginHostService::new_with_clap(cache_with_test_plugin())
}

fn run_gain_processor(processor: &mut dyn PluginProcessor, input: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let mut left = vec![0.0; input.len()];
    let mut right = vec![0.0; input.len()];
    let inputs: [&[f32]; 2] = [input, input];
    let mut outputs: [&mut [f32]; 2] = [&mut left, &mut right];
    processor.process(&inputs, &mut outputs, input.len(), &[]);
    (left, right)
}

#[test]
fn checkout_activation_release_and_restart_lifecycle() {
    let mut service = service();
    let instance = service.instantiate(PLUGIN_ID).expect("instantiate");
    service.set_param(instance, PARAM_GAIN, 0.5).unwrap();
    assert!(service.generic_params(instance).unwrap().iter().any(|p| {
        p.info.id == PARAM_GAIN && p.value == Some(0.5) && p.normalized == Some(0.25)
    }));

    let device = service
        .processor_for_instance(instance, 48_000, 256)
        .expect("checkout");
    assert_eq!(device.latency_samples, 0);
    assert!(service.is_active(instance));
    assert!(matches!(
        service.processor_for_instance(instance, 48_000, 256),
        Err(PluginHostError::ProcessorBusy(id)) if id == instance
    ));

    let input: Vec<f32> = (0..256).map(|i| i as f32 / 512.0).collect();
    let mut processor = device.processor;
    let (left, right) = run_gain_processor(processor.as_mut(), &input);
    for (i, (&a, &b)) in left.iter().zip(&right).enumerate() {
        assert!((a - input[i] * 0.5).abs() <= 1e-6);
        assert!((b - input[i] * 0.5).abs() <= 1e-6);
    }

    assert_eq!(
        service.restart_instance(instance).unwrap(),
        RestartRequestResult::PendingRetirement
    );
    std::thread::spawn(move || drop(processor)).join().unwrap();
    let events = service.poll();
    assert!(
        events.contains(&PluginHostEvent::ProcessorReleased { instance }),
        "{events:?}"
    );
    assert!(
        events.contains(&PluginHostEvent::RestartReady { instance }),
        "{events:?}"
    );
    assert!(!service.is_active(instance));

    // The next checkout activates again at the requested configuration.
    let device = service
        .processor_for_instance(instance, 48_000, 256)
        .expect("reactivate");
    assert!(service.is_active(instance));
    drop(device.processor);
    let _ = service.poll();
    assert!(
        !service.is_active(instance),
        "retirement alone deactivates the instance before re-checkout"
    );
    assert_eq!(
        service.restart_instance(instance).unwrap(),
        RestartRequestResult::Ready
    );
    assert!(!service.is_active(instance));
}

#[test]
fn removal_waits_for_processor_retirement() {
    let mut service = service();
    let instance = service.instantiate(PLUGIN_ID).unwrap();
    let device = service
        .processor_for_instance(instance, 48_000, 256)
        .unwrap();
    assert_eq!(
        service.remove_instance(instance),
        RemoveInstanceResult::PendingRetirement
    );
    std::thread::spawn(move || drop(device.processor))
        .join()
        .unwrap();
    let events = service.poll();
    assert!(
        events.contains(&PluginHostEvent::ProcessorReleased { instance }),
        "{events:?}"
    );
    assert!(
        events.contains(&PluginHostEvent::InstanceRemoved { instance }),
        "{events:?}"
    );
    assert_eq!(
        service.remove_instance(instance),
        RemoveInstanceResult::NotFound
    );
}

#[test]
fn generic_normalized_parameters_and_missing_placeholders() {
    let mut service = service();
    let instance = service.instantiate(PLUGIN_ID).unwrap();
    service
        .set_param_normalized(instance, PARAM_GAIN, 0.75)
        .unwrap();
    let gain = service
        .generic_params(instance)
        .unwrap()
        .into_iter()
        .find(|p| p.info.id == PARAM_GAIN)
        .unwrap();
    assert_eq!(gain.value, Some(1.5));
    assert_eq!(gain.normalized, Some(0.75));
    assert!(gain.is_editable());
    assert_eq!(gain.value_text.as_deref(), Some("1.500 x"));

    let missing_id = rizz_core::PluginInstanceId::new();
    let outcome = service.restore_instance(
        "com.example.not-installed",
        "Not Installed",
        missing_id,
        Some(b"opaque-state"),
    );
    assert!(matches!(outcome, RestoreOutcome::Missing(_)), "{outcome:?}");
    assert!(service.is_missing(missing_id));
    assert_eq!(
        service.instance_name(missing_id).as_deref(),
        Some("Not Installed")
    );
    assert_eq!(
        service.capture_state(missing_id).unwrap(),
        Some(b"opaque-state".to_vec())
    );
    assert!(matches!(
        service.processor_for_instance(missing_id, 48_000, 256),
        Err(PluginHostError::MissingPlugin { .. })
    ));
    assert_eq!(
        service.remove_instance(missing_id),
        RemoveInstanceResult::Removed
    );
}

fn helper() -> ChildScanner {
    ChildScanner::new(env!("CARGO_BIN_EXE_rizz-scan-helper"))
}

#[test]
fn scan_service_scans_in_worker_and_isolates_crashes() {
    let built_good = plugin_path(Variant::Normal);
    let built_bad = plugin_path(Variant::CrashOnScan);
    let folder = temp_dir("host-scan-input");
    let good = folder.join("good.clap");
    let bad = folder.join("bad.clap");
    std::fs::copy(&built_good, &good).unwrap();
    std::fs::copy(&built_bad, &bad).unwrap();

    let dir = temp_dir("host-scan");
    let cache_file = dir.join("clap-cache.json");
    let mut service = PluginHostService::new_with_clap(ScanCache::new());
    service.configure_scanning(helper(), rizz_plugin::SearchPaths::default(), &cache_file);
    service
        .start_scan_in_roots(std::slice::from_ref(&folder))
        .expect("start scan");
    assert!(service.scan_running());

    let deadline = Instant::now() + Duration::from_secs(15);
    let mut finished = None;
    let mut saw_progress = false;
    while Instant::now() < deadline {
        for event in service.poll() {
            match event {
                PluginHostEvent::ScanProgress(ScanProgress { .. }) => saw_progress = true,
                PluginHostEvent::ScanFinished {
                    summary,
                    canceled,
                    cache_save_error,
                } => finished = Some((summary, canceled, cache_save_error)),
                PluginHostEvent::ScanWorkerLost => panic!("scan worker lost"),
                _ => {}
            }
        }
        if finished.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let (summary, canceled, cache_save_error) = finished.expect("scan finished");
    assert!(!canceled);
    assert_eq!(cache_save_error, None);
    assert!(saw_progress || summary.probed > 0);
    assert_eq!(summary.plugins, 1, "{summary:?}");
    assert_eq!(summary.failed, 1, "{summary:?}");
    assert!(cache_file.exists(), "worker saved the cache");

    assert!(
        service
            .registry()
            .find(rizz_core::plugin_api::PluginFormatId::Clap, PLUGIN_ID)
            .is_some()
    );
    let bad_entry = service
        .cache()
        .entry_for_path(&bad)
        .expect("bad cache entry");
    assert!(bad_entry.is_failed());
    assert_eq!(service.registry().failed().len(), 1);

    // Failed files are remembered but can be marked for a later retry.
    assert!(service.retry_failed(&bad));
    assert!(matches!(
        &service.cache().entry_for_path(&bad).unwrap().status,
        EntryStatus::Failed { retry: true, .. }
    ));
    assert_eq!(service.registry().failed().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
