//! The writer also owns stream lifetimes. Stop/join CPAL before the final
//! drain, including when stop races a callback or the UI is no longer polling.
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait};
use hound::{WavSpec, WavWriter};
use rizz_core::{ConstantTempoMap, Samples, TempoBpm, Ticks, TimeMap, time::TICKS_PER_BAR};
use rtrb::{Consumer, RingBuffer};

use super::input::{Monitor, Tap, microphone};
use super::{Frame, Live, Preferences, Take, device};

#[cfg(test)]
mod tests;

fn input(prefs: &Preferences) -> Result<(cpal::Device, cpal::SupportedStreamConfig), String> {
    let host = device::host()?;
    let device = match &prefs.device {
        None => host.default_input_device(),
        Some(id) => host
            .input_devices()
            .map_err(|e| e.to_string())?
            .find(|d| d.id().is_ok_and(|value| value.to_string() == *id)),
    }
    .ok_or("Input disconnected. Refresh devices and choose an input.")?;
    let mut config = device
        .default_input_config()
        .map_err(|e| format!("Input unavailable: {e}"))?;
    let needed = prefs.channel + if prefs.stereo { 2 } else { 1 };
    if config.channels() < needed {
        config = device
            .supported_input_configs()
            .map_err(|e| e.to_string())?
            .filter(|r| r.channels() >= needed && r.contains_rate(config.sample_rate()))
            .min_by_key(|r| (r.channels(), r.sample_format() != config.sample_format()))
            .ok_or("Channel unavailable. Choose a lower channel or mono.")?
            .with_sample_rate(config.sample_rate());
    }
    device::validate(&config)?;
    Ok((device, config))
}

fn monitor(queue: Consumer<Frame>, live: Arc<Live>, rate: u32) -> Result<device::Stream, String> {
    let (device, config) = device::output()?;
    if config.sample_rate() != rate {
        return Err(
            "Monitor needs matching input/output rates. Match them or disable monitoring.".into(),
        );
    }
    let stream = device::speaker(&device, config, Monitor { queue, live })?;
    stream.play()?;
    Ok(stream)
}

struct Plan {
    ticks: i64,
    skip: u64,
    frames: u64,
    spec: WavSpec,
}

pub(super) fn record(
    folder: PathBuf,
    prefs: Preferences,
    live: Arc<Live>,
    bpm: f64,
    at: i64,
) -> Take {
    let (device, config) = input(&prefs)?;
    let rate = config.sample_rate();
    let plan = Plan::new(&prefs, rate, bpm, at)?;
    live.rate.store(rate, Relaxed);
    let (disk, consumer) = RingBuffer::new(rate as usize * 2);
    let (send, mut output) = if prefs.monitor {
        let (tx, rx) = RingBuffer::new(rate as usize / 10);
        (Some(tx), Some(monitor(rx, live.clone(), rate)?))
    } else {
        (None, None)
    };
    let tap = Tap {
        live: live.clone(),
        disk,
        monitor: send,
        first: usize::from(prefs.channel),
        stereo: prefs.stereo,
        skip: plan.skip,
        remaining: plan.frames,
    };
    let mut stream = device::build!(&device, config, microphone, tap)?;
    let mut sink = FileSink::open(&folder, plan.spec, consumer)?;
    if let Err(message) = stream.play() {
        return sink.finish(plan.ticks, Some(message), Ok(()));
    }
    live.running.store(true, Relaxed);
    let mut progress = Instant::now();
    let mut fault = None;
    let mut write = Ok(());
    while !live.stop.load(Relaxed) {
        if let Some(error) = stream.fault() {
            fault = Some(format!("Input interrupted: {error}"));
            break;
        }
        if let Some(speaker) = &mut output
            && speaker.fault().is_some()
        {
            live.monitor_muted.store(true, Relaxed);
            output = None;
        }
        if !sink.disk.is_empty() {
            write = sink.drain();
            if write.is_err() {
                break;
            }
            progress = Instant::now();
        } else if progress.elapsed() > Duration::from_secs(5) {
            fault = Some("Input stopped delivering audio".into());
            break;
        } else {
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    live.running.store(false, Relaxed);
    live.stop.store(true, Relaxed);
    drop(stream);
    drop(output);
    if live.overflow.load(Relaxed) {
        fault = Some("Recording buffer overflow".into());
    } else if live.failed.load(Relaxed) && fault.is_none() {
        fault = Some("Input disconnected".into());
    }
    sink.finish(plan.ticks, fault, write)
}

struct FileSink {
    path: PathBuf,
    writer: WavWriter<BufWriter<File>>,
    disk: Consumer<Frame>,
    checkpoint: Instant,
}

impl FileSink {
    fn open(folder: &Path, spec: WavSpec, disk: Consumer<Frame>) -> Result<Self, String> {
        fs::create_dir_all(folder)
            .map_err(|e| format!("Cannot create {}: {e}", folder.display()))?;
        let path = folder.join(format!("Take-{}.wav", uuid::Uuid::new_v4()));
        let file = File::create_new(&path)
            .map_err(|e| format!("Cannot create {}: {e}", path.display()))?;
        let writer = WavWriter::new(BufWriter::with_capacity(65536, file), spec)
            .map_err(|e| format!("Cannot start {}: {e}", path.display()))?;
        Ok(Self {
            path,
            writer,
            disk,
            checkpoint: Instant::now(),
        })
    }

    fn drain(&mut self) -> Result<(), hound::Error> {
        // Bounded snapshot, so a fast producer cannot prevent fault checks.
        for _ in 0..self.disk.slots() {
            if let Ok([left, right]) = self.disk.pop() {
                self.writer.write_sample(left)?;
                if self.writer.spec().channels == 2 {
                    self.writer.write_sample(right)?;
                }
            }
        }
        if self.checkpoint.elapsed() >= Duration::from_secs(1) {
            self.writer.flush()?;
            self.checkpoint = Instant::now();
        }
        Ok(())
    }

    fn finish(
        mut self,
        ticks: i64,
        fault: Option<String>,
        write: Result<(), hound::Error>,
    ) -> Take {
        let write = write.and_then(|()| self.drain());
        let frames = self.writer.duration();
        let finalized = self.writer.finalize();
        write.and(finalized).map_err(|e| {
            format!(
                "Write failed: {e}. Inspect partial WAV: {}",
                self.path.display()
            )
        })?;
        if frames == 0 {
            let _ = fs::remove_file(&self.path);
            return Err(fault.unwrap_or_else(|| "No frames recorded".into()));
        }
        if let Some(reason) = fault {
            return Err(format!(
                "{reason}. Partial WAV saved: {}",
                self.path.display()
            ));
        }
        Ok((self.path, ticks))
    }
}

impl Plan {
    fn new(prefs: &Preferences, rate: u32, bpm: f64, at: i64) -> Result<Self, String> {
        let map = TempoBpm::new(bpm)
            .and_then(|t| ConstantTempoMap::new(t, rate))
            .map_err(|e| e.to_string())?;
        let offset = (f64::from(prefs.offset_ms) * f64::from(rate) / 1000.0).round() as i64;
        let start = map
            .ticks_to_samples(Ticks(at.max(0)))
            .0
            .saturating_add(offset);
        let ticks = map.samples_to_ticks(Samples(start.max(0))).0;
        // If compensation crosses project zero, trim just the excess.
        let skip = start.min(0).unsigned_abs();
        let channels = if prefs.stereo { 2 } else { 1 };
        let limit = (u64::from(u32::MAX) - 128) / (4 * u64::from(channels));
        let frames = if prefs.bars == 0 {
            limit
        } else {
            map.ticks_to_samples(Ticks(i64::from(prefs.bars) * TICKS_PER_BAR))
                .0 as u64
        };
        if frames > limit {
            return Err("Punch too long for WAV; reduce bars".into());
        }
        Ok(Self {
            ticks,
            skip,
            frames,
            spec: WavSpec {
                channels,
                sample_rate: rate,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        })
    }
}
