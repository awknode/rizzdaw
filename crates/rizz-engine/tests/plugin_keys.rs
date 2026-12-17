//! B4: real VST3 auxiliary audio through the managed host and offline engine.
#![cfg(any(windows, target_os = "linux"))]

mod common;
#[path = "../../rizz-plugin-clap/tests/common/vst_fixture.rs"]
mod vst_fixture;

use common::{BEAT, Proj, TestFactory, alloc_guard, builtin, cfg, clip, render, track};
use rizz_core::{BuiltinKind, DeviceId, DeviceKind, DeviceSlot};
use rizz_engine::automation::{Lane, Lanes, Parameter, Point, Shape};
use rizz_engine::mix::v2::{DeviceKey, Patch, Tap};
use rizz_engine::{compile, plugin_node::ClapPluginProvider};
use rizz_plugin::{CacheEntry, EntryStatus, FileKey, ScanCache};
use rizz_plugin_clap::{host_service::PluginHostService, scan_one};
use std::f32::consts::FRAC_1_SQRT_2;
use std::sync::Arc;
use vst_fixture::{SIDECHAIN, fixture};

const FRAMES: usize = 4317;

fn cache() -> ScanCache {
    let path = fixture();
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(path).unwrap(),
        status: EntryStatus::Ok {
            plugins: scan_one(path).unwrap(),
        },
    });
    cache
}

// Opposite signs and distinct periods on all four planes. No period divides
// the 256-frame automation slice; restarting the key at each split is audible.
fn main_signal(i: usize) -> [f32; 2] {
    [(1 + i % 31) as f32 / 64., -((1 + i % 47) as f32) / 128.]
}

fn trigger(i: usize) -> [f32; 2] {
    [-((1 + i % 127) as f32) / 256., (1 + i % 83) as f32 / 128.]
}

fn planes(signal: fn(usize) -> [f32; 2]) -> Vec<Vec<f32>> {
    (0..2)
        .map(|ch| (0..24000).map(|i| signal(i)[ch]).collect())
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Route {
    Unkeyed,
    DelayMain,
    DelayKey,
}

fn check(cache: &ScanCache, route: Route, automated: bool, block: usize) {
    let mut host = PluginHostService::new_with_clap(cache.clone());
    let instance = host.instantiate(SIDECHAIN).unwrap();
    let effect = Arc::new(DeviceSlot::new(
        DeviceId::new(),
        DeviceKind::Clap {
            plugin_id: SIDECHAIN.into(),
            plugin_name: "Rizz Fixture Sidechain".into(),
            instance,
            state: None,
        },
    ));
    let mut p = Proj::new();
    let key_media = p.add_media(planes(trigger));
    let mut key = track(vec![clip(key_media, 0, BEAT)]).with_mute(true);
    let mut chain = Vec::new();
    // TestFactory's Compressor is a pure 64-frame delay. Keep the delay on
    // the main for the unkeyed control, with the same muted source present.
    let delay = Arc::new(builtin(BuiltinKind::Compressor));
    if route == Route::DelayKey {
        key = key.with_devices(vec![delay]);
    } else {
        chain.push(delay);
    }
    let source = p.add_track(key);
    chain.push(effect.clone());
    let main_media = p.add_media(planes(main_signal));
    let mut main = track(vec![clip(main_media, 0, BEAT)]).with_devices(chain);
    if automated {
        let mut lanes = Lanes::default();
        lanes.lanes.push(Lane {
            device: effect.id(),
            parameter: Parameter::Plugin {
                plugin_id: SIDECHAIN.into(),
                id: 3,
            },
            points: [(0, 0.5), (5, 0.25), (18, 1.), (160, 0.75)]
                .into_iter()
                .map(|(tick, value)| Point {
                    tick,
                    value,
                    shape: Shape::Step,
                })
                .collect(),
        });
        let extra = lanes.apply(&main).unwrap();
        main = main.with_passthrough(extra);
    }
    if route != Route::Unkeyed {
        main = Patch {
            device_keys: vec![DeviceKey {
                device: effect.id(),
                source,
                tap: Tap::PreFader,
            }],
            ..Default::default()
        }
        .apply(&main)
        .unwrap();
    }
    p.add_track(main);
    let plan = compile(
        &p.doc,
        &p.media,
        &TestFactory::default(),
        &ClapPluginProvider::new(&host),
        cfg(block),
    )
    .unwrap();
    assert!(plan.report().is_clean(), "{:?}", plan.report());
    assert!(alloc_guard::is_installed());
    let (left, right) = render(plan, block, FRAMES);

    // At 48 kHz and 120 BPM one tick is 25 frames. Both paths arrive at
    // frame 64, so gain edges land at output frames 189, 514 and 4064.
    // Only the main track's final centre pan applies to the fixture output.
    for (frame, (&l, &r)) in left.iter().zip(&right).enumerate() {
        let expected = if let Some(i) = frame.checked_sub(64) {
            let gain = match frame {
                _ if !automated => 0.5,
                0..189 => 0.5,
                189..514 => 0.25,
                514..4064 => 1.,
                _ => 0.75,
            };
            let mut wet = main_signal(i).map(|x| x * gain);
            if route != Route::Unkeyed {
                for (x, k) in wet.iter_mut().zip(trigger(i)) {
                    *x += k * 0.25;
                }
            }
            wet.map(|x| x * FRAC_1_SQRT_2)
        } else {
            [0.; 2]
        };
        assert_eq!(
            [l, r].map(f32::to_bits),
            expected.map(f32::to_bits),
            "{route:?}, automated={automated}, block={block}, frame={frame}"
        );
    }
}

#[test]
fn vst3_key_aligns_both_directions_across_dense_automation_splits() {
    let cache = cache();
    // One value per running sample: the 4096 callback spans 16 slices,
    // 480 has a partial second slice, and 37 is shorter than the delay.
    for block in [37, 480, 4096] {
        for route in [Route::DelayMain, Route::DelayKey, Route::Unkeyed] {
            check(&cache, route, true, block);
        }
    }
}

#[test]
fn vst3_direct_key_and_unkeyed_default_gain_preserve_stereo() {
    let cache = cache();
    for route in [Route::Unkeyed, Route::DelayMain, Route::DelayKey] {
        check(&cache, route, false, 512);
    }
}
