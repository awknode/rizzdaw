//! Real CLAP ABI matrix, with independent strict and main-only processes.
mod common;

use common::alloc_guard::assert_no_alloc;
use rizz_core::{
    ConstantTempoMap, PluginInstanceId, TempoBpm,
    plugin_api::{ParamEvent, PluginInstance},
};
use rizz_plugin::{CacheEntry, EntryStatus, FileKey, ScanCache};
use rizz_plugin_clap::{
    ClapInstance, InstrumentEvents, InstrumentSequence, PluginTransport,
    host_service::PluginHostService, instrument_parameters, scan_one,
};
use std::{path::Path, process::Command};

#[global_allocator]
static ALLOC: common::alloc_guard::CountingAlloc = common::alloc_guard::CountingAlloc;

#[test]
#[ignore = "requires T-179 fixture builds in RIZZ_CLAP_MATRIX"]
fn layouts() {
    let root = std::path::PathBuf::from(std::env::var_os("RIZZ_CLAP_MATRIX").unwrap());
    if std::env::var_os("RIZZ_MATRIX_CHILD").is_none() {
        for policy in ["1", "0"] {
            assert!(
                Command::new(std::env::current_exe().unwrap())
                    .args(["--ignored", "--exact", "layouts", "--nocapture"])
                    .env("RIZZ_MAIN_ONLY", policy)
                    .env("RIZZ_MATRIX_CHILD", "1")
                    .status()
                    .unwrap()
                    .success()
            );
        }
        return;
    }
    let enabled = std::env::var("RIZZ_MAIN_ONLY").unwrap() == "1";
    for case in [
        "key",
        "neutral",
        "refuse",
        "change",
        "fail",
        "pass",
        "mandatory",
        "invalid",
        "aux",
        "multi",
    ] {
        eprintln!("main-only={enabled}: {case}");
        let path = root.join(format!("{case}.clap"));
        let id = format!("org.rizzdaw.layout.{case}");
        let plugins = scan_one(&path).unwrap();
        assert_eq!(plugins.len(), 1);
        let d = &plugins[0];
        assert_eq!(d.id, id);
        let synth = matches!(case, "aux" | "multi");
        assert_eq!(d.is_instrument, synth);
        let extra = !matches!(case, "pass" | "change");
        let supported = !matches!(case, "mandatory" | "invalid") && (enabled || !extra);
        let layout = d
            .audio_ports
            .as_ref()
            .expect("policy failure is not probe failure");
        assert_eq!(
            layout.outputs == [2]
                && if synth {
                    layout.inputs.is_empty()
                } else {
                    layout.inputs == [2]
                },
            supported
        );
        assert_eq!(
            d.features.iter().any(|s| s == "rizz:main-only"),
            extra && supported
        );
        assert_eq!(
            d.features
                .iter()
                .any(|s| s.starts_with("rizz:unsupported:")),
            !supported
        );
        let mut cache = ScanCache::new();
        cache.upsert(CacheEntry {
            key: FileKey::from_file(&path).unwrap(),
            status: EntryStatus::Ok { plugins },
        });
        let mut host = PluginHostService::new_with_clap(cache);
        if synth {
            synth_case(&mut host, &path, &id, supported);
        } else if supported {
            effect(&path, &id, case, enabled);
            if matches!(case, "key" | "pass") {
                measure(&mut host, &id);
            }
        } else {
            assert!(host.instantiate(&id).is_err());
            assert!(
                ClapInstance::load(&path, &id)
                    .and_then(|mut i| i.activate(48000, 64))
                    .is_err()
            );
        }
    }
}

fn measure(host: &mut PluginHostService, id: &str) {
    let slot = host.instantiate(id).unwrap();
    let (mut processor, latency) = host.checkout_processor(slot, 48000, 256).unwrap();
    assert_eq!(latency, if id.ends_with("key") { 7 } else { 0 });
    let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), 48000).unwrap();
    let mut left = [0.; 256];
    let mut right = [0.; 256];
    let mut run = |offset: usize| {
        processor.process_at(
            &[&[0.5; 256], &[-0.25; 256]],
            &mut [&mut left, &mut right],
            256,
            &[],
            PluginTransport::new(&map, (offset * 256) as i64, true, None),
        );
    };
    for i in 0..100 {
        run(i);
    }
    let now = std::time::Instant::now();
    assert_no_alloc(|| {
        for i in 100..4100 {
            run(i);
        }
    });
    eprintln!("{id}: 4000 x 256 guarded calls: {:?}", now.elapsed());
    assert_eq!(left, [0.5; 256]);
    assert_eq!(right, [-0.25; 256]);
}

fn effect(path: &Path, id: &str, case: &str, enabled: bool) {
    let mut i = ClapInstance::load(path, id).unwrap();
    let state = i.save_state().unwrap();
    if case == "change" && !enabled {
        assert!(i.load_state(&state).is_err());
        assert!(i.activate(48000, 64).is_err());
        return;
    }
    i.load_state(&state).unwrap();
    if case == "refuse" {
        let error = i.activate(48000, 64).unwrap_err();
        assert!(
            error.to_string().contains("refused active=false"),
            "{error}"
        );
        assert!(!i.is_active());
        return;
    }
    if case == "fail" {
        assert!(i.activate(48000, 64).is_err());
        assert!(!i.is_active());
    }
    for block in [64, 512, 4096] {
        i.activate(48000, block).unwrap();
        let delay = if case == "key" { 7 } else { 0 };
        assert_eq!(i.latency_samples() as usize, delay);
        let mut p = i.audio_processor().unwrap();
        let mut l = [f32::NAN; 4101];
        let mut r = l;
        let event = ParamEvent {
            param_id: rizz_test_plugin::PARAM_GAIN,
            value: 0.5,
            sample_offset: 65,
        };
        assert_no_alloc(|| {
            p.process(
                &[&[1.; 4101], &[-0.25; 4101], &[9.; 4101]],
                &mut [&mut l, &mut r],
                4101,
                &[event],
            )
        });
        for j in 0..4101 {
            let x = if j < delay {
                0.
            } else if j < 65 + delay {
                1.
            } else {
                0.5
            };
            assert_eq!((l[j], r[j]), (x, -0.25 * x), "frame {j}");
        }
        drop(p);
        i.deactivate();
        i.load_state(&state).unwrap();
    }
}

fn synth_case(host: &mut PluginHostService, path: &Path, id: &str, supported: bool) {
    let slot = PluginInstanceId::new();
    assert!(host.instantiate_with_id(id, slot).is_err());
    let seq = InstrumentSequence {
        notes: &[(0, 48, 60, 127)],
        length_ticks: 48,
        bpm: 120.,
        rate: 48000,
        changes: &[(20, 73, 0.5)],
    };
    if !supported {
        assert!(host.authorize_instrument(slot, id).is_err());
        assert!(seq.render(path, id).is_err());
        return;
    }
    host.authorize_instrument(slot, id).unwrap();
    host.instantiate_with_id(id, slot).unwrap();
    let (mut p, latency) = host.checkout_processor(slot, 48000, 64).unwrap();
    assert_eq!(latency, 7);
    let mut events = InstrumentEvents::with_capacity(4);
    events.parameter(0, 73, 64.);
    events.note(0, 1, 60, 127);
    let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), 48000).unwrap();
    for (pos, n) in [(93, 7), (0, 64), (8192, 9), (1, 1)] {
        let time = PluginTransport::new(&map, pos, true, (pos < 100).then_some((0, 100)));
        let mut l = [f32::NAN; 64];
        let mut r = l;
        assert_no_alloc(|| p.play_at(&mut l[..n], &mut r[..n], &events, time));
        events.clear();
        let x = if pos == 93 { 0. } else { 0.5 };
        assert!(l[..n].iter().all(|s| *s == x));
        assert!(r[..n].iter().all(|s| *s == -x));
    }
    drop(p);
    host.poll();
    let state = b"RZP1\x20";
    assert_eq!(
        instrument_parameters(path, id, Some(state)).unwrap()[0].current,
        0.25
    );
    let print = seq.render_with_state(path, id, Some(state)).unwrap();
    assert_eq!(print.state, b"RZP1\x40");
    assert_eq!(print.frames.len(), 1205);
    for (index, pair) in print.frames.iter().enumerate() {
        let x = match index {
            0..500 => 0.25,
            500..1200 => 0.5,
            _ => 0.0625,
        };
        assert_eq!(*pair, [x, -x]);
    }
}
