//! App-facing host-service integration tests (R-PLUG-01..04, R-PLUG-06).

mod common;
#[cfg(any(windows, target_os = "linux"))]
#[path = "common/vst_fixture.rs"]
mod vst_fixture;

use std::time::{Duration, Instant};

use common::{Variant, plugin_path, temp_dir};
use rizz_core::PluginInstanceId;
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
    cache_with_path(&path)
}

fn cache_with_path(path: &std::path::Path) -> ScanCache {
    let plugins = scan_one(path).expect("scan test plugin");
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(path).unwrap(),
        status: EntryStatus::Ok { plugins },
    });
    cache
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires Xvfb and xwininfo"]
fn native_editor_lifecycle() {
    use rizz_core::plugin_api::RawEditorParent;
    use std::process::Command;
    // Isolate each mode in a subprocess: no process-wide environment writes
    // or shared Xlib state between parallel tests.
    let Some(path) = std::env::var_os("RIZZ_TEST_PLUGIN_PATH") else {
        let _desktop = rizz_test_plugin::TestDisplay::open().expect("run with xvfb-run");
        let path = plugin_path(Variant::Normal);
        for mode in ["both", "embedded", "retry", "fail-show", "none", "headless"] {
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            cmd.args(["--ignored", "--exact", "native_editor_lifecycle"])
                .env("RIZZ_TEST_PLUGIN_PATH", &path)
                .env("RIZZ_TEST_PLUGIN_EDITOR", mode)
                .env_remove("WAYLAND_DISPLAY")
                .env_remove("WAYLAND_SOCKET");
            if mode == "headless" {
                cmd.env_remove("DISPLAY");
            }
            assert!(cmd.status().unwrap().success(), "editor mode: {mode}");
        }
        return;
    };
    let tree = || {
        let out = Command::new("xwininfo")
            .args(["-root", "-tree"])
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let mode = std::env::var("RIZZ_TEST_PLUGIN_EDITOR").unwrap();
    let mut host = PluginHostService::new_with_clap(cache_with_path(path.as_ref()));
    let id = host.instantiate(PLUGIN_ID).unwrap();
    let title = "T36 editor test";
    let windows_parent = RawEditorParent::Win32 {
        hwnd: std::num::NonZeroIsize::new(1).unwrap(),
    };
    assert!(host.open_editor(id, title, Some(windows_parent)).is_err());
    assert!(!host.is_editor_open(id));
    let supported = !matches!(mode.as_str(), "none" | "headless");
    assert_eq!(host.has_editor(id), supported);
    if !supported || mode == "fail-show" {
        assert!(host.open_editor(id, title, None).is_err());
        assert!(!host.is_editor_open(id));
        assert!(!host.generic_params(id).unwrap().is_empty());
        if mode != "headless" {
            assert!(!tree().contains(title));
        }
        return;
    }
    let check_closed = || {
        let t = tree();
        assert!(
            !t.contains(title) && !t.contains("RizzDAW test child"),
            "{t}"
        );
    };
    host.open_editor(id, title, None).unwrap();
    host.open_editor(id, title, None).unwrap();
    let t = tree();
    assert_eq!(t.matches(title).count(), 1, "{t}");
    assert_eq!(t.contains("RizzDAW test child"), mode != "both", "{t}");
    let line = t.lines().find(|l| l.contains(title)).unwrap();
    assert!(
        line.contains(rizz_test_plugin::PLUGIN_NAME) && line.contains("320x120"),
        "{line}"
    );
    let xid = line
        .split_whitespace()
        .next()
        .unwrap()
        .trim_start_matches("0x");
    rizz_test_plugin::TestDisplay::open()
        .unwrap()
        .request_close(std::ffi::c_ulong::from_str_radix(xid, 16).unwrap());
    assert!(
        host.poll()
            .iter()
            .any(|e| matches!(e, PluginHostEvent::EditorClosed { instance } if *instance == id))
    );
    assert!(!host.is_editor_open(id));
    check_closed();
    host.open_editor(id, title, None).unwrap();
    host.close_editor(id);
    check_closed();
    host.open_editor(id, title, None).unwrap();
    assert_eq!(host.remove_instance(id), RemoveInstanceResult::Removed);
    check_closed();
    let id = host.instantiate(PLUGIN_ID).unwrap();
    host.open_editor(id, title, None).unwrap();
    drop(host);
    check_closed();
}

fn service() -> PluginHostService {
    PluginHostService::new_with_clap(cache_with_test_plugin())
}

const PULSE: &str = "org.rizzdaw.test-pulse";

#[test]
fn current_effect_restores_without_consent_but_instrument_needs_its_own_approval() {
    let mut host = service();
    let id = host.instantiate(PLUGIN_ID).unwrap();
    host.set_param(id, PARAM_GAIN, 0.375).unwrap();
    let state = host.capture_state(id).unwrap().unwrap();
    host.remove_instance(id);
    assert_eq!(
        host.restore_instance(PLUGIN_ID, "Gain", id, Some(&state)),
        RestoreOutcome::Restored
    );
    assert_eq!(host.capture_state(id).unwrap().unwrap(), state);
    assert!(!host.is_instrument(id));

    let mut host =
        PluginHostService::new_with_clap(cache_with_path(&plugin_path(Variant::Instrument)));
    host.authorize_instrument(id, PULSE).unwrap();
    assert!(host.instantiate(PULSE).is_err());
    assert_eq!(
        host.restore_instance(PULSE, "Pulse", id, Some(b"RZP1\x40")),
        RestoreOutcome::Restored
    );
    assert!(host.is_instrument(id));
    host.remove_instance(id);
    host.clear_instrument_authorizations();
    assert!(host.instantiate_with_id(PULSE, id).is_err());
}

#[test]
fn replaced_clap_effect_is_refused_before_native_load() {
    let dir = temp_dir("replaced-effect");
    let path = dir.join("gain.clap");
    std::fs::copy(plugin_path(Variant::Normal), &path).unwrap();
    // Use the child so the original module is not mapped in this process.
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(&path).unwrap(),
        status: helper().probe(&path).into_status(),
    });
    assert_eq!(cache.plugins().next().unwrap().id, PLUGIN_ID);
    let mut host = PluginHostService::new_with_clap(cache);
    std::fs::copy(plugin_path(Variant::Instrument), &path).unwrap();
    assert!(!host.cache().entries[0].is_current());
    let id = PluginInstanceId::new();
    let bytes = b"saved gain";
    let outcome = host.restore_instance(PLUGIN_ID, "Gain", id, Some(bytes));
    std::fs::remove_dir_all(dir).unwrap();
    // A factory lookup would instead fail with NotFound (different class ID).
    assert!(
        matches!(&outcome, RestoreOutcome::Missing(m) if m.contains("stale")),
        "{outcome:?}"
    );
    assert_eq!(
        host.capture_state(id).unwrap().as_deref(),
        Some(bytes.as_slice())
    );
}

#[test]
fn current_clap_instrument_mislabeled_as_effect_never_receives_project_state() {
    let mut cache = cache_with_path(&plugin_path(Variant::Instrument));
    // Simulate matching file metadata but a stale role for this same ID.
    let mut effect = cache_with_test_plugin().plugins().next().unwrap().clone();
    effect.id = PULSE.into();
    effect.path.clone_from(&cache.entries[0].key.path);
    cache.entries[0].status = EntryStatus::Ok {
        plugins: vec![effect],
    };
    assert!(cache.entries[0].is_current());
    let mut host = PluginHostService::new_with_clap(cache);
    for bytes in [b"RZP1\x40".as_slice(), b"invalid"] {
        let id = PluginInstanceId::new();
        let outcome = host.restore_instance(PULSE, "Effect", id, Some(bytes));
        // The real instrument would accept the first blob and reject the second
        // as StateError. Neither may reach state loading.
        assert!(matches!(outcome, RestoreOutcome::Missing(_)), "{outcome:?}");
        assert!(host.is_missing(id));
        assert_eq!(host.capture_state(id).unwrap().as_deref(), Some(bytes));
    }
    assert!(host.instantiate(PULSE).is_err());
}

#[test]
fn clap_effect_requires_unique_matching_scan_provenance() {
    let mut cache = cache_with_test_plugin();
    let desc = cache.plugins().next().unwrap().clone();
    let mut host = PluginHostService::new_with_clap(ScanCache::new());
    host.registry_mut().set_plugins(vec![desc]);
    assert!(host.instantiate(PLUGIN_ID).is_err());

    cache.entries.push(cache.entries[0].clone());
    host.adopt_cache(cache);
    assert!(host.instantiate(PLUGIN_ID).is_err());
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn current_vst3_instrument_mislabeled_as_effect_never_receives_project_state() {
    use vst_fixture::{FX, SYNTH, fixture};

    let mut cache = cache_with_path(fixture());
    let mut trusted = PluginHostService::new_with_clap(cache.clone());
    let id = PluginInstanceId::new();
    trusted.authorize_instrument(id, SYNTH).unwrap();
    trusted.instantiate_with_id(SYNTH, id).unwrap();
    let state = trusted.capture_state(id).unwrap().unwrap();
    drop(trusted);
    let mut effect = cache.plugins().find(|d| d.id == FX).unwrap().clone();
    effect.id = SYNTH.into();
    cache.entries[0].status = EntryStatus::Ok {
        plugins: vec![effect],
    };
    assert!(cache.entries[0].is_current());
    let mut host = PluginHostService::new_with_clap(cache);
    let id = PluginInstanceId::new();
    let outcome = host.restore_instance(SYNTH, "Effect", id, Some(&state));
    assert!(matches!(outcome, RestoreOutcome::Missing(_)), "{outcome:?}");
    assert_eq!(host.capture_state(id).unwrap(), Some(state));
    assert!(host.instantiate(SYNTH).is_err());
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
fn capture_waits_for_successful_processing_including_fifo_overflow() {
    let mut host = service();
    let id = host.instantiate(PLUGIN_ID).unwrap();
    let mut dev = host.processor_for_instance(id, 48_000, 1).unwrap();
    let pending = || {
        assert!(
            host.capture_state(id)
                .unwrap_err()
                .to_string()
                .contains("pending")
        )
    };
    host.set_param(id, PARAM_GAIN, 0.5).unwrap();
    pending();
    assert_eq!(run_gain_processor(dev.processor.as_mut(), &[1.0]).0, [0.5]);
    let blob = host.capture_state(id).unwrap().unwrap();
    assert_eq!(rizz_test_plugin::decode_state(&blob).unwrap().gain, 0.5);
    // 512 + 512 in the 1024-slot queue, plus one beyond its capacity.
    // The preceding call also makes the following reads wrap the FIFO.
    for gain in [0.25, 0.75] {
        for _ in 0..512 {
            host.set_param(id, PARAM_GAIN, gain).unwrap();
        }
    }
    host.set_param(id, PARAM_GAIN, 1.25).unwrap();
    for gain in [0.25, 0.75, 1.25] {
        pending();
        assert_eq!(run_gain_processor(dev.processor.as_mut(), &[1.0]).0, [gain]);
    }
    let blob = host.capture_state(id).unwrap().unwrap();
    drop(dev);
    host.poll();
    let mut fresh = service();
    assert_eq!(
        fresh.restore_instance(PLUGIN_ID, "Gain", id, Some(&blob)),
        RestoreOutcome::Restored
    );
    let mut reopened = fresh.processor_for_instance(id, 48_000, 1).unwrap();
    assert_eq!(
        run_gain_processor(reopened.processor.as_mut(), &[1.0]).0,
        [1.25]
    );
    drop(reopened);
    fresh.poll();
}

fn disabled_document(id: rizz_core::PluginInstanceId, bytes: &[u8]) -> rizz_core::Document {
    use rizz_core::document::{Blob, DeviceKind, DeviceSlot, Document, MasterBus, ProjectMeta};
    use std::sync::Arc;
    let slot = DeviceSlot::new(
        rizz_core::DeviceId::new(),
        DeviceKind::Clap {
            plugin_id: PLUGIN_ID.into(),
            plugin_name: "Gain".into(),
            instance: id,
            state: Some(Blob::new(bytes.to_vec())),
        },
    )
    .with_enabled(false);
    Document::new(ProjectMeta::new(
        rizz_core::ProjectId::new(),
        "Test",
        "2026-12-12T00:00:00Z",
        "test",
    ))
    .with_master(Arc::new(
        MasterBus::new().with_devices(vec![Arc::new(slot)]),
    ))
}

#[test]
fn bypassed_capture_preserves_slot_and_restart_flushes_unprocessed_edits() {
    let mut host = service();
    let id = host.instantiate(PLUGIN_ID).unwrap();
    let doc = disabled_document(id, &host.capture_state(id).unwrap().unwrap());
    let dev = host.processor_for_instance(id, 48_000, 1).unwrap();
    // A bypassed processor is held by the graph but never called.
    host.set_param(id, PARAM_GAIN, 0.25).unwrap();
    for _ in 0..3 {
        host.poll();
        let capture = host.capture_states_into_document(&doc);
        assert_eq!(capture.failures.len(), 1);
        assert!(capture.failures[0].error.contains("pending"));
        assert_eq!(capture.document.master().devices(), doc.master().devices());
    }
    assert_eq!(
        host.restart_instance(id).unwrap(),
        RestartRequestResult::PendingRetirement
    );
    // The gain stays in the ring; the final latency change is in overflow.
    for _ in 0..1024 {
        host.set_param(id, rizz_test_plugin::PARAM_LATENCY, 64.0)
            .unwrap();
    }
    host.set_param(id, rizz_test_plugin::PARAM_LATENCY, 128.0)
        .unwrap();
    assert!(host.capture_state(id).is_err());
    drop(dev);
    host.poll();
    let state = rizz_test_plugin::decode_state(&host.capture_state(id).unwrap().unwrap()).unwrap();
    assert_eq!((state.gain, state.latency), (0.25, 128));
    assert!(host.capture_states_into_document(&doc).failures.is_empty());
}

#[test]
fn rejected_state_is_quarantined_until_explicit_replacement() {
    let mut service = service();
    let id = rizz_core::PluginInstanceId::new();
    let original = b"incompatible\0\xff";
    let result = service.restore_instance(PLUGIN_ID, "Original", id, Some(original));
    assert!(matches!(result, RestoreOutcome::StateError(_)));
    assert!(service.is_missing(id));
    let doc = disabled_document(id, original);
    let captured = service.capture_states_into_document(&doc);
    assert!(captured.failures.is_empty());
    assert_eq!(captured.missing_preserved, 1);
    assert_eq!(captured.document.master().devices(), doc.master().devices());
    assert!(matches!(
        service.processor_for_instance(id, 48_000, 256),
        Err(PluginHostError::MissingPlugin { .. })
    ));
    assert!(service.set_param(id, PARAM_GAIN, 0.25).is_err());
    assert_eq!(
        service.capture_state(id).unwrap().as_deref(),
        Some(original.as_slice())
    );
    assert_eq!(service.remove_instance(id), RemoveInstanceResult::Removed);
    assert_eq!(
        service.restore_instance(PLUGIN_ID, "Original", id, None),
        RestoreOutcome::Restored
    );
    assert!(!service.is_missing(id));
}

#[test]
fn no_state_plugin_cannot_be_inserted_and_existing_slots_are_preserved() {
    let cache = cache_with_path(&plugin_path(Variant::NoState));
    let mut host = PluginHostService::new_with_clap(cache);
    assert!(matches!(
        host.instantiate(PLUGIN_ID),
        Err(PluginHostError::Plugin(
            rizz_core::plugin_api::PluginError::Unsupported(_)
        ))
    ));
    for original in [None, Some(b"old version".as_slice())] {
        let id = rizz_core::PluginInstanceId::new();
        assert!(matches!(
            host.restore_instance(PLUGIN_ID, "Old", id, original),
            RestoreOutcome::Missing(_)
        ));
        assert!(host.is_missing(id));
        assert_eq!(host.capture_state(id).unwrap().as_deref(), original);
    }
}

#[test]
fn invalid_host_edits_are_rejected_before_queueing() {
    let mut service = service();
    let id = service.instantiate(PLUGIN_ID).unwrap();
    assert!(service.set_param(id, u32::MAX, 0.0).is_err());
    let _checkout = service.processor_for_instance(id, 48_000, 1).unwrap();
    for (param, value) in [
        (u32::MAX, 0.0),
        (9999, 0.0),
        (rizz_test_plugin::PARAM_COUNTER, 0.0),
        (PARAM_GAIN, f64::NAN),
    ] {
        assert!(service.set_param(id, param, value).is_err());
    }
    assert!(service.capture_state(id).is_ok());
    drop(_checkout);
    service.poll();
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
