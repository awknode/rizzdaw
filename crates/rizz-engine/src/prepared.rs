//! Exact playback handoff. The private replay engine relinquishes its entire
//! claimed plan. No one unclaims it or borrows its RT cell on the producer.
use crate::{
    DspProcessorFactory, Engine, EngineConfig, EngineHandle, MediaProvider, NoPlugins, RenderPlan,
    compile,
};
use rizz_core::{DeviceKind, Document};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

#[derive(Debug, PartialEq, Eq)]
pub enum SeekError {
    Stale,
    Unsupported,
    InvalidPlan,
    QueueFull,
    Disconnected,
}

pub(crate) struct Sender {
    tx: Producer<Entry>,
    epoch: Arc<AtomicU64>,
    cfg: EngineConfig,
}

pub(crate) struct Receiver {
    rx: Consumer<Entry>,
    epoch: Arc<AtomicU64>,
}

struct Entry {
    plan: Arc<RenderPlan>,
    ticket: u64,
    sample: i64,
}

pub(crate) fn channel(cfg: EngineConfig) -> (Sender, Receiver) {
    let (tx, rx) = RingBuffer::new(1);
    let epoch = Arc::new(AtomicU64::new(0));
    (
        Sender {
            tx,
            epoch: epoch.clone(),
            cfg,
        },
        Receiver { rx, epoch },
    )
}

impl Receiver {
    pub(crate) fn invalidate(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
    }

    pub(crate) fn pending(&mut self) -> bool {
        self.rx.slots() != 0
    }

    // Transfer the Arc even on rejection: only the collector may release it.
    pub(crate) fn take(&mut self) -> Option<(Arc<RenderPlan>, Option<i64>)> {
        let entry = self.rx.pop().ok()?;
        // The final decision races a control-side edit. Exactly one side
        // commits: either the edit keeps the previous plan or it writes to
        // this new one, even before the next UI poll. No extra RT Arc drop.
        let state = &entry.plan.playback_state;
        let current = if self.epoch.load(Ordering::Acquire) == entry.ticket {
            state
                .compare_exchange(0, INSTALLED, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        } else {
            state.store(CANCELLED, Ordering::Release);
            false
        };
        Some((entry.plan, current.then_some(entry.sample)))
    }
}

/// Single-use worker job, bound to a particular engine and document snapshot.
pub struct SeekRequest {
    document: Arc<Document>,
    revision: u64,
    epoch: Arc<AtomicU64>,
    ticket: u64,
    cfg: EngineConfig,
    sample: i64,
}

/// Ready to play from the requested sample. Submit only to the originating handle.
pub struct PreparedPlayback {
    entry: Entry,
    epoch: Arc<AtomicU64>,
    revision: u64,
}

const INSTALLED: u8 = 1;
const CANCELLED: u8 = 2;

/// Control-side pin for the exact graph selected at a callback boundary.
pub struct PlaybackReceipt(Arc<RenderPlan>);
impl PlaybackReceipt {
    pub fn pending(&self) -> bool {
        self.0.playback_state.load(Ordering::Acquire) == 0
    }

    /// Resolve a concurrent installation before touching parameter handles.
    /// A pending graph is cancelled; an accepted one becomes the host pin.
    pub fn settle(self) -> Option<Arc<RenderPlan>> {
        let outcome = self.0.playback_state.compare_exchange(
            0,
            CANCELLED,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
        (outcome == Err(INSTALLED)).then_some(self.0)
    }
}

impl PreparedPlayback {
    pub fn receipt(&self) -> PlaybackReceipt {
        PlaybackReceipt(self.entry.plan.clone())
    }
}

impl EngineHandle {
    /// Control-side cancellation for a stream owner that cannot borrow the
    /// command producer. Rebind when replacing the engine, never on callback.
    pub fn playback_invalidator(&self) -> impl Fn() + Send + Sync + 'static + use<> {
        let epoch = self.prepared.epoch.clone();
        move || {
            epoch.fetch_add(1, Ordering::AcqRel);
        }
    }

    /// Only this handle produces entries, so an available slot remains free
    /// until its next submission. Keep a completed job off RT under pressure.
    pub fn prepared_capacity(&self) -> bool {
        self.prepared.tx.slots() != 0 || self.prepared.tx.is_abandoned()
    }

    /// Begin a new exact play request. The revision must cover the document,
    /// resolved media and fast parameter edits. Samples are absolute, before PDC.
    pub fn request_playback(
        &mut self,
        document: Arc<Document>,
        revision: u64,
        sample: i64,
    ) -> SeekRequest {
        let sender = &self.prepared;
        let ticket = sender.epoch.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        SeekRequest {
            document,
            revision,
            epoch: sender.epoch.clone(),
            ticket,
            cfg: sender.cfg,
            sample,
        }
    }

    /// Call before a revision change without a plan submission (including
    /// fast control writes). Ordinary plan and transport submissions cancel
    /// outstanding jobs automatically, including already queued results.
    pub fn cancel_prepared(&mut self) {
        self.prepared.epoch.fetch_add(1, Ordering::AcqRel);
    }

    /// Submit off-thread. Rejected results are released on this caller.
    pub fn submit_prepared(
        &mut self,
        ready: PreparedPlayback,
        revision: u64,
    ) -> Result<(), SeekError> {
        let sender = &mut self.prepared;
        if !Arc::ptr_eq(&sender.epoch, &ready.epoch)
            || ready.revision != revision
            || sender.epoch.load(Ordering::Acquire) != ready.entry.ticket
        {
            return Err(SeekError::Stale);
        }
        if sender.tx.is_abandoned() {
            return Err(SeekError::Disconnected);
        }
        sender
            .tx
            .push(ready.entry)
            .map_err(|_| SeekError::QueueFull)
    }
}

impl SeekRequest {
    /// Worker only. Use a fresh, complete production graph, never a prelink.
    /// Reject degraded media/device admission and prefixes beyond ten minutes.
    pub fn prepare(self, media: &dyn MediaProvider) -> Result<PreparedPlayback, SeekError> {
        self.prepare_observed(media, DspProcessorFactory::new(), |_, _, _| ())
            .map(|(ready, ())| ready)
    }

    /// Worker only. Use a fresh native factory and collect its private
    /// observers after replay. The host must release them on rejection and
    /// promote them only with the corresponding successful playback receipt.
    pub fn prepare_observed<F: crate::ProcessorFactory, T>(
        self,
        media: &dyn MediaProvider,
        factory: F,
        collect: impl FnOnce(F, &Document, &RenderPlan) -> T,
    ) -> Result<(PreparedPlayback, T), SeekError> {
        let current = || self.epoch.load(Ordering::Acquire) == self.ticket;
        if !current() {
            return Err(SeekError::Stale);
        }
        if !(0..=600 * i64::from(self.cfg.sample_rate)).contains(&self.sample)
            || self
                .document
                .tracks()
                .iter()
                .flat_map(|t| t.devices())
                .chain(self.document.master().devices())
                .any(|slot| matches!(slot.kind(), DeviceKind::Clap { .. }))
        {
            return Err(SeekError::Unsupported);
        }
        let plan = compile(&self.document, media, &factory, &NoPlugins, self.cfg)
            .map_err(|_| SeekError::InvalidPlan)?;
        if plan.has_paged_media() || plan.sync_plugins || !plan.report().warnings.is_empty() {
            return Err(SeekError::Unsupported);
        }
        let plan = Engine::replay(plan, self.sample, current)?;
        if !current() {
            return Err(SeekError::Stale);
        }
        let observers = collect(factory, &self.document, &plan);
        Ok((
            PreparedPlayback {
                entry: Entry {
                    plan,
                    ticket: self.ticket,
                    sample: self.sample,
                },
                epoch: self.epoch,
                revision: self.revision,
            },
            observers,
        ))
    }
}
