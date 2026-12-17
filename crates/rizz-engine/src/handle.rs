//! UI-side handle, retire queue and collector thread (SPEC §2.1, §3.5,
//! R-RT-02).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use rizz_core::engine_api::{
    EngineCommandSink, EngineStatus, MeterFrame, ScopeSample, SinkError, TransportCmd,
};
use rtrb::{Consumer, Producer, PushError};

use crate::plan::RenderPlan;

/// One writer (the audio thread). Zero means no usable receipt. Both ends
/// count the same FIFO entries; a rejected command advances neither end.
#[derive(Default)]
pub(crate) struct BlockReceipt {
    sequence: AtomicU64,
    generation: AtomicU64,
    rolling: AtomicU64,
    pub(crate) settled: AtomicU64,
}

impl BlockReceipt {
    pub(crate) fn publish(&self, generation: u64, rolling: u64) {
        // Sole writer. An acquire of either new field also observes the odd
        // sequence, even if the reader started on the previous receipt.
        let seq = self.sequence.load(Ordering::Relaxed);
        self.sequence.store(seq.wrapping_add(1), Ordering::Relaxed);
        self.generation.store(generation, Ordering::Release);
        self.rolling.store(rolling, Ordering::Release);
        self.sequence.store(seq.wrapping_add(2), Ordering::Release);
    }

    pub(crate) fn invalidate_rolling(&self) {
        self.publish(self.generation.load(Ordering::Relaxed), 0);
    }

    fn live<T>(&self, generation: u64, ticket: u64, read: impl FnOnce() -> Option<T>) -> Option<T> {
        // One bounded attempt. Never combine a new prepared generation
        // (which can already have replay observations) with the old ticket.
        let seq = self.sequence.load(Ordering::Acquire);
        if seq & 1 != 0
            || self.generation.load(Ordering::Acquire) != generation
            || self.rolling.load(Ordering::Acquire) != ticket
        {
            return None;
        }
        let value = read()?;
        (self.sequence.load(Ordering::Acquire) == seq).then_some(value)
    }
}

pub(crate) fn next_ticket(ticket: u64) -> u64 {
    ticket.wrapping_add(1).max(1)
}

/// UI-side handle: implements [`EngineCommandSink`] with
/// `type Plan = RenderPlan`, and exposes the status block, `MeterQueue` and
/// `ScopeQueue` consumers. Use from one non-real-time thread.
pub struct EngineHandle {
    pub(crate) prepared: crate::prepared::Sender,
    plans: Producer<Arc<RenderPlan>>,
    cmds: Producer<(u64, TransportCmd)>,
    submitted: u64,
    receipt: Arc<BlockReceipt>,
    command_ticket: u64,
    status: Arc<EngineStatus>,
    meters: Consumer<MeterFrame>,
    scope: Consumer<ScopeSample>,
}

impl std::fmt::Debug for EngineHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineHandle")
            .field("status", &self.status.snapshot())
            .finish_non_exhaustive()
    }
}

impl EngineHandle {
    pub(crate) fn new(
        prepared: crate::prepared::Sender,
        plans: Producer<Arc<RenderPlan>>,
        cmds: Producer<(u64, TransportCmd)>,
        status: Arc<EngineStatus>,
        meters: Consumer<MeterFrame>,
        scope: Consumer<ScopeSample>,
        receipt: Arc<BlockReceipt>,
    ) -> Self {
        Self {
            prepared,
            plans,
            cmds,
            submitted: 0,
            receipt,
            command_ticket: 1,
            status,
            meters,
            scope,
        }
    }

    /// Shared engine status (read every UI frame).
    #[must_use]
    pub fn status(&self) -> &Arc<EngineStatus> {
        &self.status
    }

    /// The [`RenderPlan::generation`] installed at the last completed block.
    /// Returns `None` before installation, without a plan, on a fault or
    /// when the engine has disconnected. Submission alone is not a receipt.
    ///
    /// Compare for equality with the plan whose telemetry you intend to read.
    /// This is a snapshot, not a guarantee of transport or seek freshness:
    /// even a stopped block can acknowledge a plan.
    #[must_use]
    pub fn installed_generation(&self) -> Option<u64> {
        let generation = self.receipt.generation.load(Ordering::Acquire);
        // Plan generations start at one. Fail closed on the zero sentinel.
        (generation != 0 && !self.plans.is_abandoned()).then_some(generation)
    }

    /// All accepted transport commands have reached a completed callback,
    /// including any fade to stop. Check this before inspecting `playing`
    /// to decide whether a temporary plugin-retirement plan is safe.
    #[must_use]
    pub fn transport_settled(&self) -> bool {
        self.receipt.settled.load(Ordering::Acquire) == self.command_ticket
            && !self.cmds.is_abandoned()
    }

    /// Last pre-smoothing observation for a rolling, installed direct insert.
    /// Hide it immediately on accepted transport commands. A seek also requires
    /// an aligned span from this destination after its compensation reset.
    /// Pass the host's current plan, including while its installation is pending.
    #[must_use]
    pub fn live_modulation<'a>(
        &self,
        plan: &'a RenderPlan,
        device: rizz_core::DeviceId,
        key: &str,
    ) -> Option<crate::modulators::InsertReading<'a>> {
        if self.plans.is_abandoned() {
            return None;
        }
        self.receipt
            .live(plan.generation(), self.command_ticket, || {
                let reading = plan.read_insert(device, key, true)?;
                reading.target_plain?;
                Some(reading)
            })
    }

    /// Pops one meter frame (`MeterQueue`, R-DSP-06).
    pub fn pop_meter(&mut self) -> Option<MeterFrame> {
        self.meters.pop().ok()
    }

    /// Pops one mono master sample (`ScopeQueue`).
    pub fn pop_scope(&mut self) -> Option<ScopeSample> {
        self.scope.pop().ok()
    }

    /// Reads up to `buf.len()` scope samples; returns how many were read.
    pub fn read_scope(&mut self, buf: &mut [ScopeSample]) -> usize {
        let mut n = 0;
        while n < buf.len() {
            match self.scope.pop() {
                Ok(s) => {
                    buf[n] = s;
                    n += 1;
                }
                Err(_) => break,
            }
        }
        n
    }
}

impl EngineCommandSink for EngineHandle {
    type Plan = RenderPlan;

    fn submit_plan(&mut self, plan: Arc<RenderPlan>) -> Result<(), SinkError> {
        if self.plans.is_abandoned() {
            return Err(SinkError::Disconnected);
        }
        self.cancel_prepared();
        match self.plans.push(plan) {
            Ok(()) => {
                self.submitted = self.submitted.wrapping_add(1);
                Ok(())
            }
            // The rejected plan is dropped here, on the caller's thread.
            Err(PushError::Full(_)) => Err(SinkError::QueueFull),
        }
    }

    fn transport(&mut self, cmd: TransportCmd) -> Result<(), SinkError> {
        if self.cmds.is_abandoned() {
            return Err(SinkError::Disconnected);
        }
        self.cancel_prepared();
        self.cmds
            .push((self.submitted, cmd))
            .map_err(|_| SinkError::QueueFull)?;
        self.command_ticket = next_ticket(self.command_ticket);
        Ok(())
    }
}

/// Consumer end of the `RetireQueue` (R-RT-02). Plans popped here may be
/// dropped (off the audio thread).
pub struct RetireQueue {
    rx: Consumer<Arc<RenderPlan>>,
}

impl std::fmt::Debug for RetireQueue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RetireQueue")
            .field("len", &self.rx.slots())
            .finish()
    }
}

impl RetireQueue {
    pub(crate) fn new(rx: Consumer<Arc<RenderPlan>>) -> Self {
        Self { rx }
    }

    /// Pops the oldest retired plan.
    pub fn pop(&mut self) -> Option<Arc<RenderPlan>> {
        self.rx.pop().ok()
    }

    /// Number of plans waiting.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rx.slots()
    }

    /// Whether no plans are waiting.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rx.is_empty()
    }

    /// Drops every waiting plan; returns how many.
    pub fn drain(&mut self) -> usize {
        let mut n = 0;
        while let Some(p) = self.pop() {
            drop(p);
            n += 1;
        }
        n
    }
}

/// The collector thread: drops retired plans off the audio thread
/// (SPEC §2.1, R-RT-02).
pub struct Collector {
    stop: Arc<AtomicBool>,
    collected: Arc<AtomicU64>,
    thread: Option<JoinHandle<RetireQueue>>,
}

impl std::fmt::Debug for Collector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Collector")
            .field("collected", &self.collected())
            .finish_non_exhaustive()
    }
}

impl Collector {
    /// Default polling interval.
    pub const POLL: Duration = Duration::from_millis(5);

    /// Spawns the collector thread.
    ///
    /// # Errors
    /// If the OS cannot spawn a thread.
    pub fn spawn(mut queue: RetireQueue) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let collected = Arc::new(AtomicU64::new(0));
        let (s, c) = (Arc::clone(&stop), Arc::clone(&collected));
        let thread = std::thread::Builder::new()
            .name("rizz-collector".into())
            .spawn(move || {
                loop {
                    let n = queue.drain() as u64;
                    c.fetch_add(n, Ordering::Relaxed);
                    if s.load(Ordering::Acquire) {
                        let n = queue.drain() as u64;
                        c.fetch_add(n, Ordering::Relaxed);
                        return queue;
                    }
                    std::thread::sleep(Self::POLL);
                }
            })?;
        Ok(Self {
            stop,
            collected,
            thread: Some(thread),
        })
    }

    /// Plans dropped so far.
    #[must_use]
    pub fn collected(&self) -> u64 {
        self.collected.load(Ordering::Relaxed)
    }

    /// Stops the thread after a final drain and returns the queue.
    #[must_use]
    pub fn stop(mut self) -> Option<RetireQueue> {
        self.shutdown()
    }

    fn shutdown(&mut self) -> Option<RetireQueue> {
        self.stop.store(true, Ordering::Release);
        self.thread.take().and_then(|t| t.join().ok())
    }
}

impl Drop for Collector {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_receipt_rejects_interrupted_publications_and_reads() {
        let receipt = BlockReceipt::default();
        receipt.publish(10, 7);
        assert_eq!(receipt.live(10, 7, || Some(1)), Some(1));

        // Suspend the writer between installing a prepared graph and
        // clearing the old ticket at the end of a zero-frame callback.
        receipt.sequence.store(3, Ordering::Relaxed);
        receipt.generation.store(11, Ordering::Release);
        assert_eq!(receipt.live(11, 7, || Some(2)), None);
        receipt.rolling.store(0, Ordering::Release);
        receipt.sequence.store(4, Ordering::Release);
        assert_eq!(receipt.live(11, 7, || Some(2)), None);

        // A driver seek can invalidate and resume even the same pair
        // while the control thread has paused inside a destination read.
        receipt.publish(11, 7);
        let interrupted = receipt.live(11, 7, || {
            receipt.invalidate_rolling();
            receipt.publish(11, 7);
            Some(3)
        });
        assert_eq!(interrupted, None);
        assert_eq!(receipt.live(11, 7, || Some(4)), Some(4));
    }
}
