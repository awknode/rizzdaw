//! One private prefix worker per desktop engine. No waiting on the UI thread.
use super::*;
use rizz_engine::{PlaybackReceipt, PreparedPlayback, SeekError};
use std::path::{Path, PathBuf};

type Observed = (PreparedPlayback, bass::Readings);

struct Native {
    document: Arc<Document>,
    source: Arc<Document>,
    project: PathBuf,
}

// The prefix worker needs a fresh set of single-use patches, never the
// active plan's instances. Fail the whole seek if any native source fails.
// Recheck after replay too: long prefixes may outlive the disk generation.
fn verify_native(input: &Arc<Native>) -> Result<forge::Patches, SeekError> {
    if !input.project.is_file() {
        return Err(SeekError::InvalidPlan);
    }
    let dsp = DspProcessorFactory::new();
    let host = rizzdaw_cli::forge::ProjectForge::new(&input.project, &rizz_persist::NoCodec, &dsp);
    let mut patches = forge::Patches::new();
    for track in input.document.tracks() {
        if Arc::strong_count(input) == 1 {
            return Err(SeekError::Stale);
        }
        if let Some(slot) = track.native_instrument() {
            let patch = host
                .verify(&input.source, track, slot)
                .ok()
                .flatten()
                .ok_or(SeekError::InvalidPlan)?;
            if patches.insert(slot.id, (track.id(), patch)).is_some() {
                return Err(SeekError::InvalidPlan);
            }
        }
    }
    Ok(patches)
}

#[derive(Default)]
pub(super) struct Replay {
    revision: u64,
    generation: Option<u64>,
    blocked: bool,
    interrupted: bool,
    rebase: Option<Arc<Document>>,
    native: Option<Arc<Native>>,
    worker: Option<mpsc::Receiver<Result<Observed, SeekError>>>,
    ready: Option<Observed>,
    receipt: Option<(PlaybackReceipt, bass::Readings)>,
    // Original commands may be retried on admission failure, Save As or a
    // rate switch, never after a user cancellation or callback acceptance.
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
            self.exact.native = None;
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
            self.exact.native = None;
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
        self.settle_playback();
        self.exact.rebase = None;
        self.exact.fallback.clear();
        self.invalidate_preparation();
    }

    fn invalidate_preparation(&mut self) {
        self.exact.interrupted = false;
        self.handle.cancel_prepared();
        self.exact.revision = self.exact.revision.wrapping_add(1);
        self.exact.ready = None;
        self.exact.native = None;
        // Keep the receiver until the cancelled worker exits. Rapid scrubs
        // cannot start an unbounded number of simultaneous compiles.
    }

    /// Only native replay depends on saved media locations. Settle first so
    /// a callback that already installed the plan never gets a second seek.
    pub(super) fn rebase_native_playback(&mut self) {
        if self.exact.native.is_none() {
            return;
        }
        self.settle_playback();
        // Keep the request interruptible by Stop, edits and newer scrubs
        // while the single worker finishes with the obsolete paths.
        if let Some(native) = &self.exact.native {
            self.exact.rebase = Some(native.document.clone());
            self.invalidate_preparation();
        }
    }

    /// At rate replacement the old consumer has already stopped. A worker
    /// or queued prepared plan may still own the only copy of Seek + Play.
    /// Settle first: an installed plan already contributed its live cursor.
    pub(super) fn recover_prepared_transport(&mut self) {
        self.settle_playback();
        if self.pending_transport.is_empty() {
            self.pending_transport.append(&mut self.exact.fallback);
        }
    }

    fn play_sample(&self, doc: &Document, project: Option<&Path>) -> Option<i64> {
        let plan = self.plan.as_ref()?;
        if self.exact.blocked
            || self.pages.enabled
            || !plan.has_modulation()
            || plan.has_paged_media()
            || !plan.report().warnings.is_empty()
            || crate::plugins::slots(doc)
                .any(|s| matches!(s.kind(), rizz_core::DeviceKind::Clap { .. }))
            || doc
                .tracks()
                .iter()
                .filter_map(|t| t.native_instrument())
                .any(|s| {
                    project.is_none() || !s.enabled || plan.device_available(s.id) != Some(true)
                })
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
    pub(super) fn prepare_playback(
        &mut self,
        doc: &Document,
        project: Option<&Path>,
    ) -> Result<bool, String> {
        // Save As can change the relative base without an editor generation.
        if let Some(native) = &self.exact.native {
            if native.document.as_ref() != doc || project.is_none() {
                self.cancel_playback();
            } else if Some(native.project.as_path()) != project {
                self.rebase_native_playback();
            }
        }
        self.refresh_playback();
        if let Some(rx) = &self.exact.worker {
            let result = match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    return Ok(
                        !self.exact.fallback.is_empty() || self.play_sample(doc, project).is_some()
                    );
                }
                Err(mpsc::TryRecvError::Disconnected) => Err(SeekError::InvalidPlan),
                Ok(result) => result,
            };
            self.exact.worker = None;
            if self.exact.rebase.is_none() && !self.exact.fallback.is_empty() {
                match result {
                    Ok(ready) => self.exact.ready = Some(ready),
                    Err(SeekError::Stale) => {
                        self.exact.native = None;
                        self.exact.fallback.clear();
                        return Ok(true);
                    }
                    Err(_) if self.exact.native.is_some() => {
                        // Do not forward this seek to the old native graph.
                        // Rebuild through ordinary desktop verification so a
                        // missing input can select the compatibility plan.
                        self.cancel_playback();
                        self.rebuild = true;
                        return Err("Cannot verify Forge seek; refreshing project audio".into());
                    }
                    Err(_) => {
                        self.pending_transport = std::mem::take(&mut self.exact.fallback);
                        return Ok(false);
                    }
                }
            }
        }
        if let Some(original) = self.exact.rebase.take() {
            // Discard even a successful result from the previous base. Only
            // the new request below may verify and publish the saved paths.
            if self.pending_transport.is_empty() && project.is_some() && original.as_ref() == doc {
                self.pending_transport = std::mem::take(&mut self.exact.fallback);
            } else {
                self.exact.fallback.clear();
            }
        }
        if self.exact.ready.is_some() && !self.handle.prepared_capacity() {
            return Ok(true);
        }
        if let Some((ready, taps)) = self.exact.ready.take() {
            let receipt = ready.receipt();
            match self.handle.submit_prepared(ready, self.exact.revision) {
                Ok(()) => self.exact.receipt = Some((receipt, taps)),
                Err(SeekError::Stale) => self.cancel_playback(),
                Err(e) => {
                    self.cancel_playback();
                    return Err(format!("Prepared playback rejected: {e:?}"));
                }
            }
            return Ok(true);
        }
        if self.pending_transport.is_empty() {
            return Ok(true);
        }
        let Some(sample) = self.play_sample(doc, project) else {
            return Ok(false);
        };
        let document = Arc::new(doc.clone());
        let native = project
            .filter(|_| doc.tracks().iter().any(|t| t.native_instrument().is_some()))
            .map(|p| {
                Arc::new(Native {
                    project: p.to_owned(),
                    source: self.forge_input(&document),
                    document: document.clone(),
                })
            });
        let input = native.clone();
        let request = self
            .handle
            .request_playback(document, self.exact.revision, sample);
        let cache = self.cache.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        if std::thread::Builder::new()
            .name("resident-playback".into())
            .spawn(move || {
                let prepare = || {
                    let patches = input
                        .as_ref()
                        .map(verify_native)
                        .transpose()?
                        .unwrap_or_default();
                    let result = request.prepare_observed(
                        &MediaCacheProvider::new(cache),
                        bass::Factory::verified(patches),
                        |factory, doc, plan| {
                            let mut taps =
                                factory.bind(doc, plan, None, &bass::Readings::default());
                            // Drain all private prefix publications before submission.
                            let _ = taps.poll(&[], false);
                            taps
                        },
                    )?;
                    if let Some(native) = &input {
                        verify_native(native)?;
                    }
                    Ok(result)
                };
                let _ = tx.send(prepare());
            })
            .is_err()
        {
            return Ok(false);
        }
        self.exact.worker = Some(rx);
        self.exact.native = native;
        self.exact.interrupted = false;
        self.exact.fallback = std::mem::take(&mut self.pending_transport);
        Ok(true)
    }
}
