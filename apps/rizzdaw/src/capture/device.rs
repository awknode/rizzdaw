//! CPAL boundary shared by input, monitor and preview.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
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

// CPAL owns the callback closures. Retain the error consumer until *after*
// the stream is closed. Even on an error path CPAL may pass us an owned String.
pub(super) struct Stream {
    pub stream: cpal::Stream,
    pub errors: Consumer<cpal::Error>,
    pub failed: Arc<AtomicBool>,
}

impl Stream {
    pub fn play(&self) -> Result<(), String> {
        self.stream.play().map_err(|e| e.to_string())
    }

    pub fn fault(&mut self) -> Option<String> {
        for _ in 0..self.errors.slots() {
            if let Ok(error) = self.errors.pop()
                && error.kind() != ErrorKind::RealtimeDenied
            {
                return Some(error.to_string());
            }
        }
        self.failed
            .load(Relaxed)
            .then(|| "Audio stream interrupted".into())
    }
}

pub(super) fn errors(
    failed: Arc<AtomicBool>,
) -> (
    impl FnMut(cpal::Error) + Send + 'static,
    Consumer<cpal::Error>,
) {
    let (mut tx, rx) = RingBuffer::new(256);
    let report = move |error: cpal::Error| {
        if error.kind() != ErrorKind::RealtimeDenied {
            failed.store(true, Relaxed);
        }
        if let Err(full) = tx.push(error) {
            // Pathological backend storm before teardown. Never free the
            // backend's strings here, even if the retirement queue filled.
            failed.store(true, Relaxed);
            std::mem::forget(full);
        }
    };
    (report, rx)
}

pub(super) trait Source: Send + 'static {
    fn next(&mut self) -> Frame;
    fn publish(&mut self) {}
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
    let (report, errors) = errors(failed.clone());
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
