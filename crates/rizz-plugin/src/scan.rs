//! Crash-isolated plugin scanning (R-PLUG-01).
//!
//! Every candidate file is probed in a **child process**:
//!
//! ```text
//! <exe> [prefix args...] scan-plugins --one <plugin path> --out <report.json>
//! ```
//!
//! In the product, `<exe>` is `rizzdaw-cli` (Wave 2 wires the subcommand to
//! [`run_child`] with the CLAP backend's `scan_one`). The parent waits at most
//! [`DEFAULT_TIMEOUT`] (20 s). A crash, a timeout, or an error marks the file
//! failed with a reason ([`ProbeOutcome::Failed`]) and the parent carries on.
//!
//! The child writes a [`ScanOneReport`] JSON file. Exit code 0 means the report
//! says `ok`; exit code [`EXIT_PROBE_ERROR`] means the report holds an error.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::cache::{CacheEntry, EntryStatus, FileKey, ScanCache, descriptor_matches, probe_policy};
use crate::paths::has_extension;
use rizz_core::plugin_api::PluginDescriptor;

/// Probe timeout per file (R-PLUG-01).
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(20);

/// Subcommand name used for child probes.
pub const SCAN_SUBCOMMAND: &str = "scan-plugins";

/// Child exit code when the probe itself reported an error (the report file
/// contains the message).
pub const EXIT_PROBE_ERROR: i32 = 2;

/// Child exit code for bad command-line arguments.
pub const EXIT_USAGE: i32 = 64;

/// Report format version.
pub const REPORT_FORMAT_VERSION: u32 = 1;

/// JSON report written by a child probe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanOneReport {
    /// [`REPORT_FORMAT_VERSION`].
    pub format_version: u32,
    /// Layout policy used by the child. Older scanners did not report it.
    #[serde(default)]
    pub probe_generation: u32,
    /// The probed file.
    pub path: PathBuf,
    /// Result.
    pub result: ReportResult,
}

/// Result part of a [`ScanOneReport`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReportResult {
    /// The plugins in the file.
    Ok {
        /// Descriptors found.
        plugins: Vec<PluginDescriptor>,
    },
    /// The file could not be probed.
    Error {
        /// Reason.
        message: String,
    },
}

/// Outcome of probing one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeOutcome {
    /// Probe succeeded.
    Ok(Vec<PluginDescriptor>),
    /// Crash, timeout, or error, with a human-readable reason.
    Failed(String),
}

impl ProbeOutcome {
    /// Converts into a cache status (failed entries start without retry).
    #[must_use]
    pub fn into_status(self) -> EntryStatus {
        match self {
            Self::Ok(plugins) => EntryStatus::Ok { plugins },
            Self::Failed(reason) => EntryStatus::Failed {
                reason,
                retry: false,
            },
        }
    }
}

/// Also handle a bundle passed directly to `--one`. Never pass an arbitrary
/// library to either backend, even if the caller bypassed discovery.
fn probe_target(path: &Path) -> Result<PathBuf, String> {
    if has_extension(path, "clap") {
        return Ok(path.to_owned());
    }
    let binary = if path.is_dir() {
        crate::vst3::module(path)
    } else {
        Some(path.to_owned())
    };
    binary
        .filter(|p| crate::is_vst3_binary(p))
        .ok_or_else(|| format!("{} is not a CLAP or native VST3 module", path.display()))
}

/// Parent side: probes files by running a child process (R-PLUG-01).
#[derive(Debug, Clone)]
pub struct ChildScanner {
    exe: PathBuf,
    prefix_args: Vec<OsString>,
    timeout: Duration,
    report_dir: PathBuf,
    pub(crate) refresh_policy: bool,
}

impl ChildScanner {
    /// A scanner running `exe scan-plugins --one <path> --out <json>` with the
    /// default 20 s timeout. Reports go to the system temporary folder.
    #[must_use]
    pub fn new(exe: impl Into<PathBuf>) -> Self {
        Self {
            exe: exe.into(),
            prefix_args: Vec::new(),
            timeout: DEFAULT_TIMEOUT,
            report_dir: std::env::temp_dir(),
            refresh_policy: true,
        }
    }

    /// On automatic startup discovery, leave unchanged layout verdicts for
    /// the next user-requested rescan. New and changed binaries still scan.
    #[must_use]
    pub fn for_startup(mut self) -> Self {
        self.refresh_policy = false;
        self
    }

    /// Arguments inserted before `scan-plugins` (e.g. global CLI flags).
    #[must_use]
    pub fn with_prefix_args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        self.prefix_args = args.into_iter().map(Into::into).collect();
        self
    }

    /// Overrides the timeout (tests).
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Folder for temporary report files.
    #[must_use]
    pub fn with_report_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.report_dir = dir.into();
        self
    }

    /// The command line the scanner runs for `plugin` (for logs and tests).
    #[must_use]
    pub fn command_args(&self, plugin: &Path, out: &Path) -> Vec<OsString> {
        let mut args = self.prefix_args.clone();
        args.extend([
            OsString::from(SCAN_SUBCOMMAND),
            OsString::from("--one"),
            plugin.as_os_str().to_owned(),
            OsString::from("--out"),
            out.as_os_str().to_owned(),
        ]);
        args
    }

    /// Probes one file in a child process. Never panics and never crashes the
    /// caller, whatever the plugin does.
    #[must_use]
    pub fn probe(&self, plugin: &Path) -> ProbeOutcome {
        let plugin = match probe_target(plugin) {
            Ok(path) => path,
            Err(message) => return ProbeOutcome::Failed(message),
        };
        let out = self.report_path();
        let _ = std::fs::remove_file(&out);
        let outcome = self.probe_with_report(&plugin, &out);
        let _ = std::fs::remove_file(&out);
        outcome
    }

    fn report_path(&self) -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        self.report_dir
            .join(format!("rizz-scan-{}-{n}.json", std::process::id()))
    }

    fn probe_with_report(&self, plugin: &Path, out: &Path) -> ProbeOutcome {
        let mut child = match Command::new(&self.exe)
            .args(self.command_args(plugin, out))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                return ProbeOutcome::Failed(format!(
                    "could not start scanner {}: {e}",
                    self.exe.display()
                ));
            }
        };
        let start = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if start.elapsed() >= self.timeout => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return ProbeOutcome::Failed(format!(
                        "timed out after {} s",
                        self.timeout.as_secs_f64()
                    ));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return ProbeOutcome::Failed(format!("lost the scanner process: {e}"));
                }
            }
        };
        interpret(status, out, plugin)
    }
}

/// Maps the child's exit status and report into an outcome.
fn interpret(status: ExitStatus, out: &Path, plugin: &Path) -> ProbeOutcome {
    let report = std::fs::read_to_string(out)
        .ok()
        .and_then(|s| serde_json::from_str::<ScanOneReport>(&s).ok())
        .filter(|r| r.format_version == REPORT_FORMAT_VERSION && r.path == plugin);
    match (status.success(), report) {
        (true, Some(ref r)) if r.probe_generation != probe_policy() => {
            ProbeOutcome::Failed("Scanner policy mismatch; use matching binaries and retry".into())
        }
        (
            true,
            Some(ScanOneReport {
                result: ReportResult::Ok { plugins },
                ..
            }),
        ) if plugins.iter().all(|d| descriptor_matches(plugin, d)) => ProbeOutcome::Ok(plugins),
        (
            _,
            Some(ScanOneReport {
                result: ReportResult::Error { message },
                ..
            }),
        ) => ProbeOutcome::Failed(message),
        (true, _) => ProbeOutcome::Failed("scanner exited without a valid report".into()),
        (false, _) => ProbeOutcome::Failed(describe_crash(status)),
    }
}

fn describe_crash(status: ExitStatus) -> String {
    match status.code() {
        // Windows NTSTATUS codes (e.g. 0xC0000005 access violation) read
        // better in hex; abort() exits with 3.
        Some(code) => format!("crashed (exit code 0x{:08X})", code.cast_unsigned()),
        None => format!("crashed ({status})"),
    }
}

/// Parses the child arguments `--one <path> --out <json>` (after the
/// `scan-plugins` subcommand). Returns `None` on any other shape.
#[must_use]
pub fn parse_child_args<I, S>(args: I) -> Option<(PathBuf, PathBuf)>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let mut one = None;
    let mut out = None;
    let mut it = args.into_iter().map(Into::into);
    while let Some(a) = it.next() {
        match a.to_str() {
            Some("--one") => one = Some(PathBuf::from(it.next()?)),
            Some("--out") => out = Some(PathBuf::from(it.next()?)),
            _ => return None,
        }
    }
    Some((one?, out?))
}

/// Child side: probes `plugin` with `scan_one`, writes the report to `out`,
/// and returns the process exit code (0, or [`EXIT_PROBE_ERROR`]).
///
/// The CLI's `scan-plugins --one <path> --out <json>` calls this with
/// `rizz_plugin_clap::scan_one`. If the plugin crashes the process, no report
/// is written and the parent records the crash.
pub fn run_child<F, E>(plugin: &Path, out: &Path, scan_one: F) -> i32
where
    F: FnOnce(&Path) -> Result<Vec<PluginDescriptor>, E>,
    E: std::fmt::Display,
{
    let probe_generation = probe_policy();
    let target = probe_target(plugin);
    let path = target.as_deref().unwrap_or(plugin).to_owned();
    let result = target.and_then(|binary| scan_one(&binary).map_err(|e| e.to_string()));
    let (result, code) = match result {
        Ok(plugins) if plugins.iter().all(|d| descriptor_matches(&path, d)) => {
            (ReportResult::Ok { plugins }, 0)
        }
        Ok(_) => (
            ReportResult::Error {
                message: "Descriptor does not match probed module".into(),
            },
            EXIT_PROBE_ERROR,
        ),
        Err(e) => (
            ReportResult::Error {
                message: e.to_string(),
            },
            EXIT_PROBE_ERROR,
        ),
    };
    let report = ScanOneReport {
        format_version: REPORT_FORMAT_VERSION,
        probe_generation,
        path,
        result,
    };
    let written = serde_json::to_string_pretty(&report)
        .ok()
        .is_some_and(|json| std::fs::write(out, json).is_ok());
    if written { code } else { EXIT_PROBE_ERROR }
}

/// Totals of one scan pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanSummary {
    /// Candidate files found.
    pub files: usize,
    /// Files probed this pass (new, changed, or retried).
    pub probed: usize,
    /// Files reused from the cache without loading them.
    pub cached: usize,
    /// Files that are failed after this pass (including older failures).
    pub failed: usize,
    /// Plugins known after this pass.
    pub plugins: usize,
}

/// Brings `cache` up to date for `files` (R-PLUG-01): probes new, changed, and
/// retried files with `probe`, keeps unchanged ones, and drops entries for
/// files that no longer exist. `progress(done, total, path)` is called before
/// each probe. Run this on a worker thread; it never touches the UI.
pub fn scan_with_cache<P, G>(
    files: &[PathBuf],
    cache: &mut ScanCache,
    mut probe: P,
    mut progress: G,
) -> ScanSummary
where
    P: FnMut(&Path) -> ProbeOutcome,
    G: FnMut(usize, usize, &Path),
{
    let mut summary = ScanSummary {
        files: files.len(),
        ..ScanSummary::default()
    };
    cache.retain_paths(files);
    for (i, path) in files.iter().enumerate() {
        let key = match FileKey::from_file(path) {
            Ok(k) => k,
            Err(e) => {
                cache.upsert(CacheEntry {
                    key: FileKey {
                        path: path.clone(),
                        size: 0,
                        mtime_ns: 0,
                    },
                    status: EntryStatus::Failed {
                        reason: format!("cannot read file: {e}"),
                        retry: false,
                    },
                });
                continue;
            }
        };
        if cache.needs_probe(&key) {
            progress(i, files.len(), path);
            let status = probe(path).into_status();
            cache.upsert(CacheEntry { key, status });
            summary.probed += 1;
        } else {
            summary.cached += 1;
        }
    }
    summary.failed = cache.failed().count();
    summary.plugins = cache.plugins().count();
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::tests::temp_dir;
    use rizz_core::plugin_api::PluginFormatId;

    fn desc(id: &str, path: &Path) -> PluginDescriptor {
        PluginDescriptor {
            format: PluginFormatId::Clap,
            id: id.into(),
            name: id.into(),
            vendor: String::new(),
            version: String::new(),
            path: path.into(),
            features: vec![],
            is_instrument: false,
            is_effect: true,
            audio_ports: None,
        }
    }

    const VST_ID: &str = "vst3:0123456789abcdef0123456789abcdef";

    fn vst_effect(path: &Path) -> PluginDescriptor {
        let mut plugin = desc(VST_ID, path);
        plugin.features = vec!["vst3".into(), "audio-effect".into()];
        plugin.audio_ports = Some(crate::AudioPortLayout {
            inputs: vec![2],
            outputs: vec![2],
        });
        plugin
    }

    #[test]
    fn reject_arbitrary_libraries_and_cross_format_child_reports() {
        let dir = temp_dir("validation");
        let out = dir.join("report.json");
        let vst = dir.join("Effect.vst3");
        let clap = dir.join("Effect.clap");
        let ordinary = dir.join("Effect.so");
        std::fs::write(&ordinary, b"not a plugin").unwrap();
        std::fs::write(&vst, b"vst").unwrap();
        assert_eq!(
            run_child(&ordinary, &out, |_| -> Result<_, String> {
                panic!("must not load")
            }),
            EXIT_PROBE_ERROR
        );
        assert_eq!(
            run_child(&clap, &out, |path| Ok::<_, String>(vec![vst_effect(path)])),
            EXIT_PROBE_ERROR
        );
        assert_eq!(
            run_child(&vst, &out, |path| Ok::<_, String>(vec![vst_effect(path)])),
            0
        );
        let success = Command::new(if cfg!(windows) { "cmd" } else { "true" })
            .args(if cfg!(windows) {
                vec!["/C", "exit 0"]
            } else {
                vec![]
            })
            .status()
            .unwrap();
        assert_eq!(
            interpret(success, &out, &vst),
            ProbeOutcome::Ok(vec![vst_effect(&vst)])
        );
        assert!(matches!(
            interpret(success, &out, &clap),
            ProbeOutcome::Failed(_)
        ));
        let mut report: ScanOneReport =
            serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
        let rejected = |report: &ScanOneReport| {
            std::fs::write(&out, serde_json::to_vec(report).unwrap()).unwrap();
            assert!(matches!(
                interpret(success, &out, &vst),
                ProbeOutcome::Failed(_)
            ));
        };
        report.format_version += 1;
        rejected(&report);
        report.format_version = REPORT_FORMAT_VERSION;
        report.probe_generation = 0;
        rejected(&report);
        report.probe_generation = probe_policy();
        for id in [
            "not.vst3",
            "vst3:abcd",
            "vst3:0123456789ABCDEF0123456789ABCDEF",
            "vst3:0123456789abcdef0123456789abcdeg",
        ] {
            report.result = ReportResult::Ok {
                plugins: vec![PluginDescriptor {
                    id: id.into(),
                    ..vst_effect(&vst)
                }],
            };
            rejected(&report);
        }
        report.result = ReportResult::Ok {
            plugins: vec![desc(VST_ID, &vst)],
        };
        rejected(&report);
        report.result = ReportResult::Ok {
            plugins: vec![vst_effect(&dir.join("Elsewhere.vst3"))],
        };
        rejected(&report);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn bundle_probe_cache_and_instrument_trust_bind_to_native_file() {
        let dir = temp_dir("module");
        let bundle = dir.join("Poly.vst3");
        let binary = crate::vst3::module(&bundle).unwrap();
        std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
        std::fs::write(&binary, b"abc").unwrap();
        let files = crate::find_hosted_plugin_files(std::slice::from_ref(&bundle));
        let id = "vst3:abcdef0123456789abcdef0123456789";
        let probe = |path: &Path| {
            assert_eq!(path, binary);
            let synth = PluginDescriptor {
                id: id.into(),
                is_effect: false,
                is_instrument: true,
                features: vec!["vst3".into(), "instrument".into()],
                audio_ports: Some(crate::AudioPortLayout {
                    inputs: vec![],
                    outputs: vec![2],
                }),
                ..vst_effect(path)
            };
            ProbeOutcome::Ok(vec![vst_effect(path), synth])
        };
        let mut cache = ScanCache::new();
        let summary = scan_with_cache(&files, &mut cache, probe, |_, _, _| {});
        assert_eq!((summary.files, summary.probed, summary.plugins), (1, 1, 2));
        let cache_file = dir.join("cache.json");
        cache.save(&cache_file).unwrap();
        let mut cache = ScanCache::load(&cache_file).unwrap();
        assert_eq!(
            scan_with_cache(&files, &mut cache, probe, |_, _, _| {}).cached,
            1
        );
        let mut registry = crate::PluginRegistry::new();
        registry.load_from_cache(&cache);
        assert!(
            registry
                .find(PluginFormatId::Clap, VST_ID)
                .unwrap()
                .is_supported_phase1()
        );
        assert!(cache.trusted_instrument(VST_ID).is_err());
        assert_eq!(
            cache.trusted_instrument(id).unwrap(),
            &FileKey::from_file(&binary).unwrap()
        );
        cache.entries.push(cache.entries[0].clone());
        assert!(cache.trusted_instrument(id).is_err());
        cache.entries.pop();
        std::fs::write(&binary, b"longer").unwrap();
        assert!(!cache.entries[0].is_current());
        assert!(cache.trusted_instrument(id).is_err());
        assert_eq!(
            scan_with_cache(&files, &mut cache, probe, |_, _, _| {}).probed,
            1
        );
        assert_eq!(cache.trusted_instrument(id).unwrap().size, 6);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn child_args_round_trip() {
        let s = ChildScanner::new("cli.exe").with_prefix_args(["--quiet"]);
        let args = s.command_args(Path::new("a b.clap"), Path::new("o.json"));
        assert_eq!(
            args,
            [
                "--quiet",
                "scan-plugins",
                "--one",
                "a b.clap",
                "--out",
                "o.json"
            ]
            .map(OsString::from)
        );
        assert_eq!(
            parse_child_args(&args[2..]),
            Some((PathBuf::from("a b.clap"), PathBuf::from("o.json")))
        );
        assert_eq!(parse_child_args(["--one", "x"]), None);
        assert_eq!(parse_child_args(["--bogus"]), None);
        assert_eq!(parse_child_args(["--out"]), None);
    }

    #[test]
    fn run_child_writes_reports() {
        let dir = temp_dir("child");
        let out = dir.join("r.json");
        let code = run_child(Path::new("p.clap"), &out, |p| {
            Ok::<_, String>(vec![desc("x", p)])
        });
        assert_eq!(code, 0);
        let r: ScanOneReport =
            serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
        assert_eq!(
            r.result,
            ReportResult::Ok {
                plugins: vec![desc("x", Path::new("p.clap"))]
            }
        );
        let code = run_child(Path::new("p.clap"), &out, |_| {
            Err::<Vec<PluginDescriptor>, _>("no factory")
        });
        assert_eq!(code, EXIT_PROBE_ERROR);
        let status = std::process::Command::new(if cfg!(windows) { "cmd" } else { "false" })
            .args(if cfg!(windows) {
                vec!["/C", "exit 2"]
            } else {
                vec![]
            })
            .status()
            .unwrap();
        assert_eq!(
            interpret(status, &out, Path::new("p.clap")),
            ProbeOutcome::Failed("no factory".into())
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_executable_is_a_failure() {
        let s = ChildScanner::new("definitely-not-a-real-exe-rizz");
        assert!(matches!(
            s.probe(Path::new("x.clap")),
            ProbeOutcome::Failed(r) if r.contains("could not start")
        ));
    }

    #[cfg(windows)]
    #[test]
    fn crash_and_timeout_are_failures() {
        // `cmd /C exit 3` stands in for a crashing child (no report written).
        let crash = std::process::Command::new("cmd")
            .args(["/C", "exit 3"])
            .status()
            .unwrap();
        assert_eq!(
            interpret(crash, Path::new("no-such-report.json"), Path::new("x.clap")),
            ProbeOutcome::Failed("crashed (exit code 0x00000003)".into())
        );
        // A hanging child is killed at the timeout. PowerShell joins the
        // trailing `scan-plugins ...` arguments onto the command, so it sleeps
        // 30 s first.
        let s = ChildScanner::new("powershell")
            .with_prefix_args(["-NoProfile", "-Command", "Start-Sleep -Seconds 30;"])
            .with_timeout(Duration::from_millis(1500));
        let start = Instant::now();
        let outcome = s.probe(Path::new("x.clap"));
        assert!(start.elapsed() < Duration::from_secs(15));
        assert!(
            matches!(&outcome, ProbeOutcome::Failed(r) if r.starts_with("timed out after 1.5 s")),
            "{outcome:?}"
        );
    }

    #[test]
    fn scan_with_cache_probes_only_new_changed_or_retried() {
        let dir = temp_dir("pass");
        let a = dir.join("a.clap");
        let b = dir.join("b.clap");
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(&b, b"b").unwrap();
        let files = vec![a.clone(), b.clone()];
        let mut cache = ScanCache::new();
        let mut probed = Vec::new();
        let mut probe = |p: &Path| {
            probed.push(p.to_path_buf());
            if p.ends_with("b.clap") {
                ProbeOutcome::Failed("crashed".into())
            } else {
                ProbeOutcome::Ok(vec![desc("a", p)])
            }
        };
        let s1 = scan_with_cache(&files, &mut cache, &mut probe, |_, _, _| {});
        assert_eq!((s1.probed, s1.cached, s1.failed, s1.plugins), (2, 0, 1, 1));
        let s2 = scan_with_cache(&files, &mut cache, &mut probe, |_, _, _| {});
        assert_eq!(
            (s2.probed, s2.cached, s2.failed),
            (0, 2, 1),
            "failed skipped"
        );
        assert!(cache.mark_retry(&b));
        let s3 = scan_with_cache(&files, &mut cache, &mut probe, |_, _, _| {});
        assert_eq!((s3.probed, s3.cached), (1, 1));
        let s4 = scan_with_cache(
            std::slice::from_ref(&a),
            &mut cache,
            &mut probe,
            |_, _, _| {},
        );
        assert_eq!((s4.files, s4.failed, cache.entries.len()), (1, 0, 1));
        assert_eq!(probed, vec![a.clone(), b.clone(), b.clone()]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
