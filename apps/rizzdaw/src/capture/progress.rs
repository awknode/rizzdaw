//! UI-only take estimate. The frame clock excludes count-in and project-zero
//! trim. Peaks are input-meter observations, not the saved WAV's waveform.
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

use rizz_core::{ConstantTempoMap, Samples, TempoBpm, Ticks, TimeMap};

use super::{Live, Preferences, Recorder, metronome::Window};

#[cfg(test)]
mod tests;

const MAX_BINS: usize = 512;
type Progress = (i64, i64, &'static str, Arc<[f32]>);

impl Recorder {
    /// Start correction relative to the requested tick, current pass length
    /// in project ticks, phase and linear mono peaks (oldest first).
    pub fn progress(&self, bpm: f64) -> Option<Progress> {
        if !self.active() {
            return None;
        }
        let phase = if self.live.stop.load(Relaxed) || self.live.failed.load(Relaxed) {
            "Finalizing"
        } else if self.recording() {
            "Recording"
        } else if self.live.beats_left.load(Relaxed) > 0 {
            "Count-in"
        } else {
            "Opening"
        };
        let rate = self.live.rate.load(Relaxed);
        let (delta, duration) = self.trace.timing(rate, bpm);
        Some((delta, duration, phase, self.trace.snapshot.clone()))
    }
}

#[derive(Default)]
pub(super) struct Trace {
    at: i64,
    tempo: TempoBpm,
    offset_ms: i32,
    stereo: bool,
    window: Window,
    pub(super) pass: u16,
    total: u64,
    pass_start: u64,
    bin_frames: u64,
    bins: Vec<f32>,
    snapshot: Arc<[f32]>,
}

impl Trace {
    pub(super) fn new(prefs: &Preferences, bpm: f64, at: i64) -> Self {
        Self {
            at: at.max(0),
            tempo: TempoBpm::new(bpm).unwrap_or_default(),
            offset_ms: if prefs.punch.is_some() {
                0
            } else {
                prefs.offset_ms
            },
            stereo: prefs.stereo,
            window: Window::new(prefs).unwrap_or_default(),
            ..Self::default()
        }
    }

    fn timing(&self, rate: u32, bpm: f64) -> (i64, i64) {
        let Ok(map) = ConstantTempoMap::new(self.tempo, rate) else {
            return (0, 0);
        };
        // Mirror worker::Plan: round offset in native samples before clamping.
        let offset = (f64::from(self.offset_ms) * f64::from(rate) / 1000.).round() as i64;
        let start = map
            .ticks_to_samples(Ticks(self.at))
            .0
            .saturating_add(offset);
        let delta = map.samples_to_ticks(Samples(start.max(0))).0 - self.at;
        let project = TempoBpm::new(bpm)
            .and_then(|tempo| ConstantTempoMap::new(tempo, rate))
            .unwrap_or(map);
        let length = project.samples_to_ticks(Samples((self.total - self.pass_start) as i64));
        (delta, length.0)
    }

    pub(super) fn sample(&mut self, live: &Live) {
        let total = live.frames.load(Relaxed);
        if total <= self.total {
            return;
        }
        let rate = live.rate.load(Relaxed);
        let Ok(map) = ConstantTempoMap::new(self.tempo, rate) else {
            return;
        };
        // As in FileSink, rotate only on the first frame *after* the
        // absolute endpoint. Rounding one pass then multiplying can drift.
        let mut pass_start = 0;
        for pass in 1..self.window.passes {
            let end = self.window.endpoint(map, pass);
            if end >= total {
                break;
            }
            self.pass = pass;
            pass_start = end;
        }
        if self.pass_start != pass_start {
            self.pass_start = pass_start;
            self.bins.clear();
        }
        if self.bins.is_empty() {
            self.bin_frames = u64::from(rate).div_ceil(100);
        }
        // Only the panel resets the input meters. In mono it never drains
        // the right channel, which therefore holds the all-time maximum.
        let peak = live
            .peaks
            .iter()
            .take(if self.stereo { 2 } else { 1 })
            .map(|meter| f32::from_bits(meter.load(Relaxed)))
            .fold(0.0, f32::max)
            .min(1.0);
        let previous = self.total.saturating_sub(pass_start);
        self.total = total;
        self.append(previous, total - pass_start, peak);
    }

    // Uniform frame bins keep a slow or irregular UI from stretching time.
    // Merge adjacent maxima for long takes; even a large jump is bounded.
    fn append(&mut self, previous: u64, frames: u64, peak: f32) {
        let mut changed = false;
        while frames.div_ceil(self.bin_frames) > MAX_BINS as u64 {
            let pairs = self.bins.len().div_ceil(2);
            for i in 0..pairs {
                let right = self.bins.get(2 * i + 1).copied().unwrap_or_default();
                self.bins[i] = self.bins[2 * i].max(right);
            }
            self.bins.truncate(pairs);
            self.bin_frames *= 2;
            changed = true;
        }
        let count = frames.div_ceil(self.bin_frames) as usize;
        if count > self.bins.len() {
            self.bins.resize(count, 0.0);
            changed = true;
        }
        for bin in &mut self.bins[(previous / self.bin_frames) as usize..] {
            if peak > *bin {
                *bin = peak;
                changed = true;
            }
        }
        if changed {
            self.snapshot = Arc::from(self.bins.as_slice());
        }
    }
}
