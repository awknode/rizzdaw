//! Exercise the native ABI through a real module, including the scanner child.
#![cfg(any(windows, target_os = "linux"))]
mod common;
#[path = "common/vst_fixture.rs"]
mod vst_fixture;
use common::alloc_guard::{CountingAlloc, assert_no_alloc};
use rizz_core::{PluginInstanceId, plugin_api::ParamEvent};
use rizz_plugin::{CacheEntry, ChildScanner, FileKey, ScanCache};
use rizz_plugin_clap::{
    InstrumentEvents, InstrumentSequence,
    host_service::{PluginHostService, RestoreOutcome},
    instrument_parameters,
};
use vst_fixture::{FX, SYNTH, fixture};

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
    assert_eq!(cache.plugins().count(), 2, "{cache:?}");
    assert!(
        cache
            .plugins()
            .any(|p| p.id == FX && p.is_supported_phase1() && p.is_effect)
    );
    assert!(cache.trusted_instrument(SYNTH).is_ok());
    cache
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
