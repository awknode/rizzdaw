//! A single worker owns each export. Cancellation and publication contend
//! for the same state transition so an accepted cancel can never publish.
use super::{StemLevels, StereoLevels};
use anyhow::{Result, ensure};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicU8, Ordering::Relaxed},
};
use std::time::{Duration, Instant};

const PREPARING: u8 = 0;
const RENDERING: u8 = 1;
const FLUSHING: u8 = 2;
const PUBLISHING: u8 = 3;
const COMPLETE: u8 = 4;
const CANCELLED: u8 = 5;
#[cfg(test)]
const CUE_FAILED: u8 = 6;

struct State {
    start: Instant,
    // Single export worker, one write per transition. No per-block clocks.
    rendering: OnceLock<Duration>,
    saving: OnceLock<Duration>,
    publishing: OnceLock<Duration>,
    finished: OnceLock<Duration>,
    master: OnceLock<(rizz_engine::MasterLevels, StereoLevels)>,
    stems: OnceLock<Vec<StemLevels>>,
    silent_stems: OnceLock<Vec<String>>,
    delivery_hashes: OnceLock<Vec<(Option<rizz_core::TrackId>, blake3::Hash)>>,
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
            rendering: OnceLock::new(),
            saving: OnceLock::new(),
            publishing: OnceLock::new(),
            finished: OnceLock::new(),
            master: OnceLock::new(),
            stems: OnceLock::new(),
            silent_stems: OnceLock::new(),
            delivery_hashes: OnceLock::new(),
            stage: AtomicU8::new(PREPARING),
            percent: AtomicU8::new(0),
        }))
    }
}

impl ExportProgress {
    /// Complete encoded WAV bytes (including header) in Float32 delivery
    /// order. The final, trackless entry is the master. Never read from disk.
    pub fn completed_delivery_hashes(
        &self,
    ) -> Option<&[(Option<rizz_core::TrackId>, blake3::Hash)]> {
        self.0.finished.get()?;
        self.0.delivery_hashes.get().map(Vec::as_slice)
    }

    pub(super) fn delivery_hashes(&self, hashes: Vec<(Option<rizz_core::TrackId>, blake3::Hash)>) {
        let _ = self.0.delivery_hashes.set(hashes);
    }

    /// Names of delivered stems whose entire post-fader signal was zero
    /// before encoding/dither. No report for unfinished jobs or master-only mixes.
    pub fn completed_silent_stems(&self) -> Option<&[String]> {
        self.0.finished.get()?;
        self.0.silent_stems.get().map(Vec::as_slice)
    }

    /// Published source files in document order, with compensated, trimmed
    /// stereo measurements at the input to the WAV encoder.
    pub fn completed_stems(&self) -> Option<&[StemLevels]> {
        self.0.finished.get()?;
        self.0.stems.get().map(Vec::as_slice)
    }

    pub(super) fn stems(&self, stems: Vec<StemLevels>) {
        let names = stems
            .iter()
            .filter(|s| s.levels.silent())
            .map(|s| s.name.clone())
            .collect();
        let _ = self.0.silent_stems.set(names);
        let _ = self.0.stems.set(stems);
    }

    /// Only delivered master frames. A cancelled or failed publication and
    /// a stems-only job never yield a measurement, even after a full render.
    pub fn completed_master(&self) -> Option<rizz_engine::MasterLevels> {
        self.0.finished.get()?;
        self.0.master.get().map(|(engine, _)| *engine)
    }
    /// After the engine's output clamp, before WAV encoding and dither.
    /// `completed_master` separately retains the pre-clamp overload warning.
    pub fn completed_master_stereo(&self) -> Option<StereoLevels> {
        self.0.finished.get()?;
        self.0.master.get().map(|(_, delivered)| *delivered)
    }
    pub(super) fn master(&self, levels: rizz_engine::MasterLevels, delivered: StereoLevels) {
        let _ = self.0.master.set((levels, delivered));
    }
    pub fn elapsed(&self) -> Duration {
        self.0
            .finished
            .get()
            .copied()
            .unwrap_or_else(|| self.0.start.elapsed())
    }
    /// Completed worker wall time: setup, render including encoding, sync,
    /// publication. Excludes any wait for the next Studio poll or page change.
    pub fn completed_phases(&self) -> Option<[Duration; 4]> {
        let done = *self.0.finished.get()?;
        let render = *self.0.rendering.get()?;
        let save = *self.0.saving.get()?;
        let publish = *self.0.publishing.get()?;
        Some([
            render,
            save.checked_sub(render)?,
            publish.checked_sub(save)?,
            done.checked_sub(publish)?,
        ])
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
            #[cfg(test)]
            CUE_FAILED => "Failed",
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
    // The audition worker can fail before a packet exists. Finish its clock
    // even if the editor is still waiting for an earlier retirement credit.
    #[cfg(test)]
    pub(super) fn cue_failed(&self) {
        if self
            .0
            .stage
            .try_update(Relaxed, Relaxed, |s| (s < PUBLISHING).then_some(CUE_FAILED))
            .is_ok()
        {
            let _ = self.0.finished.set(self.0.start.elapsed());
        }
    }
    pub fn cancel(&self) -> bool {
        self.0
            .stage
            .try_update(Relaxed, Relaxed, |s| (s < PUBLISHING).then_some(CANCELLED))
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
        self.advance(PREPARING, RENDERING)?;
        let _ = self.0.rendering.set(self.0.start.elapsed());
        Ok(())
    }
    pub(super) fn rendered(&self, frames: usize, total: usize) {
        self.0
            .percent
            .store(((frames as u64 * 99) / total as u64) as u8, Relaxed);
    }
    pub(super) fn flush(&self) -> Result<()> {
        self.advance(RENDERING, FLUSHING)?;
        let _ = self.0.saving.set(self.0.start.elapsed());
        Ok(())
    }
    pub(super) fn commit(&self) -> Result<()> {
        self.advance(FLUSHING, PUBLISHING)?;
        let _ = self.0.publishing.set(self.0.start.elapsed());
        Ok(())
    }
    pub(super) fn complete(&self) {
        let _ = self.0.finished.set(self.0.start.elapsed());
        self.0.stage.store(COMPLETE, Relaxed);
        self.0.percent.store(100, Relaxed);
    }
}
