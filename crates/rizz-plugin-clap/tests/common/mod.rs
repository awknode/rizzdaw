//! Shared helpers for the CLAP integration tests.
//!
//! The test plugin is built as a real `.clap` binary by a nested
//! `cargo build -p rizz-test-plugin` into a separate target directory (so it
//! never fights over the outer build's lock and so the `crash_on_scan`
//! feature does not unify with the normal build). The resulting DLL is copied
//! to a per-process `*.clap` file (a loaded DLL cannot be overwritten on
//! Windows).

#![allow(dead_code)]

pub mod alloc_guard;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// Which build of the test plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    /// Default features.
    Normal,
    /// `--features crash_on_scan`.
    CrashOnScan,
    NoState,
    Instrument,
}

impl Variant {
    fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::CrashOnScan => "crash_on_scan",
            Self::NoState => "no_state",
            Self::Instrument => "instrument",
        }
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("workspace root")
}

fn dylib_name() -> &'static str {
    if cfg!(windows) {
        "rizz_test_plugin.dll"
    } else if cfg!(target_os = "macos") {
        "librizz_test_plugin.dylib"
    } else {
        "librizz_test_plugin.so"
    }
}

fn build(variant: Variant) -> PathBuf {
    let root = workspace_root();
    let target_dir = std::env::var_os("CARGO_TARGET_DIR")
        .map(|dir| root.join(dir))
        .unwrap_or_else(|| root.join("target"))
        .join("rizz-test-plugin-build")
        .join(variant.name());
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut cmd = Command::new(cargo);
    cmd.current_dir(&root)
        .args(["build", "-p", "rizz-test-plugin", "--lib", "--target-dir"])
        .arg(&target_dir)
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_TARGET_DIR");
    if variant != Variant::Normal {
        cmd.args(["--features", variant.name()]);
    }
    let status = cmd.status().expect("run cargo build for rizz-test-plugin");
    assert!(
        status.success(),
        "building rizz-test-plugin ({variant:?}) failed"
    );
    let dll = target_dir.join("debug").join(dylib_name());
    assert!(dll.exists(), "missing {}", dll.display());

    // Best-effort cleanup of copies left by earlier test processes (a copy
    // still loaded by a running process cannot be deleted and is skipped).
    let clap_root = target_dir.join("clap");
    let own = format!("pid-{}", std::process::id());
    if let Ok(entries) = std::fs::read_dir(&clap_root) {
        for e in entries.flatten() {
            if e.file_name() != own.as_str() {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    let out_dir = clap_root.join(own);
    std::fs::create_dir_all(&out_dir).unwrap();
    let file = match variant {
        Variant::Normal => "rizz-test-plugin.clap",
        Variant::CrashOnScan => "rizz-test-plugin-crash.clap",
        Variant::NoState => "rizz-test-plugin-no-state.clap",
        Variant::Instrument => "rizz-test-instrument.clap",
    };
    let clap = out_dir.join(file);
    std::fs::copy(&dll, &clap).expect("copy plugin dll to .clap");
    clap
}

/// Path of a freshly built `.clap` file for `variant` (built once per test
/// process).
pub fn plugin_path(variant: Variant) -> PathBuf {
    static NORMAL: OnceLock<PathBuf> = OnceLock::new();
    static CRASH: OnceLock<PathBuf> = OnceLock::new();
    static NO_STATE: OnceLock<PathBuf> = OnceLock::new();
    static INSTRUMENT: OnceLock<PathBuf> = OnceLock::new();
    let cell = match variant {
        Variant::Normal => &NORMAL,
        Variant::CrashOnScan => &CRASH,
        Variant::NoState => &NO_STATE,
        Variant::Instrument => &INSTRUMENT,
    };
    cell.get_or_init(|| build(variant)).clone()
}

/// A fresh empty temporary folder.
pub fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "rizz-plugin-clap-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}
