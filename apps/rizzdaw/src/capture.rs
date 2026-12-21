//! Independent CPAL streams for audio takes and rendered previews.

pub(crate) mod comparison;
mod device;
mod guide;
mod input;
#[cfg(feature = "journey-capture")]
mod journey;
#[cfg(feature = "journey-capture")]
pub use crate::studio::JourneyCapture;
#[cfg(feature = "journey-capture")]
pub use journey::JourneyInput;
pub(crate) mod keyboard;
mod meter;
mod metronome;
mod panel;
mod preview;
mod progress;
mod review;
mod timing;
mod worker;

#[cfg(test)]
mod tests;

pub(crate) use guide::Backing;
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
    part: Part,
}

/// Offsets are in native input frames. Silence ranges are local to a WAV;
/// the anchor is relative to the start of its pass, before tick rounding.
#[derive(Clone, Default, Debug, Serialize)]
struct Part {
    offset: u64,
    capture_ns: Option<u64>,
    silence: Vec<(u32, u32)>,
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
        // Never stack pieces of a split take as simultaneous pass lanes.
        // In particular, decoding a multi-GiB take automatically can exhaust
        // memory. Keep the ordered WAVs and their native positions for review.
        if self
            .files
            .iter()
            .any(|s| s.part.capture_ns.is_some() || s.part.offset != 0)
        {
            return Err(format!(
                "{} WAV segments saved · Review positions in Session Takes before adding",
                self.files.len()
            ));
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
    #[cfg(feature = "journey-capture")]
    #[serde(skip)]
    journey: Option<JourneyInput>,
    device: Option<String>,
    channel: u16, // zero-based first input
    stereo: bool,
    strict: bool,
    offset_ms: i32,
    bars: u16, // zero = manual stop
    #[serde(skip)]
    extra_passes: u16, // session only; don't silently re-arm multi-pass
    #[serde(skip)]
    punch: Option<(i64, i64)>, // timeline in/out, latched at Record
    #[serde(skip)]
    backing: Option<Backing>, // immutable snapshot for this invocation only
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
    // `armed` is set before play; the Windows lifecycle probe needs to
    // distinguish an opened stream from a successfully issued play.
    #[cfg(all(test, windows))]
    play_ack: AtomicBool,
    phase: AtomicU8,
    received: AtomicU64,
    packet: AtomicU64,
    beats_left: AtomicU8,
    first_capture_ns: AtomicU64,
    discontinuity: AtomicBool,
    input_xruns: Arc<AtomicU64>,
    count_loss: AtomicBool,
    first_loss: AtomicU64, // one-based to distinguish a gap at frame zero
    split: AtomicBool,
    strict: AtomicBool,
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

    fn loss(&self, at: u64, unknown: bool) -> bool {
        let _ = self
            .first_loss
            .compare_exchange(0, at.saturating_add(1), Relaxed, Relaxed);
        if unknown {
            self.split.store(true, Relaxed);
        }
        if self.strict.load(Relaxed) {
            self.discontinuity.store(true, Relaxed);
            self.stop.store(true, Relaxed);
            return false;
        }
        true
    }

    fn warning(&self) -> Option<String> {
        let Some(frame) = self.first_loss.load(Relaxed).checked_sub(1) else {
            return self
                .count_loss
                .load(Relaxed)
                .then(|| "Input gap during count-in · check timing".into());
        };
        let action = if self.discontinuity.load(Relaxed) {
            "stopped"
        } else if self.split.load(Relaxed) {
            "check segment timing"
        } else {
            "missing audio replaced by silence"
        };
        Some(format!("Input loss at take frame {frame} · {action}"))
    }

    fn riff_remaining(&self) -> Option<u64> {
        let limit = self.riff_limit.load(Relaxed);
        let rate = u64::from(self.rate.load(Relaxed));
        if limit == 0 || rate == 0 {
            return None;
        }
        let seconds = limit
            .saturating_sub(self.frames.load(Relaxed))
            .div_ceil(rate);
        Some(seconds)
    }
}

/// UI-thread controller. Only the worker touches take files and input streams.
pub struct Recorder {
    prefs: Preferences,
    routes: meter::Routes,
    probe: Option<meter::Probe>,
    devices: Option<Vec<(String, String)>>,
    default_input: Option<String>,
    live: Arc<Live>,
    trace: progress::Trace,
    worker: Option<JoinHandle<Result<Batch, String>>>,
    finished: Option<Take>,
    // Only a successful writer delivery may attach companion passes. A later
    // Session Takes action must never inherit the previous recording's lane.
    companions: Vec<PathBuf>,
    review: review::Review,
    timing: timing::Timing,
    notice: String,
    levels: Frame,
}

impl Default for Recorder {
    fn default() -> Self {
        Self {
            prefs: Preferences::load(),
            routes: Default::default(),
            probe: None,
            devices: None,
            default_input: None,
            live: Arc::default(),
            trace: progress::Trace::default(),
            worker: None,
            finished: None,
            companions: Vec::new(),
            review: review::Review::default(),
            timing: timing::Timing::default(),
            notice: String::new(),
            levels: [0.0; 2],
        }
    }
}

impl Recorder {
    fn start(&mut self, folder: PathBuf, bpm: f64, at_ticks: i64) {
        if self.active() || self.finished.is_some() || self.timing.testing() {
            return;
        }
        self.stop_meter();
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
        self.companions.clear();
        let result = batch.and_then(|b| {
            let delivery = b.delivery();
            if let Ok((_, at)) = &delivery {
                self.companions = b
                    .files
                    .iter()
                    .filter(|file| file.status == TakeStatus::Saved && file.ticks == *at)
                    .map(|file| file.path.clone())
                    .collect();
            }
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
        if let Some(warning) = self.live.warning() {
            self.notice = format!("{warning}  ·  {}", self.notice);
        }
        self.finished = Some(result);
    }

    /// Call each UI frame, even when the recording window is hidden.
    pub fn poll(&mut self) {
        self.timing.update();
        self.poll_meter();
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

    /// Take running, excluding count-in.
    pub fn recording(&self) -> bool {
        self.active()
            && self.live.phase.load(std::sync::atomic::Ordering::Acquire) == TAKING
            && !self.live.failed.load(Relaxed)
            && !self.live.stop.load(Relaxed)
    }

    pub fn stop(&mut self) {
        self.timing.cancel();
        self.stop_meter();
        self.review.stop();
        self.live.cancel_pending();
        self.live.stop.store(true, Relaxed);
    }

    pub fn take_finished(&mut self) -> Option<Result<(PathBuf, i64), String>> {
        self.finished.take()
    }

    pub(crate) fn completed_passes(&mut self, last: &std::path::Path) -> Vec<PathBuf> {
        let paths = std::mem::take(&mut self.companions);
        if paths.last().is_some_and(|p| p == last) {
            paths
        } else {
            vec![last.to_owned()]
        }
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
