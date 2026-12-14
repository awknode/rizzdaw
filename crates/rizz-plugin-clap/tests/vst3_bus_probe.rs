//! Probe VST3 bus layouts of installed plugins. Ignored by default.
#![cfg(windows)]

use rizz_plugin::ScanCache;
use rizz_plugin_clap::host_service::PluginHostService;

/// List each VST3 plugin's cache state for diagnosis.
#[test]
#[ignore = "requires real VST3 plugins installed"]
fn vst3_cache_layout_report() {
    let path = ScanCache::default_path("clap-cache.json").unwrap();
    let cache = ScanCache::load(&path).unwrap();
    for p in cache.plugins() {
        if !p.id.starts_with("vst3:") {
            continue;
        }
        eprintln!(
            "{}: effect={} instrument={} audio_ports={:?}",
            p.name, p.is_effect, p.is_instrument, p.audio_ports
        );
    }
}

/// Try instantiating Massive (the only VST3 with a cached layout).
#[test]
#[ignore = "requires real VST3 plugins installed"]
fn massive_instrument_lifecycle() {
    use rizz_core::PluginInstanceId;
    let path = ScanCache::default_path("clap-cache.json").unwrap();
    let cache = ScanCache::load(&path).unwrap();
    let massive_id = cache
        .plugins()
        .find(|p| p.name == "Massive" && p.id.starts_with("vst3:"))
        .expect("Massive not found")
        .id
        .clone();
    eprintln!("Massive: id={massive_id}");

    let mut host = PluginHostService::new_with_clap(cache);
    let iid = PluginInstanceId::new();

    // Without trust, must fail
    assert!(host.instantiate(&massive_id).is_err());
    eprintln!("Massive correctly refused without trust");

    // Authorize, then instantiate
    host.authorize_instrument(iid, &massive_id)
        .expect("authorize failed");
    match host.instantiate_with_id(&massive_id, iid) {
        Ok(()) => {
            let instance = iid;
            eprintln!("Massive instantiated successfully");
            let has_editor = host.has_editor(instance);
            eprintln!("Massive editor: {has_editor}");

            // Try creating a processor
            match host.processor_for_instance(instance, 48_000, 512) {
                Ok(mut device) => {
                    eprintln!("Massive processor created");
                    // Process silence through the instrument
                    let n = 512usize;
                    let input_l = vec![0.0f32; n];
                    let input_r = vec![0.0f32; n];
                    let input = [&input_l[..], &input_r[..]];
                    let mut out_l = vec![0.0f32; n];
                    let mut out_r = vec![0.0f32; n];
                    device
                        .processor
                        .process(&input, &mut [&mut out_l, &mut out_r], n, &[]);
                    eprintln!("Massive processed {n} frames without crash");
                    drop(device);
                }
                Err(e) => eprintln!("Massive processor creation failed (may be licensing): {e}"),
            }
            host.poll();
            host.remove_instance(instance);
            eprintln!("Massive removed cleanly");
        }
        Err(e) => {
            eprintln!("Massive instantiate failed after trust (may be licensing): {e}");
        }
    }
}
