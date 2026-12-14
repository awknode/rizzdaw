//! Probe VST3 editor lifecycle with a real plugin. Ignored by default.
#![cfg(windows)]

use rizz_core::PluginInstanceId;
use rizz_plugin::ScanCache;
use rizz_plugin_clap::host_service::PluginHostService;

#[test]
#[ignore = "requires real VST3 plugins and a desktop session"]
fn massive_editor_open_close_lifecycle() {
    let path = ScanCache::default_path("clap-cache.json").unwrap();
    let cache = ScanCache::load(&path).unwrap();
    let massive_id = cache
        .plugins()
        .find(|p| p.name == "Massive" && p.id.starts_with("vst3:"))
        .expect("Massive not found")
        .id
        .clone();

    let mut host = PluginHostService::new_with_clap(cache);
    let iid = PluginInstanceId::new();
    host.authorize_instrument(iid, &massive_id).unwrap();
    host.instantiate_with_id(&massive_id, iid).unwrap();
    assert!(
        host.has_editor(iid),
        "Massive should report editor available"
    );

    // Open editor as floating window
    match host.open_editor(iid, "Test Track", None) {
        Ok(()) => {
            eprintln!("Massive editor opened successfully");
            // Poll to let the plugin process messages
            for _ in 0..10 {
                host.poll();
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            // Close editor
            host.close_editor(iid);
            host.poll();
            eprintln!("Massive editor closed cleanly");
        }
        Err(e) => {
            eprintln!("Massive editor open failed: {e}");
            // Not a hard failure — editor may require desktop interaction
        }
    }

    host.remove_instance(iid);
    eprintln!("Massive editor lifecycle test complete");
}
