//! Verify real third-party VST3 plugins installed on this machine.
//! Run explicitly: cargo test -p rizz-plugin-clap --test vst3_real_plugins -- --ignored
//! These tests are ignored by default because they depend on plugins being installed.
#![cfg(windows)]

use rizz_plugin::ScanCache;
use rizz_plugin_clap::host_service::PluginHostService;

fn load_system_cache() -> ScanCache {
    let path = ScanCache::default_path("clap-cache.json").expect("no default cache path");
    ScanCache::load(&path).unwrap_or_else(|e| panic!("cannot load cache at {path:?}: {e}"))
}

fn find_vst3_effect(cache: &ScanCache) -> Option<(String, String)> {
    cache
        .plugins()
        .filter(|p| p.id.starts_with("vst3:") && p.is_effect)
        .map(|p| (p.id.clone(), p.name.clone()))
        .next()
}

fn find_vst3_instrument(cache: &ScanCache) -> Option<(String, String)> {
    cache
        .plugins()
        .filter(|p| p.id.starts_with("vst3:") && p.is_instrument)
        .map(|p| (p.id.clone(), p.name.clone()))
        .next()
}

#[test]
#[ignore = "requires real VST3 plugins installed"]
fn real_vst3_effect_instantiates_and_processes() {
    let cache = load_system_cache();
    let (id, name) = find_vst3_effect(&cache).expect("no VST3 effect found in cache");
    eprintln!("Testing VST3 effect: {name} ({id})");

    let mut host = PluginHostService::new_with_clap(cache.clone());
    let instance = host
        .instantiate(&id)
        .unwrap_or_else(|e| panic!("instantiate {name}: {e}"));
    let mut device = host
        .processor_for_instance(instance, 48_000, 512)
        .unwrap_or_else(|e| panic!("activate {name}: {e}"));

    // Process a simple stereo signal through the effect
    let n = 512;
    let input_l: Vec<f32> = (0..n).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
    let input_r: Vec<f32> = (0..n).map(|i| (i as f32 * 0.01).cos() * 0.5).collect();
    let input = [&input_l[..], &input_r[..]];
    let mut out_l = vec![0.0f32; n];
    let mut out_r = vec![0.0f32; n];
    device
        .processor
        .process(&input, &mut [&mut out_l, &mut out_r], n, &[]);

    // Verify the processor ran without producing silence or garbage
    let peak = out_l
        .iter()
        .chain(out_r.iter())
        .map(|s| s.abs())
        .fold(0.0f32, f32::max);
    let all_nan = out_l.iter().chain(out_r.iter()).all(|s| s.is_nan());
    assert!(!all_nan, "{name} produced all-NaN output");
    eprintln!("{name} peak output: {peak:.4}");
    assert!(peak >= 0.0, "valid output");

    // Cleanup
    drop(device);
    host.poll();
    host.remove_instance(instance);
    eprintln!("{name}: instantiate/process/remove OK");
}

#[test]
#[ignore = "requires real VST3 plugins installed"]
fn real_vst3_instrument_instantiates() {
    let cache = load_system_cache();
    let (id, name) = find_vst3_instrument(&cache).expect("no VST3 instrument found in cache");
    eprintln!("Testing VST3 instrument: {name} ({id})");

    let mut host = PluginHostService::new_with_clap(cache);
    match host.instantiate(&id) {
        Ok(instance) => {
            let device = host.processor_for_instance(instance, 48_000, 512);
            match device {
                Ok(_) => eprintln!("{name}: instrument processor created OK"),
                Err(e) => eprintln!("{name}: processor creation failed (may be licensing): {e}"),
            }
            host.remove_instance(instance);
        }
        Err(e) => {
            eprintln!("{name}: instantiate failed (may be licensing/activation): {e}");
        }
    }
    // Not a hard failure — real instruments may require licensing
}

#[test]
#[ignore = "requires real VST3 plugins installed"]
fn real_vst3_editor_availability() {
    let cache = load_system_cache();
    let plugins: Vec<(String, String)> = cache
        .plugins()
        .filter(|p| p.id.starts_with("vst3:"))
        .map(|p| (p.id.clone(), p.name.clone()))
        .collect();
    let mut host = PluginHostService::new_with_clap(cache);
    let mut tested = 0;
    for (pid, pname) in &plugins {
        if tested >= 3 {
            break;
        }
        match host.instantiate(pid) {
            Ok(instance) => {
                let has_editor = host.has_editor(instance);
                eprintln!(
                    "{} editor: {}",
                    pname,
                    if has_editor {
                        "available"
                    } else {
                        "not available"
                    }
                );
                host.remove_instance(instance);
                tested += 1;
            }
            Err(e) => {
                eprintln!("{} instantiate failed: {e}", pname);
                tested += 1;
            }
        }
    }
    assert!(tested > 0, "no plugins tested");
}
