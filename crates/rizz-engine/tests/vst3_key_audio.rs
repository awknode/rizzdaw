//! Original native detector module. Scan → instantiate → negotiated checkout →
//! graph → live and offline output. No installed plug-in or audio device.
#![cfg(any(windows, target_os = "linux"))]
mod common;
#[path = "../../rizz-plugin-clap/tests/common/vst_fixture.rs"]
mod vst_fixture;

use common::*;
use rizz_core::{
    BuiltinKind, DeviceKind,
    engine_api::{EngineCommandSink, TransportCmd},
};
use rizz_engine::{
    Engine,
    automation::{Lane, Lanes, Parameter, Point, Shape},
    compile,
    mix::v2::{DeviceKey, Patch, Tap},
    plugin_node::ClapPluginProvider,
};
use rizz_plugin::{CacheEntry, EntryStatus, FileKey, ScanCache};
use rizz_plugin_clap::{
    host_service::{PluginHostService, RestoreOutcome},
    scan_one,
};
use std::{env, path::PathBuf, process::Command, sync::Arc};

fn cache() -> ScanCache {
    let path = vst_fixture::fixture();
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(path).unwrap(),
        status: EntryStatus::Ok {
            plugins: scan_one(path).unwrap(),
        },
    });
    cache
}

#[test]
fn native_key_audio() {
    if env::var("RIZZ_VST3_DETECTORS").as_deref() != Ok("1") {
        let target =
            PathBuf::from(env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into()));
        let status = Command::new(env::current_exe().unwrap())
            .args(["--exact", "native_key_audio", "--nocapture"])
            .env("CARGO_TARGET_DIR", target.join("vst3-detector-tests"))
            .env("RIZZ_VST3_DETECTORS", "1")
            .env_remove("RIZZ_MAIN_ONLY")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let cache = cache();
    assert_eq!(cache.plugins().count(), 2);
    for (name, width) in [("Key Mono", 1), ("Key Stereo", 2)] {
        let id = &cache.plugins().find(|d| d.name == name).unwrap().id;
        for (post, bypassed) in [(false, false), (true, false), (false, true)] {
            for delay_key in [false, true] {
                let mut project = Proj::new();
                let mut kick = dc(0., 24000);
                for i in [25, 63, 64, 99, 100, 127, 128, 180] {
                    kick[i] = 0.5;
                }
                let key_media = project.add_media(vec![kick, dc(0., 24000)]);
                let mut bass = dc(1., 24000);
                bass[180] = 0.; // loud key with zero main must stay silent
                let main_media = project.add_media(vec![bass, dc(0., 24000)]);
                let mut source = hard_left(track(vec![clip(key_media, 0, BEAT)])).with_mute(true);
                let slot = plugin_slot(id).with_enabled(!bypassed);
                let DeviceKind::Clap { instance, .. } = *slot.kind() else {
                    unreachable!()
                };
                let device = slot.id();
                let delay = Arc::new(builtin(BuiltinKind::Compressor));
                let mut inserts = vec![];
                if delay_key {
                    source = source.with_devices(vec![delay]);
                } else {
                    inserts.push(delay);
                }
                inserts.push(Arc::new(slot));
                let owner = hard_left(track(vec![clip(main_media, 0, BEAT)])).with_devices(inserts);
                let route = DeviceKey {
                    device,
                    source: source.id(),
                    tap: if post { Tap::PostFader } else { Tap::PreFader },
                };
                let owner = Patch {
                    device_keys: vec![route],
                    ..Patch::default()
                }
                .apply(&owner)
                .unwrap();
                let mut lanes = Lanes::default();
                lanes.lanes.push(Lane {
                    device,
                    parameter: Parameter::Plugin {
                        plugin_id: id.clone(),
                        id: 1,
                    },
                    points: vec![
                        Point {
                            tick: 0,
                            value: 0.5,
                            shape: Shape::Step,
                        },
                        Point {
                            tick: 4,
                            value: 0.25,
                            shape: Shape::Step,
                        },
                    ],
                });
                let fields = lanes.apply(&owner).unwrap();
                project.add_track(owner.with_passthrough(fields));
                project.add_track(source);
                let mut host = PluginHostService::new_with_clap(cache.clone());
                host.instantiate_with_id(id, instance).unwrap();
                let saved = host.capture_state(instance).unwrap().unwrap();
                host.remove_instance(instance);
                assert_eq!(
                    host.restore_instance(id, name, instance, Some(&saved)),
                    RestoreOutcome::Restored
                );
                for live in [false, true] {
                    let block = if live { 127 } else { 256 };
                    let plan = compile(
                        &project.doc,
                        &project.media,
                        &TestFactory::default(),
                        &ClapPluginProvider::new(&host),
                        cfg(block),
                    )
                    .unwrap();
                    assert!(plan.report().is_clean(), "{:?}", plan.report().warnings);
                    assert_eq!(plan.device_available(device), Some(true));
                    assert_eq!(host.key_input_width(instance), Some(width));
                    assert_eq!(plan.output_latency(), 65);
                    let (left, right) = if live {
                        let mut parts = Engine::create(cfg(block)).unwrap();
                        parts.handle.submit_plan(Arc::new(plan)).unwrap();
                        parts.handle.transport(TransportCmd::Play).unwrap();
                        let (mut left, mut right) = (vec![0.; 320], vec![0.; 320]);
                        let mut start = 0;
                        for n in [13, 91, 127, 89] {
                            let end = start + n;
                            assert_no_alloc(|| {
                                parts.engine.process_block(
                                    &mut [&mut left[start..end], &mut right[start..end]],
                                    n,
                                )
                            });
                            start = end;
                        }
                        (left, right)
                    } else {
                        render(plan, block, 320)
                    };
                    for (i, sample) in left.into_iter().enumerate() {
                        let frame = i.saturating_sub(65);
                        let gain = if frame < 100 { 0.5 } else { 0.25 };
                        let expected = if i < 65 || frame == 180 {
                            0.
                        } else if bypassed {
                            1.
                        } else if !post && matches!(frame, 25 | 63 | 64 | 99 | 100 | 127 | 128) {
                            gain * if width == 1 { 0.75 } else { 0.5 }
                        } else {
                            gain
                        };
                        // TransportCmd::Play has the mandated 5 ms start fade;
                        // offline starts immediately at full level (R-ENG-04/06).
                        let transport = if live {
                            (i + 1).min(240) as f32 / 240.
                        } else {
                            1.
                        };
                        assert_eq!(
                            sample,
                            expected * transport,
                            "{name} live={live} post={post} delay_key={delay_key} i={i}"
                        );
                        assert_eq!(right[i], 0.);
                    }
                    host.poll();
                }
                let (mut ordinary, _) = host.checkout_processor(instance, SR, 64).unwrap();
                assert_eq!(host.keyed_activation(instance), Some(false));
                use rizz_core::plugin_api::PluginProcessor;
                let mut dry = [0.; 4];
                assert_no_alloc(|| {
                    ordinary.process(&[&[1.; 4], &[0.; 4]], &mut [&mut dry, &mut [0.; 4]], 4, &[])
                });
                assert_eq!(dry[0], 0.);
                assert!(dry[1..].iter().all(|v| *v > 0.));
                // Change a persistent value with no key, retire it, then
                // reconstruct a keyed instance from that new state.
                host.set_param(instance, 1, 0.375).unwrap();
                ordinary.process(&[&[1.; 4], &[0.; 4]], &mut [&mut dry, &mut [0.; 4]], 4, &[]);
                drop(ordinary);
                host.poll();
                let state = host.capture_state(instance).unwrap().unwrap();
                assert_ne!(state, saved);
                host.remove_instance(instance);
                assert_eq!(
                    host.restore_instance(id, name, instance, Some(&state)),
                    RestoreOutcome::Restored
                );
                let (mut keyed, latency) = host.checkout_with_key(instance, SR, 64, true).unwrap();
                assert_eq!(latency, 1);
                assert!(host.checkout_processor(instance, SR, 64).is_err());
                let side = [0., 1., 0.5, 0.];
                assert_no_alloc(|| {
                    keyed.process(
                        &[&[1.; 4], &[0.; 4], &side, &side.map(|x| -x)],
                        &mut [&mut dry, &mut [0.; 4]],
                        4,
                        &[],
                    )
                });
                assert_eq!(
                    dry,
                    if width == 1 {
                        [0., 0.375, 0.375, 0.375]
                    } else {
                        [0., 0.375, 0., 0.1875]
                    }
                );
            }
        }
    }
}
