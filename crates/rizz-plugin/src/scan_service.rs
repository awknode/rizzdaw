//! Worker-thread scan service (R-PLUG-01).
//!
//! [`ScanService`] is the small UI-side controller for one scan at a time.
//! The potentially slow work — recursive file discovery, probing candidates
//! in child processes, and writing the scan cache — happens on a worker
//! thread. The UI calls [`ScanService::poll`] every frame and applies the
//! returned events.
//!
//! Cancellation is cooperative: the worker stops before the next candidate.
//! A child probe already in progress is allowed to finish (or hit its own
//! timeout), because killing it mid-`probe` would lose the cache update for
//! that file. No UI-thread work blocks on the worker.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;

use crate::cache::{CacheEntry, EntryStatus, FileKey, ScanCache};
use crate::paths::{find_hosted_plugin_files, find_plugin_files};
use crate::scan::{ChildScanner, ScanSummary};

/// Progress of the active scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanProgress {
    /// Files fully examined so far.
    pub completed: usize,
    /// Candidate files found for this scan.
    pub total: usize,
    /// The file currently being examined or just finished.
    pub current: Option<PathBuf>,
}

/// Events emitted by the worker; consume them with [`ScanService::poll`].
#[derive(Debug)]
pub enum ScanServiceEvent {
    /// Scan progress changed.
    Progress(ScanProgress),
    /// The scan ended (including a cancelled scan). `cache` contains all
    /// successful updates made before cancellation and replaces the caller's
    /// cache wholesale.
    Finished {
        /// Updated cache.
        cache: ScanCache,
        /// Totals of the pass.
        summary: ScanSummary,
        /// Whether cancellation stopped the pass early.
        canceled: bool,
        /// Cache-save failure, if a cache path was configured and saving
        /// failed. Scanning itself still succeeded.
        cache_save_error: Option<String>,
    },
    /// The worker ended without sending a final report (for example it
    /// panicked). The previous cache remains authoritative.
    WorkerLost,
}

/// Errors starting a scan.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScanServiceError {
    /// A scan is already active.
    #[error("a plugin scan is already running")]
    AlreadyRunning,
    /// The worker thread could not be spawned.
    #[error("could not start the plugin scan worker: {0}")]
    SpawnFailed(String),
}

struct ActiveScan {
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<ScanServiceEvent>,
    thread: Option<JoinHandle<()>>,
}

/// UI-side controller for crash-isolated scanning on a worker thread.
///
/// The service is deliberately independent of the plugin registry: the app
/// (or host service) owns the authoritative [`ScanCache`], passes a snapshot
/// to [`ScanService::start`], and adopts the cache returned in
/// [`ScanServiceEvent::Finished`].
pub struct ScanService {
    scanner: ChildScanner,
    extension: Option<String>,
    cache_path: Option<PathBuf>,
    active: Option<ActiveScan>,
}

impl std::fmt::Debug for ScanService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScanService")
            .field("extension", &self.extension)
            .field("cache_path", &self.cache_path)
            .field("running", &self.is_running())
            .finish_non_exhaustive()
    }
}

impl ScanService {
    /// Creates a controller using `scanner` to probe files with extension
    /// `extension` (without a dot, e.g. `"clap"`).
    #[must_use]
    pub fn new(scanner: ChildScanner, extension: impl Into<String>) -> Self {
        Self {
            scanner,
            extension: Some(extension.into()),
            cache_path: None,
            active: None,
        }
    }

    /// Scans CLAP and VST3 together so each pass retains both formats in the
    /// shared cache. Only the supplied roots are searched.
    #[must_use]
    pub fn for_hosted_plugins(scanner: ChildScanner) -> Self {
        Self {
            scanner,
            extension: None,
            cache_path: None,
            active: None,
        }
    }

    /// Writes the updated cache to `path` on the worker when a scan finishes.
    #[must_use]
    pub fn with_cache_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.cache_path = Some(path.into());
        self
    }

    /// Whether a scan is active.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.active.is_some()
    }

    /// Starts a scan of `roots` (folders, bundle folders, or individual
    /// files). `cache` is a snapshot of the authoritative cache; unchanged
    /// entries are reused and failed entries are skipped unless marked retry.
    ///
    /// # Errors
    /// [`ScanServiceError::AlreadyRunning`] or [`ScanServiceError::SpawnFailed`].
    pub fn start(&mut self, roots: &[PathBuf], cache: ScanCache) -> Result<(), ScanServiceError> {
        if self.active.is_some() {
            return Err(ScanServiceError::AlreadyRunning);
        }
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let scanner = self.scanner.clone();
        let extension = self.extension.clone();
        let cache_path = self.cache_path.clone();
        let roots = roots.to_vec();
        let thread = std::thread::Builder::new()
            .name("rizz-plugin-scan".into())
            .spawn(move || {
                scan_worker(
                    scanner,
                    roots,
                    extension,
                    cache,
                    cache_path,
                    tx,
                    worker_cancel,
                );
            })
            .map_err(|e| ScanServiceError::SpawnFailed(e.to_string()))?;
        self.active = Some(ActiveScan {
            cancel,
            rx,
            thread: Some(thread),
        });
        Ok(())
    }

    /// Cooperatively cancels the active scan. The worker finishes the child
    /// probe already in progress, keeps every update made so far, and then
    /// sends `Finished { canceled: true, .. }`.
    pub fn cancel(&self) {
        if let Some(active) = &self.active {
            active.cancel.store(true, Ordering::Release);
        }
    }

    /// Drains worker events without blocking. Call once per UI frame.
    pub fn poll(&mut self) -> Vec<ScanServiceEvent> {
        let Some(active) = &mut self.active else {
            return Vec::new();
        };
        let mut events = Vec::new();
        let mut finished = false;
        loop {
            match active.rx.try_recv() {
                Ok(event) => {
                    finished |= matches!(event, ScanServiceEvent::Finished { .. });
                    events.push(event);
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    // The worker drops its sender immediately after sending
                    // `Finished`; after draining that queued report the next
                    // read is disconnected too. That is normal completion, not
                    // a lost worker.
                    if !events
                        .iter()
                        .any(|e| matches!(e, ScanServiceEvent::Finished { .. }))
                    {
                        events.push(ScanServiceEvent::WorkerLost);
                    }
                    finished = true;
                    break;
                }
            }
        }
        if finished {
            if let Some(thread) = active.thread.take() {
                let _ = thread.join();
            }
            self.active = None;
        }
        events
    }
}

impl Drop for ScanService {
    fn drop(&mut self) {
        self.cancel();
        // Do not join here: a probe can legitimately wait for its timeout,
        // and dropping the service (often application shutdown) must not
        // block the UI. Detaching the thread is safe because all data it uses
        // is owned by the thread.
    }
}

#[allow(clippy::too_many_arguments)]
fn scan_worker(
    scanner: ChildScanner,
    roots: Vec<PathBuf>,
    extension: Option<String>,
    mut cache: ScanCache,
    cache_path: Option<PathBuf>,
    tx: mpsc::Sender<ScanServiceEvent>,
    cancel: Arc<AtomicBool>,
) {
    let files = match extension {
        Some(ext) => find_plugin_files(&roots, &ext),
        None => find_hosted_plugin_files(&roots),
    };
    let total = files.len();
    let mut summary = ScanSummary {
        files: total,
        ..ScanSummary::default()
    };
    cache.retain_paths(&files);
    let mut canceled = false;

    for (index, path) in files.iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            canceled = true;
            break;
        }
        let key = match FileKey::from_file(path) {
            Ok(key) => key,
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
                send_progress(&tx, index + 1, total, path);
                continue;
            }
        };
        if cache.needs_probe_for_scan(&key, scanner.refresh_policy) {
            send_progress(&tx, index, total, path);
            let status = scanner.probe(path).into_status();
            cache.upsert(CacheEntry { key, status });
            summary.probed += 1;
        } else {
            summary.cached += 1;
        }
        send_progress(&tx, index + 1, total, path);
    }
    if !canceled {
        canceled = cancel.load(Ordering::Acquire);
    }
    summary.failed = cache.failed().count();
    summary.plugins = cache.plugins().count();
    let cache_save_error = cache_path
        .as_deref()
        .and_then(|path| cache.save(path).err().map(|e| e.to_string()));
    let _ = tx.send(ScanServiceEvent::Finished {
        cache,
        summary,
        canceled,
        cache_save_error,
    });
}

fn send_progress(tx: &mpsc::Sender<ScanServiceEvent>, completed: usize, total: usize, path: &Path) {
    let _ = tx.send(ScanServiceEvent::Progress(ScanProgress {
        completed,
        total,
        current: Some(path.to_path_buf()),
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn hosted_worker_scans_only_explicit_roots_and_reuses_both_formats() {
        let root = crate::paths::tests::temp_dir("worker");
        let clap = root.join("a.clap");
        let bundle = root.join("b.vst3");
        let binary = crate::vst3::module(&bundle).unwrap();
        std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
        for path in [&clap, &binary, &root.join("not-selected.vst3")] {
            std::fs::write(path, b"fixture").unwrap();
        }
        let mut worker = ScanService::for_hosted_plugins(ChildScanner::new(root.join("missing")));
        let mut cache = ScanCache::new();
        for expected in [(2, 0), (0, 2)] {
            worker
                .start(&[clap.clone(), bundle.clone()], cache)
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            cache = loop {
                if let Some(ScanServiceEvent::Finished { cache, summary, .. }) = worker.poll().pop()
                {
                    assert_eq!((summary.probed, summary.cached), expected);
                    assert_eq!((summary.files, summary.failed), (2, 2));
                    break cache;
                }
                assert!(Instant::now() < deadline && worker.is_running());
                std::thread::sleep(Duration::from_millis(5));
            };
            assert!(cache.entry_for_path(&binary).is_some());
            assert!(cache.entry_for_path(&clap).is_some());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cannot_start_two_scans() {
        let dir = std::env::temp_dir().join(format!("rizz-scan-service-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut service = ScanService::new(ChildScanner::new("missing-scan-helper"), "clap");
        service
            .start(std::slice::from_ref(&dir), ScanCache::new())
            .unwrap();
        assert_eq!(
            service.start(std::slice::from_ref(&dir), ScanCache::new()),
            Err(ScanServiceError::AlreadyRunning)
        );
        // The worker quickly discovers that there are no candidates.
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut saw_finish = false;
        while !saw_finish {
            let events = service.poll();
            assert!(
                !events
                    .iter()
                    .any(|e| matches!(e, ScanServiceEvent::WorkerLost)),
                "normal completion must not be reported as a lost worker"
            );
            saw_finish = events
                .iter()
                .any(|e| matches!(e, ScanServiceEvent::Finished { .. }));
            assert!(Instant::now() < deadline, "scan did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!service.is_running());
        let _ = std::fs::remove_dir_all(dir);
    }
}
