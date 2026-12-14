//! Asynchronous media import on worker threads (R-MEDIA-01..03).
//!
//! [`import`] returns immediately with an [`ImportHandle`]. A worker thread
//! hashes the file (BLAKE3), decodes it, resamples it to the engine rate,
//! builds or loads the peak pyramid, and optionally publishes the buffers in a
//! [`MediaCache`]. The UI polls [`ImportHandle::progress`] (0..=1) to drive
//! the placeholder clip's progress indicator and [`ImportHandle::try_take`]
//! for completion. On failure, [`ImportError`] carries the file name and a
//! reason suitable for a toast.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use rizz_core::MediaId;
use rizz_core::document::{Blake3Hex, MediaRef};

use crate::buffer::DecodedBuffer;
use crate::cache::MediaCache;
use crate::decode::{DecodedAudio, MediaWarning, decode_file_with_progress, decode_snapshot};
use crate::error::MediaError;
use crate::hash::{hash_file_with_progress, to_hex};
use crate::peaks::{PeakCache, PeakPyramid, PeaksOrigin};
use crate::resample::resample_buffer_with_progress;

// Progress weights of each stage (sum = 1).
const W_HASH: f32 = 0.10;
const W_DECODE: f32 = 0.60;
const W_RESAMPLE: f32 = 0.20;
// Peaks take the remaining 0.10.

/// Options for [`import`].
#[derive(Debug, Clone, Default)]
pub struct ImportOptions {
    /// Id to assign; a fresh one is generated if `None`.
    pub media_id: Option<MediaId>,
    /// Engine rate to resample to; `None` keeps the native rate only.
    pub engine_rate: Option<u32>,
    /// Peak cache; if `None`, no peaks are built.
    pub peaks: Option<Arc<PeakCache>>,
    /// Cache to publish native and engine-rate buffers in.
    pub cache: Option<Arc<MediaCache>>,
}

/// A successful import.
#[derive(Debug, Clone)]
pub struct ImportOutput {
    /// Assigned media id.
    pub media_id: MediaId,
    /// Absolute (as given) path of the source file.
    pub path: PathBuf,
    /// BLAKE3 hash of the file contents (R-MEDIA-02).
    pub content_hash: Blake3Hex,
    /// Raw digest.
    pub hash: blake3::Hash,
    /// Channel count in the file (before the channel policy).
    pub source_channels: u16,
    /// Decoded audio at the native rate (≤ 2 channels).
    pub native: Arc<DecodedBuffer>,
    /// Audio at the engine rate, if one was requested.
    pub resampled: Option<Arc<DecodedBuffer>>,
    /// Peak pyramid (built from the native-rate audio), if a peak cache was given.
    pub peaks: Option<Arc<PeakPyramid>>,
    /// Whether the peaks came from disk or were built.
    pub peaks_origin: Option<PeaksOrigin>,
    /// Non-fatal warnings (e.g. channels dropped).
    pub warnings: Vec<MediaWarning>,
}

impl ImportOutput {
    /// Native sample rate in Hz.
    #[must_use]
    pub fn native_rate(&self) -> u32 {
        self.native.sample_rate()
    }

    /// Length in frames at the native rate.
    #[must_use]
    pub fn length_frames(&self) -> u64 {
        self.native.frames() as u64
    }

    /// A document [`MediaRef`] for this import. `channels` is the channel
    /// count actually used (after the channel policy).
    ///
    /// # Errors
    /// Propagates [`rizz_core::document::DocError`] (cannot happen for a
    /// successful import, which always has ≥ 1 channel and a non-zero rate).
    pub fn media_ref(&self) -> Result<MediaRef, rizz_core::document::DocError> {
        MediaRef::new(
            self.media_id,
            self.path.to_string_lossy().into_owned(),
            self.content_hash.clone(),
            self.native.num_channels() as u16,
            self.native_rate(),
            self.length_frames(),
        )
    }
}

/// A failed import: which file and why (R-MEDIA-01 toast).
#[derive(Debug, thiserror::Error)]
#[error("could not import \"{file_name}\": {reason}")]
pub struct ImportError {
    /// File name (last path component) for display.
    pub file_name: String,
    /// Full path.
    pub path: PathBuf,
    /// Underlying reason.
    #[source]
    pub reason: MediaError,
}

/// Coarse import state for polling.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ImportState {
    /// Still working; progress in `0..=1`.
    Running(f32),
    /// Finished successfully (result not yet taken, or taken).
    Done,
    /// Failed or cancelled.
    Failed,
}

type Outcome = Result<ImportOutput, ImportError>;

#[derive(Debug)]
struct Shared {
    progress: AtomicU32,
    cancel: AtomicBool,
    finished: AtomicBool,
    succeeded: AtomicBool,
    result: Mutex<Option<Outcome>>,
    cv: Condvar,
}

impl Shared {
    fn set_progress(&self, p: f32) {
        // Progress never goes backwards.
        let p = p.clamp(0.0, 1.0);
        let mut cur = self.progress.load(Ordering::Relaxed);
        while f32::from_bits(cur) < p {
            match self.progress.compare_exchange_weak(
                cur,
                p.to_bits(),
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(c) => cur = c,
            }
        }
    }
}

/// Handle to a running import (see [`import`]).
#[derive(Debug, Clone)]
pub struct ImportHandle {
    shared: Arc<Shared>,
    path: PathBuf,
}

impl ImportHandle {
    /// Progress in `0..=1`; reaches exactly `1.0` on success.
    #[must_use]
    pub fn progress(&self) -> f32 {
        f32::from_bits(self.shared.progress.load(Ordering::Relaxed))
    }

    /// The file being imported.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the worker has finished (success or failure).
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.shared.finished.load(Ordering::Acquire)
    }

    /// Current state.
    #[must_use]
    pub fn state(&self) -> ImportState {
        if !self.is_finished() {
            ImportState::Running(self.progress())
        } else if self.shared.succeeded.load(Ordering::Acquire) {
            ImportState::Done
        } else {
            ImportState::Failed
        }
    }

    /// Requests cancellation; the worker stops at the next checkpoint and
    /// finishes with [`MediaError::Cancelled`].
    pub fn cancel(&self) {
        self.shared.cancel.store(true, Ordering::Relaxed);
    }

    /// Takes the result if finished (only the first call gets it).
    pub fn try_take(&self) -> Option<Outcome> {
        if !self.is_finished() {
            return None;
        }
        self.shared
            .result
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Blocks until finished and takes the result.
    ///
    /// # Errors
    /// The import's error. If another clone already took the result, an
    /// error with [`MediaError::Cancelled`] is returned.
    pub fn wait(self) -> Outcome {
        let mut guard = self
            .shared
            .result
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        while !self.shared.finished.load(Ordering::Acquire) {
            guard = self
                .shared
                .cv
                .wait(guard)
                .unwrap_or_else(PoisonError::into_inner);
        }
        guard
            .take()
            .unwrap_or_else(|| Err(make_error(&self.path, MediaError::Cancelled)))
    }
}

fn make_error(path: &Path, reason: MediaError) -> ImportError {
    ImportError {
        file_name: path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        ),
        path: path.to_path_buf(),
        reason,
    }
}

/// Starts importing `path` on a worker thread and returns immediately.
///
/// If the worker thread cannot be spawned, the handle finishes immediately
/// with an I/O error.
#[must_use]
pub fn import(path: impl Into<PathBuf>, options: ImportOptions) -> ImportHandle {
    let path = path.into();
    let shared = Arc::new(Shared {
        progress: AtomicU32::new(0f32.to_bits()),
        cancel: AtomicBool::new(false),
        finished: AtomicBool::new(false),
        succeeded: AtomicBool::new(false),
        result: Mutex::new(None),
        cv: Condvar::new(),
    });
    let handle = ImportHandle {
        shared: shared.clone(),
        path: path.clone(),
    };
    let worker_shared = shared.clone();
    let worker_path = path.clone();
    let spawned = std::thread::Builder::new()
        .name("rizz-media-import".to_owned())
        .spawn(move || {
            let outcome = run_import(&worker_path, &options, &worker_shared)
                .map_err(|e| make_error(&worker_path, e));
            finish(&worker_shared, outcome);
        });
    if let Err(e) = spawned {
        finish(&shared, Err(make_error(&path, MediaError::Io(e))));
    }
    handle
}

fn finish(shared: &Shared, outcome: Outcome) {
    let ok = outcome.is_ok();
    if ok {
        shared.progress.store(1f32.to_bits(), Ordering::Relaxed);
    } else if let Err(e) = &outcome {
        tracing::warn!(error = %e, "media import failed");
    }
    let mut guard = shared.result.lock().unwrap_or_else(PoisonError::into_inner);
    *guard = Some(outcome);
    shared.succeeded.store(ok, Ordering::Release);
    shared.finished.store(true, Ordering::Release);
    drop(guard);
    shared.cv.notify_all();
}

/// A worker-side immutable input for verified resident fallback. The path is
/// retained for format hints and project identity, never reopened for decode.
pub struct VerifiedSnapshot {
    path: PathBuf,
    media: MediaRef,
    hash: blake3::Hash,
    bytes: Vec<u8>,
}

impl VerifiedSnapshot {
    /// Capture one regular file within the caller's remaining byte budget.
    ///
    /// # Errors
    /// Rejects oversize, unreadable, truncated, growing or mismatched files.
    pub fn capture(path: &Path, media: &MediaRef, max_bytes: u64) -> Result<Self, MediaError> {
        let mut file = std::fs::File::open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() > max_bytes {
            return Err(MediaError::Unsupported(
                "file exceeds resident snapshot budget or is not a regular file".into(),
            ));
        }
        let len = usize::try_from(metadata.len())
            .map_err(|_| MediaError::Unsupported("snapshot too large".into()))?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(len)
            .map_err(|_| MediaError::Unsupported("cannot allocate resident snapshot".into()))?;
        bytes.resize(len, 0);
        file.read_exact(&mut bytes)?;
        let hash = blake3::hash(&bytes);
        if file.read(&mut [0])? != 0 || &to_hex(&hash) != media.content_hash() {
            return Err(MediaError::Corrupt(
                "Content hash changed. Locate the original file.".into(),
            ));
        }
        Ok(Self {
            path: path.to_owned(),
            media: media.clone(),
            hash,
            bytes,
        })
    }

    /// Verified bytes for read-only header checks.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Decode the captured bytes and keep the verified media ID.
    ///
    /// # Errors
    /// Returns decode, native metadata mismatch or resampling errors.
    pub fn import(self, mut options: ImportOptions) -> Result<ImportOutput, MediaError> {
        let decoded = decode_snapshot(&self.path, self.bytes, &self.media)?;
        if decoded.native_rate() != self.media.native_rate()
            || decoded.buffer.frames() as u64 != self.media.length_frames()
            || decoded.buffer.num_channels() != usize::from(self.media.channels())
        {
            return Err(MediaError::Corrupt(
                "verified audio disagrees with saved audio format".into(),
            ));
        }
        options.media_id = Some(self.media.id());
        finish_import(&self.path, &options, &blocking_state(), self.hash, decoded)
    }
}

/// Runs the import synchronously on the current thread (used by the worker;
/// also handy for CLI tools).
///
/// # Errors
/// Any [`MediaError`] from hashing, decoding, or resampling.
pub fn import_blocking(path: &Path, options: &ImportOptions) -> Result<ImportOutput, MediaError> {
    run_import(path, options, &blocking_state())
}

fn blocking_state() -> Shared {
    Shared {
        progress: AtomicU32::new(0),
        cancel: AtomicBool::new(false),
        finished: AtomicBool::new(false),
        succeeded: AtomicBool::new(false),
        result: Mutex::new(None),
        cv: Condvar::new(),
    }
}

fn run_import(
    path: &Path,
    options: &ImportOptions,
    shared: &Shared,
) -> Result<ImportOutput, MediaError> {
    let cancelled = || shared.cancel.load(Ordering::Relaxed);

    let hash = hash_file_with_progress(path, &mut |p| shared.set_progress(p * W_HASH))?;
    if cancelled() {
        return Err(MediaError::Cancelled);
    }

    let decoded = decode_file_with_progress(path, &mut |p| {
        shared.set_progress(W_HASH + p * W_DECODE);
        !cancelled()
    })?;
    finish_import(path, options, shared, hash, decoded)
}

fn finish_import(
    path: &Path,
    options: &ImportOptions,
    shared: &Shared,
    hash: blake3::Hash,
    decoded: DecodedAudio,
) -> Result<ImportOutput, MediaError> {
    let cancelled = || shared.cancel.load(Ordering::Relaxed);
    let native = Arc::new(decoded.buffer);
    let media_id = options.media_id.unwrap_or_default();

    let resampled = match options.engine_rate {
        Some(rate) if rate == native.sample_rate() => Some(native.clone()),
        Some(rate) => Some(Arc::new(resample_buffer_with_progress(
            &native,
            rate,
            &mut |p| {
                shared.set_progress(W_HASH + W_DECODE + p * W_RESAMPLE);
                !cancelled()
            },
        )?)),
        None => None,
    };
    shared.set_progress(W_HASH + W_DECODE + W_RESAMPLE);
    if cancelled() {
        return Err(MediaError::Cancelled);
    }

    let (peaks, peaks_origin) = match &options.peaks {
        Some(pc) => {
            let (p, o) = pc.get_or_build(&hash, &native);
            (Some(p), Some(o))
        }
        None => (None, None),
    };

    if let Some(cache) = &options.cache {
        cache.insert_native(media_id, native.clone());
        if let Some(r) = &resampled {
            cache.insert(media_id, r.clone());
        }
    }

    Ok(ImportOutput {
        media_id,
        path: path.to_path_buf(),
        content_hash: to_hex(&hash),
        hash,
        source_channels: decoded.source_channels,
        native,
        resampled,
        peaks,
        peaks_origin,
        warnings: decoded.warnings,
    })
}
