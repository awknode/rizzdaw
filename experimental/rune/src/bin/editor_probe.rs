//! Windows native plugin editor verification probe.
//!
//! Builds a project around an externally supplied VST3/CLAP effect, opens the
//! plugin's native editor as a real top-level window, then pumps the thread
//! message loop so the editor renders without the full Studio shell. An outer
//! witness (Python/Win32 capture) can screenshot the window while the probe
//! holds it open. Opt-in verification tooling, not a shipping binary.
//!
//! Usage: editor_probe <module-path> <hold-secs>

#![allow(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use rizz_core::edit::DeviceTarget;
use rizz_plugin::{CacheEntry, EntryStatus, FileKey, ScanCache};
use rizzdaw_rune::controller::Controller;

fn scan_cache(module: &Path) -> Result<ScanCache> {
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(module)?,
        status: EntryStatus::Ok {
            plugins: rizz_plugin_clap::scan_one(module)?,
        },
    });
    Ok(cache)
}

#[cfg(windows)]
fn pump_until(deadline: Instant) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
    };
    while Instant::now() < deadline {
        let mut msg = MSG::default();
        // SAFETY: `msg` is valid writable storage; null HWND means any message
        // on this thread's queue, which is what a UI loop dispatches.
        while unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            // SAFETY: standard message dispatch for the message just retrieved.
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(not(windows))]
fn pump_until(_: Instant) {}

fn main() -> Result<()> {
    let module = PathBuf::from(
        std::env::args()
            .nth(1)
            .context("usage: editor_probe <module-path> <hold-secs>")?,
    );
    let hold = std::env::args()
        .nth(2)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(10);
    let plugins = rizz_plugin_clap::scan_one(&module)?;
    let desc = plugins
        .iter()
        .find(|d| !d.is_instrument && d.is_supported())
        .or_else(|| plugins.iter().find(|d| d.is_supported()))
        .context("no supported plugin in module")?;
    eprintln!("probe: scanning {} -> {}", module.display(), desc.id);
    let cache = scan_cache(&module)?;
    let root = std::env::temp_dir().join(format!("rune-editor-probe-{}", std::process::id()));
    fs::create_dir(&root)?;
    let source = Controller::create(&root.join("EditorProbe.rizz"))?;
    let mut ctl = Controller::open(&source, true)?;
    let track = ctl.project().tracks()[0].id();
    ctl.import_audio(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/afterglow/break.wav"),
        track,
        0,
    )?;
    let target = DeviceTarget::Track(track);
    ctl.adopt_scan(cache);
    let id = ctl.add_effect(target, &desc.id)?;
    ctl.play()?;
    ctl.set_plugin_editor(target, id, true)?;
    eprintln!("probe: editor open for {} s — capture now", hold);
    pump_until(Instant::now() + Duration::from_secs(hold));
    ctl.set_plugin_editor(target, id, false)?;
    eprintln!("probe: editor closed cleanly");
    Ok(())
}
