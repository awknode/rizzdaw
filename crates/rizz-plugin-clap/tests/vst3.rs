//! Exercise the native ABI through a real module, including the scanner child.
#![cfg(any(windows, target_os = "linux"))]
mod common;
#[path = "common/vst_fixture.rs"]
mod vst_fixture;
use common::alloc_guard::{CountingAlloc, assert_no_alloc};
use rizz_core::{PluginInstanceId, plugin_api::ParamEvent};
use rizz_plugin::{CacheEntry, ChildScanner, FileKey, ScanCache};
use rizz_plugin_clap::{
    InstrumentEvents, InstrumentSequence, PluginTransport,
    host_service::{PluginHostError, PluginHostService, RestoreOutcome},
    instrument_parameters,
};
use vst_fixture::{AUXES, FX, MONO, MULTIOUT, SIDECHAIN, SYNTH, WIDE, fixture};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn cache() -> ScanCache {
    let path = fixture();
    let mut cache = ScanCache::new();
    let child = ChildScanner::new(env!("CARGO_BIN_EXE_rizz-scan-helper"));
    let status = child.probe(path).into_status();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(path).unwrap(),
        status,
    });
    assert_eq!(cache.plugins().count(), 7, "{cache:?}");
    assert!(
        cache
            .plugins()
            .any(|p| p.id == FX && p.is_supported_phase1() && p.is_effect)
    );
    assert!(cache.trusted_instrument(SYNTH).is_ok());
    cache
}

fn layout(cache: &ScanCache, id: &str) -> rizz_core::plugin_api::AudioPortLayout {
    cache
        .plugins()
        .find(|p| p.id == id)
        .unwrap_or_else(|| panic!("{id} missing"))
        .audio_ports
        .clone()
        .unwrap_or_else(|| panic!("{id} has no probed layout"))
}

#[test]
fn scanner_records_complete_bus_layouts() {
    let cache = cache();
    // CR-006: the scanner records real topologies, and the shared rules
    // decide support exactly like the runtime does.
    assert_eq!(layout(&cache, FX).inputs, [2]);
    assert_eq!(layout(&cache, SIDECHAIN).inputs, [2, 2]);
    assert_eq!(layout(&cache, SIDECHAIN).outputs, [2]);
    assert_eq!(layout(&cache, MULTIOUT).outputs, [2, 2, 2]);
    assert_eq!(layout(&cache, AUXES).inputs, [2, 2, 2]);
    assert_eq!(layout(&cache, AUXES).outputs, [2, 2]);
    assert_eq!(layout(&cache, MONO).inputs, [1]);
    assert_eq!(layout(&cache, MONO).outputs, [1]);
    for id in [FX, SIDECHAIN, MULTIOUT, AUXES] {
        let p = cache.plugins().find(|p| p.id == id).unwrap();
        assert!(p.is_supported(), "{id} should be supported: {p:?}");
    }
    for id in [MONO, WIDE] {
        let p = cache.plugins().find(|p| p.id == id).unwrap();
        assert!(!p.is_supported(), "{id} must stay unsupported");
    }
    // The excessive fixture is unsound enough to fail enumeration entirely.
    assert!(
        cache
            .plugins()
            .find(|p| p.id == WIDE)
            .unwrap()
            .audio_ports
            .is_none()
    );
}

#[test]
fn sidechain_effect_processes_main_bus_with_aux_deactivated() {
    let mut host = PluginHostService::new_with_clap(cache());
    let id = host.instantiate(SIDECHAIN).unwrap();
    let mut device = host.processor_for_instance(id, 48_000, 256).unwrap();
    let mut l = [0.; 4];
    let mut r = [0.; 4];
    let input = [&[1.; 4][..], &[0.5; 4][..]];
    assert_no_alloc(|| {
        device
            .processor
            .process(&input, &mut [&mut l, &mut r], 4, &[])
    });
    // Default gain 0.5 applies to the main stereo bus only; the strict
    // fixture fails processing if any aux entry carries channels.
    assert_eq!(l, [0.5; 4]);
    assert_eq!(r, [0.25; 4]);
    assert!(!host.capture_state(id).unwrap().is_none());
    drop(device);
    host.poll();
    host.remove_instance(id);
}

fn effect_time() -> PluginTransport {
    let map =
        rizz_core::ConstantTempoMap::new(rizz_core::TempoBpm::new(120.).unwrap(), 48000).unwrap();
    PluginTransport::new(&map, 24000, true, None)
}

#[test]
fn managed_sidechain_is_aligned_and_reactivates_after_retirement() {
    let mut host = PluginHostService::new_with_clap(cache());
    let id = host.instantiate(SIDECHAIN).unwrap();
    let time = effect_time();
    // The second checkout must explicitly re-enable the aux after the
    // intervening main-only activation, at an identical rate and block size.
    for _ in 0..2 {
        let mut keyed = host.checkout_keyed_effect(id, 48_000, 4).unwrap();
        assert!(keyed.refusal.is_none(), "{:?}", keyed.refusal);
        assert_eq!(keyed.latency_samples, 0);
        assert!(matches!(
            host.checkout_processor(id, 48_000, 4),
            Err(PluginHostError::ProcessorBusy(busy)) if busy == id
        ));
        // The instance stays on its creator thread. Process and retire the
        // checkout on another thread; only the owner may change bus state.
        std::thread::spawn(move || {
            let input = [&[0.5; 9][..], &[-0.5; 9][..]];
            let left = [0., 0., 0., 1., -1., 0., 0., 0., 0.5];
            let right = [-1., 0., 0., 0., 0., 0., 0., 0.5, 1.];
            let (mut l, mut r) = ([0.; 9], [0.; 9]);
            assert_no_alloc(|| {
                keyed.processor.process_keyed_at(
                    &input,
                    &mut [&mut l, &mut r],
                    9,
                    &[],
                    time,
                    Some((&left, &right)),
                );
            });
            // Main × 0.5 + auxiliary × 0.25. Distinct impulses straddle both
            // internal block boundaries (4 + 4 + 1), including the tail.
            assert_eq!(l, [0.25, 0.25, 0.25, 0.5, 0., 0.25, 0.25, 0.25, 0.375]);
            assert_eq!(
                r,
                [-0.5, -0.25, -0.25, -0.25, -0.25, -0.25, -0.25, -0.125, 0.]
            );
            assert_no_alloc(|| {
                keyed
                    .processor
                    .process_at(&input, &mut [&mut l, &mut r], 9, &[], time.offset(9));
            });
            assert_eq!(l, [0.25; 9]);
            assert_eq!(r, [-0.25; 9]);
        })
        .join()
        .unwrap();
        host.poll();
        assert!(!host.is_active(id));
        let (mut plain, _) = host.checkout_processor(id, 48_000, 4).unwrap();
        let (mut l, mut r) = ([0.; 4], [0.; 4]);
        assert_no_alloc(|| {
            plain.process_keyed_at(
                &[&[0.5; 4], &[-0.5; 4]],
                &mut [&mut l, &mut r],
                4,
                &[],
                time,
                Some((&[1.; 4], &[1.; 4])),
            );
        });
        assert_eq!((l, r), ([0.25; 4], [-0.25; 4]));
        drop(plain);
        host.poll();
    }
    host.remove_instance(id);
}

#[test]
fn refused_or_absent_aux_reports_reason_and_runs_only_the_mains() {
    let mut host = PluginHostService::new_with_clap(cache());
    let time = effect_time();
    for (plugin, why) in [(AUXES, "activateBus"), (FX, "input 1 missing")] {
        let id = host.instantiate(plugin).unwrap();
        let mut device = host.checkout_keyed_effect(id, 48_000, 4).unwrap();
        let refusal = device
            .refusal
            .as_ref()
            .expect("report fallback")
            .to_string();
        assert!(refusal.contains(why), "{plugin}: {refusal}");
        let (mut l, mut r) = ([0.; 4], [0.; 4]);
        assert_no_alloc(|| {
            device.processor.process_keyed_at(
                &[&[1.; 4], &[-1.; 4]],
                &mut [&mut l, &mut r],
                4,
                &[],
                time,
                Some((&[1.; 4], &[-1.; 4])),
            );
        });
        assert_eq!((l, r), ([0.5; 4], [-0.5; 4]));
        drop(device);
        host.poll();
        assert!(!host.is_active(id));
        host.remove_instance(id);
    }
}

#[test]
fn multiple_inactive_aux_buses_are_tolerated() {
    let mut host = PluginHostService::new_with_clap(cache());
    let id = host.instantiate(AUXES).unwrap();
    let mut device = host.processor_for_instance(id, 48_000, 256).unwrap();
    let mut l = [0.; 4];
    let mut r = [0.; 4];
    let input = [&[1.; 4][..], &[1.; 4][..]];
    device
        .processor
        .process(&input, &mut [&mut l, &mut r], 4, &[]);
    assert_eq!(l, [0.5; 4]);
    drop(device);
    host.poll();
    host.remove_instance(id);
}

#[test]
fn multiout_instrument_renders_primary_output() {
    let mut host = PluginHostService::new_with_clap(cache());
    let id = PluginInstanceId::new();
    host.authorize_instrument(id, MULTIOUT).unwrap();
    host.instantiate_with_id(MULTIOUT, id).unwrap();
    let (mut processor, _) = host.checkout_processor(id, 48_000, 256).unwrap();
    let mut events = InstrumentEvents::with_capacity(2);
    events.note(0, 7, 60, 127);
    let mut l = [0.; 4];
    let mut r = [0.; 4];
    processor.play(&mut l, &mut r, &events);
    assert!(l.iter().any(|&s| s != 0.0), "primary output carries signal");
    drop(processor);
    host.poll();
    // State capture and restoration work for multi-bus instruments.
    let state = host.capture_state(id).unwrap().unwrap();
    host.remove_instance(id);
    host.authorize_instrument(id, MULTIOUT).unwrap();
    assert_eq!(
        host.restore_instance(MULTIOUT, "Multiout", id, Some(&state)),
        RestoreOutcome::Restored
    );
    host.remove_instance(id);
}

#[test]
fn mono_and_excessive_plugins_are_rejected_with_diagnosis() {
    let mut host = PluginHostService::new_with_clap(cache());
    let mono = host.instantiate(MONO).err().unwrap().to_string();
    assert!(mono.contains("stereo"), "{mono}");
    let wide = host.instantiate(WIDE).err().unwrap().to_string();
    assert!(!wide.is_empty());
}

#[test]
fn repeated_insertion_and_removal_is_stable() {
    let mut host = PluginHostService::new_with_clap(cache());
    for _ in 0..8 {
        let fx = host.instantiate(SIDECHAIN).unwrap();
        let aux = host.instantiate(AUXES).unwrap();
        let id = PluginInstanceId::new();
        host.authorize_instrument(id, MULTIOUT).unwrap();
        host.instantiate_with_id(MULTIOUT, id).unwrap();
        host.remove_instance(fx);
        host.remove_instance(aux);
        host.remove_instance(id);
        host.poll();
    }
}

#[test]
fn effect_automation_retirement_recall_and_stale_cache() {
    let mut cache = cache();
    let mut host = PluginHostService::new_with_clap(cache.clone());
    let id = host.instantiate(FX).unwrap();
    assert!(!host.has_editor(id));
    let mut device = host.processor_for_instance(id, 48_000, 256).unwrap();
    let mut l = [0.; 4];
    let mut r = [0.; 4];
    let input = [&[1.; 4][..], &[-1.; 4][..]];
    let events = [
        ParamEvent {
            sample_offset: 1,
            param_id: 1,
            value: 0.5,
        },
        ParamEvent {
            sample_offset: 2,
            param_id: 1,
            value: 0.25,
        },
    ];
    assert_no_alloc(|| {
        device
            .processor
            .process(&input, &mut [&mut l, &mut r], 4, &events)
    });
    assert_eq!(l, [0.5, 0.5, 0.25, 0.25]);
    assert_eq!(r, [-0.5, -0.5, -0.25, -0.25]);
    host.set_param_normalized(id, 1, 0.75).unwrap();
    assert!(host.capture_state(id).is_err());
    assert_no_alloc(|| {
        device
            .processor
            .process(&input, &mut [&mut l, &mut r], 4, &[])
    });
    assert_eq!(l, [0.75; 4]);
    std::thread::spawn(move || drop(device)).join().unwrap();
    host.poll();
    let state = host.capture_state(id).unwrap().unwrap();
    host.remove_instance(id);
    assert_eq!(
        host.restore_instance(FX, "Gain", id, Some(&state)),
        RestoreOutcome::Restored
    );
    assert_eq!(host.generic_params(id).unwrap()[0].normalized, Some(0.75));
    host.remove_instance(id);
    let truncated = &state[..state.len() - 1];
    assert!(matches!(
        host.restore_instance(FX, "Gain", id, Some(truncated)),
        RestoreOutcome::StateError(_)
    ));
    assert_eq!(host.capture_state(id).unwrap().as_deref(), Some(truncated));
    cache.entries[0].key.size += 1;
    assert!(
        PluginHostService::new_with_clap(cache)
            .instantiate(FX)
            .is_err()
    );
}

#[test]
fn live_instrument_requires_approval_and_obeys_sample_offsets() {
    let mut host = PluginHostService::new_with_clap(cache());
    let id = PluginInstanceId::new();
    assert!(host.instantiate_with_id(SYNTH, id).is_err());
    host.authorize_instrument(id, SYNTH).unwrap();
    host.instantiate_with_id(SYNTH, id).unwrap();
    assert!(host.is_instrument(id));
    let (mut processor, _) = host.checkout_processor(id, 48_000, 256).unwrap();
    host.instrument_note(id, 60, 100).unwrap();
    assert_eq!(processor.velocity(60), 100);
    host.instrument_panic(id);
    assert_eq!(processor.velocity(60), 0);
    let mut events = InstrumentEvents::with_capacity(3);
    events.parameter(0, 2, 0.25);
    events.note(1, 7, 60, 127);
    events.note(3, 7, 60, 0);
    let mut l = [0.; 4];
    let mut r = [0.; 4];
    assert_no_alloc(|| processor.play(&mut l, &mut r, &events));
    assert_eq!(l, [0., 0.25, 0.25, 0.]);
    assert_eq!(r, l);
    drop(processor);
    host.poll();
    assert!(!host.is_active(id));
}

#[test]
fn print_and_recall_across_block_boundary() {
    let path = fixture();
    let sequence = InstrumentSequence {
        notes: &[(24, 4, 60, 127)],
        length_ticks: 32,
        bpm: 125.,
        rate: 40_000,
        changes: &[(0, 2, 0.75)],
    };
    let print = sequence.render_with_state(path, SYNTH, None).unwrap();
    // At 125 BPM and 40 kHz a tick is exactly 20 frames.
    assert_eq!(print.frames.len(), 640);
    for (i, frame) in print.frames.iter().enumerate() {
        assert_eq!(
            *frame,
            [if (480..560).contains(&i) { 0.75 } else { 0. }; 2],
            "{i}"
        );
    }
    let params = instrument_parameters(path, SYNTH, Some(&print.state)).unwrap();
    assert_eq!((params[0].id, params[0].current), (2, 0.75));
    let again = InstrumentSequence {
        changes: &[],
        ..sequence
    }
    .render_with_state(path, SYNTH, Some(&print.state))
    .unwrap();
    assert_eq!(again.frames, print.frames);
}
