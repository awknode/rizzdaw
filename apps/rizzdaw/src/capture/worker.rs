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

use super::input::{Event, Monitor, Tap, microphone};
use super::{
    Batch, CANCELLED, Frame, Live, Part, Preferences, Saved, TakeStatus, device,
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
    limit: u32,
    map: ConstantTempoMap,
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
    #[cfg(feature = "journey-capture")]
    let hardware = prefs.journey.is_none().then(|| input(&prefs)).transpose()?;
    #[cfg(not(feature = "journey-capture"))]
    let hardware = Some(input(&prefs)?);
    let rate = hardware.as_ref().map_or(48_000, |(_, c)| c.sample_rate());
    let plan = Plan::new(&prefs, rate, bpm, at)?;
    live.rate.store(rate, Relaxed);
    live.strict.store(prefs.strict, Relaxed);
    live.riff_limit.store(u64::from(plan.limit), Relaxed);
    let (disk, consumer) = RingBuffer::new(rate as usize * 2);
    // Declared before both stream handles: retained through both joins, even
    // if setup fails or a supervisor closes its own stream first.
    let mut output = Output::default();
    if hardware.is_some()
        && let Err(error) = output.open(&prefs, &live, bpm, &plan)
    {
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
    #[cfg(feature = "journey-capture")]
    let mut source = None;
    let mut stream = if let Some((device, config)) = &hardware {
        match device::build!(device, config, microphone, tap).and_then(|stream| {
            live.armed.store(true, Relaxed);
            stream.play()
        }) {
            Ok(stream) => {
                #[cfg(all(test, windows))]
                live.play_ack
                    .store(true, std::sync::atomic::Ordering::Release);
                Some(stream)
            }
            Err(message) => return sink.finish(Some(message), Ok(())),
        }
    } else {
        #[cfg(feature = "journey-capture")]
        {
            live.armed.store(true, Relaxed);
            source = Some(super::journey::Source {
                input: prefs.journey.ok_or("Missing journey device")?,
                tap,
                cursor: 0,
            });
        }
        None
    };
    let mut progress = Instant::now();
    let mut received = 0;
    let mut fault = None;
    let mut write = Ok(());
    while !live.stop.load(Relaxed) {
        if prefs.strict && live.input_xruns.load(Relaxed) != 0 {
            // A faulted device may not send a following data packet.
            live.loss(live.frames.load(Relaxed), true);
            break;
        }
        #[cfg(feature = "journey-capture")]
        if let Some(source) = &mut source {
            source.pump();
        }
        if let Some(error) = stream.as_mut().and_then(device::Playing::fault) {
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
            live.riff_limit.store(
                sink.part_start.saturating_add(u64::from(plan.limit)),
                Relaxed,
            );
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
    #[cfg(feature = "journey-capture")]
    drop(source);
    output.check(&live);
    drop(output);
    sink.total = live.frames.load(Relaxed);
    let fault = completion_fault(&live, fault);
    sink.finish(fault, write)
}

fn completion_fault(live: &Live, mut fault: Option<String>) -> Option<String> {
    if live.input_xruns.load(Relaxed) > 0 {
        live.loss(live.frames.load(Relaxed), true);
        fault = Some("Input interrupted before a new timestamp arrived".into());
    } else if live.discontinuity.load(Relaxed) {
        fault = Some("Recording stopped on input loss".into());
    } else if live.failed.load(Relaxed) && fault.is_none() {
        fault = Some("Input stream interrupted".into());
    } else if live.phase.load(Relaxed) == CANCELLED && fault.is_none() {
        fault = Some("Recording cancelled".into());
    }
    fault
}

struct FileSink {
    path: PathBuf,
    writer: Option<WavWriter<BufWriter<File>>>,
    disk: Consumer<Event>,
    cursor: u64,
    total: u64,
    part_start: u64,
    pass_start: u64,
    pass: usize,
    part: Part,
    map: ConstantTempoMap,
    spec: WavSpec,
    limit: u32,
    checkpoint: Instant,
    ticks: i64,
    lengths: Vec<u32>,
    files: Vec<Saved>,
}

impl FileSink {
    fn open(folder: &Path, plan: &Plan, disk: Consumer<Event>) -> Result<Self, String> {
        fs::create_dir_all(folder)
            .map_err(|e| format!("Cannot create {}: {e}", folder.display()))?;
        let mut sink = Self {
            path: folder.to_owned(),
            writer: None,
            disk,
            cursor: 0,
            total: 0,
            part_start: 0,
            pass_start: 0,
            pass: 0,
            part: Part::default(),
            map: plan.map,
            spec: plan.spec,
            limit: plan.limit,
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
            let status = match self.lengths.get(self.pass) {
                Some(&end) if self.cursor - self.pass_start == u64::from(end) => TakeStatus::Saved,
                _ if interrupted => TakeStatus::Partial,
                Some(_) => TakeStatus::Short,
                None => TakeStatus::Saved,
            };
            let saved = Saved {
                path: self.path.clone(),
                ticks: self.ticks.saturating_add(
                    self.map
                        .samples_to_ticks(Samples(self.part.offset as i64))
                        .0,
                ),
                frames,
                spec,
                pass: self.pass + 1,
                passes: self.lengths.len().max(1),
                status,
                part: std::mem::take(&mut self.part),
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
        for _ in 0..self.disk.slots() {
            match self.disk.pop() {
                Ok(Event::Audio(at, sample)) => {
                    self.fill_to(at)?;
                    self.frame(sample, false)?;
                }
                Ok(Event::Anchor {
                    before,
                    after,
                    capture_ns,
                }) => {
                    self.fill_to(before)?;
                    self.close(true)?;
                    self.cursor = after;
                    self.part.capture_ns = Some(capture_ns);
                }
                Err(_) => break,
            }
        }
        if self.checkpoint.elapsed() >= Duration::from_secs(1)
            && let Some(writer) = &mut self.writer
        {
            writer.flush().map_err(|e| e.to_string())?;
            self.checkpoint = Instant::now();
        }
        Ok(())
    }

    fn fill_to(&mut self, at: u64) -> Result<(), String> {
        if at < self.cursor {
            return Err("Out-of-order recording event".into());
        }
        while self.cursor < at {
            self.frame([0.; 2], true)?;
        }
        Ok(())
    }

    fn frame(&mut self, [left, right]: Frame, silence: bool) -> Result<(), String> {
        // Rotate on demand, including *inside* a filled range. Never create
        // an empty trailing file when Stop lands exactly on an edge.
        while let Some(&length) = self.lengths.get(self.pass) {
            let end = self.pass_start + u64::from(length);
            if self.cursor < end {
                break;
            }
            self.close(false)?;
            self.pass_start = end;
            self.pass += 1;
            if self.pass == self.lengths.len() {
                return Err("Pass limit reached".into());
            }
        }
        if self
            .writer
            .as_ref()
            .is_some_and(|w| w.duration() == self.limit)
        {
            self.close(false)?;
        }
        if self.writer.is_none() {
            self.part_start = self.cursor;
            self.part.offset = self.cursor - self.pass_start;
            let folder = self
                .path
                .parent()
                .ok_or("Missing take directory")?
                .to_owned();
            self.begin(&folder, self.spec)?;
        }
        let writer = self.writer.as_mut().ok_or("No take writer")?;
        if silence {
            let at = writer.duration();
            match self.part.silence.last_mut() {
                Some((first, n)) if *first + *n == at => *n += 1,
                _ => self.part.silence.push((at, 1)),
            }
        }
        writer.write_sample(left).map_err(|e| e.to_string())?;
        if self.spec.channels == 2 {
            writer.write_sample(right).map_err(|e| e.to_string())?;
        }
        self.cursor += 1;
        Ok(())
    }

    fn finish(
        mut self,
        mut fault: Option<String>,
        write: Result<(), String>,
    ) -> Result<Batch, String> {
        // Only after the input thread joins can the final length establish
        // a trailing overflow with no following audio event.
        if let Err(error) = write
            .and_then(|()| self.drain())
            .and_then(|()| self.fill_to(self.total.max(self.cursor)))
        {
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
        if self.files.iter().any(|s| {
            s.part.offset != 0 || s.part.capture_ns.is_some() || !s.part.silence.is_empty()
        }) {
            let path = self.files[0].path.with_extension("take.json");
            let entries: Vec<_> = self
                .files
                .iter()
                .map(|s| {
                    serde_json::json!({
                        "wav": s.path.file_name().and_then(|name| name.to_str()), "pass": s.pass, "tick": s.ticks,
                        "rate": s.spec.sample_rate, "frames": s.frames, "part": s.part
                    })
                })
                .collect();
            if let Err(e) = File::create_new(&path).and_then(|file| {
                serde_json::to_writer_pretty(&file, &entries).map_err(std::io::Error::other)?;
                file.sync_all()
            }) {
                let warning =
                    format!("Cannot save take positions: {e} · Review WAVs in Session Takes");
                fault = Some(match fault {
                    Some(reason) => format!("{reason} · {warning}"),
                    None => warning,
                });
            }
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
            u64::MAX
        } else {
            let mut previous = 0;
            for pass in 1..=window.passes {
                // Absolute endpoints match the click grid even at fractional BPM.
                let end = window.endpoint(map, pass);
                if end <= previous {
                    return Err("Choose a longer punch range closer to project start".into());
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
            map,
            limit: limit as u32,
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
