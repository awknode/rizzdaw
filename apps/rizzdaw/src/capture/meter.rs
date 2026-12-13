//! Explicit, short-lived level check. No WAV writer, monitor or playback path.
use super::{Frame, Preferences, Recorder, device, worker};
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, SizedSample};
use rizz_core::TrackId;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

#[derive(PartialEq)]
pub(super) struct Route {
    device: Option<String>,
    channel: u16,
    stereo: bool,
}

impl Preferences {
    pub(super) fn route(&self) -> Route {
        Route {
            device: self.device.clone(),
            channel: self.channel,
            stereo: self.stereo,
        }
    }
}

// Only the input follows a track. Never recall permission to access the mic
// or route audio to the speakers. None is the independent new-track route.
#[derive(Default)]
pub(super) struct Routes {
    current: Option<TrackId>,
    saved: HashMap<Option<TrackId>, Route>,
}

impl Recorder {
    pub(crate) fn select_input_for(&mut self, track: Option<TrackId>) {
        self.stop_meter();
        self.prefs.monitor = false;
        if track != self.routes.current {
            let saved = &mut self.routes.saved;
            saved.insert(self.routes.current, self.prefs.route());
            self.routes.current = track;
            if let Some(route) = saved.get(&track).or_else(|| saved.get(&None)) {
                self.prefs.device.clone_from(&route.device);
                self.prefs.channel = route.channel;
                self.prefs.stereo = route.stereo;
            }
        }
    }

    pub(crate) fn stop_meter(&mut self) {
        if self.probe.take().is_some() {
            self.levels = [0.; 2];
        }
    }

    pub(crate) fn metering(&self) -> bool {
        self.probe.is_some()
    }

    pub(crate) fn input_peaks(&self) -> Option<Frame> {
        (self.metering() || self.active()).then_some(self.levels)
    }

    pub(super) fn meter_button(&mut self, ui: &mut egui::Ui, ready: bool) {
        let running = self.metering();
        let label = if running { "Stop meter" } else { "Meter input" };
        if ui
            .add_enabled(ready || running, egui::Button::new(label).selected(running))
            .on_hover_text(
                "Open the selected input for live levels only · no recording or playback",
            )
            .clicked()
        {
            if running {
                self.stop_meter();
            } else {
                self.levels = [0.; 2];
                match Probe::open(self.prefs.clone()) {
                    Ok(probe) => self.probe = Some(probe),
                    Err(error) => self.notice = error,
                }
            }
        }
        if self.metering() {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
    }

    pub(super) fn poll_meter(&mut self) {
        if let Some(probe) = &mut self.probe
            && let Some(job) = &probe.job
            && job.is_finished()
        {
            let message = probe.join().err().unwrap_or_else(|| "Input closed".into());
            self.notice = format!("Meter stopped · {message}");
            self.stop_meter();
        }
    }
}

#[derive(Default)]
pub(super) struct Peaks {
    pub values: [AtomicU32; 2],
    packets: AtomicU32,
    stop: AtomicBool,
}

impl Peaks {
    fn sample<T: SizedSample>(&self, data: &[T], channels: usize, first: usize, stereo: bool)
    where
        f32: FromSample<T>,
    {
        let mut peaks = [0.0f32; 2];
        for frame in data.chunks_exact(channels.max(1)) {
            let read = |i| {
                frame
                    .get(i)
                    .copied()
                    .map_or(0., |x| device::finite(f32::from_sample_(x)).abs())
            };
            peaks[0] = peaks[0].max(read(first));
            if stereo {
                peaks[1] = peaks[1].max(read(first.saturating_add(1)));
            }
        }
        for (value, peak) in self.values.iter().zip(peaks) {
            value.fetch_max(peak.to_bits(), Relaxed);
        }
        if data.len() >= channels.max(1) {
            self.packets.fetch_add(1, Relaxed);
        }
    }
}

pub(super) struct Probe {
    pub peaks: Arc<Peaks>,
    job: Option<JoinHandle<Result<(), String>>>,
}

impl Probe {
    fn open(prefs: Preferences) -> Result<Self, String> {
        let peaks = Arc::new(Peaks::default());
        let source = peaks.clone();
        let job = thread::Builder::new()
            .name("input-meter".into())
            .spawn(move || run(prefs, source))
            .map_err(|e| format!("Cannot start input meter: {e}"))?;
        Ok(Self {
            peaks,
            job: Some(job),
        })
    }

    fn join(&mut self) -> Result<(), String> {
        if let Some(job) = self.job.take() {
            self.peaks.stop.store(true, Relaxed);
            job.thread().unpark();
            return job.join().map_err(|_| "Input meter failed")?;
        }
        Ok(())
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        // Release exclusive devices before opening the take writer.
        let _ = self.join();
    }
}

fn run(prefs: Preferences, peaks: Arc<Peaks>) -> Result<(), String> {
    let (input, config) = worker::input(&prefs)?;
    if peaks.stop.load(Relaxed) {
        return Ok(());
    }
    let tap = (peaks.clone(), usize::from(prefs.channel), prefs.stereo);
    let mut stream = device::build!(&input, config, build_meter, tap)?;
    if peaks.stop.load(Relaxed) {
        return Ok(());
    }
    stream.stream.play().map_err(|e| e.to_string())?;
    let mut last_packet = Instant::now();
    let mut previous = 0;
    while !peaks.stop.load(Relaxed) {
        if let Some(error) = stream.fault() {
            return Err(error);
        }
        let packets = peaks.packets.load(Relaxed);
        if packets != previous {
            previous = packets;
            last_packet = Instant::now();
        } else if last_packet.elapsed() > Duration::from_secs(5) {
            return Err("No input frames received".into());
        }
        thread::park_timeout(Duration::from_millis(20));
    }
    Ok(())
}

fn build_meter<T: SizedSample>(
    input: &cpal::Device,
    config: cpal::StreamConfig,
    (peaks, first, stereo): (Arc<Peaks>, usize, bool),
) -> Result<device::Stream, String>
where
    f32: FromSample<T>,
{
    let failed = Arc::new(AtomicBool::new(false));
    let (report, errors) = device::errors(failed.clone(), None);
    let channels = usize::from(config.channels);
    let stream = input
        .build_input_stream(
            config,
            move |data: &[T], _| peaks.sample(data, channels, first, stereo),
            report,
            device::TIMEOUT,
        )
        .map_err(|e| format!("Cannot open input: {e}"))?;
    Ok(device::Stream {
        stream,
        errors,
        failed,
    })
}
