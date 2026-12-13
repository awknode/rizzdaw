//! Independent CPAL streams for audio takes and rendered previews.

mod device;
mod input;
pub(crate) mod keyboard;
mod metronome;
mod panel;
mod preview;
mod progress;
mod review;
mod timing;
mod worker;

#[cfg(test)]
mod tests;

pub(crate) use panel::position;
pub use preview::Audition;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::thread::JoinHandle;

use serde::{Deserialize, Serialize};

type Frame = [f32; 2];
type Take = Result<(PathBuf, i64), String>;
const MAX_BARS: u16 = 128;
const MAX_PASSES: u16 = 8;
const MAX_OFFSET_MS: i32 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TakeStatus {
    Saved,
    Short,   // Early manual stop during a punch.
    Partial, // Interrupted before a known endpoint, or in manual mode.
}

#[derive(Clone, Debug)]
struct Saved {
    path: PathBuf,
    ticks: i64,
    frames: u32,
    spec: hound::WavSpec,
    pass: usize,
    passes: usize,
    status: TakeStatus,
}

#[derive(Debug)]
struct Batch {
    files: Vec<Saved>,
    // A later fault must not discard earlier, cleanly closed passes.
    fault: Option<String>,
}

impl Batch {
    fn delivery(&self) -> Take {
        if let Some(reason) = &self.fault {
            return Err(reason.clone());
        }
        let saved = self
            .files
            .iter()
            .rfind(|s| s.status == TakeStatus::Saved)
            .or_else(|| {
                self.files
                    .first()
                    .filter(|s| s.passes == 1 && s.status == TakeStatus::Short)
            })
            .ok_or_else(|| {
                if self.files.is_empty() {
                    "No frames recorded".to_owned()
                } else {
                    "No complete pass · Check Session takes to preview the recording".to_owned()
                }
            })?;
        Ok((saved.path.clone(), saved.ticks))
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    device: Option<String>,
    channel: u16, // zero-based first input
    stereo: bool,
    offset_ms: i32,
    bars: u16, // zero = manual stop
    #[serde(skip)]
    extra_passes: u16, // session only; don't silently re-arm multi-pass
    click: metronome::Settings,
    #[serde(skip)]
    monitor: bool,
}

impl Preferences {
    fn load() -> Self {
        let mut prefs: Self = Self::path()
            .ok()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        prefs.channel = prefs.channel.min(63);
        prefs.offset_ms = prefs.offset_ms.clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS);
        prefs.bars = prefs.bars.min(MAX_BARS);
        prefs.click.count_bars = prefs.click.count_bars.min(2);
        prefs.click.volume = prefs.click.volume.min(100);
        prefs
    }

    fn path() -> Result<PathBuf, String> {
        Ok(crate::AppPaths::system()?
            .settings
            .with_file_name("recording.json"))
    }

    fn save(&self) -> Result<(), String> {
        let path = Self::path()?;
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(path.parent().ok_or("Missing settings directory")?)
            .and_then(|()| std::fs::write(path, bytes))
            .map_err(|e| e.to_string())
    }
}

const WAITING: u8 = 0;
const TAKING: u8 = 1;
const CANCELLED: u8 = 2;

#[derive(Default)]
struct Live {
    armed: AtomicBool,
    phase: AtomicU8,
    received: AtomicU64,
    beats_left: AtomicU8,
    first_capture_ns: AtomicU64,
    discontinuity: AtomicBool,
    riff_limit: AtomicU64,
    stop: AtomicBool,
    failed: Arc<AtomicBool>,
    overflow: AtomicBool,
    monitor_muted: AtomicBool,
    rate_mismatch: AtomicBool,
    output_xruns: Arc<AtomicU64>,
    output_error: std::sync::OnceLock<String>,
    monitor_overruns: AtomicU64,
    monitor_underruns: AtomicU64,
    peaks: [AtomicU32; 2],
    frames: AtomicU64,
    rate: AtomicU32,
}

impl Live {
    // Worker only. The input frame clock is authoritative, even if the
    // optional output cannot open or disappears during the lead-in.
    fn mute_output(&self, error: String) {
        self.monitor_muted.store(true, Relaxed);
        let _ = self.output_error.set(error);
    }

    fn begin_take(&self) -> bool {
        !self.failed.load(Relaxed)
            && self
                .phase
                .compare_exchange(
                    WAITING,
                    TAKING,
                    std::sync::atomic::Ordering::Release,
                    Relaxed,
                )
                .is_ok()
    }

    // The first take sample and cancellation compete for the same transition.
    // A callback already inside a block cannot undo a successful cancellation.
    fn cancel_pending(&self) -> bool {
        self.phase
            .compare_exchange(WAITING, CANCELLED, Relaxed, Relaxed)
            .is_ok()
    }

    fn riff_warning(&self) -> Option<u64> {
        let limit = self.riff_limit.load(Relaxed);
        let rate = u64::from(self.rate.load(Relaxed));
        if limit == 0 || rate == 0 {
            return None;
        }
        let seconds = limit
            .saturating_sub(self.frames.load(Relaxed))
            .div_ceil(rate);
        (seconds <= 60).then_some(seconds)
    }
}

/// UI-thread controller. Only the worker touches take files and input streams.
pub struct Recorder {
    prefs: Preferences,
    devices: Option<Vec<(String, String)>>,
    default_input: Option<String>,
    live: Arc<Live>,
    trace: progress::Trace,
    worker: Option<JoinHandle<Result<Batch, String>>>,
    finished: Option<Take>,
    review: review::Review,
    timing: timing::Timing,
    notice: String,
    levels: Frame,
}

impl Default for Recorder {
    fn default() -> Self {
        Self {
            prefs: Preferences::load(),
            devices: None,
            default_input: None,
            live: Arc::default(),
            trace: progress::Trace::default(),
            worker: None,
            finished: None,
            review: review::Review::default(),
            timing: timing::Timing::default(),
            notice: String::new(),
            levels: [0.0; 2],
        }
    }
}

impl Recorder {
    fn start(&mut self, folder: PathBuf, bpm: f64, at_ticks: i64) {
        if self.active() || self.finished.is_some() {
            return;
        }
        self.review.stop();
        self.notice.clear();
        self.levels = [0.0; 2];
        self.live = Arc::default();
        self.trace = progress::Trace::new(&self.prefs, bpm, at_ticks);
        let live = self.live.clone();
        let prefs = self.prefs.clone();
        match std::thread::Builder::new()
            .name("take-writer".into())
            .spawn(move || worker::record(folder, prefs, live, bpm, at_ticks))
        {
            Ok(handle) => self.worker = Some(handle),
            Err(e) => self.finish(Err(format!("Could not start recording: {e}"))),
        }
    }

    fn finish(&mut self, batch: Result<Batch, String>) {
        self.trace = progress::Trace::default();
        let result = batch.and_then(|b| {
            let delivery = b.delivery();
            self.review
                .remember(b.files, delivery.as_ref().ok().map(|(path, _)| path));
            delivery
        });
        self.prefs.monitor = false;
        self.notice = match &result {
            Ok((path, ticks)) => {
                let saved = format!("Saved at {}  ·  {}", position(*ticks), path.display());
                if let Some(error) = self.live.output_error.get() {
                    format!("Output interrupted · {saved} · {error}")
                } else if self.live.rate_mismatch.load(Relaxed) {
                    format!("Monitor off · Match input/output rates · {saved}")
                } else if self.live.output_xruns.load(Relaxed) > 0 {
                    format!("Output had gaps · {saved}")
                } else {
                    saved
                }
            }
            Err(message) => message.clone(),
        };
        self.finished = Some(result);
    }

    /// Call each UI frame, even when the recording window is hidden.
    pub fn poll(&mut self) {
        self.review.poll(&mut self.notice);
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(worker) = self.worker.take()
        {
            self.finish(worker.join().unwrap_or_else(|_| {
                Err("Recording worker failed; inspect the take folder".into())
            }));
        } else if self.active() {
            self.trace.sample(&self.live);
        }
    }

    /// Includes opening, draining and finalizing. Guard project close while true.
    pub fn active(&self) -> bool {
        self.worker.is_some()
    }

    /// Take running, excluding count-in (not sample-locked to playback).
    pub fn recording(&self) -> bool {
        self.active()
            && self.live.phase.load(std::sync::atomic::Ordering::Acquire) == TAKING
            && !self.live.failed.load(Relaxed)
            && !self.live.stop.load(Relaxed)
    }

    pub fn stop(&mut self) {
        self.review.stop();
        self.live.cancel_pending();
        self.live.stop.store(true, Relaxed);
    }

    pub fn take_finished(&mut self) -> Option<Result<(PathBuf, i64), String>> {
        self.finished.take()
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
