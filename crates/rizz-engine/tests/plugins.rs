//! End-to-end integration of the real CLAP test plugin with plan compilation,
//! offline rendering, PDC, persistence, and host-service requests
//! (R-PLUG-02..06, R-ENG-05).

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};

use common::*;
use rizz_core::document::Blob;
use rizz_core::{Db, DeviceId, DeviceKind, DeviceSlot, Document, PluginInstanceId, Track};
use rizz_engine::plugin_node::{ClapPluginProvider, without_plugin_instances};
use rizz_engine::{
    CompileIssueKind, EngineConfig, OfflineRenderer, RenderPlan, compile, recompile,
};
use rizz_persist::{Extensions, NoCodec, decode_json, to_json_bytes};
use rizz_plugin::{CacheEntry, EntryStatus, FileKey, ScanCache};
use rizz_plugin_clap::host_service::{
    PluginHostEvent, PluginHostService, RestartRequestResult, RestoreOutcome,
};
use rizz_plugin_clap::scan_one;
use rizz_test_plugin::{
    Action, PARAM_ACTION, PARAM_COUNTER, PARAM_GAIN, PARAM_LATENCY, PLUGIN_ID, PLUGIN_NAME,
};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("workspace root")
}

fn dylib_name() -> &'static str {
    if cfg!(windows) {
        "rizz_test_plugin.dll"
    } else if cfg!(target_os = "macos") {
        "librizz_test_plugin.dylib"
    } else {
        "librizz_test_plugin.so"
    }
}

/// Builds the test plugin as a real shared library and copies it to a
/// per-test-process `.clap` file (a loaded DLL cannot be overwritten on
/// Windows). This mirrors the CLAP crate's integration-test fixture.
fn plugin_path() -> PathBuf {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let root = workspace_root();
        let target_dir = root
            .join("target")
            .join("rizz-test-plugin-build")
            .join("normal");
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let status = Command::new(cargo)
            .current_dir(&root)
            .args(["build", "-p", "rizz-test-plugin", "--lib", "--target-dir"])
            .arg(&target_dir)
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("CARGO_BUILD_TARGET_DIR")
            .status()
            .expect("run cargo build for rizz-test-plugin");
        assert!(status.success(), "building rizz-test-plugin failed");
        let dll = target_dir.join("debug").join(dylib_name());
        assert!(dll.exists(), "missing {}", dll.display());
        let out_dir = target_dir
            .join("clap")
            .join(format!("engine-pid-{}", std::process::id()));
        std::fs::create_dir_all(&out_dir).unwrap();
        let clap = out_dir.join("rizz-test-plugin.clap");
        std::fs::copy(&dll, &clap).expect("copy plugin dll to .clap");
        clap
    })
    .clone()
}

fn test_host() -> PluginHostService {
    let path = plugin_path();
    let plugins = scan_one(&path).expect("scan test plugin");
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(&path).unwrap(),
        status: EntryStatus::Ok { plugins },
    });
    PluginHostService::new_with_clap(cache)
}

fn clap_slot(instance: PluginInstanceId, state: Option<Blob>) -> DeviceSlot {
    DeviceSlot::new(
        DeviceId::new(),
        DeviceKind::Clap {
            plugin_id: PLUGIN_ID.into(),
            plugin_name: PLUGIN_NAME.into(),
            instance,
            state,
        },
    )
}

fn compile_with_host(
    doc: &Document,
    media: &TestMedia,
    host: &PluginHostService,
    max_block: usize,
) -> RenderPlan {
    let factory = TestFactory::default();
    let provider = ClapPluginProvider::new(host);
    compile(
        doc,
        media,
        &factory,
        &provider,
        EngineConfig::new(SR, max_block),
    )
    .expect("compile")
}

fn recompile_with_host(
    doc: &Document,
    media: &TestMedia,
    host: &PluginHostService,
    max_block: usize,
    previous: &RenderPlan,
) -> RenderPlan {
    let factory = TestFactory::default();
    let provider = ClapPluginProvider::new(host);
    recompile(
        doc,
        media,
        &factory,
        &provider,
        EngineConfig::new(SR, max_block),
        previous,
    )
    .expect("recompile")
}

fn track_with_devices(clips: Vec<rizz_core::Clip>, devices: Vec<DeviceSlot>) -> Track {
    track(clips).with_devices(devices.into_iter().map(Arc::new).collect())
}

fn find_clap_state(doc: &Document, instance: PluginInstanceId) -> Option<Vec<u8>> {
    doc.tracks()
        .iter()
        .flat_map(|t| t.devices().iter())
        .chain(doc.master().devices().iter())
        .find_map(|slot| match slot.kind() {
            DeviceKind::Clap {
                instance: id,
                state,
                ..
            } if *id == instance => state.as_ref().map(|b| b.as_bytes().to_vec()),
            _ => None,
        })
}

/// Real end-to-end render: the CLAP test plugin at gain 0.5 scales the track
/// signal by exactly 0.5 within floating-point tolerance. The unchanged
/// recompile is also clean, proving the engine carries the checked-out
/// processor over instead of asking the host for a second instance.
#[test]
fn offline_render_with_real_test_plugin_gain_half() {
    let mut host = test_host();
    let instance = host.instantiate(PLUGIN_ID).unwrap();
    host.set_param(instance, PARAM_GAIN, 0.5).unwrap();

    let input: Vec<f32> = (0..24_000)
        .map(|i| (i as f32 * 0.031).sin() * 0.75)
        .collect();
    let mut p = Proj::new();
    let media = p.mono(input.clone());
    let slot = clap_slot(instance, None);
    p.add_track(hard_left(track_with_devices(
        vec![clip(media, 0, BEAT)],
        vec![slot],
    )));

    let plan = compile_with_host(&p.doc, &p.media, &host, 256);
    assert!(plan.report().is_clean(), "{}", plan.report());
    let plan2 = recompile_with_host(&p.doc, &p.media, &host, 256, &plan);
    assert!(
        plan2.report().is_clean(),
        "unchanged recompile must carry over the plugin device: {}",
        plan2.report()
    );

    // A carried-over device is represented as a link back to the previously
    // installed plan, so render the original plan here; plan2 only proves
    // that compilation did not ask the host for a second processor.
    drop(plan2);
    let (left, right) = render(plan, 256, input.len());
    for (i, (&actual, &source)) in left.iter().zip(&input).enumerate() {
        assert!(
            (actual - source * 0.5).abs() <= 1e-6,
            "sample {i}: {actual} vs {}",
            source * 0.5
        );
    }
    assert!(
        nonzero(&right).is_empty(),
        "hard-left pan keeps right silent"
    );
    let events = host.poll();
    assert!(
        events.contains(&PluginHostEvent::ProcessorReleased { instance }),
        "{events:?}"
    );
}

/// R-ENG-05 with the real latency-capable CLAP test plugin: the latent track
/// and a zero-latency track arrive aligned in the master.
#[test]
fn pdc_uses_real_plugin_latency() {
    let mut host = test_host();
    let instance = host.instantiate(PLUGIN_ID).unwrap();
    host.set_param(instance, PARAM_LATENCY, 64.0).unwrap();
    let events = host.poll();
    assert!(
        events.iter().any(|e| matches!(
            e,
            PluginHostEvent::LatencyChanged {
                instance: id,
                ..
            } if *id == instance
        )),
        "{events:?}"
    );

    let mut p = Proj::new();
    let media = p.mono(impulse(96_000));
    let clean = hard_left(track(vec![clip(media, 0, BEAT)]))
        .with_volume_db(Db::new(-12.0).unwrap())
        .unwrap();
    let latent = hard_left(track_with_devices(
        vec![clip(media, 0, BEAT)],
        vec![clap_slot(instance, None)],
    ))
    .with_volume_db(Db::new(-12.0).unwrap())
    .unwrap();
    let (clean_id, latent_id) = (p.add_track(clean), p.add_track(latent));

    let plan = compile_with_host(&p.doc, &p.media, &host, 256);
    assert!(plan.report().is_clean(), "{}", plan.report());
    assert_eq!(plan.track_latency(latent_id), Some(64));
    assert_eq!(plan.track_compensation(clean_id), Some(64));
    assert_eq!(plan.track_compensation(latent_id), Some(0));
    let (left, _) = render(plan, 256, 2048);
    assert_eq!(nonzero(&left), vec![64]);
    let gain = 10f32.powf(-12.0 / 20.0);
    assert!(approx(left[64], 2.0 * gain, 1e-6), "{}", left[64]);
    drop(host);
}

/// A quick undo cannot check out P0's processor a second time. Retry after
/// the removal plan is installed and P0 has actually left retirement.
#[test]
fn undo_of_live_delay_retries_after_checkout_release() {
    use rizz_core::engine_api::EngineCommandSink;
    for pressure in [false, true] {
        let mut host = test_host();
        let instance = host.instantiate(PLUGIN_ID).unwrap();
        host.set_param(instance, PARAM_GAIN, 0.5).unwrap();
        host.set_param(instance, PARAM_LATENCY, 64.).unwrap();
        let _ = host.poll();
        let mut p = Proj::new();
        let media = p.mono(impulse(24_000));
        let clean = p.add_track(track(vec![clip(media, 0, BEAT)]).with_pan(1.).unwrap());
        let wet = p.add_track(hard_left(track_with_devices(
            vec![clip(media, 0, BEAT)],
            vec![clap_slot(instance, None)],
        )));
        let mut c = cfg(128);
        c.retire_queue_capacity = 1;
        let parts = rizz_engine::Engine::create(c).unwrap();
        let (mut e, mut h, mut retired) = (parts.engine, parts.handle, parts.retired);
        if pressure {
            h.submit_plan(Arc::new(Proj::new().compile(128))).unwrap();
            assert_no_alloc(|| e.process_block(&mut [&mut [0.]], 1));
        }
        let first = Arc::new(compile_with_host(&p.doc, &p.media, &host, 128));
        h.submit_plan(first.clone()).unwrap();
        assert_no_alloc(|| e.process_block(&mut [&mut [0.]], 1));
        let bare = without_plugin_instances(&p.doc, [instance]);
        let removal = Arc::new(recompile_with_host(&bare, &p.media, &host, 128, &first));
        h.submit_plan(removal.clone()).unwrap();
        drop(first);
        let undo = |host: &PluginHostService| {
            recompile(
                &p.doc,
                &p.media,
                &TestFactory::default(),
                &ClapPluginProvider::new(host),
                c,
                &removal,
            )
        };
        let err = undo(&host).expect_err("busy checkout must reject undo, not compile a dry plan");
        assert_eq!(
            err.errors[0].kind,
            CompileIssueKind::ProcessorBusy(instance)
        );
        assert_no_alloc(|| e.process_block(&mut [&mut [0.]], 1));
        assert_eq!(e.has_held_plan(), pressure);
        if pressure {
            assert_eq!(retired.drain(), 1);
            assert!(undo(&host).is_err(), "held P0 still owns the checkout");
            assert_no_alloc(|| e.process_block(&mut [&mut [0.]], 1));
        }
        assert_eq!(retired.drain(), 1);
        assert!(
            host.poll()
                .contains(&PluginHostEvent::ProcessorReleased { instance })
        );
        let restored = undo(&host).unwrap();
        assert!(restored.report().is_clean(), "{}", restored.report());
        assert_eq!(restored.track_latency(wet), Some(64));
        assert_eq!(restored.track_compensation(clean), Some(64));
        h.submit_plan(Arc::new(restored)).unwrap();
        e.start_without_fade();
        let (mut l, mut r) = ([0.; 128], [0.; 128]);
        assert_no_alloc(|| e.process_block(&mut [&mut l, &mut r], 128));
        assert_eq!(nonzero(&l), [64]);
        assert_eq!(nonzero(&r), [64]);
        assert_eq!((l[64], r[64]), (0.5, 1.));
        drop(e);
        let _ = host.poll();
        assert!(host.checked_out_instances().is_empty());
    }
}

/// Plugin state is captured into the document, base64-encoded by
/// `rizz-persist` as an opaque blob, decoded byte-for-byte, and restored into
/// a fresh instance before activation (R-PLUG-04, R-FILE-01).
#[test]
fn state_blob_round_trips_through_persistence() {
    let mut host = test_host();
    let instance = PluginInstanceId::new();
    let slot = clap_slot(instance, None);

    let mut p = Proj::new();
    let media = p.mono(dc(0.25, 24_000));
    p.add_track(hard_left(track_with_devices(
        vec![clip(media, 0, BEAT)],
        vec![slot],
    )));
    let reports = host.restore_instances_from_document(&p.doc);
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].outcome, RestoreOutcome::Restored);
    host.set_param(instance, PARAM_GAIN, 0.75).unwrap();

    // Three offline blocks increment the test plugin's persisted counter.
    let plan = compile_with_host(&p.doc, &p.media, &host, 256);
    let _ = render(plan, 256, 768);
    let _ = host.poll();

    let capture = host.capture_states_into_document(&p.doc);
    assert_eq!(capture.captured, 1);
    assert!(capture.failures.is_empty(), "{:?}", capture.failures);
    let blob = find_clap_state(&capture.document, instance).expect("captured blob");
    let decoded_state = rizz_test_plugin::decode_state(&blob).unwrap();
    assert_eq!(decoded_state.counter, 3);
    assert_eq!(decoded_state.gain, 0.75);

    let json = to_json_bytes(&capture.document, &Extensions::default(), &NoCodec, false)
        .expect("encode project json");
    let loaded = decode_json(&json, &NoCodec).expect("decode project json");
    let persisted_blob = find_clap_state(&loaded.document, instance).expect("persisted blob");
    assert_eq!(persisted_blob, blob, "base64 passthrough is byte-for-byte");

    let mut restored_host = test_host();
    let reports = restored_host.restore_instances_from_document(&loaded.document);
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].outcome, RestoreOutcome::Restored);
    let params = restored_host.generic_params(instance).unwrap();
    assert_eq!(
        params
            .iter()
            .find(|p| p.info.id == PARAM_GAIN)
            .and_then(|p| p.value),
        Some(0.75)
    );
    assert_eq!(
        params
            .iter()
            .find(|p| p.info.id == PARAM_COUNTER)
            .and_then(|p| p.value),
        Some(3.0)
    );
    assert_eq!(
        restored_host.capture_state(instance).unwrap(),
        Some(blob),
        "restored state re-saves byte-for-byte"
    );
}

/// A missing plugin keeps its opaque blob, instantiates as a placeholder, and
/// the engine passes audio through with a compile warning (R-PLUG-04).
#[test]
fn missing_plugin_preserves_blob_and_passes_audio() {
    let mut host = test_host();
    let instance = PluginInstanceId::new();
    let original = Blob::new(b"host-opaque-state".to_vec());
    let slot = DeviceSlot::new(
        DeviceId::new(),
        DeviceKind::Clap {
            plugin_id: "com.example.missing".into(),
            plugin_name: "Missing Plug".into(),
            instance,
            state: Some(original.clone()),
        },
    );
    let input: Vec<f32> = (0..6_000).map(|i| (i as f32 * 0.02).cos()).collect();
    let mut p = Proj::new();
    let media = p.mono(input.clone());
    p.add_track(hard_left(track_with_devices(
        vec![clip(media, 0, BEAT / 4)],
        vec![slot],
    )));
    let reports = host.restore_instances_from_document(&p.doc);
    assert!(matches!(reports[0].outcome, RestoreOutcome::Missing(_)));

    let plan = compile_with_host(&p.doc, &p.media, &host, 256);
    assert!(
        plan.report()
            .warnings
            .iter()
            .any(|w| w.kind == CompileIssueKind::DeviceUnavailable),
        "{}",
        plan.report()
    );
    let (left, _) = render(plan, 256, input.len());
    for (i, (&actual, &source)) in left.iter().zip(&input).enumerate() {
        assert!((actual - source).abs() <= 1e-6, "sample {i}");
    }
    let capture = host.capture_states_into_document(&p.doc);
    assert_eq!(capture.missing_preserved, 1);
    assert_eq!(
        find_clap_state(&capture.document, instance),
        Some(original.as_bytes().to_vec())
    );
}

/// Active latency changes use the documented restart workflow: transitional
/// compile without the device, retire the old processor, then compile the full
/// document again. The final activation reports and applies the new latency.
#[test]
fn latency_restart_workflow_reactivates_with_new_latency() {
    let mut host = test_host();
    let instance = host.instantiate(PLUGIN_ID).unwrap();
    host.set_param(instance, PARAM_LATENCY, 64.0).unwrap();
    let _ = host.poll();

    let mut p = Proj::new();
    let media = p.mono(impulse(96_000));
    p.add_track(hard_left(track_with_devices(
        vec![clip(media, 0, 2 * BEAT)],
        vec![clap_slot(instance, None)],
    )));
    let plan = Arc::new(compile_with_host(&p.doc, &p.media, &host, 256));
    assert_eq!(plan.track_latency(p.doc.tracks()[0].id()), Some(64));
    let mut offline = OfflineRenderer::new(Arc::clone(&plan), 256).unwrap();
    let (mut l, mut r) = (vec![0.0; 256], vec![0.0; 256]);
    offline.render_into(&mut l, &mut r);

    // The parameter event is consumed by the plugin on its next process call;
    // the resulting host callback is serviced by the next UI-thread poll.
    host.set_param(instance, PARAM_LATENCY, 128.0).unwrap();
    offline.render_into(&mut l, &mut r);
    let events = host.poll();
    assert!(
        events.iter().any(
            |e| matches!(e, PluginHostEvent::RestartRequested { instance: id } if *id == instance)
        ),
        "{events:?}"
    );
    assert_eq!(
        host.restart_instance(instance).unwrap(),
        RestartRequestResult::PendingRetirement
    );

    // Install the transitional plan first (simulated here by building it and
    // then dropping the old offline renderer/plan), wait for retirement, then
    // compile the full document again.
    let transitional_doc = without_plugin_instances(&p.doc, [instance]);
    let transitional = recompile_with_host(&transitional_doc, &p.media, &host, 256, &plan);
    drop(offline);
    drop(plan);
    let events = host.poll();
    assert!(
        events.contains(&PluginHostEvent::ProcessorReleased { instance }),
        "{events:?}"
    );
    assert!(
        events.contains(&PluginHostEvent::RestartReady { instance }),
        "{events:?}"
    );
    assert!(!host.is_active(instance));

    let restored = recompile_with_host(&p.doc, &p.media, &host, 256, &transitional);
    assert!(restored.report().is_clean(), "{}", restored.report());
    assert_eq!(restored.track_latency(p.doc.tracks()[0].id()), Some(128));
    let (left, _) = render(restored, 256, 512);
    assert_eq!(nonzero(&left), vec![128]);
    let _ = host.poll();
}

/// The host's latency-changed request is surfaced as an explicit recompile
/// signal for the app shell (R-PLUG-06 → R-ENG-05).
#[test]
fn latency_host_request_is_a_recompile_signal() {
    let mut host = test_host();
    let instance = host.instantiate(PLUGIN_ID).unwrap();
    host.set_param(
        instance,
        PARAM_ACTION,
        f64::from(Action::LatencyChanged as u32),
    )
    .unwrap();
    let events = host.poll();
    let event = events
        .iter()
        .find(|e| matches!(e, PluginHostEvent::LatencyChanged { instance: id, .. } if *id == instance))
        .unwrap_or_else(|| panic!("no latency event in {events:?}"));
    assert!(event.triggers_recompile());
}

/// The transitional restart helper removes exactly the requested plugin
/// device slots from track and master chains.
#[test]
fn transitional_document_removes_only_requested_instances() {
    let keep = PluginInstanceId::new();
    let remove = PluginInstanceId::new();
    let mut p = Proj::new();
    p.add_track(track_with_devices(
        Vec::new(),
        vec![clap_slot(keep, None), clap_slot(remove, None)],
    ));
    let transitional = without_plugin_instances(&p.doc, [remove]);
    let devices = transitional.tracks()[0].devices();
    assert_eq!(devices.len(), 1);
    assert!(matches!(
        devices[0].kind(),
        DeviceKind::Clap { instance, .. } if *instance == keep
    ));
}
