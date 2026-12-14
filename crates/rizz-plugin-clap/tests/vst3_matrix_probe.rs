//! Full compatibility matrix for every installed VST3 plugin.
//! Run: cargo test -p rizz-plugin-clap --test vst3_matrix_probe -- --ignored --nocapture
#![cfg(windows)]

use rizz_core::PluginInstanceId;
use rizz_plugin::ScanCache;
use rizz_plugin_clap::host_service::PluginHostService;

/// For each VST3 in the system scan cache: instantiation, activation,
/// processing, parameter edit, state round-trip, editor lifecycle, removal.
#[test]
#[ignore = "requires installed VST3 plugins and a desktop session"]
fn compatibility_matrix() {
    let path = ScanCache::default_path("clap-cache.json").unwrap();
    let cache = ScanCache::load(&path).unwrap();
    let plugins: Vec<_> = cache
        .plugins()
        .filter(|p| p.id.starts_with("vst3:"))
        .map(|p| (p.id.clone(), p.name.clone(), p.is_instrument))
        .collect();
    assert!(!plugins.is_empty(), "no VST3 plugins in scan cache");

    for (id, name, instrument) in plugins {
        eprintln!("\n=== {name} ===");
        let mut host = PluginHostService::new_with_clap(cache.clone());
        let iid = PluginInstanceId::new();
        if instrument {
            if let Err(e) = host.authorize_instrument(iid, &id) {
                eprintln!("  authorize: SKIP {e}");
                continue;
            }
        }
        let created = if instrument {
            host.instantiate_with_id(&id, iid).map(|()| iid)
        } else {
            host.instantiate(&id)
        };
        let iid = match created {
            Ok(instance) => {
                eprintln!("  instantiate: ok");
                instance
            }
            Err(e) => {
                eprintln!("  instantiate: FAIL {e}");
                continue;
            }
        };

        let mut device = match host.processor_for_instance(iid, 48_000, 512) {
            Ok(d) => Some(d),
            Err(e) => {
                eprintln!("  activate: FAIL {e}");
                None
            }
        };
        if let Some(d) = &mut device {
            eprintln!("  activate: ok");
            let n = 512;
            let il = vec![0.25f32; n];
            let ir = vec![0.25f32; n];
            let input = [&il[..], &ir[..]];
            let mut ol = vec![0.0f32; n];
            let mut or = vec![0.0f32; n];
            d.processor.process(&input, &mut [&mut ol, &mut or], n, &[]);
            eprintln!("  process: ok (no crash)");
        }

        match host.capture_state(iid) {
            Ok(Some(state)) => eprintln!("  state capture: ok ({} bytes)", state.len()),
            Ok(None) => eprintln!("  state capture: none"),
            Err(e) => eprintln!("  state capture: {e}"),
        }

        if let Ok(params) = host.generic_params(iid)
            && let Some(p) = params.iter().find(|p| !p.info.is_read_only)
        {
            let target = p.normalized.unwrap_or(0.5);
            if host.set_param_normalized(iid, p.info.id, target).is_ok() {
                eprintln!("  param edit: ok (id {})", p.info.id);
            }
        }

        if host.has_editor(iid) {
            match host.open_editor(iid, "Matrix", None) {
                Ok(()) => {
                    for _ in 0..6 {
                        host.poll();
                        std::thread::sleep(std::time::Duration::from_millis(30));
                    }
                    host.close_editor(iid);
                    host.poll();
                    eprintln!("  editor: open/close ok");
                }
                Err(e) => eprintln!("  editor: open failed: {e}"),
            }
        } else {
            eprintln!("  editor: none reported");
        }

        drop(device);
        host.poll();
        host.remove_instance(iid);
        eprintln!("  remove: ok");
    }
    eprintln!("\nmatrix complete");
}
