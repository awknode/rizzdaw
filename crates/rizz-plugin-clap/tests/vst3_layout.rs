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
    host_service::{PluginHostService, RestoreOutcome},
    instrument_parameters,
};
use std::{env, path::PathBuf, process::Command};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

// Set both environment switches before starting threads. Keep this fixture
// build separate from the two-class module used by the legacy tests.
fn run(name: &str, extended: bool) -> bool {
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
    if extended {
        child.env("RIZZ_MAIN_ONLY", "1");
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
    assert_eq!(cache.plugins().count(), 11, "{cache:?}");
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
fn strict_default_and_verified_fallback() {
    if !run("strict_default_and_verified_fallback", false) {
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
        true,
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
    if !run("aux_and_multi_trust_live_and_print", true) {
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
