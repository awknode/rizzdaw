//! Original multi-bus module, scanner child, native checkout and print path.
#![cfg(any(windows, target_os = "linux"))]
mod common;
#[allow(dead_code)]
#[path = "common/vst_fixture.rs"]
mod vst_fixture;

use common::alloc_guard::{CountingAlloc, assert_no_alloc};
use rizz_core::{ConstantTempoMap, PluginInstanceId, TempoBpm, plugin_api::ParamEvent};
use rizz_plugin::{CacheEntry, ChildScanner, FileKey, ScanCache};
use rizz_plugin_clap::{
    InstrumentEvents, InstrumentSequence, PluginTransport,
    host_service::{PluginHostEvent, PluginHostService, RestoreOutcome},
    instrument_parameters,
};
use std::alloc::{GlobalAlloc, Layout};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::{env, path::PathBuf, process::Command};

#[global_allocator]
static ALLOC: PrintAlloc = PrintAlloc;
static LARGEST: AtomicUsize = AtomicUsize::new(0);
struct PrintAlloc;

// SAFETY: forward every operation unchanged to the RT guard. Each test runs in
// its own child, so the largest request during a print is isolated.
unsafe impl GlobalAlloc for PrintAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LARGEST.fetch_max(layout.size(), Relaxed);
        unsafe { CountingAlloc.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { CountingAlloc.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        LARGEST.fetch_max(size, Relaxed);
        unsafe { CountingAlloc.realloc(ptr, layout, size) }
    }
}

// Set both environment switches before starting threads. Keep this fixture
// build separate from the production module used by the other tests.
fn run(name: &str, policy: Option<&str>) -> bool {
    if env::var("RIZZ_LAYOUT_TEST").as_deref() == Ok(name) {
        return true;
    }
    let target = PathBuf::from(env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into()));
    let mut child = Command::new(env::current_exe().unwrap());
    child
        .args(["--exact", name, "--nocapture"])
        .env("CARGO_TARGET_DIR", target.join("layout-tests"))
        .env("RIZZ_VST3_LAYOUTS", "1")
        .env("RIZZ_LAYOUT_TEST", name)
        .env_remove("RIZZ_MAIN_ONLY");
    if let Some(value) = policy {
        child.env("RIZZ_MAIN_ONLY", value);
    }
    assert!(child.status().unwrap().success());
    false
}

fn scan() -> ScanCache {
    let path = vst_fixture::fixture();
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(path).unwrap(),
        status: ChildScanner::new(env!("CARGO_BIN_EXE_rizz-scan-helper"))
            .probe(path)
            .into_status(),
    });
    assert_eq!(cache.plugins().count(), 18, "{cache:?}");
    cache
}

fn cid(cache: &ScanCache, name: &str) -> String {
    cache.plugins().find(|d| d.name == name).unwrap().id.clone()
}

fn clock() -> PluginTransport {
    let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), 48_000).unwrap();
    PluginTransport::new(&map, 23_994, true, Some((0, 48_000)))
}

#[test]
fn review_setup_width_change_blocks_checkout() {
    if !run("review_setup_width_change_blocks_checkout", None) {
        return;
    }
    let cache = scan();
    let mut host = PluginHostService::new_with_clap(cache.clone());
    let id = host.instantiate(&cid(&cache, "SetupWidth")).unwrap();
    assert!(host.checkout_processor(id, 48_000, 4).is_err());
}

#[test]
fn review_activation_role_change_rolls_back_all_buses() {
    if !run("review_activation_role_change_rolls_back_all_buses", None) {
        return;
    }
    check_activation_rollback("ActiveRole");
    check_activation_rollback("ActiveWidth");
}

#[test]
fn review_activation_strict_rechecks_main_after_set_active() {
    if run(
        "review_activation_strict_rechecks_main_after_set_active",
        Some("0"),
    ) {
        check_activation_rollback("ActiveRole");
        check_activation_rollback("ActiveWidth");
    }
}

#[test]
fn review_activation_extended_rechecks_main_after_set_active() {
    if run(
        "review_activation_extended_rechecks_main_after_set_active",
        Some("1"),
    ) {
        check_activation_rollback("ActiveWidth");
        check_activation_rollback("ActiveRole");
    }
}

fn check_activation_rollback(name: &str) {
    let cache = scan();
    let mut host = PluginHostService::new_with_clap(cache.clone());
    let id = host.instantiate(&cid(&cache, name)).unwrap();
    assert!(host.checkout_processor(id, 48_000, 4).is_err(), "{name}");
    let (mut p, _) = host.checkout_processor(id, 48_000, 4).unwrap();
    let mut l = [0.; 5];
    assert_no_alloc(|| p.process_at(&[&[1.; 5]], &mut [&mut l], 5, &[], clock()));
    assert_eq!(l, [0.5; 5]);
}

#[test]
fn review_parameter_remap_requires_reinstantiation_after_retirement() {
    if !run(
        "review_parameter_remap_requires_reinstantiation_after_retirement",
        None,
    ) {
        return;
    }
    let cache = scan();
    let mut host = PluginHostService::new_with_clap(cache.clone());
    let class = cid(&cache, "Remap");
    let id = host.instantiate(&class).unwrap();
    let (mut p, _) = host.checkout_processor(id, 48_000, 4).unwrap();
    host.set_param(id, 1, 0.25).unwrap();
    // The handler has notified us but the UI has not polled yet.
    let mut before_poll = [1.; 5];
    assert_no_alloc(|| p.process_at(&[&[1.; 5]], &mut [&mut before_poll], 5, &[], clock()));
    assert_eq!(before_poll, [0.; 5]);
    assert!(host.set_param(id, 1, 0.75).is_err());
    assert!(host.generic_params(id).unwrap().is_empty());
    assert!(host.capture_state(id).is_err());
    let events = host.poll();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, PluginHostEvent::RestartRequested {instance} if *instance == id))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, PluginHostEvent::ParamsRescan {instance} if *instance == id))
    );
    let mut l = [1.; 5];
    assert_no_alloc(|| p.process_at(&[&[1.; 5]], &mut [&mut l], 5, &[], clock()));
    assert_eq!(l, [0.; 5]);
    host.restart_instance(id).unwrap();
    drop(p);
    host.poll();
    let error = host
        .checkout_processor(id, 48_000, 4)
        .err()
        .expect("stale checkout");
    assert!(error.to_string().contains("re-instantiate"), "{error}");
    assert!(host.generic_params(id).unwrap().is_empty());
    assert!(host.set_param(id, 1, 0.5).is_err());
    assert!(host.set_param(id, 42, 0.5).is_err());
    assert!(host.capture_state(id).is_err());
    host.remove_instance(id);
    let fresh = host.instantiate(&class).unwrap();
    assert_eq!(host.generic_params(fresh).unwrap()[0].info.id, 1);
    let (mut p, _) = host.checkout_processor(fresh, 48_000, 4).unwrap();
    assert_no_alloc(|| p.process_at(&[&[1.; 5]], &mut [&mut l], 5, &[], clock()));
    assert_eq!(l, [0.5; 5]);
}

#[test]
fn production_default_reports_physical_ports_and_accepts_stereo_fallback() {
    if !run(
        "production_default_reports_physical_ports_and_accepts_stereo_fallback",
        None,
    ) {
        return;
    }
    let cache = scan();
    for (name, instrument, inputs, outputs) in [
        ("Key", false, &[2, 1][..], &[2][..]),
        ("Aux", true, &[1], &[2]),
        ("Multi", true, &[], &[2, 1, 2]),
        ("Mandatory", false, &[2, 2], &[2]),
    ] {
        let d = cache.plugins().find(|d| d.name == name).unwrap();
        assert_eq!(d.is_instrument, instrument);
        assert!(!d.features.iter().any(|tag| tag == "rizz:main-only"));
        let ports = d.audio_ports.as_ref().unwrap_or_else(|| panic!("{d:?}"));
        assert_eq!(ports.inputs, inputs);
        assert_eq!(ports.outputs, outputs);
    }
    for name in ["Invalid", "Switch"] {
        // Negative counts and counts that change during negotiation fail closed.
        assert!(
            cache
                .plugins()
                .find(|d| d.name == name)
                .unwrap()
                .audio_ports
                .is_none()
        );
    }
    let mut host = PluginHostService::new_with_clap(cache.clone());
    let id = host.instantiate(&cid(&cache, "Decline")).unwrap();
    let (mut p, _) = host.checkout_processor(id, 48_000, 4).unwrap();
    let mut l = [0.; 5];
    assert_no_alloc(|| p.process_at(&[&[1.; 5]], &mut [&mut l], 5, &[], clock()));
    assert_eq!(l, [0.5; 5]);
}

#[test]
fn decline_reclassifies_from_final_audio_and_event_inputs() {
    if !run(
        "decline_reclassifies_from_final_audio_and_event_inputs",
        Some("0"),
    ) {
        return;
    }
    let cache = scan();
    let id = cid(&cache, "Switch");
    let d = cache.plugins().find(|d| d.id == id).unwrap();
    assert!(d.is_instrument && !d.is_effect, "{d:?}");
    assert!(cache.trusted_instrument(&id).is_ok());
    let mut host = PluginHostService::new_with_clap(cache);
    let instance = PluginInstanceId::new();
    assert!(host.instantiate_with_id(&id, instance).is_err());
    host.authorize_instrument(instance, &id).unwrap();
    host.instantiate_with_id(&id, instance).unwrap();
    let (mut p, _) = host.checkout_processor(instance, 48_000, 4).unwrap();
    let mut notes = InstrumentEvents::with_capacity(1);
    notes.note(1, 1, 60, 127);
    let (mut l, mut r) = ([0.; 4], [0.; 4]);
    assert_no_alloc(|| p.play_at(&mut l, &mut r, &notes, clock()));
    assert_eq!(l, [0., 0.5, 0.5, 0.5]);
    assert_eq!(r, l);
}

#[test]
fn io_restart_silences_before_poll_and_recovers_with_new_tables() {
    if !run(
        "io_restart_silences_before_poll_and_recovers_with_new_tables",
        Some("1"),
    ) {
        return;
    }
    let cache = scan();
    let mut host = PluginHostService::new_with_clap(cache.clone());
    let id = host.instantiate(&cid(&cache, "Restart")).unwrap();
    let (mut p, _) = host.checkout_processor(id, 48_000, 4).unwrap();
    let mut l = [0.; 9];
    assert_no_alloc(|| p.process_at(&[&[1.; 9]], &mut [&mut l], 9, &[], clock()));
    assert_eq!(l, [0.5; 9]);
    host.set_param(id, 1, 0.25).unwrap();
    assert_no_alloc(|| p.process_at(&[&[1.; 9]], &mut [&mut l], 9, &[], clock()));
    assert_eq!(l, [0.; 9]);
    assert!(host.capture_state(id).is_err()); // still pending
    assert!(
        host.poll()
            .iter()
            .any(|e| matches!(e, PluginHostEvent::RestartRequested {instance} if *instance == id))
    );
    host.restart_instance(id).unwrap();
    drop(p);
    host.poll();
    let (mut p, _) = host.checkout_processor(id, 48_000, 4).unwrap();
    assert_no_alloc(|| p.process_at(&[&[1.; 9]], &mut [&mut l], 9, &[], clock()));
    assert_eq!(l, [0.25; 9]);
    assert!(host.capture_state(id).unwrap().is_some());
}

#[test]
fn invalidation_during_activation_blocks_checkout() {
    if !run("invalidation_during_activation_blocks_checkout", Some("1")) {
        return;
    }
    let cache = scan();
    let mut host = PluginHostService::new_with_clap(cache.clone());
    let id = host.instantiate(&cid(&cache, "Restart")).unwrap();
    host.set_param(id, 1, 0.75).unwrap();
    assert!(host.checkout_processor(id, 48_000, 4).is_err());
    host.poll();
    host.restart_instance(id).unwrap();
    let (mut p, _) = host.checkout_processor(id, 48_000, 4).unwrap();
    let mut l = [0.; 4];
    assert_no_alloc(|| p.process_at(&[&[1.; 4]], &mut [&mut l], 4, &[], clock()));
    assert_eq!(l, [0.75; 4]);
}

#[test]
fn print_drains_dense_feedback_each_block() {
    if !run("print_drains_dense_feedback_each_block", None) {
        return;
    }
    let id = cid(&scan(), "Feedback");
    let path = vst_fixture::fixture();
    let score = InstrumentSequence {
        notes: &[(0, 5000, 60, 127)],
        length_ticks: 5120,
        bpm: 125.,
        rate: 40_000,
        changes: &[],
    };
    LARGEST.store(0, Relaxed);
    let frames = score.render(path, &id).unwrap();
    let largest = LARGEST.load(Relaxed);
    assert_eq!(frames.len(), 102_400);
    assert_eq!(frames[0], [0.5; 2]);
    assert_eq!(frames[512], [0.25; 2]); // feedback reached the controller
    // One point per frame for 200 blocks. Only the stereo result should need
    // a song-sized buffer; a retained vector of notifications exceeds it.
    assert_eq!(largest, 102_400 * 8);
}

#[test]
fn strict_rollback_and_verified_fallback() {
    if !run("strict_rollback_and_verified_fallback", Some("0")) {
        return;
    }
    let cache = scan();
    for d in cache.plugins() {
        assert!(!d.features.iter().any(|tag| tag == "rizz:main-only"));
        if matches!(
            d.name.as_str(),
            "Key" | "Aux" | "Multi" | "Mandatory" | "Invalid" | "Fail"
        ) {
            assert!(d.audio_ports.is_none(), "{d:?}");
        }
    }
    let mut host = PluginHostService::new_with_clap(cache.clone());
    for (name, expected) in [("Decline", 0.5), ("Pass", 1.)] {
        let id = host.instantiate(&cid(&cache, name)).unwrap();
        let (mut p, _) = host.checkout_processor(id, 48_000, 4).unwrap();
        let mut l = [0.; 5];
        assert_no_alloc(|| p.process_at(&[&[1.; 5]], &mut [&mut l], 5, &[], clock()));
        assert_eq!(l, [expected; 5]);
    }
    let change = cid(&cache, "Change");
    let id = host.instantiate(&change).unwrap();
    let state = host.capture_state(id).unwrap().unwrap();
    host.remove_instance(id);
    assert!(matches!(
        host.restore_instance(&change, "Change", id, Some(&state)),
        RestoreOutcome::StateError(_)
    ));
    assert_eq!(host.capture_state(id).unwrap().unwrap(), state);
}

#[test]
fn extended_effects_rollback_latency_automation_and_restore() {
    if !run(
        "extended_effects_rollback_latency_automation_and_restore",
        Some("1"),
    ) {
        return;
    }
    let cache = scan();
    for d in cache.plugins() {
        assert_eq!(
            d.features.iter().any(|tag| tag == "rizz:main-only"),
            matches!(d.name.as_str(), "Key" | "Fail" | "Aux" | "Multi")
        );
        if matches!(d.name.as_str(), "Mandatory" | "Invalid") {
            assert!(d.audio_ports.is_none());
            assert!(
                d.features
                    .iter()
                    .any(|tag| tag.starts_with("rizz:unsupported:"))
            );
        } else if matches!(d.name.as_str(), "Key" | "Fail") {
            assert!(d.is_supported_phase1(), "{d:?}");
        }
    }
    let mut host = PluginHostService::new_with_clap(cache.clone());
    let id = host.instantiate(&cid(&cache, "Key")).unwrap();
    // Three channels in: 3 * 174763 exceeds the direction sample cap.
    assert!(host.checkout_processor(id, 48_000, 174_763).is_err());
    let (mut p, latency) = host.checkout_processor(id, 48_000, 4).unwrap();
    assert_eq!(latency, 1);
    let events = [ParamEvent {
        sample_offset: 4,
        param_id: 1,
        value: 0.25,
    }];
    let (mut l, mut r) = ([0.; 9], [0.; 9]);
    assert_no_alloc(|| {
        p.process_at(
            &[&[1.; 9], &[-1.; 9]],
            &mut [&mut l, &mut r],
            9,
            &events,
            clock(),
        )
    });
    assert_eq!(l, [0., 0.5, 0.5, 0.5, 0.5, 0.25, 0.25, 0.25, 0.25]);
    assert_eq!(r, l.map(|x| -x));
    drop(p);
    host.poll();
    let fail = host.instantiate(&cid(&cache, "Fail")).unwrap();
    assert!(host.checkout_processor(fail, 48_000, 4).is_err());
    for rate in [48_000, 44_100] {
        let (mut p, _) = host.checkout_processor(fail, rate, 4).unwrap();
        let map = ConstantTempoMap::new(TempoBpm::new(90.).unwrap(), rate).unwrap();
        let stopped = PluginTransport::new(&map, 14700, false, None);
        assert_no_alloc(|| p.process_at(&[&[1.; 9]], &mut [&mut l], 9, &[], stopped));
        assert_eq!(l, [0.5; 9]);
        drop(p);
        host.poll();
    }
    let change = cid(&cache, "Change");
    let id = host.instantiate(&change).unwrap();
    let state = host.capture_state(id).unwrap().unwrap();
    host.remove_instance(id);
    assert_eq!(
        host.restore_instance(&change, "Change", id, Some(&state)),
        RestoreOutcome::Restored
    );
    let (mut p, _) = host.checkout_processor(id, 48_000, 4).unwrap();
    assert_no_alloc(|| p.process_at(&[&[1.; 9]], &mut [&mut l], 9, &[], clock()));
    assert_eq!(l, [0.5; 9]);
}

#[test]
fn aux_and_multi_trust_live_and_print() {
    if !run("aux_and_multi_trust_live_and_print", Some("1")) {
        return;
    }
    let cache = scan();
    let path = vst_fixture::fixture();
    for name in ["Aux", "Multi"] {
        let synth = cid(&cache, name);
        assert!(cache.trusted_instrument(&synth).is_ok());
        let mut host = PluginHostService::new_with_clap(cache.clone());
        let id = PluginInstanceId::new();
        assert!(host.instantiate_with_id(&synth, id).is_err());
        host.authorize_instrument(id, &synth).unwrap();
        host.instantiate_with_id(&synth, id).unwrap();
        let (mut p, _) = host.checkout_processor(id, 48_000, 4).unwrap();
        let mut events = InstrumentEvents::with_capacity(4);
        events.parameter(0, 2, 0.75);
        events.note(1, 7, 60, 127);
        events.parameter(4, 2, 0.25);
        events.note(6, 7, 60, 0);
        let (mut l, mut r) = ([0.; 7], [0.; 7]);
        assert_no_alloc(|| p.play_at(&mut l, &mut r, &events, clock()));
        assert_eq!(l, [0., 0.75, 0.75, 0.75, 0.25, 0.25, 0.]);
        assert_eq!(r, l);
        drop(p);
        host.poll();
        let score = InstrumentSequence {
            notes: &[(24, 4, 60, 127)],
            length_ticks: 32,
            bpm: 125.,
            rate: 40_000,
            changes: &[(0, 2, 0.75)],
        };
        let print = score.render_with_state(path, &synth, None).unwrap();
        assert_eq!(print.frames.len(), 640);
        for (i, frame) in print.frames.iter().enumerate() {
            assert_eq!(*frame, [if (480..560).contains(&i) { 0.75 } else { 0. }; 2]);
        }
        let params = instrument_parameters(path, &synth, Some(&print.state)).unwrap();
        assert_eq!((params[0].id, params[0].current), (2, 0.75));
        let again = InstrumentSequence {
            changes: &[],
            ..score
        }
        .render_with_state(path, &synth, Some(&print.state))
        .unwrap();
        assert_eq!(again.frames, print.frames);
    }
}
