//! B4: real CLAP auxiliary inputs through the managed checkout boundary.
mod common;

use common::alloc_guard::assert_no_alloc;
use rizz_core::{ConstantTempoMap, TempoBpm, plugin_api::ParamEvent};
use rizz_plugin::{CacheEntry, EntryStatus, FileKey, ScanCache};
use rizz_plugin_clap::{
    PluginTransport,
    host_service::{ManagedProcessor, PluginHostEvent, PluginHostService},
    scan_one,
};
use std::{env, path::PathBuf, process::Command};

#[global_allocator]
static ALLOC: common::alloc_guard::CountingAlloc = common::alloc_guard::CountingAlloc;

const CHILD: &str = "RIZZ_CLAP_KEYS_CHILD";
const BLOCK: usize = 64;
const FRAMES: usize = 2 * BLOCK + 11;

#[test]
#[ignore = "requires B4 fixture builds in RIZZ_CLAP_MATRIX"]
fn keyed_layouts() {
    let root = PathBuf::from(env::var_os("RIZZ_CLAP_MATRIX").expect("set RIZZ_CLAP_MATRIX"));
    let Ok(policy) = env::var(CHILD) else {
        for policy in ["default", "0", "1"] {
            let mut cmd = Command::new(env::current_exe().unwrap());
            cmd.args(["--ignored", "--exact", "keyed_layouts", "--nocapture"])
                .env(CHILD, policy)
                .env_remove("RIZZ_MAIN_ONLY");
            if policy != "default" {
                cmd.env("RIZZ_MAIN_ONLY", policy);
            }
            let result = cmd.output().unwrap();
            let stdout = String::from_utf8_lossy(&result.stdout);
            let stderr = String::from_utf8_lossy(&result.stderr);
            let marker = format!("B4 CLAP completed: {policy}");
            assert!(
                result.status.success() && stderr.lines().any(|line| line == marker),
                "policy {policy}: {}\n{stdout}\n{stderr}",
                result.status
            );
            eprintln!("{marker}");
        }
        return;
    };
    assert!(matches!(policy.as_str(), "default" | "0" | "1"));
    assert_eq!(
        env::var("RIZZ_MAIN_ONLY").ok().as_deref(),
        (policy != "default").then_some(policy.as_str())
    );
    let enabled = policy == "1";
    for case in ["b4stereo", "b4mono", "b4neutral", "b4refuse", "key", "fail"] {
        eprintln!("policy {policy}: {case}");
        let path = root.join(format!("{case}.clap"));
        let id = format!("org.rizzdaw.layout.{case}");
        let plugins = scan_one(&path).unwrap();
        assert_eq!(plugins.len(), 1);
        let d = &plugins[0];
        assert_eq!(d.id, id);
        assert!(!d.is_instrument);
        let ports = d.audio_ports.as_ref().expect("expected a successful probe");
        assert_eq!(ports.inputs == [2] && ports.outputs == [2], enabled);
        assert_eq!(
            d.features
                .iter()
                .any(|f| f.starts_with("rizz:unsupported:")),
            !enabled
        );
        let mut cache = ScanCache::new();
        cache.upsert(CacheEntry {
            key: FileKey::from_file(&path).unwrap(),
            status: EntryStatus::Ok { plugins },
        });
        let mut host = PluginHostService::new_with_clap(cache);
        if !enabled {
            assert!(
                host.instantiate(&id).is_err(),
                "{case} accepted under {policy}"
            );
            continue;
        }

        let instance = host.instantiate(&id).unwrap();
        let released = PluginHostEvent::ProcessorReleased { instance };
        // The legacy `key` and `fail` fixtures accept set_active(true)
        // but refuse component activation until the auxiliary is disabled.
        // `fail` also rejects the first unkeyed retry. Never hand out a
        // processor in that case; a fresh checkout requires clean rollback.
        if case == "fail" {
            assert!(host.checkout_keyed_effect(instance, 48_000, BLOCK).is_err());
            assert!(host.checked_out_instances().is_empty());
            assert!(!host.is_active(instance));
        }
        let mut checkout = host.checkout_keyed_effect(instance, 48_000, BLOCK).unwrap();
        let refused = matches!(case, "b4refuse" | "key" | "fail");
        assert_eq!(
            checkout.refusal.is_some(),
            refused,
            "{case}: {:?}",
            checkout.refusal
        );
        if case == "key" {
            // The legacy fixture also has a seven-frame delay. A dry
            // passthrough or a fallback without latency would fail here.
            assert_eq!(checkout.latency_samples, 7);
            let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), 48_000).unwrap();
            let time = PluginTransport::new(&map, 0, true, None);
            let (mut left, mut right) = ([f32::NAN; FRAMES], [f32::NAN; FRAMES]);
            assert_no_alloc(|| {
                checkout.processor.process_keyed_at(
                    &[&[0.5; FRAMES], &[-0.25; FRAMES]],
                    &mut [&mut left, &mut right],
                    FRAMES,
                    &[],
                    time,
                    Some((&[1.; FRAMES], &[1.; FRAMES])),
                );
            });
            assert_eq!(left[..7], [0.; 7]);
            assert_eq!(right[..7], [0.; 7]);
            assert_eq!(left[7..], [0.5; FRAMES - 7]);
            assert_eq!(right[7..], [-0.25; FRAMES - 7]);
            drop(checkout);
            assert!(host.poll().contains(&released));
            continue;
        }
        let expected = match case {
            "b4mono" => Key::Mono,
            _ if refused => Key::Silent,
            _ => Key::Stereo,
        };
        check(&mut checkout.processor, 0, true, expected);
        // Missing input must clear the preceding nonzero key, even without
        // the activation extension. Resuming it must not require a checkout.
        check(&mut checkout.processor, 1, false, Key::Silent);
        check(&mut checkout.processor, 2, true, expected);
        drop(checkout);
        assert!(host.poll().contains(&released));
        assert!(!host.is_active(instance));

        let (mut ordinary, _) = host.checkout_processor(instance, 48_000, BLOCK).unwrap();
        check(&mut ordinary, 3, true, Key::Silent);
        drop(ordinary);
        assert!(host.poll().contains(&released));
        let mut restored = host.checkout_keyed_effect(instance, 48_000, BLOCK).unwrap();
        assert_eq!(restored.refusal.is_some(), refused);
        check(&mut restored.processor, 4, true, expected);
        drop(restored);
        assert!(host.poll().contains(&released));
    }
    eprintln!("B4 CLAP completed: {policy}");
}

#[derive(Clone, Copy)]
enum Key {
    Silent,
    Mono,
    Stereo,
}

fn check(processor: &mut ManagedProcessor, pass: usize, supply: bool, expected: Key) {
    let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), 48_000).unwrap();
    let time = PluginTransport::new(&map, (pass * FRAMES) as i64, true, None);
    let plane = |period: usize, scale: f32| -> [f32; FRAMES] {
        std::array::from_fn(|i| (1 + (pass * FRAMES + i) % period) as f32 * scale)
    };
    let (l, r) = (plane(31, 1. / 64.), plane(47, -1. / 128.));
    let (kl, kr) = (plane(127, -1. / 256.), plane(83, 1. / 128.));
    let (kl, kr) = if pass == 4 {
        // Both inputs end inside different chunks. Preserve the final
        // partial samples on each plane and clear only the missing suffix.
        (&kl[..BLOCK + 6], &kr[..2 * BLOCK + 3])
    } else {
        (kl.as_slice(), kr.as_slice())
    };
    let key = supply.then_some((kl, kr));
    // Distinguish real fallback processing from a dry copy; restore unity
    // inside the last short chunk for the next call on this instance.
    let events = [(BLOCK + 1, 0.5), (2 * BLOCK + 3, 1.)].map(|(offset, value)| ParamEvent {
        param_id: rizz_test_plugin::PARAM_GAIN,
        sample_offset: offset as u32,
        value,
    });
    let (mut left, mut right) = ([f32::NAN; FRAMES], [f32::NAN; FRAMES]);
    assert_no_alloc(|| {
        processor.process_keyed_at(
            &[&l, &r],
            &mut [&mut left, &mut right],
            FRAMES,
            &events,
            time,
            key,
        );
    });
    for i in 0..FRAMES {
        let gain = if (BLOCK + 1..2 * BLOCK + 3).contains(&i) {
            0.5
        } else {
            1.
        };
        let sample = |plane: &[f32]| plane.get(i).copied().unwrap_or(0.);
        let [a, b] = match expected {
            Key::Silent => [0.; 2],
            Key::Mono => [sample(kl); 2],
            Key::Stereo => [sample(kl), sample(kr)],
        };
        let want = [l[i] * gain + a * 0.25, r[i] * gain + b * 0.25];
        assert_eq!(
            [left[i], right[i]].map(f32::to_bits),
            want.map(f32::to_bits),
            "pass {pass}, sample {i}"
        );
    }
}
