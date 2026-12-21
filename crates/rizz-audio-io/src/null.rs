//! The Null driver (§2.3 `NullAudioIo`, R-IO-02): keeps the renderer running
//! from a timer thread at device cadence when no device is available.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rizz_core::engine_api::EngineStatus;

use crate::backend::StreamSignals;
use crate::bridge::RenderSlot;
use crate::renderer::AudioRenderer;

/// A timer thread that calls the renderer every `block / sample_rate`
/// seconds and discards the output.
///
/// Deadlines are absolute between resets (`start + n * period`).
/// If the thread falls more than one period behind, it counts an xrun in
/// `EngineStatus` (R-RT-04) and resynchronises
/// instead of rendering a burst. Stopping (or dropping) joins the thread.
pub struct NullDriver {
    pub(crate) signals: Arc<StreamSignals>,
    stop: Arc<AtomicBool>,
    frames: Arc<AtomicU64>,
    handle: Option<JoinHandle<()>>,
    sample_rate: u32,
    block: u32,
}

impl NullDriver {
    /// Starts the timer thread rendering `block` frames at `sample_rate` Hz
    /// through `slot`. Publishes the format to `status`.
    ///
    /// The caller is responsible for having prepared the bridge at this
    /// format (see [`NullDriver::start_with_renderer`] for a standalone driver).
    ///
    /// # Panics
    /// If the OS cannot spawn a thread.
    #[must_use]
    pub fn start(
        slot: Arc<RenderSlot>,
        status: Arc<EngineStatus>,
        sample_rate: u32,
        block: u32,
    ) -> Self {
        let sample_rate = sample_rate.max(1);
        let block = block.max(1);
        status.set_stream_format(sample_rate, block);
        let stop = Arc::new(AtomicBool::new(false));
        let frames = Arc::new(AtomicU64::new(0));
        let signals = Arc::new(StreamSignals::default());
        let period = Duration::from_secs_f64(f64::from(block) / f64::from(sample_rate));
        let handle = {
            let stop = Arc::clone(&stop);
            let frames = Arc::clone(&frames);
            let signals = Arc::clone(&signals);
            std::thread::Builder::new()
                .name("rizz-null-audio".into())
                .spawn(move || run(&slot, &status, &stop, &frames, period, block, &signals))
                .expect("spawn null audio thread")
        };
        Self {
            signals,
            stop,
            frames,
            handle: Some(handle),
            sample_rate,
            block,
        }
    }

    /// Standalone Null audio I/O: prepares `renderer` and starts driving it.
    #[must_use]
    pub fn start_with_renderer(
        renderer: Box<dyn AudioRenderer>,
        status: Arc<EngineStatus>,
        sample_rate: u32,
        block: u32,
    ) -> Self {
        let slot = Arc::new(RenderSlot::new(renderer));
        slot.with_exclusive(|b| b.prepare(sample_rate, block as usize));
        Self::start(slot, status, sample_rate, block)
    }

    /// Frames rendered so far.
    #[must_use]
    pub fn frames_rendered(&self) -> u64 {
        self.frames.load(Ordering::Relaxed)
    }

    /// The `(sample_rate, block)` the driver runs at.
    #[must_use]
    pub fn format(&self) -> (u32, u32) {
        (self.sample_rate, self.block)
    }

    /// Stops and joins the timer thread.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for NullDriver {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn reset_lateness(now: Instant, next: Instant, period: Duration) -> Option<Duration> {
    let late = now.saturating_duration_since(next);
    (late > period).then_some(late)
}

fn run(
    slot: &RenderSlot,
    status: &EngineStatus,
    stop: &AtomicBool,
    frames: &AtomicU64,
    period: Duration,
    block: u32,
    signals: &StreamSignals,
) {
    let mut next = Instant::now() + period;
    let mut slept = false;
    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        if now < next {
            slept = true;
            std::thread::sleep(next - now);
            continue;
        }
        let reset = reset_lateness(now, next, period);
        if reset.is_some() {
            status.add_xrun();
            next = now;
        }
        if slot
            .try_with(|b| {
                b.render_discard(block as usize);
                if let (Some(late), Some(timing)) = (reset, &b.timing) {
                    timing.record_null_reset(slept, late);
                }
            })
            .is_some()
        {
            frames.fetch_add(u64::from(block), Ordering::Relaxed);
        } else {
            signals.skipped.fetch_add(1, Ordering::Relaxed);
        }
        slept = false;
        next += period;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn reset_counts_full_lateness_only_beyond_one_period() {
        use crate::{CallbackTiming, NullTimerResets};

        let timing = CallbackTiming::default();
        assert_eq!(timing.null_timer_resets(), None);
        assert!(timing.bind(1, 48_000, true, Arc::default()));
        assert_eq!(timing.null_timer_resets(), Some(NullTimerResets::default()));
        let next = Instant::now();
        let period = Duration::from_millis(10);
        // Exactly one period late is still recoverable without a reset.
        assert_eq!(reset_lateness(next, next, period), None);
        assert_eq!(reset_lateness(next + period, next, period), None);
        for (slept, ns) in [(true, 10_000_001), (false, 35_500_000), (true, 22_000_000)] {
            let now = next + Duration::from_nanos(ns);
            let late = reset_lateness(now, next, period).unwrap();
            timing.record_null_reset(slept, late);
        }
        assert_eq!(
            timing.null_timer_resets(),
            Some(NullTimerResets {
                after_sleep_count: 2,
                after_sleep_ns: 32_000_001,
                immediate_count: 1,
                immediate_ns: 35_500_000,
            })
        );
        // A timer reset is not a measured service-time overrun.
        assert_eq!(timing.summary().deadline_misses, 0);
        let physical = CallbackTiming::default();
        assert!(physical.bind(2, 48_000, false, Arc::default()));
        assert_eq!(physical.null_timer_resets(), None);
    }

    struct Counter(Arc<AtomicUsize>);
    impl AudioRenderer for Counter {
        fn prepare(&mut self, _: u32, _: usize) {}
        fn process(&mut self, _: &mut [&mut [f32]], frames: usize) {
            self.0.fetch_add(frames, Ordering::Relaxed);
        }
    }

    #[test]
    fn null_driver_runs_at_device_cadence() {
        let count = Arc::new(AtomicUsize::new(0));
        let status = Arc::new(EngineStatus::new());
        // 480 frames at 48 kHz = 10 ms per block.
        let d = NullDriver::start_with_renderer(
            Box::new(Counter(Arc::clone(&count))),
            Arc::clone(&status),
            48_000,
            480,
        );
        assert_eq!(d.format(), (48_000, 480));
        let t0 = Instant::now();
        std::thread::sleep(Duration::from_millis(500));
        let frames = count.load(Ordering::Relaxed) as f64;
        let elapsed = t0.elapsed().as_secs_f64();
        d.stop();
        let expected = elapsed * 48_000.0;
        // Cadence within 15% of real time (scheduler jitter on CI).
        assert!(
            (frames - expected).abs() < expected * 0.15,
            "rendered {frames} frames, expected about {expected}"
        );
        let snap = status.snapshot();
        assert_eq!((snap.sample_rate, snap.block_size), (48_000, 480));
    }
}
