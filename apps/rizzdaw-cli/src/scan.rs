//! `scan-plugins` command: the crash-isolated child probe and the cached
//! full scan (R-PLUG-01).

use std::ffi::OsString;

use rizz_plugin::scan::{EXIT_USAGE, parse_child_args, run_child};
use rizz_plugin::{
    ChildScanner, EntryStatus, ScanCache, SearchPaths, find_plugin_files, scan_with_cache,
};

use crate::{EXIT_IO_ERROR, EXIT_OK};

fn print_scan_usage() {
    eprintln!("usage: rizzdaw-cli scan-plugins [--one <plugin.clap> --out <report.json>]");
}

fn full_scan() -> u8 {
    let Some(cache_path) = ScanCache::default_path("clap-cache.json") else {
        eprintln!("scan error: LOCALAPPDATA is not set; cannot locate the scan cache");
        return EXIT_IO_ERROR;
    };
    let mut cache = match ScanCache::load(&cache_path) {
        Ok(cache) => cache,
        Err(error) => {
            eprintln!("warning: ignoring unusable plugin scan cache: {error}");
            ScanCache::new()
        }
    };

    let roots = SearchPaths::from_env().build();
    let files = find_plugin_files(&roots, rizz_plugin_clap::CLAP_EXTENSION);
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(error) => {
            eprintln!("scan error: cannot locate the current executable: {error}");
            return EXIT_IO_ERROR;
        }
    };
    let scanner = ChildScanner::new(exe);
    let summary = scan_with_cache(
        &files,
        &mut cache,
        |path| scanner.probe(path),
        |done, total, path| {
            eprintln!("probing {}/{}: {}", done + 1, total, path.display());
        },
    );
    if let Err(error) = cache.save(&cache_path) {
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
    for entry in cache.failed() {
        if let EntryStatus::Failed { reason, .. } = &entry.status {
            eprintln!("failed: {}: {reason}", entry.key.path.display());
        }
    }
    EXIT_OK
}

/// Implements `scan-plugins`. With no arguments it scans the standard CLAP
/// search paths through the cache. With exactly `--one <path> --out <json>`
/// it is the isolated probe child specified by T-16/R-PLUG-01.
pub fn scan_plugins_command(args: &[OsString]) -> u8 {
    if args.is_empty() {
        return full_scan();
    }
    if let Some((plugin, out)) = parse_child_args(args.iter().cloned()) {
        let code = run_child(&plugin, &out, rizz_plugin_clap::scan_one);
        return u8::try_from(code).unwrap_or(EXIT_IO_ERROR);
    }
    print_scan_usage();
    EXIT_USAGE as u8
}
