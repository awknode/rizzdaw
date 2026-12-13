//! CPAL boundary shared by input, monitor and preview.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, ErrorKind, FromSample, SizedSample, SupportedStreamConfig};
use rtrb::{Consumer, RingBuffer};

use super::Frame;

pub(super) fn host() -> Result<cpal::Host, String> {
    #[cfg(target_os = "linux")]
    return cpal::host_from_id(cpal::HostId::Alsa).map_err(|e| e.to_string());
    #[cfg(windows)]
    return cpal::host_from_id(cpal::HostId::Wasapi).map_err(|e| e.to_string());
    #[cfg(not(any(target_os = "linux", windows)))]
    Ok(cpal::default_host())
}

pub(super) fn output() -> Result<(Device, SupportedStreamConfig), String> {
    let device = host()?
        .default_output_device()
        .ok_or("No default audio output")?;
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    validate(&config)?;
    Ok((device, config))
}

pub(super) fn validate(config: &SupportedStreamConfig) -> Result<(), String> {
    if !(8000..=384000).contains(&config.sample_rate()) || config.channels() == 0 {
        return Err("Unsupported device rate or channel count".into());
    }
    Ok(())
}

pub(super) const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

pub(super) struct Diagnostic {
    pub error: cpal::Error,
    pub fatal: bool,
}

// CPAL owns the callback closures. Retain the error consumer until *after*
// the stream is closed. Even on an error path CPAL may pass us an owned String.
pub(super) struct Stream {
    pub stream: cpal::Stream,
    pub errors: Consumer<Diagnostic>,
    pub failed: Arc<AtomicBool>,
}

// A stalled disk write or a closed preview window must not keep a faulted
// stream alive. Only the supervisor owns CPAL after a successful play.
pub(super) struct Playing {
    pub failed: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    supervisor: Option<JoinHandle<Option<String>>>,
}

impl Playing {
    pub fn fault(&mut self) -> Option<String> {
        let worker = self.supervisor.as_ref()?;
        if !self.failed.load(Relaxed) && !worker.is_finished() {
            return None;
        }
        let result = self.supervisor.take()?.join().ok().flatten();
        Some(result.unwrap_or_else(|| "Audio stream interrupted".into()))
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        if let Some(worker) = self.supervisor.take() {
            self.stop.store(true, Relaxed);
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}

impl Stream {
    pub fn play(mut self) -> Result<Playing, String> {
        self.stream.play().map_err(|e| e.to_string())?;
        let failed = self.failed.clone();
        let stop = Arc::new(AtomicBool::default());
        let shutdown = stop.clone();
        let worker = thread::Builder::new()
            .name("audio-supervisor".into())
            .spawn(move || {
                while !shutdown.load(Relaxed) {
                    if let Some(error) = self.fault() {
                        return Some(error);
                    }
                    thread::park_timeout(Duration::from_millis(5));
                }
                None
            })
            .map_err(|e| e.to_string())?;
        Ok(Playing {
            failed,
            stop,
            supervisor: Some(worker),
        })
    }

    pub fn fault(&mut self) -> Option<String> {
        for _ in 0..self.errors.slots() {
            if let Ok(report) = self.errors.pop()
                && report.fatal
            {
                return Some(report.error.to_string());
            }
        }
        self.failed
            .load(Relaxed)
            .then(|| "Audio stream interrupted".into())
    }
}

pub(super) fn errors(
    failed: Arc<AtomicBool>,
    output_xruns: Option<Arc<AtomicU64>>,
) -> (
    impl FnMut(cpal::Error) + Send + 'static,
    Consumer<Diagnostic>,
) {
    let (mut tx, rx) = RingBuffer::new(1024);
    let report = move |error: cpal::Error| {
        // CPAL can re-prime playback after an underrun. Only the optional
        // monitor opts in: lost *input* samples must always end the take.
        let fatal = match (error.kind(), &output_xruns) {
            (ErrorKind::RealtimeDenied, _) => false,
            (ErrorKind::Xrun, Some(total)) => {
                total.fetch_add(1, Relaxed);
                false
            }
            _ => true,
        };
        if fatal {
            failed.store(true, Relaxed);
        }
        if tx.push(Diagnostic { error, fatal }).is_err() {
            // CPAL's separate error callback transfers ownership. Under a
            // pathological storm shed excess diagnostics here rather than
            // leak, spin or block. This may free an owned error string ONLY
            // on that exceptional error path, never in data callbacks.
            failed.store(true, Relaxed);
        }
    };
    (report, rx)
}

pub(super) trait Source: Send + 'static {
    fn next(&mut self) -> Frame;
    fn publish(&mut self) {}
    fn output_xruns(&self) -> Option<Arc<AtomicU64>> {
        None
    }
}

pub(super) fn finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

fn sample<T: SizedSample + FromSample<f32>>(value: f32) -> T {
    // dasp's packed I24 conversion assumes strictly less than +1.
    let limit = if T::FORMAT.is_float() {
        1.0
    } else {
        1.0f32.next_down()
    };
    T::from_sample_(finite(value).clamp(-1.0, limit))
}

pub(super) fn render<T: SizedSample + FromSample<f32>>(
    source: &mut impl Source,
    data: &mut [T],
    channels: usize,
) {
    data.fill(T::EQUILIBRIUM);
    for frame in data.chunks_exact_mut(channels.max(1)) {
        let [left, right] = source.next();
        match frame {
            [l, r, ..] => {
                *l = sample(left);
                *r = sample(right);
            }
            [mono] => *mono = sample(0.5 * finite(left) + 0.5 * finite(right)),
            [] => {}
        }
    }
    source.publish();
}

// Dispatch once at setup; no dynamic sample typing in the data callbacks.
macro_rules! build {
    ($device:expr, $cfg:expr, $build:ident, $state:expr) => {
        match $cfg.sample_format() {
            cpal::SampleFormat::F32 => $build::<f32>($device, $cfg.config(), $state),
            cpal::SampleFormat::F64 => $build::<f64>($device, $cfg.config(), $state),
            cpal::SampleFormat::I16 => $build::<i16>($device, $cfg.config(), $state),
            cpal::SampleFormat::U16 => $build::<u16>($device, $cfg.config(), $state),
            cpal::SampleFormat::I24 => $build::<cpal::I24>($device, $cfg.config(), $state),
            cpal::SampleFormat::I32 => $build::<i32>($device, $cfg.config(), $state),
            other => Err(format!("Unsupported audio format: {other}")),
        }
    };
}
pub(super) use build;

pub(super) fn speaker(
    device: &Device,
    config: SupportedStreamConfig,
    source: impl Source,
) -> Result<Stream, String> {
    build!(device, config, playback, source)
}

fn playback<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: cpal::StreamConfig,
    mut source: impl Source,
) -> Result<Stream, String> {
    let failed = Arc::new(AtomicBool::new(false));
    let (report, errors) = errors(failed.clone(), source.output_xruns());
    let channels = usize::from(config.channels);
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [T], _| render(&mut source, data, channels),
            report,
            TIMEOUT,
        )
        .map_err(|e| e.to_string())?;
    Ok(Stream {
        stream,
        errors,
        failed,
    })
}
