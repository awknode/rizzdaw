//! Thread-safe decoded-buffer cache keyed by `(MediaId, engine_rate)`
//! (R-MEDIA-01).
//!
//! The engine's plan compiler looks buffers up here and stores the returned
//! `Arc<DecodedBuffer>` in the `RenderPlan`; the audio thread then only reads
//! from it. The cache never mutates a buffer after publishing it.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rizz_core::MediaId;

use crate::buffer::DecodedBuffer;
use crate::decode::decode_file;
use crate::error::MediaError;
use crate::resample::resample_buffer;

/// Cache key: media id and the engine sample rate of the buffer.
pub type CacheKey = (MediaId, u32);

type Slot = Arc<Mutex<Option<Arc<DecodedBuffer>>>>;

/// Instrumentation counters (R-MEDIA-03 style "cache hit avoids recomputation").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheStats {
    /// Lookups served from memory.
    pub hits: u64,
    /// Files decoded.
    pub decodes: u64,
    /// Buffers resampled (or adopted at native rate) and inserted.
    pub builds: u64,
}

/// Thread-safe cache of decoded, resampled audio.
///
/// Holds the native-rate decode per `MediaId` (so an engine-rate change only
/// re-resamples, R-MEDIA-01) and one buffer per `(MediaId, engine_rate)`.
/// Concurrent requests for the same key are coalesced: one thread builds,
/// the others wait and then share the result.
#[derive(Debug, Default)]
pub struct MediaCache {
    native: Mutex<HashMap<MediaId, Arc<DecodedBuffer>>>,
    slots: Mutex<HashMap<CacheKey, Slot>>,
    hits: AtomicU64,
    decodes: AtomicU64,
    builds: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic while holding the lock cannot leave the maps inconsistent
    // (every mutation is a single insert/remove), so poisoning is ignored.
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl MediaCache {
    /// Creates an empty cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Current counters.
    #[must_use]
    pub fn stats(&self) -> CacheStats {
        CacheStats {
            hits: self.hits.load(Ordering::Relaxed),
            decodes: self.decodes.load(Ordering::Relaxed),
            builds: self.builds.load(Ordering::Relaxed),
        }
    }

    /// Returns the cached buffer for `(id, engine_rate)` without building.
    /// Use this from the plan compiler: a missing buffer means "still
    /// decoding", and the clip is treated as silent (R-MEDIA-01).
    #[must_use]
    pub fn get(&self, id: MediaId, engine_rate: u32) -> Option<Arc<DecodedBuffer>> {
        let slot = lock(&self.slots).get(&(id, engine_rate)).cloned()?;
        let v = lock(&slot).clone();
        if v.is_some() {
            self.hits.fetch_add(1, Ordering::Relaxed);
        }
        v
    }

    /// Whether a buffer for `(id, engine_rate)` is ready.
    #[must_use]
    pub fn contains(&self, id: MediaId, engine_rate: u32) -> bool {
        lock(&self.slots)
            .get(&(id, engine_rate))
            .is_some_and(|s| lock(s).is_some())
    }

    /// The native-rate decode of `id`, if held.
    #[must_use]
    pub fn native(&self, id: MediaId) -> Option<Arc<DecodedBuffer>> {
        lock(&self.native).get(&id).cloned()
    }

    /// Stores a native-rate decode for `id` (e.g. from an import).
    pub fn insert_native(&self, id: MediaId, buffer: Arc<DecodedBuffer>) {
        lock(&self.native).insert(id, buffer);
    }

    /// Stores a ready buffer for `(id, buffer.sample_rate())`.
    pub fn insert(&self, id: MediaId, buffer: Arc<DecodedBuffer>) {
        let slot = self.slot((id, buffer.sample_rate()));
        *lock(&slot) = Some(buffer);
    }

    fn slot(&self, key: CacheKey) -> Slot {
        lock(&self.slots).entry(key).or_default().clone()
    }

    /// Returns the buffer for `(id, engine_rate)`, building it if needed: the
    /// native decode is reused if held, otherwise `path` is decoded; the
    /// result is resampled to `engine_rate` and cached. A second call for the
    /// same key is a hit and does no work.
    ///
    /// Blocking; call from worker threads, never from the audio thread.
    ///
    /// # Errors
    /// Decode or resample errors. Nothing is cached on error.
    pub fn get_or_load(
        &self,
        id: MediaId,
        engine_rate: u32,
        path: &Path,
    ) -> Result<Arc<DecodedBuffer>, MediaError> {
        self.get_or_build(id, engine_rate, || {
            self.decodes.fetch_add(1, Ordering::Relaxed);
            Ok(Arc::new(decode_file(path)?.buffer))
        })
    }

    /// Like [`MediaCache::get_or_load`], but re-resamples from the held native
    /// decode only (for engine-rate changes, R-MEDIA-01).
    ///
    /// # Errors
    /// [`MediaError::Io`] (`NotFound`) if no native decode is held; resample errors.
    pub fn get_or_resample(
        &self,
        id: MediaId,
        engine_rate: u32,
    ) -> Result<Arc<DecodedBuffer>, MediaError> {
        self.get_or_build(id, engine_rate, || {
            Err(MediaError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no decoded audio is held for this media",
            )))
        })
    }

    fn get_or_build(
        &self,
        id: MediaId,
        engine_rate: u32,
        decode: impl FnOnce() -> Result<Arc<DecodedBuffer>, MediaError>,
    ) -> Result<Arc<DecodedBuffer>, MediaError> {
        let slot = self.slot((id, engine_rate));
        let mut guard = lock(&slot);
        if let Some(b) = guard.as_ref() {
            self.hits.fetch_add(1, Ordering::Relaxed);
            return Ok(b.clone());
        }
        let native = match self.native(id) {
            Some(n) => n,
            None => {
                let n = decode()?;
                self.insert_native(id, n.clone());
                n
            }
        };
        let built = if native.sample_rate() == engine_rate {
            native
        } else {
            Arc::new(resample_buffer(&native, engine_rate)?)
        };
        self.builds.fetch_add(1, Ordering::Relaxed);
        *guard = Some(built.clone());
        Ok(built)
    }

    /// Drops every buffer of `id` (native and all rates).
    pub fn evict(&self, id: MediaId) {
        lock(&self.native).remove(&id);
        lock(&self.slots).retain(|(m, _), _| *m != id);
    }

    /// Drops all buffers not at `engine_rate` (after a rate change has
    /// completed); native decodes are kept.
    pub fn retain_rate(&self, engine_rate: u32) {
        lock(&self.slots).retain(|(_, r), _| *r == engine_rate);
    }

    /// Drops native-rate decodes (to save memory once engine-rate buffers exist).
    pub fn clear_native(&self) {
        lock(&self.native).clear();
    }
}
