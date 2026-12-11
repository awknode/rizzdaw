//! Engine contracts (SPEC §3.5, R-RT-02, R-RT-04).
//!
//! # `RenderPlan` and `submit_plan`
//!
//! `RenderPlan` is defined by `rizz-engine` (T-13) and is opaque to the UI.
//! `rizz-core` cannot name it without a dependency cycle, so
//! [`EngineCommandSink`] has an **associated type** [`EngineCommandSink::Plan`].
//! `rizz-engine` implements the sink with `type Plan = RenderPlan`, giving
//! callers static typing with no downcasting and no `dyn Any`. Code that must
//! be generic over the engine (tests, the UI) uses
//! `impl EngineCommandSink` or `dyn EngineCommandSink<Plan = RenderPlan>`.
//!
//! Plans are passed as `Arc<Plan>` so the UI can keep a reference for
//! inspection and so retirement (dropping on the collector thread, R-RT-02)
//! is just dropping an `Arc`.
//!
//! # Not defined here
//!
//! `Engine::process_block(&mut self, out: &mut [&mut [f32]], frames: usize)`,
//! `compile(...)`, the queues (`PlanQueue`, `RetireQueue`, `MeterQueue`,
//! `ScopeQueue`, all `rtrb` SPSC rings) live in `rizz-engine`. The element
//! types of `MeterQueue` ([`MeterFrame`]) and `ScopeQueue` ([`ScopeSample`])
//! are defined here so the UI does not depend on engine internals.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};

use crate::ids::TrackId;
use crate::processor::AtomicF32;
use crate::time::Ticks;

/// Transport commands from the UI to the engine (§3.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportCmd {
    /// Start playback from the current position.
    Play,
    /// Stop playback (position is kept).
    Stop,
    /// Move the playhead to an absolute tick position.
    Seek(Ticks),
    /// Set the loop range `[start, end)` and whether looping is enabled.
    SetLoop(Option<(Ticks, Ticks)>, bool),
}

/// Why a command could not be delivered to the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SinkError {
    /// The queue is full; the command/plan was dropped on the caller's
    /// (non-RT) thread. Plans are latest-wins, so resubmit on the next edit
    /// or frame.
    #[error("engine command queue is full")]
    QueueFull,
    /// The engine side no longer exists.
    #[error("engine is disconnected")]
    Disconnected,
}

/// The UI-side handle used to send work to the engine (§3.5).
///
/// Called only from non-real-time threads (normally the UI thread). `&mut
/// self` matches single-producer queues.
pub trait EngineCommandSink {
    /// The engine's compiled plan type (`rizz_engine::RenderPlan`).
    type Plan: Send + Sync + 'static;

    /// Queues a new plan. The engine installs the newest queued plan at the
    /// next block boundary and retires the others (R-RT-02).
    ///
    /// # Errors
    /// [`SinkError`] if the plan could not be queued.
    fn submit_plan(&mut self, plan: Arc<Self::Plan>) -> Result<(), SinkError>;

    /// Queues a transport command, applied at the next block boundary.
    ///
    /// # Errors
    /// [`SinkError`] if the command could not be queued.
    fn transport(&mut self, cmd: TransportCmd) -> Result<(), SinkError>;
}

/// Engine state published with atomics; written by the audio thread, read by
/// the UI every frame (§3.5, R-RT-04, §8).
///
/// All accesses use `Relaxed` ordering: fields are independent counters and
/// gauges; a snapshot may mix values from adjacent blocks, which is fine for
/// display. Typically shared as `Arc<EngineStatus>`.
#[derive(Debug, Default)]
pub struct EngineStatus {
    playing: AtomicBool,
    position_samples: AtomicI64,
    xrun_count: AtomicU64,
    missed_plan_count: AtomicU64,
    callback_load_pct_avg: AtomicF32,
    callback_load_pct_max_recent: AtomicF32,
    sample_rate: AtomicU32,
    block_size: AtomicU32,
    master_clip_count: AtomicU64,
    fault_reset: AtomicBool,
}

/// A plain copy of [`EngineStatus`] at one moment.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EngineStatusSnapshot {
    /// Transport is playing.
    pub playing: bool,
    /// Playhead in samples at the engine rate.
    pub position_samples: i64,
    /// Xruns reported by the device or detected as load > 100% (R-RT-04).
    pub xrun_count: u64,
    /// Plans that could not be retired/installed promptly (R-RT-02).
    pub missed_plan_count: u64,
    /// Callback load, exponential moving average (~1 s), percent (R-RT-04).
    pub callback_load_pct_avg: f32,
    /// Maximum callback load over the last ~2 s, percent (R-RT-04).
    pub callback_load_pct_max_recent: f32,
    /// Engine sample rate in Hz (0 = not running).
    pub sample_rate: u32,
    /// Current block size in frames.
    pub block_size: u32,
    /// Samples hard-clipped at the final output write (R-RT-03). Refinement.
    pub master_clip_count: u64,
    /// The engine switched to silence-and-reset after a host-side panic (§8). Refinement.
    pub fault_reset: bool,
}

impl EngineStatus {
    /// All-zero status (stopped, not running).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Copies every field (UI thread).
    #[must_use]
    pub fn snapshot(&self) -> EngineStatusSnapshot {
        let r = Ordering::Relaxed;
        EngineStatusSnapshot {
            playing: self.playing.load(r),
            position_samples: self.position_samples.load(r),
            xrun_count: self.xrun_count.load(r),
            missed_plan_count: self.missed_plan_count.load(r),
            callback_load_pct_avg: self.callback_load_pct_avg.load(r),
            callback_load_pct_max_recent: self.callback_load_pct_max_recent.load(r),
            sample_rate: self.sample_rate.load(r),
            block_size: self.block_size.load(r),
            master_clip_count: self.master_clip_count.load(r),
            fault_reset: self.fault_reset.load(r),
        }
    }

    /// Sets `playing` (audio thread).
    pub fn set_playing(&self, v: bool) {
        self.playing.store(v, Ordering::Relaxed);
    }
    /// Sets the playhead position (audio thread).
    pub fn set_position_samples(&self, v: i64) {
        self.position_samples.store(v, Ordering::Relaxed);
    }
    /// Increments the xrun counter (audio thread or device error callback).
    pub fn add_xrun(&self) {
        self.xrun_count.fetch_add(1, Ordering::Relaxed);
    }
    /// Increments the missed-plan counter (audio thread).
    pub fn add_missed_plan(&self) {
        self.missed_plan_count.fetch_add(1, Ordering::Relaxed);
    }
    /// Publishes callback load figures in percent (audio thread).
    pub fn set_callback_load(&self, avg_pct: f32, max_recent_pct: f32) {
        self.callback_load_pct_avg.store(avg_pct, Ordering::Relaxed);
        self.callback_load_pct_max_recent
            .store(max_recent_pct, Ordering::Relaxed);
    }
    /// Publishes stream format (audio I/O thread when a stream opens).
    pub fn set_stream_format(&self, sample_rate: u32, block_size: u32) {
        self.sample_rate.store(sample_rate, Ordering::Relaxed);
        self.block_size.store(block_size, Ordering::Relaxed);
    }
    /// Adds hard-clipped samples to the master clip counter (audio thread).
    pub fn add_master_clips(&self, n: u64) {
        self.master_clip_count.fetch_add(n, Ordering::Relaxed);
    }
    /// Sets or clears the fault-reset flag.
    pub fn set_fault_reset(&self, v: bool) {
        self.fault_reset.store(v, Ordering::Relaxed);
    }
}

/// What a meter frame measures (§3.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MeterTarget {
    /// A track's post-fader output.
    Track(TrackId),
    /// The master output.
    Master,
}

/// One meter reading, sent through `MeterQueue` (SPSC) (§3.5).
/// Values are linear amplitudes (not dB) over one block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeterFrame {
    /// Measured bus.
    pub target: MeterTarget,
    /// Left peak.
    pub peak_l: f32,
    /// Right peak.
    pub peak_r: f32,
    /// Left RMS.
    pub rms_l: f32,
    /// Right RMS.
    pub rms_r: f32,
}

/// Element type of `ScopeQueue`: one master output sample, mono sum
/// `(l + r) / 2` (§3.5).
pub type ScopeSample = f32;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_snapshot_reflects_writes() {
        let s = Arc::new(EngineStatus::new());
        assert_eq!(s.snapshot(), EngineStatusSnapshot::default());
        let w = Arc::clone(&s);
        std::thread::spawn(move || {
            w.set_playing(true);
            w.set_position_samples(24_000);
            w.add_xrun();
            w.add_xrun();
            w.add_missed_plan();
            w.set_callback_load(12.5, 40.0);
            w.set_stream_format(48_000, 256);
            w.add_master_clips(3);
        })
        .join()
        .unwrap();
        let snap = s.snapshot();
        assert!(snap.playing);
        assert_eq!(snap.position_samples, 24_000);
        assert_eq!(snap.xrun_count, 2);
        assert_eq!(snap.missed_plan_count, 1);
        assert_eq!(snap.callback_load_pct_avg, 12.5);
        assert_eq!(snap.callback_load_pct_max_recent, 40.0);
        assert_eq!((snap.sample_rate, snap.block_size), (48_000, 256));
        assert_eq!(snap.master_clip_count, 3);
        assert!(!snap.fault_reset);
    }

    struct FakePlan(u32);
    #[derive(Default)]
    struct Recorder {
        plans: Vec<Arc<FakePlan>>,
        cmds: Vec<TransportCmd>,
    }
    impl EngineCommandSink for Recorder {
        type Plan = FakePlan;
        fn submit_plan(&mut self, plan: Arc<FakePlan>) -> Result<(), SinkError> {
            self.plans.push(plan);
            Ok(())
        }
        fn transport(&mut self, cmd: TransportCmd) -> Result<(), SinkError> {
            self.cmds.push(cmd);
            Ok(())
        }
    }

    #[test]
    fn sink_is_usable_as_trait_object() {
        let mut rec = Recorder::default();
        {
            let sink: &mut dyn EngineCommandSink<Plan = FakePlan> = &mut rec;
            sink.submit_plan(Arc::new(FakePlan(7))).unwrap();
            sink.transport(TransportCmd::Seek(Ticks(960))).unwrap();
            sink.transport(TransportCmd::SetLoop(Some((Ticks(0), Ticks(3840))), true))
                .unwrap();
        }
        assert_eq!(rec.plans[0].0, 7);
        assert_eq!(rec.cmds.len(), 2);
    }
}
