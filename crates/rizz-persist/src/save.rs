//! Atomic, verified save (R-FILE-02) and background saving on a
//! caller-provided worker (§2.1: serialization runs off the UI thread).
//!
//! Steps (numbered as in R-FILE-02):
//! 1. serialize the document; 2. compress it; 3. write
//!    `<target>.tmp-<random>` in the **same directory**; 4. flush and
//!    `sync_all`; 5. re-open the temp file, decompress and parse it fully,
//!    and compare it to the in-memory document (semantic equality);
//!    6. atomically replace the target (`std::fs::rename`); 7. sync the
//!    directory where the OS supports it (Unix; a no-op on Windows).
//!
//! On any failure the target is untouched, the temp file is deleted, and the
//! returned [`SaveError`] names the failed step.

use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use rizz_core::Document;

use crate::error::PersistError;
use crate::mapping::{Extensions, ParamCodec, matches_snapshot};
use crate::project::{FileFormat, decode_any, to_json_value};
use crate::{container, project};

/// The R-FILE-02 save steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SaveStep {
    /// 1. Serialize the document to JSON.
    Serialize,
    /// 2. Compress into the container.
    Compress,
    /// 3. Write the temp file in the target directory.
    WriteTemp,
    /// 4. Flush and `sync_all` the temp file.
    Sync,
    /// 5. Re-open, decode, and semantically compare.
    Verify,
    /// 6. Atomically replace the target.
    Replace,
    /// 7. Sync the directory.
    SyncDir,
}

impl SaveStep {
    /// Step number in R-FILE-02.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::Serialize => 1,
            Self::Compress => 2,
            Self::WriteTemp => 3,
            Self::Sync => 4,
            Self::Verify => 5,
            Self::Replace => 6,
            Self::SyncDir => 7,
        }
    }

    /// User-facing name for the error dialog.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Serialize => "serializing the project",
            Self::Compress => "compressing the project",
            Self::WriteTemp => "writing the temporary file",
            Self::Sync => "flushing the temporary file to disk",
            Self::Verify => "verifying the written file",
            Self::Replace => "replacing the project file",
            Self::SyncDir => "syncing the project folder",
        }
    }
}

impl fmt::Display for SaveStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "step {} ({})", self.number(), self.label())
    }
}

/// Why a save step failed.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SaveErrorKind {
    /// An I/O error.
    #[error("{0}")]
    Io(String),
    /// Encoding the document failed (also covers read-only documents).
    #[error(transparent)]
    Encode(PersistError),
    /// The temp file could not be decoded.
    #[error("the written file could not be read back: {0}")]
    VerifyDecode(PersistError),
    /// The temp file decoded to something different from the document.
    #[error("the written file does not match the document")]
    VerifyMismatch,
    /// A fault injected by a test hook.
    #[error("injected fault")]
    Injected,
}

/// A failed save: the step and the reason. The target file is untouched.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("Save failed at {step}: {kind}")]
pub struct SaveError {
    /// The failed step.
    pub step: SaveStep,
    /// Why.
    pub kind: SaveErrorKind,
    /// Set if deleting the temp file also failed (path and reason).
    pub cleanup_error: Option<String>,
}

impl SaveError {
    fn new(step: SaveStep, kind: SaveErrorKind) -> Self {
        Self {
            step,
            kind,
            cleanup_error: None,
        }
    }
    fn io(step: SaveStep, e: &std::io::Error) -> Self {
        Self::new(step, SaveErrorKind::Io(e.to_string()))
    }
}

/// Test-only fault-injection hooks (R-FILE-02 verification). Compiled only
/// with the `fault-injection` cargo feature and debug assertions.
#[cfg(all(feature = "fault-injection", debug_assertions))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// Fail with [`SaveErrorKind::Injected`] right after the given step completes.
    FailAfter(SaveStep),
    /// Flip the byte at this offset (modulo the file length) in the temp file
    /// after step 4, so verification must catch it.
    CorruptTemp(usize),
}

/// Save options.
#[derive(Debug, Clone, Default)]
pub struct SaveOptions {
    /// Output format; `None` picks from the target extension
    /// ([`FileFormat::from_path`]).
    pub format: Option<FileFormat>,
    /// Test hook (feature `fault-injection` only).
    #[cfg(all(feature = "fault-injection", debug_assertions))]
    pub fault: Option<Fault>,
}

impl SaveOptions {
    /// Options with an explicit format and no test hooks.
    #[must_use]
    pub fn with_format(format: FileFormat) -> Self {
        Self {
            format: Some(format),
            #[cfg(all(feature = "fault-injection", debug_assertions))]
            fault: None,
        }
    }
}

/// A completed save.
#[derive(Debug, Clone)]
pub struct SaveOutcome {
    /// The target path.
    pub path: PathBuf,
    /// Bytes written.
    pub bytes: u64,
    /// Whether step 7 (directory sync) was performed successfully.
    pub dir_synced: bool,
}

/// The temp-file prefix for `target`: `<file name>.tmp-`.
#[must_use]
pub fn temp_prefix(target: &Path) -> String {
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{name}.tmp-")
}

// Reopening the staged project is required by R-FILE-02, so lock a separate
// marker rather than the data file (Windows honors locks during reads).
// The marker gets its digest only *after* create_new and a successful sync.
struct TempLease {
    marker: PathBuf,
    file: fs::File,
}

impl TempLease {
    fn create(temp: &Path, marker: PathBuf) -> std::io::Result<(Self, fs::File)> {
        let file = fs::File::create_new(&marker)?;
        let lease = Self { marker, file };
        lease.file.try_lock()?;
        Ok((lease, fs::File::create_new(temp)?))
    }
}

impl Drop for TempLease {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.marker);
    }
}

fn marker_path(target: &Path, token: &str) -> PathBuf {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    target.with_file_name(format!("{name}.rizz-write-{token}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(unix, windows))]
    #[test]
    fn staged_replacement_obeys_the_production_lock_and_original_digest() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        let path = dir.join("song.rizz");
        fs::write(&path, b"first").unwrap();
        let original = crate::paths::hash_file(&path).unwrap();
        let writer = commit_lock(&path).unwrap();
        assert!(try_guard_replacement(&path, &original).is_err());
        fs::write(&path, b"other").unwrap();
        drop(writer);
        assert!(try_guard_replacement(&path, &original).is_err());
        let latest = crate::paths::hash_file(&path).unwrap();
        let guard = try_guard_replacement(&path, &latest).unwrap();
        assert!(try_guard_replacement(&path, &latest).is_err());
        drop(guard);
        assert_eq!(fs::read(&path).unwrap(), b"other");
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn forced_name_collision_does_not_arm_temp_cleanup() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        let temp = dir.join("song.rizz.tmp-collision");
        let marker = dir.join("song.rizz.rizz-write-collision");
        fs::write(&temp, b"other owner's temp").unwrap();
        assert!(
            matches!(TempLease::create(&temp, marker.clone()), Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists)
        );
        assert_eq!(fs::read(&temp).unwrap(), b"other owner's temp");
        assert!(!marker.exists());
        fs::remove_file(temp).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}

#[cfg(all(feature = "fault-injection", debug_assertions))]
fn check_fault(opts: &SaveOptions, step: SaveStep) -> Result<(), SaveError> {
    if opts.fault == Some(Fault::FailAfter(step)) {
        return Err(SaveError::new(step, SaveErrorKind::Injected));
    }
    Ok(())
}

#[cfg(not(all(feature = "fault-injection", debug_assertions)))]
#[allow(clippy::unnecessary_wraps)]
fn check_fault(_opts: &SaveOptions, _step: SaveStep) -> Result<(), SaveError> {
    Ok(())
}

#[cfg(all(feature = "fault-injection", debug_assertions))]
fn corrupt_temp(opts: &SaveOptions, temp: &Path) -> Result<(), SaveError> {
    if let Some(Fault::CorruptTemp(offset)) = opts.fault {
        let mut bytes = fs::read(temp).map_err(|e| SaveError::io(SaveStep::Sync, &e))?;
        if !bytes.is_empty() {
            let i = offset % bytes.len();
            bytes[i] ^= 0xFF;
            fs::write(temp, &bytes).map_err(|e| SaveError::io(SaveStep::Sync, &e))?;
        }
    }
    Ok(())
}

#[cfg(not(all(feature = "fault-injection", debug_assertions)))]
#[allow(clippy::unnecessary_wraps)]
fn corrupt_temp(_opts: &SaveOptions, _temp: &Path) -> Result<(), SaveError> {
    Ok(())
}

/// Saves `doc` atomically to `target` with verification (R-FILE-02).
///
/// Blocking; call it on a worker (see [`save_in_background`]).
///
/// # Errors
/// [`SaveError`] naming the failed step. The target is untouched and no temp
/// file remains (unless deleting it failed, see `cleanup_error`).
pub fn save_atomic(
    target: &Path,
    doc: &Document,
    ext: &Extensions,
    codec: &dyn ParamCodec,
    opts: &SaveOptions,
) -> Result<SaveOutcome, SaveError> {
    save_atomic_checked(target, doc, ext, codec, opts, |_| Ok(()))
}

// Lock a stable name, not the inode about to be replaced. In particular a
// second writer may already have opened that inode before our rename.
#[cfg(unix)]
fn commit_lock(target: &Path) -> std::io::Result<fs::File> {
    // Serialize only the final check + rename in this directory. Waiting
    // here on the worker lets unrelated siblings in the same folder save.
    let dir = fs::File::open(crate::paths::project_dir(target))?;
    dir.lock()?;
    Ok(dir)
}

#[cfg(windows)]
fn commit_lock(target: &Path) -> std::io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    // Windows byte-range locks on the original would block re-reading it.
    // Reserve a sibling exclusively, removed by the OS even on process death.
    const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
    let mut name = target.as_os_str().to_owned();
    name.push(".rizz-commit");
    fs::File::options()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(name)
}

#[cfg(not(any(unix, windows)))]
fn commit_lock(_: &Path) -> std::io::Result<fs::File> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Cooperating-writer lease for an editor with its own verified staging file.
#[must_use = "keep the guard alive through the atomic replacement"]
pub struct ReplacementGuard {
    _lock: fs::File,
}

/// Acquire the same lock as [`save_atomic_guarded`] without waiting for a busy
/// writer and compare the original with the digest of the bytes opened.
/// The editor must still check file identity, permissions and staging integrity
/// and keep the returned guard until after rename. Non-audio threads only.
///
/// # Errors
/// If another writer holds the lock, the original changed or I/O fails.
pub fn try_guard_replacement(
    target: &Path,
    original_digest: &str,
) -> std::io::Result<ReplacementGuard> {
    #[cfg(unix)]
    let lock = {
        let dir = fs::File::open(crate::paths::project_dir(target))?;
        dir.try_lock()?;
        dir
    };
    #[cfg(not(unix))]
    let lock = commit_lock(target)?;
    if !fs::symlink_metadata(target)?.is_file()
        || crate::paths::hash_file(target)? != original_digest
    {
        return Err(std::io::Error::other(
            "Original project changed; use Save As",
        ));
    }
    Ok(ReplacementGuard { _lock: lock })
}

/// Final check for cooperating project writers. The callback receives the
/// staged file's BLAKE3 hex digest so the next save need not trust a re-read
/// of the destination after releasing the lock. Return false to abort.
///
/// # Errors
/// As for [`save_atomic`], including a busy destination or stale origin.
pub fn save_atomic_guarded(
    target: &Path,
    doc: &Document,
    ext: &Extensions,
    codec: &dyn ParamCodec,
    opts: &SaveOptions,
    check: impl FnOnce(String) -> bool,
) -> Result<SaveOutcome, SaveError> {
    save_atomic_checked(target, doc, ext, codec, opts, |bytes| {
        guard_commit(target, bytes, check)
    })
}

pub(crate) fn guard_commit(
    target: &Path,
    bytes: &[u8],
    check: impl FnOnce(String) -> bool,
) -> Result<fs::File, SaveError> {
    let digest = blake3::hash(bytes).to_string();
    let lock = commit_lock(target).map_err(|e| SaveError::io(SaveStep::Replace, &e))?;
    if !check(digest) {
        return Err(SaveError::new(
            SaveStep::Replace,
            SaveErrorKind::Io(
                "The original project changed or is unavailable. Use Save As.".into(),
            ),
        ));
    }
    Ok(lock)
}

/// Run a last check on the verified generation and hold the returned guard
/// through replacement. Collect verifies the delivered files under the guard.
pub(crate) fn save_atomic_checked<G>(
    target: &Path,
    doc: &Document,
    ext: &Extensions,
    codec: &dyn ParamCodec,
    opts: &SaveOptions,
    before_replace: impl FnOnce(&[u8]) -> Result<G, SaveError>,
) -> Result<SaveOutcome, SaveError> {
    let format = opts.format.unwrap_or_else(|| FileFormat::from_path(target));

    // 1. Serialize.
    let expected = to_json_value(doc, ext, codec)
        .map_err(|e| SaveError::new(SaveStep::Serialize, SaveErrorKind::Encode(e)))?;
    let json = match format {
        FileFormat::Rizz => serde_json::to_vec(&expected),
        FileFormat::Json => serde_json::to_vec_pretty(&expected),
    }
    .map_err(|e| {
        SaveError::new(
            SaveStep::Serialize,
            SaveErrorKind::Encode(PersistError::Schema(e.to_string())),
        )
    })?;
    let json = project::score_bounds::for_save(json, doc)
        .map_err(|e| SaveError::new(SaveStep::Serialize, SaveErrorKind::Encode(e)))?;
    check_fault(opts, SaveStep::Serialize)?;

    // 2. Compress.
    let bytes = match format {
        FileFormat::Rizz => {
            container::encode(&json).map_err(|e| SaveError::io(SaveStep::Compress, &e))?
        }
        FileFormat::Json => json,
    };
    check_fault(opts, SaveStep::Compress)?;

    // 3..7 with cleanup of the temp file on failure.
    let token = uuid::Uuid::new_v4().simple().to_string();
    let temp = target.with_file_name(format!("{}{token}", temp_prefix(target)));
    let (mut lease, mut file) = TempLease::create(&temp, marker_path(target, &token))
        .map_err(|e| SaveError::io(SaveStep::WriteTemp, &e))?;
    // Only a successful create_new gives us ownership and arms cleanup.
    let result = (|| {
        // 3. Write the temp file.
        file.write_all(&bytes)
            .map_err(|e| SaveError::io(SaveStep::WriteTemp, &e))?;
        check_fault(opts, SaveStep::WriteTemp)?;

        // 4. Flush and sync.
        file.flush()
            .map_err(|e| SaveError::io(SaveStep::Sync, &e))?;
        file.sync_all()
            .map_err(|e| SaveError::io(SaveStep::Sync, &e))?;
        drop(file);
        lease
            .file
            .write_all(blake3::hash(&bytes).as_bytes())
            .map_err(|e| SaveError::io(SaveStep::Sync, &e))?;
        check_fault(opts, SaveStep::Sync)?;
        corrupt_temp(opts, &temp)?;

        verify(&temp, doc, ext, &expected, codec)?;
        check_fault(opts, SaveStep::Verify)?;
        let guard = before_replace(&bytes)?;

        // 6. Atomic replace (rename replaces existing files on Windows too).
        fs::rename(&temp, target).map_err(|e| SaveError::io(SaveStep::Replace, &e))?;
        drop(guard);
        // 7. Sync the directory (best effort; the save already succeeded).
        Ok::<_, SaveError>(sync_dir(target))
    })();
    match result {
        Ok(dir_synced) => Ok(SaveOutcome {
            path: target.to_path_buf(),
            bytes: bytes.len() as u64,
            dir_synced,
        }),
        Err(mut err) => {
            if temp.exists()
                && let Err(e) = fs::remove_file(&temp)
            {
                err.cleanup_error = Some(format!("{}: {e}", temp.display()));
            }
            Err(err)
        }
    }
}

fn verify(
    temp: &Path,
    doc: &Document,
    ext: &Extensions,
    expected: &serde_json::Value,
    codec: &dyn ParamCodec,
) -> Result<(), SaveError> {
    // 5. Re-open, decode fully, compare semantically.
    let written = fs::read(temp).map_err(|e| SaveError::io(SaveStep::Verify, &e))?;
    let loaded = decode_any(&written, codec)
        .map_err(|e| SaveError::new(SaveStep::Verify, SaveErrorKind::VerifyDecode(e)))?;
    let reencoded = project::to_json_value(&loaded.document, &Extensions::default(), codec)
        .map_err(|e| SaveError::new(SaveStep::Verify, SaveErrorKind::VerifyDecode(e)))?;
    let matches = matches_snapshot(doc, ext, &loaded.document)
        .map_err(|e| SaveError::new(SaveStep::Verify, SaveErrorKind::VerifyDecode(e)))?;
    if !matches || reencoded != *expected {
        return Err(SaveError::new(
            SaveStep::Verify,
            SaveErrorKind::VerifyMismatch,
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn sync_dir(target: &Path) -> bool {
    let dir = match target.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    fs::File::open(dir).and_then(|f| f.sync_all()).is_ok()
}

#[cfg(not(unix))]
fn sync_dir(_target: &Path) -> bool {
    // Windows offers no portable directory fsync through std; NTFS journals
    // the rename metadata. Reported as not performed.
    false
}

/// Deletes only completed temp writes with an abandoned lease and matching
/// digest. Foreign, incomplete, legacy and actively written files are left
/// alone. Returns how many staged files were removed.
///
/// # Errors
/// I/O errors listing the directory.
pub fn cleanup_temp_files(target: &Path) -> std::io::Result<usize> {
    let dir = match target.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let prefix = temp_prefix(target);
    let mut n = 0;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(token) = name.to_str().and_then(|n| n.strip_prefix(&prefix)) else {
            continue;
        };
        if token.len() != 32
            || !token.bytes().all(|c| c.is_ascii_hexdigit())
            || !entry.file_type()?.is_file()
        {
            continue;
        }
        let marker = marker_path(target, token);
        if !fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file() && m.len() == 32) {
            continue;
        }
        let Ok(mut lease) = fs::File::open(&marker) else {
            continue;
        };
        if lease.try_lock().is_err() {
            continue;
        }
        let mut expected = [0; 32];
        if lease.read_exact(&mut expected).is_err() {
            continue;
        }
        if crate::paths::hash_file(&entry.path())
            .is_ok_and(|digest| digest == blake3::Hash::from_bytes(expected).to_string())
        {
            fs::remove_file(entry.path())?;
            fs::remove_file(marker)?;
            n += 1;
        }
    }
    Ok(n)
}

// ---------------------------------------------------------------------------
// Background save on a caller-provided worker
// ---------------------------------------------------------------------------

/// A boxed job for a [`Worker`].
pub type Job = Box<dyn FnOnce() + Send + 'static>;

/// Something that runs jobs off the UI thread (the app's worker pool).
pub trait Worker {
    /// Runs `job` asynchronously.
    fn spawn(&self, job: Job);
}

impl<F: Fn(Job)> Worker for F {
    fn spawn(&self, job: Job) {
        self(job);
    }
}

/// A [`Worker`] that starts one OS thread per job (tests, CLI).
#[derive(Debug, Clone, Copy, Default)]
pub struct ThreadWorker;

impl Worker for ThreadWorker {
    fn spawn(&self, job: Job) {
        std::thread::spawn(job);
    }
}

/// Everything a background save needs; the document is an immutable snapshot.
#[derive(Clone)]
pub struct SaveJob {
    /// Target path.
    pub path: PathBuf,
    /// The snapshot to save (also used for the app's saved-pointer dirty flag).
    pub document: Arc<Document>,
    /// Compatibility data from load, or `Extensions::default()` (CR-002).
    pub extensions: Arc<Extensions>,
    /// Parameter codec.
    pub codec: Arc<dyn ParamCodec + Send + Sync>,
    /// Options.
    pub options: SaveOptions,
}

/// Result channel of a background save; poll it each frame ("Saving…").
#[derive(Debug)]
pub struct SaveHandle {
    rx: mpsc::Receiver<Result<SaveOutcome, SaveError>>,
    document: Arc<Document>,
}

impl SaveHandle {
    /// The snapshot being saved.
    #[must_use]
    pub fn document(&self) -> &Arc<Document> {
        &self.document
    }

    /// Non-blocking poll: `None` while still saving.
    #[must_use]
    pub fn try_result(&self) -> Option<Result<SaveOutcome, SaveError>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(worker_lost())),
        }
    }

    /// Blocks until the save finishes.
    ///
    /// # Errors
    /// The save's [`SaveError`].
    pub fn wait(self) -> Result<SaveOutcome, SaveError> {
        self.rx.recv().unwrap_or_else(|_| Err(worker_lost()))
    }
}

fn worker_lost() -> SaveError {
    SaveError::new(
        SaveStep::Serialize,
        SaveErrorKind::Io("the save worker stopped before finishing".into()),
    )
}

/// Runs [`save_atomic`] for `job` on `worker` and returns immediately.
#[must_use]
pub fn save_in_background(worker: &dyn Worker, job: SaveJob) -> SaveHandle {
    let (tx, rx) = mpsc::channel();
    let document = Arc::clone(&job.document);
    worker.spawn(Box::new(move || {
        let r = save_atomic(
            &job.path,
            &job.document,
            &job.extensions,
            &*job.codec,
            &job.options,
        );
        let _ = tx.send(r);
    }));
    SaveHandle { rx, document }
}
