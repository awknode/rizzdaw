//! Opt-in, single-writer timing. Read after stream teardown on the control thread.
use crate::backend::StreamSignals;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// Largest exact frame bin; larger callbacks still contribute to all totals.
pub const FRAME_BIN_MAX: usize = 8192;

/// Null-driver resynchronizations seen by the measured render slot. Each
/// duration is the full discarded lateness, including the first period.
/// A sleep means at least one timer sleep since the preceding attempt;
/// neither bucket identifies the cause of a delay.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct NullTimerResets {
    pub after_sleep_count: u64,
    pub after_sleep_ns: u64,
    pub immediate_count: u64,
    pub immediate_ns: u64,
}

#[derive(Default)]
struct ResetTotals {
    count: AtomicU64,
    ns: AtomicU64,
}

#[derive(Default)]
struct Format {
    signals: Arc<StreamSignals>,
    skipped_at_start: u64,
    generation: u64,
    rate: u32,
    null: bool,
}

/// Control-thread summary of one driver generation. Only nonempty exact
/// (frames, count) bins are returned. A zero-frame callback has no deadline.
#[derive(Debug)]
pub struct CallbackSummary {
    pub generation: u64,
    pub rate: u32,
    pub null: bool,
    pub interrupted: bool,
    pub bins: Vec<(usize, u64)>,
    pub overflow: u64,
    pub min: u64,
    pub max: u64,
    pub frames: u64,
    pub callbacks: u64,
    /// Busy-slot silence; excluded from service and frame totals.
    pub skipped: u64,
    pub service_ns: u64,
    pub deadline_misses: u64,
}

impl CallbackSummary {
    /// Observed fixed size, never inferred from the request or last callback.
    pub fn fixed_size(&self) -> Option<u64> {
        (!self.interrupted
            && self.skipped == 0
            && self.min > 0
            && self.min == self.max
            && self.overflow == 0)
            .then_some(self.min)
    }

    /// Ratio of total service time to total audio time, not an average of ratios.
    pub fn mean_load_percent(&self) -> Option<f64> {
        (self.frames != 0 && self.rate != 0)
            .then(|| self.service_ns as f64 * f64::from(self.rate) / self.frames as f64 / 1e7)
    }
}

pub struct CallbackTiming {
    format: OnceLock<Format>,
    after_sleep: ResetTotals,
    immediate: ResetTotals,
    interrupted: AtomicBool,
    frame_bins: Box<[AtomicU64]>,
    overflow: AtomicU64,
    min: AtomicU64,
    max: AtomicU64,
    deadline_misses: AtomicU64,
    pub histogram_us: Box<[AtomicU64]>,
    pub frames: AtomicU64,
    pub total_ns: AtomicU64,
    pub max_ns: AtomicU64,
    pub last_frames: AtomicU64,
}

impl Default for CallbackTiming {
    fn default() -> Self {
        Self {
            format: OnceLock::new(),
            after_sleep: ResetTotals::default(),
            immediate: ResetTotals::default(),
            interrupted: AtomicBool::new(false),
            frame_bins: (0..=FRAME_BIN_MAX).map(|_| AtomicU64::new(0)).collect(),
            overflow: AtomicU64::new(0),
            min: AtomicU64::new(u64::MAX),
            max: AtomicU64::new(0),
            deadline_misses: AtomicU64::new(0),
            // Final bin includes all callbacks taking at least 100 ms.
            histogram_us: (0..=100_000).map(|_| AtomicU64::new(0)).collect(),
            frames: AtomicU64::new(0),
            total_ns: AtomicU64::new(0),
            max_ns: AtomicU64::new(0),
            last_frames: AtomicU64::new(0),
        }
    }
}

impl CallbackTiming {
    // Control thread only. A probe cannot be reused across streams or writers.
    pub(crate) fn bind(
        &self,
        generation: u64,
        rate: u32,
        null: bool,
        signals: Arc<StreamSignals>,
    ) -> bool {
        self.format
            .set(Format {
                skipped_at_start: signals.skipped.load(Relaxed),
                signals,
                generation,
                rate,
                null,
            })
            .is_ok()
    }

    pub(crate) fn interrupt(&self) {
        self.interrupted.store(true, Relaxed);
    }

    pub fn interrupted(&self) -> bool {
        self.interrupted.load(Relaxed)
            || self.format.get().is_some_and(|f| {
                f.signals.stream_failed.load(Relaxed)
                    || f.signals.renderer_failed_generation.load(Relaxed) == f.generation
            })
    }

    pub(crate) fn record_null_reset(&self, slept: bool, lateness: Duration) {
        let bucket = if slept {
            &self.after_sleep
        } else {
            &self.immediate
        };
        let ns = lateness.as_nanos().min(u128::from(u64::MAX)) as u64;
        bucket.count.fetch_add(1, Relaxed);
        bucket.ns.fetch_add(ns, Relaxed);
    }

    /// Read after teardown. A busy render slot cannot report its timer reset;
    /// consult `summary().skipped` before reconciling with the backend count.
    pub fn null_timer_resets(&self) -> Option<NullTimerResets> {
        self.format.get()?.null.then(|| NullTimerResets {
            after_sleep_count: self.after_sleep.count.load(Relaxed),
            after_sleep_ns: self.after_sleep.ns.load(Relaxed),
            immediate_count: self.immediate.count.load(Relaxed),
            immediate_ns: self.immediate.ns.load(Relaxed),
        })
    }

    pub(crate) fn record(&self, frames: usize, rate: u32, elapsed: Duration) {
        let ns = elapsed.as_nanos().min(u64::MAX as u128) as u64;
        self.frame_bins
            .get(frames)
            .unwrap_or(&self.overflow)
            .fetch_add(1, Relaxed);
        self.min.fetch_min(frames as u64, Relaxed);
        self.max.fetch_max(frames as u64, Relaxed);
        // Compare exactly, including fractional-nanosecond periods. An engine
        // chunk overrun is a separate observation and may overlap this miss.
        if frames != 0 && u128::from(ns) * u128::from(rate) > frames as u128 * 1_000_000_000 {
            self.deadline_misses.fetch_add(1, Relaxed);
        }
        if let Some(bin) = self.histogram_us.get((ns / 1000).min(100_000) as usize) {
            bin.fetch_add(1, Relaxed);
        }
        self.total_ns.fetch_add(ns, Relaxed);
        self.max_ns.fetch_max(ns, Relaxed);
        self.frames.fetch_add(frames as u64, Relaxed);
        self.last_frames.store(frames as u64, Relaxed);
    }

    /// Aggregates and allocates off RT. Read after teardown for coherent totals.
    pub fn summary(&self) -> CallbackSummary {
        let format = self.format.get();
        let bins: Vec<_> = self
            .frame_bins
            .iter()
            .enumerate()
            .map(|(i, count)| (i, count.load(Relaxed)))
            .filter(|&(_, n)| n != 0)
            .collect();
        let overflow = self.overflow.load(Relaxed);
        let callbacks = bins.iter().map(|&(_, n)| n).sum::<u64>() + overflow;
        CallbackSummary {
            generation: format.map_or(0, |f| f.generation),
            rate: format.map_or(0, |f| f.rate),
            null: format.is_some_and(|f| f.null),
            skipped: format.map_or(0, |f| {
                f.signals
                    .skipped
                    .load(Relaxed)
                    .saturating_sub(f.skipped_at_start)
            }),
            interrupted: self.interrupted(),
            bins,
            callbacks,
            overflow,
            min: if callbacks == 0 {
                0
            } else {
                self.min.load(Relaxed)
            },
            max: self.max.load(Relaxed),
            frames: self.frames.load(Relaxed),
            service_ns: self.total_ns.load(Relaxed),
            deadline_misses: self.deadline_misses.load(Relaxed),
        }
    }

    pub fn percentile_us(&self, percent: u64) -> usize {
        let n: u64 = self.histogram_us.iter().map(|a| a.load(Relaxed)).sum();
        let rank = n.saturating_mul(percent).div_ceil(100);
        let mut count = 0;
        self.histogram_us
            .iter()
            .position(|bin| {
                count += bin.load(Relaxed);
                count >= rank
            })
            .unwrap_or_default()
    }
}

#[test]
fn weighted_load_and_exact_deadlines() {
    let t = CallbackTiming::default();
    assert!(t.bind(1, 48_000, false, Arc::default()));
    assert_eq!(t.summary().mean_load_percent(), None);
    // 864 frames = 18 ms. Only the short callback exceeds its budget.
    for (n, ms) in [(128, 3), (480, 5), (256, 1)] {
        t.record(n, 48_000, Duration::from_millis(ms));
    }
    let s = t.summary();
    assert_eq!(s.mean_load_percent(), Some(50.0));
    assert_eq!(s.service_ns, 9_000_000);
    assert_eq!(s.deadline_misses, 1);
    t.record(480, 48_000, Duration::from_millis(10));
    t.record(256, 48_000, Duration::from_nanos(5_333_333));
    assert_eq!(t.summary().deadline_misses, 1);
    t.record(256, 48_000, Duration::from_nanos(5_333_334));
    assert_eq!(t.summary().deadline_misses, 2);
}

#[test]
fn overflow_keeps_exact_totals_and_extrema() {
    let t = CallbackTiming::default();
    assert!(t.bind(1, 44_100, false, Arc::default()));
    for n in [8193, 9000, 8192, 8192] {
        t.record(n, 44_100, Duration::from_secs(1));
    }
    let s = t.summary();
    assert_eq!(s.bins, [(8192, 2)]);
    assert_eq!(s.overflow, 2);
    assert_eq!(s.callbacks, 4);
    assert_eq!(s.frames, 33577);
    assert_eq!((s.min, s.max), (8192, 9000));
    assert_eq!(s.deadline_misses, 4);
    assert_eq!(s.fixed_size(), None);
}

#[test]
fn nearest_rank_and_overflow() {
    let t = CallbackTiming::default();
    for us in 1..100 {
        t.record(480, 48_000, Duration::from_micros(us));
    }
    t.record(480, 48_000, Duration::from_millis(201));
    assert_eq!(t.frames.load(Relaxed), 48000);
    assert_eq!(t.percentile_us(95), 95);
    assert_eq!(t.percentile_us(100), 100000);
    assert_eq!(t.max_ns.load(Relaxed), 201000000);
}
