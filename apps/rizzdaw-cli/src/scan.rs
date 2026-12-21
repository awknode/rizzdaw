//! `scan-plugins` command: the crash-isolated child probe and the cached
//! full scan (R-PLUG-01).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use rizz_plugin::scan::{EXIT_USAGE, parse_child_args, run_child};
use rizz_plugin::{
    ChildScanner, EntryStatus, FileKey, ScanCache, SearchPaths, find_hosted_plugin_files,
    scan_with_cache,
};

use crate::{EXIT_IO_ERROR, EXIT_OK};

fn print_scan_usage() {
    eprintln!(
        "usage: rizzdaw-cli scan-plugins [--one <plugin.clap> --out <report.json> | --isolated-file <absolute-module> --cache <absolute-private-cache.json>]"
    );
}

/// Match the GUI profile on systems without LOCALAPPDATA. Do not search the
/// current directory or a project folder for a cache.
pub fn default_cache() -> Option<std::path::PathBuf> {
    ScanCache::default_path("clap-cache.json").or_else(|| {
        directories::BaseDirs::new().map(|dirs| {
            dirs.data_local_dir()
                .join("RizzDAW/plugins/clap-cache.json")
        })
    })
}

fn full_scan() -> u8 {
    let Some(cache_path) = default_cache() else {
        eprintln!("scan error: cannot locate the user scan cache");
        return EXIT_IO_ERROR;
    };
    let cache = match ScanCache::load(&cache_path) {
        Ok(cache) => cache,
        Err(error) => {
            eprintln!("warning: ignoring unusable plugin scan cache: {error}");
            ScanCache::new()
        }
    };

    // Persist absolute binary paths even for a relative CLAP_PATH. A later
    // render may have an entirely different working directory.
    let roots: Vec<_> = SearchPaths::from_env()
        .with_vst3_defaults()
        .build()
        .into_iter()
        .filter_map(|p| std::path::absolute(p).ok())
        .collect();
    let files = find_hosted_plugin_files(&roots);
    scan_files(files, cache, &cache_path)
}

// File roots only. Never expand a parent directory, derive a user cache or
// carry unrelated quarantine entries through this private scan.
fn isolated(file: &Path, path: &Path) -> u8 {
    if !file.is_absolute()
        || !path.is_absolute()
        || path.extension().is_none_or(|e| e != "json")
        || !file.symlink_metadata().is_ok_and(|m| m.is_file())
        || path.is_symlink()
    {
        print_scan_usage();
        return EXIT_USAGE as u8;
    }
    let files = find_hosted_plugin_files(&[file.to_owned()]);
    if files.len() != 1 || files[0] != file {
        eprintln!("scan error: expected one supported plugin binary");
        return EXIT_IO_ERROR;
    }
    let mut cache = match ScanCache::load(path) {
        Ok(cache) => cache,
        Err(e) => {
            eprintln!("scan error: cannot load private cache: {e}");
            return EXIT_IO_ERROR;
        }
    };
    cache.retain_paths(&files);
    cache.entries.retain(|entry| entry.key.path == file);
    scan_files(files, cache, path)
}

fn scan_files(files: Vec<PathBuf>, mut cache: ScanCache, cache_path: &Path) -> u8 {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(error) => {
            eprintln!("scan error: cannot locate the current executable: {error}");
            return EXIT_IO_ERROR;
        }
    };
    let scanner = ChildScanner::new(exe);
    // The CLI doesn't discover folders added in GUI Settings. Keep only
    // failures across the scan's pruning step, never unscanned descriptors.
    let quarantine: Vec<_> = cache.failed().cloned().collect();
    let summary = scan_with_cache(
        &files,
        &mut cache,
        |path| scanner.probe(path),
        |done, total, path| {
            eprintln!("probing {}/{}: {}", done + 1, total, path.display());
        },
    );
    // Append unchanged, out-of-scope failures for persistence only. A result
    // from this pass (including a consumed Retry) always takes precedence.
    let scanned = cache.entries.len();
    retain_quarantine(&mut cache, quarantine);
    if let Err(error) = cache.save(cache_path) {
        eprintln!(
            "scan error: could not save scan cache {}: {error}",
            cache_path.display()
        );
        return EXIT_IO_ERROR;
    }

    println!(
        "scan complete: files={} probed={} cached={} failed={} plugins={}",
        summary.files, summary.probed, summary.cached, summary.failed, summary.plugins
    );
    println!("cache: {}", cache_path.display());
    for entry in &cache.entries[..scanned] {
        if let EntryStatus::Failed { reason, .. } = &entry.status {
            eprintln!("failed: {}: {reason}", entry.key.path.display());
        }
    }
    EXIT_OK
}

fn retain_quarantine(cache: &mut ScanCache, entries: Vec<rizz_plugin::CacheEntry>) {
    for entry in entries {
        let path = &entry.key.path;
        if cache.entry_for_path(path).is_none()
            && path.is_absolute()
            && FileKey::from_file(path).is_ok_and(|key| key == entry.key)
        {
            cache.entries.push(entry);
        }
    }
}

/// Implements `scan-plugins`. With no arguments it scans the standard CLAP
/// search paths through the cache. With exactly `--one <path> --out <json>`
/// it is the isolated probe child specified by T-16/R-PLUG-01.
pub fn scan_plugins_command(args: &[OsString]) -> u8 {
    if args.is_empty() {
        return full_scan();
    }
    if let [flag, file, cache, path] = args
        && flag == "--isolated-file"
        && cache == "--cache"
    {
        return isolated(Path::new(file), Path::new(path));
    }
    if let Some((plugin, out)) = parse_child_args(args.iter().cloned()) {
        let code = run_child(&plugin, &out, rizz_plugin_clap::scan_one);
        return u8::try_from(code).unwrap_or(EXIT_IO_ERROR);
    }
    print_scan_usage();
    EXIT_USAGE as u8
}

#[test]
fn shared_scan_preserves_only_unchanged_unscanned_quarantine() {
    use rizz_plugin::{CacheEntry, ProbeOutcome};
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let [locked, pending, removed, changed, visible] = [
        "locked.clap",
        "pending.vst3",
        "removed.clap",
        "changed.clap",
        "visible.clap",
    ]
    .map(|name| dir.path().join(name));
    let mut cache = ScanCache::new();
    for path in [&locked, &pending, &removed, &changed, &visible] {
        std::fs::write(path, b"fixture").unwrap();
        cache.upsert(CacheEntry {
            key: FileKey::from_file(path).unwrap(),
            status: EntryStatus::Failed {
                reason: "timeout".into(),
                retry: false,
            },
        });
    }
    assert!(cache.mark_retry(&pending));
    assert!(cache.mark_retry(&visible));
    let before = cache.clone();
    std::fs::remove_file(&removed).unwrap();
    std::fs::write(&changed, b"replacement").unwrap();
    let summary = scan_with_cache(
        std::slice::from_ref(&visible),
        &mut cache,
        |p| {
            assert_eq!(p, visible);
            ProbeOutcome::Failed("fresh failure".into())
        },
        |_, _, _| {},
    );
    assert_eq!((summary.probed, summary.failed), (1, 1));
    retain_quarantine(&mut cache, before.failed().cloned().collect());
    assert_eq!(cache.entries.len(), 3);
    for path in [&locked, &pending] {
        assert_eq!(cache.entry_for_path(path), before.entry_for_path(path));
    }
    assert!(!cache.needs_probe(&FileKey::from_file(&visible).unwrap()));
    let summary = scan_with_cache(
        &[locked, pending.clone()],
        &mut cache,
        |p| {
            assert_eq!(p, pending);
            ProbeOutcome::Failed("retry".into())
        },
        |_, _, _| {},
    );
    assert_eq!((summary.probed, summary.cached), (1, 1));
}
