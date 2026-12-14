//! The real backend on cpal (ALSA on Linux, WASAPI on Windows) (R-IO-01).

use std::str::FromStr;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    BufferSize, ErrorKind, SampleFormat, SizedSample, StreamConfig, SupportedBufferSize,
    SupportedStreamConfigRange,
};

use crate::backend::{
    AudioBackend, BackendStream, DeviceInfo, DeviceState, STANDARD_RATES, StreamCallbacks,
    StreamFault, StreamRequest, channel_rank,
};
use crate::convert::{OutputSample, SampleFormatKind};
use crate::error::AudioIoError;
use crate::periods::{self, PeriodDiagnostic};
use crate::settings::StreamFormat;

const BUILD_TIMEOUT: Duration = Duration::from_secs(5);

/// [`AudioBackend`] on a cpal host: WASAPI on Windows, the platform default
/// elsewhere.
pub struct CpalBackend {
    host: cpal::Host,
}

impl CpalBackend {
    /// Opens the platform host fallibly (including ALSA initialization).
    ///
    /// # Errors
    /// [`AudioIoError::Backend`] if the host is unavailable.
    pub fn new() -> Result<Self, AudioIoError> {
        #[cfg(windows)]
        let host = cpal::host_from_id(cpal::HostId::Wasapi).map_err(map_err)?;
        #[cfg(target_os = "linux")]
        let host = cpal::host_from_id(cpal::HostId::Alsa).map_err(map_err)?;
        #[cfg(not(any(windows, target_os = "linux")))]
        let host = cpal::default_host();
        Ok(Self { host })
    }

    /// The host's display name (e.g. "WASAPI").
    #[must_use]
    pub fn host_name(&self) -> &'static str {
        self.host.id().name()
    }

    /// Opt-in, control-thread preflight. Uses the same endpoint resolution,
    /// sample format and buffer clamp as `open_output`, without starting a
    /// stream. Re-query after a device or configuration change.
    ///
    /// # Errors
    /// Returns an error if the endpoint or output configuration is unavailable.
    /// A failed WASAPI query is reported *inside* the diagnostic: CPAL can
    /// still play using its usual conversion and buffer fallback policy.
    pub fn output_periods(
        &self,
        request: &StreamRequest,
    ) -> Result<PeriodDiagnostic, AudioIoError> {
        let (_, selected) = self.prepare_output(request)?;
        Ok(periods::diagnose(request, selected))
    }

    fn prepare_output(
        &self,
        request: &StreamRequest,
    ) -> Result<(cpal::Device, StreamFormat), AudioIoError> {
        let dev = self
            .find_device(&request.device_id)
            .ok_or_else(|| AudioIoError::DeviceNotFound(request.device_id.clone()))?;
        let default = dev.default_output_config().map_err(map_err)?;
        let selected = select_output(request, default, usable_ranges(&dev))?;
        Ok((dev, selected))
    }

    fn find_device(&self, id: &str) -> Option<cpal::Device> {
        #[cfg(target_os = "linux")]
        if let Some(dev) = self.host.default_output_device()
            && dev.id().is_ok_and(|i| i.to_string() == id)
        {
            return Some(dev);
        }
        if let Ok(dev_id) = cpal::DeviceId::from_str(id)
            && let Some(d) = self.host.device_by_id(&dev_id)
        {
            return Some(d);
        }
        self.host
            .output_devices()
            .ok()?
            .find(|d| d.id().is_ok_and(|i| i.to_string() == id))
    }

    fn default_id(&self) -> Option<String> {
        self.host
            .default_output_device()
            .and_then(|d| d.id().ok())
            .map(|i| i.to_string())
    }

    fn outputs(&self) -> Result<Vec<cpal::Device>, AudioIoError> {
        let mut devices = self
            .host
            .output_devices()
            .map_err(map_err)?
            .collect::<Vec<_>>();
        // The virtual ALSA default can be usable without a PCM name hint.
        // cpal's device_by_id also searches only the enumerated devices.
        if cfg!(target_os = "linux")
            && let Some(default) = self.host.default_output_device()
            && let Ok(id) = default.id()
            && !devices.iter().any(|d| d.id().is_ok_and(|i| i == id))
        {
            devices.insert(0, default);
        }
        Ok(devices)
    }
}

fn map_err(e: cpal::Error) -> AudioIoError {
    let msg = e.to_string();
    match e.kind() {
        ErrorKind::DeviceBusy => AudioIoError::DeviceBusy(msg),
        ErrorKind::DeviceNotAvailable => AudioIoError::DeviceNotFound(msg),
        ErrorKind::UnsupportedConfig => AudioIoError::UnsupportedFormat(msg),
        _ => AudioIoError::Backend(msg),
    }
}

/// Maps cpal formats this crate can drive.
fn kind_of(f: SampleFormat) -> Option<SampleFormatKind> {
    Some(match f {
        SampleFormat::F32 => SampleFormatKind::F32,
        SampleFormat::F64 => SampleFormatKind::F64,
        SampleFormat::I8 => SampleFormatKind::I8,
        SampleFormat::I16 => SampleFormatKind::I16,
        SampleFormat::I24 => SampleFormatKind::I24,
        SampleFormat::I32 => SampleFormatKind::I32,
        SampleFormat::U8 => SampleFormatKind::U8,
        SampleFormat::U16 => SampleFormatKind::U16,
        SampleFormat::U32 => SampleFormatKind::U32,
        _ => return None,
    })
}

/// Maps a stream error to a fault (R-IO-02). Real-time denial is not fatal.
fn fault_of(e: &cpal::Error) -> Option<StreamFault> {
    match e.kind() {
        ErrorKind::Xrun => Some(StreamFault::Xrun),
        ErrorKind::DeviceNotAvailable => Some(StreamFault::DeviceNotAvailable),
        ErrorKind::StreamInvalidated | ErrorKind::DeviceChanged => Some(StreamFault::Invalidated),
        ErrorKind::RealtimeDenied => None,
        _ => Some(StreamFault::Other),
    }
}

fn usable_ranges(dev: &cpal::Device) -> Vec<SupportedStreamConfigRange> {
    dev.supported_output_configs()
        .map(|it| {
            it.filter(|r| kind_of(r.sample_format()).is_some())
                .collect()
        })
        .unwrap_or_default()
}

fn device_name(dev: &cpal::Device) -> String {
    dev.description()
        .map(|d| d.name().to_owned())
        .unwrap_or_else(|_| dev.to_string())
}

impl AudioBackend for CpalBackend {
    fn output_devices(&self) -> Result<Vec<DeviceInfo>, AudioIoError> {
        let default_id = self.default_id();
        let mut out = Vec::new();
        for dev in self.outputs()? {
            let Ok(id) = dev.id().map(|i| i.to_string()) else {
                continue;
            };
            let ranges = usable_ranges(&dev);
            let sample_rates = STANDARD_RATES
                .iter()
                .copied()
                .filter(|&r| ranges.iter().any(|c| c.contains_rate(r)))
                .collect();
            let buffer_range = ranges
                .iter()
                .filter_map(|r| match *r.buffer_size() {
                    SupportedBufferSize::Range { min, max } => Some((min, max)),
                    SupportedBufferSize::Unknown => None,
                })
                .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
            let default_cfg = dev.default_output_config().ok();
            out.push(DeviceInfo {
                is_default: default_id.as_deref() == Some(id.as_str()),
                name: device_name(&dev),
                id,
                sample_rates,
                default_rate: default_cfg.map_or(0, |c| c.sample_rate()),
                buffer_range,
                channels: default_cfg.map_or(0, |c| c.channels()),
            });
        }
        Ok(out)
    }

    fn device_states(&self) -> Result<Vec<DeviceState>, AudioIoError> {
        let default_id = self.default_id();
        let mut out = Vec::new();
        for dev in self.outputs()? {
            let Ok(id) = dev.id().map(|i| i.to_string()) else {
                continue;
            };
            out.push(DeviceState {
                is_default: default_id.as_deref() == Some(id.as_str()),
                name: device_name(&dev),
                // ALSA's default config is a capability heuristic, not a live
                // rate. Polling it would try to reopen every PCM (including
                // the busy one) twice a second. Re-negotiate on stream faults.
                current_rate: if cfg!(target_os = "linux") {
                    None
                } else {
                    dev.default_output_config().ok().map(|c| c.sample_rate())
                },
                id,
            });
        }
        Ok(out)
    }

    fn open_output(
        &self,
        request: &StreamRequest,
        callbacks: StreamCallbacks,
    ) -> Result<Box<dyn BackendStream>, AudioIoError> {
        let (dev, selected) = self.prepare_output(request)?;
        let kind = selected.sample_format;
        let config = StreamConfig {
            channels: selected.channels,
            sample_rate: selected.sample_rate,
            buffer_size: BufferSize::Fixed(selected.buffer_size),
        };
        let stream = match build_any(&dev, config, kind, callbacks.clone()) {
            Ok(s) => s,
            // Some devices refuse fixed sizes; fall back to the device default.
            Err(e) if e.kind() == ErrorKind::UnsupportedConfig => build_any(
                &dev,
                StreamConfig {
                    buffer_size: BufferSize::Default,
                    ..config
                },
                kind,
                callbacks,
            )
            .map_err(map_err)?,
            Err(e) => return Err(map_err(e)),
        };
        let buffer_size = stream.buffer_size().unwrap_or(selected.buffer_size);
        Ok(Box::new(CpalStream {
            stream,
            format: StreamFormat {
                buffer_size,
                ..selected
            },
        }))
    }
}

fn select_output(
    request: &StreamRequest,
    default: cpal::SupportedStreamConfig,
    ranges: Vec<SupportedStreamConfigRange>,
) -> Result<StreamFormat, AudioIoError> {
    let rate = request
        .sample_rate
        .filter(|&r| ranges.iter().any(|c| c.contains_rate(r)))
        .unwrap_or_else(|| default.sample_rate());
    let candidate = ranges
        .iter()
        .filter(|c| c.contains_rate(rate))
        .min_by_key(|c| {
            (
                channel_rank(c.channels()),
                kind_of(c.sample_format()).map_or(u8::MAX, SampleFormatKind::preference),
            )
        });
    let (channels, format, buf_range) = match candidate {
        Some(c) => (c.channels(), c.sample_format(), *c.buffer_size()),
        None => (
            default.channels(),
            default.sample_format(),
            *default.buffer_size(),
        ),
    };
    let sample_format = kind_of(format)
        .ok_or_else(|| AudioIoError::UnsupportedFormat(format!("sample format {format}")))?;
    let buffer_size = match buf_range {
        SupportedBufferSize::Range { min, max } => request.buffer_size.clamp(min, max),
        SupportedBufferSize::Unknown => request.buffer_size,
    };
    Ok(StreamFormat {
        sample_rate: rate,
        buffer_size,
        channels,
        sample_format,
    })
}

fn build_any(
    dev: &cpal::Device,
    config: StreamConfig,
    kind: SampleFormatKind,
    cb: StreamCallbacks,
) -> Result<cpal::Stream, cpal::Error> {
    match kind {
        SampleFormatKind::F32 => build::<f32>(dev, config, cb),
        SampleFormatKind::F64 => build::<f64>(dev, config, cb),
        SampleFormatKind::I8 => build::<i8>(dev, config, cb),
        SampleFormatKind::I16 => build::<i16>(dev, config, cb),
        SampleFormatKind::I24 => build::<cpal::I24>(dev, config, cb),
        SampleFormatKind::I32 => build::<i32>(dev, config, cb),
        SampleFormatKind::U8 => build::<u8>(dev, config, cb),
        SampleFormatKind::U16 => build::<u16>(dev, config, cb),
        SampleFormatKind::U32 => build::<u32>(dev, config, cb),
    }
}

fn build<T: SizedSample + OutputSample>(
    dev: &cpal::Device,
    config: StreamConfig,
    cb: StreamCallbacks,
) -> Result<cpal::Stream, cpal::Error> {
    let channels = usize::from(config.channels);
    let err_cb = cb.clone();
    dev.build_output_stream::<T, _, _>(
        config,
        move |data: &mut [T], _info: &cpal::OutputCallbackInfo| cb.render(data, channels),
        move |e: cpal::Error| {
            if let Some(f) = fault_of(&e) {
                err_cb.report(f);
            }
        },
        Some(BUILD_TIMEOUT),
    )
}

struct CpalStream {
    stream: cpal::Stream,
    format: StreamFormat,
}

impl BackendStream for CpalStream {
    fn format(&self) -> StreamFormat {
        self.format
    }

    fn play(&mut self) -> Result<(), AudioIoError> {
        self.stream.play().map_err(map_err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn period_preflight_and_open_select_the_same_clamped_candidate() {
        let default = cpal::SupportedStreamConfig::new(
            6,
            44_100,
            SupportedBufferSize::Unknown,
            SampleFormat::I16,
        );
        let request = StreamRequest {
            device_id: "fixture".into(),
            sample_rate: Some(48_000),
            buffer_size: 256,
        };
        let ranges = [
            (6, SampleFormat::F32),
            (2, SampleFormat::I16),
            (2, SampleFormat::F32),
        ]
        .into_iter()
        .map(|(channels, format)| {
            SupportedStreamConfigRange::new(
                channels,
                48_000,
                48_000,
                SupportedBufferSize::Range { min: 480, max: 480 },
                format,
            )
        })
        .collect();
        let selected = select_output(&request, default, ranges).unwrap();
        assert_eq!(
            selected,
            StreamFormat {
                sample_rate: 48_000,
                channels: 2,
                sample_format: SampleFormatKind::F32,
                buffer_size: 480,
            }
        );
        let fallback = select_output(&request, default, vec![]).unwrap();
        assert_eq!(
            fallback,
            StreamFormat {
                sample_rate: 44_100,
                channels: 6,
                sample_format: SampleFormatKind::I16,
                buffer_size: 256,
            }
        );
        #[cfg(not(windows))]
        assert_eq!(
            periods::diagnose(&request, fallback).shared,
            Err(periods::Unavailable::NotWasapi)
        );
    }
}
