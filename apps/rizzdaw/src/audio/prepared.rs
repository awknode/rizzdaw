//! One private prefix worker per desktop engine. No waiting on the UI thread.
use super::*;
use rizz_engine::{PlaybackReceipt, PreparedPlayback, SeekError};

#[derive(Default)]
pub(super) struct Replay {
    revision: u64,
    generation: Option<u64>,
    blocked: bool,
    worker: Option<mpsc::Receiver<Result<PreparedPlayback, SeekError>>>,
    ready: Option<PreparedPlayback>,
    receipt: Option<PlaybackReceipt>,
    // Original commands are only used on admission failure, never after
    // cancellation or after the callback has accepted the replacement.
    fallback: Vec<TransportCmd>,
}

impl Replay {
    pub(super) fn pending(&self) -> bool {
        self.receipt.is_some() || !self.fallback.is_empty()
    }
}

impl Audio {
    pub(crate) fn playback_inputs(&mut self, generation: Option<u64>, busy: bool) {
        let blocked = busy || generation.is_none();
        if self.exact.generation != generation || blocked {
            self.cancel_playback();
        }
        self.exact.generation = generation;
        self.exact.blocked = blocked;
    }

    fn settle_playback(&mut self) {
        if let Some(receipt) = self.exact.receipt.take()
            && let Some(plan) = receipt.settle()
        {
            self.plan = Some(plan);
            self.submissions += 1;
        }
    }

    pub(super) fn refresh_playback(&mut self) {
        if self.exact.receipt.as_ref().is_some_and(|r| !r.pending()) {
            self.settle_playback();
        }
    }

    pub(crate) fn cancel_playback(&mut self) {
        self.settle_playback();
        self.handle.cancel_prepared();
        self.exact.revision = self.exact.revision.wrapping_add(1);
        self.exact.ready = None;
        self.exact.fallback.clear();
        // Keep the receiver until the cancelled worker exits. Rapid scrubs
        // cannot start an unbounded number of simultaneous compiles.
    }

    fn play_sample(&self, doc: &Document) -> Option<i64> {
        let plan = self.plan.as_ref()?;
        if self.exact.blocked
            || self.pages.enabled
            || !plan.has_modulation()
            || plan.has_paged_media()
            || !plan.report().warnings.is_empty()
            || crate::plugins::slots(doc)
                .any(|s| matches!(s.kind(), rizz_core::DeviceKind::Clap { .. }))
            || doc.tracks().iter().any(|t| t.native_instrument().is_some())
        {
            return None;
        }
        let status = self.status();
        let at = match self.pending_transport.as_slice() {
            [TransportCmd::Seek(t), TransportCmd::Play] => Some(*t),
            [TransportCmd::Seek(t)] if status.playing => Some(*t),
            [TransportCmd::Play] if !status.playing => None,
            _ => return None,
        };
        let sample = match at {
            Some(t) => ConstantTempoMap::new(doc.tempo(), self.rate())
                .ok()?
                .ticks_to_samples(t)
                .get(),
            None => status.position_samples,
        };
        (1..=600 * i64::from(self.rate()))
            .contains(&sample)
            .then_some(sample)
    }

    /// True means this flush has no ordinary commands to forward. A full
    /// handoff queue retains the one primed plan and retries on another frame.
    pub(super) fn prepare_playback(&mut self, doc: &Document) -> Result<bool, String> {
        self.refresh_playback();
        if let Some(rx) = &self.exact.worker {
            let result = match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    return Ok(!self.exact.fallback.is_empty() || self.play_sample(doc).is_some());
                }
                Err(mpsc::TryRecvError::Disconnected) => Err(SeekError::InvalidPlan),
                Ok(result) => result,
            };
            self.exact.worker = None;
            if !self.exact.fallback.is_empty() {
                match result {
                    Ok(ready) => self.exact.ready = Some(ready),
                    Err(SeekError::Stale) => {
                        self.exact.fallback.clear();
                        return Ok(true);
                    }
                    Err(_) => {
                        self.pending_transport = std::mem::take(&mut self.exact.fallback);
                        return Ok(false);
                    }
                }
            }
        }
        if self.exact.ready.is_some() && !self.handle.prepared_capacity() {
            return Ok(true);
        }
        if let Some(ready) = self.exact.ready.take() {
            let receipt = ready.receipt();
            self.exact.fallback.clear();
            match self.handle.submit_prepared(ready, self.exact.revision) {
                Ok(()) => self.exact.receipt = Some(receipt),
                Err(SeekError::Stale) => (),
                Err(e) => return Err(format!("Prepared playback rejected: {e:?}")),
            }
            return Ok(true);
        }
        if self.pending_transport.is_empty() {
            return Ok(true);
        }
        let Some(sample) = self.play_sample(doc) else {
            return Ok(false);
        };
        let request =
            self.handle
                .request_playback(Arc::new(doc.clone()), self.exact.revision, sample);
        let cache = self.cache.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        if std::thread::Builder::new()
            .name("resident-playback".into())
            .spawn(move || {
                let _ = tx.send(request.prepare(&MediaCacheProvider::new(cache)));
            })
            .is_err()
        {
            return Ok(false);
        }
        self.exact.worker = Some(rx);
        self.exact.fallback = std::mem::take(&mut self.pending_transport);
        Ok(true)
    }
}
