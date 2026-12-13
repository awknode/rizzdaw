//! Opt-in, single-writer timing. Read after stream teardown on the control thread.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

pub struct CallbackTiming {
    pub histogram_us: Box<[AtomicU64]>,
    pub frames: AtomicU64,
    pub total_ns: AtomicU64,
    pub max_ns: AtomicU64,
    pub last_frames: AtomicU64,
}

impl Default for CallbackTiming {
    fn default() -> Self {
        Self {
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
    pub(crate) fn record(&self, frames: usize, elapsed: Duration) {
        let ns = elapsed.as_nanos() as u64;
        if let Some(bin) = self.histogram_us.get((ns / 1000).min(100_000) as usize) {
            bin.fetch_add(1, Relaxed);
        }
        self.total_ns.fetch_add(ns, Relaxed);
        self.max_ns.fetch_max(ns, Relaxed);
        self.frames.fetch_add(frames as u64, Relaxed);
        self.last_frames.store(frames as u64, Relaxed);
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
fn nearest_rank_and_overflow() {
    let t = CallbackTiming::default();
    for us in 1..100 {
        t.record(480, Duration::from_micros(us));
    }
    t.record(480, Duration::from_millis(201));
    assert_eq!(t.frames.load(Relaxed), 48000);
    assert_eq!(t.percentile_us(95), 95);
    assert_eq!(t.percentile_us(100), 100000);
    assert_eq!(t.max_ns.load(Relaxed), 201000000);
}
