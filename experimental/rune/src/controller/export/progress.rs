//! A single worker owns each export. Cancellation and publication contend
//! for the same state transition so an accepted cancel can never publish.
use anyhow::{Result, ensure};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering::Relaxed},
};
use std::time::{Duration, Instant};

const PREPARING: u8 = 0;
const RENDERING: u8 = 1;
const FLUSHING: u8 = 2;
const PUBLISHING: u8 = 3;
const COMPLETE: u8 = 4;
const CANCELLED: u8 = 5;

struct State {
    start: Instant,
    stage: AtomicU8,
    percent: AtomicU8,
}

/// Create one fresh handle per job; retain a clone on the UI thread.
#[derive(Clone)]
pub struct ExportProgress(Arc<State>);

impl Default for ExportProgress {
    fn default() -> Self {
        Self(Arc::new(State {
            start: Instant::now(),
            stage: AtomicU8::new(PREPARING),
            percent: AtomicU8::new(0),
        }))
    }
}

impl ExportProgress {
    pub fn elapsed(&self) -> Duration {
        self.0.start.elapsed()
    }
    pub fn percent(&self) -> u8 {
        self.0.percent.load(Relaxed)
    }
    pub fn stage(&self) -> &'static str {
        match self.0.stage.load(Relaxed) {
            PREPARING => "Preparing",
            RENDERING => "Rendering",
            FLUSHING => "Saving audio",
            PUBLISHING => "Publishing",
            COMPLETE => "Complete",
            _ => "Cancelling",
        }
    }
    pub fn eta(&self) -> Option<Duration> {
        let p = self.percent();
        (p > 0 && self.0.stage.load(Relaxed) == RENDERING)
            .then(|| self.elapsed().mul_f64(f64::from(100 - p) / f64::from(p)))
    }
    pub fn cancelled(&self) -> bool {
        self.0.stage.load(Relaxed) == CANCELLED
    }
    pub fn cancel(&self) -> bool {
        self.0
            .stage
            .fetch_update(Relaxed, Relaxed, |s| (s < PUBLISHING).then_some(CANCELLED))
            .is_ok()
            || self.cancelled()
    }
    pub(super) fn check(&self) -> Result<()> {
        ensure!(!self.cancelled(), "Export cancelled");
        Ok(())
    }
    fn advance(&self, from: u8, to: u8) -> Result<()> {
        ensure!(
            self.0
                .stage
                .compare_exchange(from, to, Relaxed, Relaxed)
                .is_ok(),
            "Export cancelled or handle reused"
        );
        Ok(())
    }
    pub(super) fn begin(&self) -> Result<()> {
        self.advance(PREPARING, RENDERING)
    }
    pub(super) fn rendered(&self, frames: usize, total: usize) {
        self.0
            .percent
            .store(((frames as u64 * 99) / total as u64) as u8, Relaxed);
    }
    pub(super) fn flush(&self) -> Result<()> {
        self.advance(RENDERING, FLUSHING)
    }
    pub(super) fn commit(&self) -> Result<()> {
        self.advance(FLUSHING, PUBLISHING)
    }
    pub(super) fn complete(&self) {
        self.0.stage.store(COMPLETE, Relaxed);
        self.0.percent.store(100, Relaxed);
    }
}
