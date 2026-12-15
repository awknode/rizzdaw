//! One private prefix worker per desktop engine. No waiting on the UI thread.
use super::*;
use rizz_engine::{PlaybackReceipt, PreparedPlayback, SeekError};

type Observed = (PreparedPlayback, bass::Readings);

#[derive(Default)]
pub(super) struct Replay {
    revision: u64,
    generation: Option<u64>,
    blocked: bool,
    interrupted: bool,
    worker: Option<mpsc::Receiver<Result<Observed, SeekError>>>,
    ready: Option<Observed>,
    receipt: Option<(PlaybackReceipt, bass::Readings)>,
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
        if let Some((receipt, taps)) = self.exact.receipt.take()
            && let Some(plan) = receipt.settle()
        {
            self.plan = Some(plan);
            self.bass = taps;
            self.exact.fallback.clear();
            self.submissions += 1;
        }
    }

    pub(super) fn refresh_playback(&mut self) {
        if self
            .exact
            .receipt
            .as_ref()
            .is_some_and(|(r, _)| !r.pending())
        {
            self.settle_playback();
            self.exact.fallback.clear();
        }
    }

    /// A later scrub supersedes the seek position, not the pending Play.
    /// A repeated Play keeps the seek position even while the engine status
    /// still reports the old cursor. Stop and revision changes cancel both.
    pub(super) fn interrupt_playback(&mut self, cmd: TransportCmd) -> bool {
        self.settle_playback();
        // A submitted receipt can be interrupted after its worker has
        // exited. Keep coalescing until the replacement is actually flushed.
        let queued_pair = self.exact.interrupted
            && matches!(
                self.pending_transport.as_slice(),
                [TransportCmd::Seek(_), TransportCmd::Play]
            );
        let resume = (!self.exact.fallback.is_empty() || queued_pair)
            && matches!(cmd, TransportCmd::Play | TransportCmd::Seek(_));
        if resume {
            let seek = match cmd {
                TransportCmd::Seek(_) => Some(cmd),
                _ => self
                    .exact
                    .fallback
                    .iter()
                    .chain(&self.pending_transport)
                    .copied()
                    .find(|c| matches!(c, TransportCmd::Seek(_))),
            };
            self.pending_transport.clear();
            self.pending_transport.extend(seek);
            self.pending_transport.push(TransportCmd::Play);
        }
        self.cancel_playback();
        self.exact.interrupted = resume;
        resume
    }

    pub(crate) fn cancel_playback(&mut self) {
        self.exact.interrupted = false;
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
        if let Some((ready, taps)) = self.exact.ready.take() {
            let receipt = ready.receipt();
            match self.handle.submit_prepared(ready, self.exact.revision) {
                Ok(()) => self.exact.receipt = Some((receipt, taps)),
                Err(SeekError::Stale) => self.exact.fallback.clear(),
                Err(e) => {
                    self.exact.fallback.clear();
                    return Err(format!("Prepared playback rejected: {e:?}"));
                }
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
                let result = request.prepare_observed(
                    &MediaCacheProvider::new(cache),
                    bass::Factory::default(),
                    |factory, doc, plan| {
                        let mut taps = factory.bind(doc, plan, None, &bass::Readings::default());
                        // Drain all private prefix publications before submission.
                        let _ = taps.poll(&[], false);
                        taps
                    },
                );
                let _ = tx.send(result);
            })
            .is_err()
        {
            return Ok(false);
        }
        self.exact.worker = Some(rx);
        self.exact.interrupted = false;
        self.exact.fallback = std::mem::take(&mut self.pending_transport);
        Ok(true)
    }
}
