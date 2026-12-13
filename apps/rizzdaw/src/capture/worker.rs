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
use rizz_core::{ConstantTempoMap, Samples, TempoBpm, Ticks, TimeMap};
use rtrb::{Consumer, Producer, RingBuffer};

use super::input::{Monitor, Tap, microphone};
use super::{
    Batch, CANCELLED, Frame, Live, Preferences, Saved, TakeStatus, device,
    guide::Guide,
    metronome::{Click, CountIn, Window},
};

#[cfg(test)]
mod tests;

pub(super) fn input(
    prefs: &Preferences,
) -> Result<(cpal::Device, cpal::SupportedStreamConfig), String> {
    let host = device::host()?;
    let device = match &prefs.device {
        None => host.default_input_device(),
        Some(id) => host
            .input_devices()
            .map_err(|e| e.to_string())?
            .find(|d| d.id().is_ok_and(|value| value.to_string() == *id)),
    }
    .ok_or("Input unavailable. Refresh devices and choose an input.")?;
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

struct Plan {
    at: i64,
    window: Window,
    ticks: i64,
    count_in: CountIn,
    skip: u64,
    frames: u64,
    lengths: Vec<u32>,
    bars: u16,
    spec: WavSpec,
}

// Field order matters: retain both queue ends through speaker shutdown,
// including when setup fails before the producer can move into the Tap.
#[derive(Default)]
struct Output {
    speaker: Option<device::Playing>,
    send: Option<Producer<Frame>>,
    retired: Option<Consumer<Consumer<Frame>>>,
    // Last owner drops only after the callback has been joined.
    guide: Option<Arc<Guide>>,
}

impl Output {
    fn open(
        &mut self,
        prefs: &Preferences,
        live: &Arc<Live>,
        bpm: f64,
        plan: &Plan,
    ) -> Result<(), String> {
        if !prefs.monitor && !prefs.click.audible() && prefs.backing.is_none() {
            return Ok(());
        }
        let rate = plan.spec.sample_rate;
        let (speaker, format) = device::output()?;
        let queue = if prefs.monitor && format.sample_rate() == rate {
            let (tx, rx) = RingBuffer::new(rate as usize / 10);
            self.send = Some(tx);
            Some(rx)
        } else {
            if prefs.monitor {
                live.rate_mismatch.store(true, Relaxed);
                if !prefs.click.audible() && prefs.backing.is_none() {
                    return Ok(());
                }
            }
            None
        };
        let click = if prefs.click.audible() || prefs.backing.is_some() {
            let map = TempoBpm::new(bpm)
                .and_then(|tempo| ConstantTempoMap::new(tempo, format.sample_rate()))
                .map_err(|e| e.to_string())?;
            self.guide = prefs
                .backing
                .as_ref()
                .map(|backing| backing.render(plan.at, plan.window, map, &prefs.click, live))
                .transpose()?
                .map(Arc::new);
            let mut click = Click::new(&prefs.click, map, plan.bars);
            if prefs.punch.is_some() {
                click.punch(plan.window);
            }
            Some(click)
        } else {
            None
        };
        let (mut source, retired) = Monitor::new(queue, click, live.clone(), rate as usize / 100);
        source.guide = self.guide.clone();
        self.retired = Some(retired);
        self.speaker = Some(device::speaker(&speaker, format, source)?.play()?);
        Ok(())
    }

    fn check(&mut self, live: &Live) {
        if let Some(error) = self.speaker.as_mut().and_then(device::Playing::fault) {
            live.mute_output(error);
            self.speaker = None;
        }
    }
}

pub(super) fn record(
    folder: PathBuf,
    prefs: Preferences,
    live: Arc<Live>,
    bpm: f64,
    at: i64,
) -> Result<Batch, String> {
    let (device, config) = input(&prefs)?;
    let rate = config.sample_rate();
    let plan = Plan::new(&prefs, rate, bpm, at)?;
    live.rate.store(rate, Relaxed);
    if plan.lengths.is_empty() {
        live.riff_limit.store(plan.frames, Relaxed);
    }
    let (disk, consumer) = RingBuffer::new(rate as usize * 2);
    // Declared before both stream handles: retained through both joins, even
    // if setup fails or a supervisor closes its own stream first.
    let mut output = Output::default();
    if let Err(error) = output.open(&prefs, &live, bpm, &plan) {
        if prefs.backing.is_some() {
            return Err(format!("Play along unavailable: {error}"));
        }
        live.mute_output(error);
        output = Output::default();
    }
    if live.stop.load(Relaxed) {
        return Err("Recording cancelled".into());
    }
    // Open before handing the producer to CPAL. The consumer then outlives
    // the input stream on every exit, including a failed play or spawn.
    let mut sink = FileSink::open(&folder, &plan, consumer)?;
    let tap = Tap {
        live: live.clone(),
        disk,
        monitor: output.send.take(),
        first: usize::from(prefs.channel),
        stereo: prefs.stereo,
        count_in: plan.count_in,
        skip: plan.skip,
        remaining: plan.frames,
        previous: None,
    };
    let mut stream = match device::build!(&device, config, microphone, tap).and_then(|stream| {
        live.armed.store(true, Relaxed);
        stream.play()
    }) {
        Ok(stream) => stream,
        Err(message) => return sink.finish(Some(message), Ok(())),
    };
    let mut progress = Instant::now();
    let mut received = 0;
    let mut fault = None;
    let mut write = Ok(());
    while !live.stop.load(Relaxed) {
        if let Some(error) = stream.fault() {
            fault = Some(format!("Input interrupted: {error}"));
            break;
        }
        output.check(&live);
        // Pre-roll and project-zero trim consume input without filling disk.
        let current = live.received.load(Relaxed);
        if current != received {
            progress = Instant::now();
            received = current;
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
    live.cancel_pending();
    live.stop.store(true, Relaxed);
    drop(stream);
    output.check(&live);
    drop(output);
    let fault = completion_fault(&live, fault);
    sink.finish(fault, write)
}

fn completion_fault(live: &Live, mut fault: Option<String>) -> Option<String> {
    if live.overflow.load(Relaxed) {
        fault = Some("Recording buffer overflow".into());
    } else if live.discontinuity.load(Relaxed) {
        fault = Some("Input timestamp gap".into());
    } else if live.failed.load(Relaxed) && fault.is_none() {
        fault = Some("Input stream interrupted".into());
    } else if live.phase.load(Relaxed) == CANCELLED && fault.is_none() {
        fault = Some("Recording cancelled".into());
    } else if fault.is_none()
        && live.riff_limit.load(Relaxed) != 0
        && live.frames.load(Relaxed) >= live.riff_limit.load(Relaxed)
    {
        fault = Some("Recording stopped at the RIFF size limit".into());
    }
    fault
}

struct FileSink {
    path: PathBuf,
    writer: Option<WavWriter<BufWriter<File>>>,
    disk: Consumer<Frame>,
    checkpoint: Instant,
    ticks: i64,
    lengths: Vec<u32>,
    files: Vec<Saved>,
}

impl FileSink {
    fn open(folder: &Path, plan: &Plan, disk: Consumer<Frame>) -> Result<Self, String> {
        fs::create_dir_all(folder)
            .map_err(|e| format!("Cannot create {}: {e}", folder.display()))?;
        let mut sink = Self {
            path: folder.to_owned(),
            writer: None,
            disk,
            checkpoint: Instant::now(),
            ticks: plan.ticks,
            lengths: plan.lengths.clone(),
            files: Vec::with_capacity(plan.lengths.len()),
        };
        sink.begin(folder, plan.spec)?;
        Ok(sink)
    }

    fn begin(&mut self, folder: &Path, spec: WavSpec) -> Result<(), String> {
        self.path = folder.join(format!("Take-{}.wav", uuid::Uuid::new_v4()));
        let file = File::create_new(&self.path)
            .map_err(|e| format!("Cannot create {}: {e}", self.path.display()))?;
        self.writer = Some(
            WavWriter::new(BufWriter::with_capacity(65536, file), spec)
                .map_err(|e| format!("Cannot start {}: {e}", self.path.display()))?,
        );
        Ok(())
    }

    fn close(&mut self, interrupted: bool) -> Result<(), String> {
        let Some(writer) = self.writer.take() else {
            return Ok(());
        };
        let spec = writer.spec();
        let frames = writer.duration();
        writer
            .finalize()
            .map_err(|e| format!("Cannot finalize {}: {e}", self.path.display()))?;
        if frames == 0 {
            let _ = fs::remove_file(&self.path);
        } else {
            let status = match self.lengths.get(self.files.len()) {
                Some(&end) if frames == end => TakeStatus::Saved,
                _ if interrupted => TakeStatus::Partial,
                Some(_) => TakeStatus::Short,
                None => TakeStatus::Saved,
            };
            let saved = Saved {
                path: self.path.clone(),
                ticks: self.ticks,
                frames,
                spec,
                pass: self.files.len() + 1,
                passes: self.lengths.len().max(1),
                status,
            };
            // Verify clean closes too, before review or auto-import. The
            // writer's sample count alone can't prove the file is readable.
            verify_tail(&saved)
                .map_err(|e| format!("Cannot verify WAV {}: {e}", self.path.display()))?;
            self.files.push(saved);
        }
        Ok(())
    }

    fn drain(&mut self) -> Result<(), String> {
        self.write()
            .map_err(|e| format!("Write failed: {e}. Inspect WAV: {}", self.path.display()))
    }

    fn write(&mut self) -> Result<(), String> {
        // Bounded snapshot, so a fast producer cannot prevent fault checks.
        let mut writer = self.writer.as_mut().ok_or("No take writer")?;
        let mut end = self.lengths.get(self.files.len()).copied();
        for _ in 0..self.disk.slots() {
            if let Ok([left, right]) = self.disk.pop() {
                // Rotate only when the first sample of the next pass arrives.
                // A stop exactly on a boundary creates no empty trailing WAV.
                if end == Some(writer.duration()) {
                    let spec = writer.spec();
                    self.close(false)?;
                    end = Some(
                        *self
                            .lengths
                            .get(self.files.len())
                            .ok_or("Pass limit reached")?,
                    );
                    let folder = self
                        .path
                        .parent()
                        .ok_or("Missing take directory")?
                        .to_owned();
                    self.begin(&folder, spec)?;
                    writer = self.writer.as_mut().ok_or("No take writer")?;
                }
                writer.write_sample(left).map_err(|e| e.to_string())?;
                if writer.spec().channels == 2 {
                    writer.write_sample(right).map_err(|e| e.to_string())?;
                }
            }
        }
        if self.checkpoint.elapsed() >= Duration::from_secs(1) {
            writer.flush().map_err(|e| e.to_string())?;
            self.checkpoint = Instant::now();
        }
        Ok(())
    }

    fn finish(
        mut self,
        mut fault: Option<String>,
        write: Result<(), String>,
    ) -> Result<Batch, String> {
        if let Err(error) = write.and_then(|()| self.drain()) {
            // Never offer a possibly corrupt write for import.
            if let Some(writer) = self.writer.take() {
                let _ = writer.finalize();
            }
            fault = Some(error);
        } else if let Err(error) = self.close(fault.is_some()) {
            fault = Some(error);
        } else if let Some(reason) = &mut fault
            && let Some(last) = self.files.last()
        {
            let kind = if last.status == TakeStatus::Partial {
                "Partial WAV"
            } else {
                "Full pass"
            };
            *reason = format!(
                "{reason}. {kind} in Session Takes · not imported. {}",
                last.path.display()
            );
        }
        if self.files.is_empty() {
            return Err(fault.unwrap_or_else(|| "No frames recorded".into()));
        }
        Ok(Batch {
            files: self.files,
            fault,
        })
    }
}

fn verify_tail(saved: &Saved) -> Result<(), String> {
    let mut wav = hound::WavReader::open(&saved.path).map_err(|e| e.to_string())?;
    if wav.spec() != saved.spec || wav.duration() != saved.frames {
        return Err("Unexpected format or length".into());
    }
    wav.seek(saved.frames - 1).map_err(|e| e.to_string())?;
    let mut samples = wav.samples::<f32>();
    for _ in 0..saved.spec.channels {
        samples
            .next()
            .ok_or("Truncated WAV")?
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

impl Plan {
    fn new(prefs: &Preferences, rate: u32, bpm: f64, at: i64) -> Result<Self, String> {
        let map = TempoBpm::new(bpm)
            .and_then(|t| ConstantTempoMap::new(t, rate))
            .map_err(|e| e.to_string())?;
        let offset = (f64::from(prefs.offset_ms) * f64::from(rate) / 1000.0).round() as i64;
        let window = Window::new(prefs)?;
        let at = prefs.punch.map_or(at.max(0), |(a, _)| a);
        let start = map
            .ticks_to_samples(Ticks(at.max(0)))
            .0
            .saturating_add(offset);
        let mut count_in = CountIn::new(map, prefs.click.count_bars);
        let (ticks, skip) = if prefs.punch.is_some() {
            // Anchor BOTH punch edges. A negative offset waits for late
            // input; a positive one takes earlier samples from the pre-roll.
            count_in.advance(offset.max(0) as u64)?;
            (at, offset.min(0).unsigned_abs())
        } else {
            // If compensation crosses project zero, trim just the excess.
            (
                map.samples_to_ticks(Samples(start.max(0))).0,
                start.min(0).unsigned_abs(),
            )
        };
        let channels = if prefs.stereo { 2 } else { 1 };
        let limit = (u64::from(u32::MAX) - 128) / (4 * u64::from(channels));
        let bars = if prefs.punch.is_some() {
            0
        } else {
            prefs.bars * window.passes
        };
        let mut lengths = Vec::new();
        let frames = if window.length == 0 {
            limit
        } else {
            let mut previous = 0;
            for pass in 1..=window.passes {
                // Absolute endpoints match the click grid even at fractional BPM.
                let end = window.endpoint(map, pass);
                if end <= previous {
                    return Err("Choose a longer punch range closer to project start".into());
                }
                if end > limit {
                    return Err("Punch too long for WAV; reduce bars".into());
                }
                lengths.push((end - previous) as u32);
                previous = end;
            }
            previous
        };
        Ok(Self {
            at,
            window,
            ticks,
            count_in,
            skip,
            frames,
            lengths,
            bars,
            spec: WavSpec {
                channels,
                sample_rate: rate,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        })
    }
}
