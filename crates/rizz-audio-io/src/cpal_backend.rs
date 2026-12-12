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
        let dev = self
            .find_device(&request.device_id)
            .ok_or_else(|| AudioIoError::DeviceNotFound(request.device_id.clone()))?;
        let default_cfg = dev.default_output_config().map_err(map_err)?;
        let ranges = usable_ranges(&dev);
        let rate = request
            .sample_rate
            .filter(|&r| ranges.iter().any(|c| c.contains_rate(r)))
            .unwrap_or_else(|| default_cfg.sample_rate());
        let mut candidates: Vec<_> = ranges.iter().filter(|c| c.contains_rate(rate)).collect();
        candidates.sort_by_key(|c| {
            (
                channel_rank(c.channels()),
                kind_of(c.sample_format()).map_or(u8::MAX, SampleFormatKind::preference),
            )
        });
        let (channels, format, buf_range) = match candidates.first() {
            Some(c) => (c.channels(), c.sample_format(), *c.buffer_size()),
            None => (
                default_cfg.channels(),
                default_cfg.sample_format(),
                *default_cfg.buffer_size(),
            ),
        };
        let kind = kind_of(format)
            .ok_or_else(|| AudioIoError::UnsupportedFormat(format!("sample format {format}")))?;
        let fixed = match buf_range {
            SupportedBufferSize::Range { min, max } => request.buffer_size.clamp(min, max),
            SupportedBufferSize::Unknown => request.buffer_size,
        };
        let config = StreamConfig {
            channels,
            sample_rate: rate,
            buffer_size: BufferSize::Fixed(fixed),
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
        let buffer_size = stream.buffer_size().unwrap_or(fixed);
        Ok(Box::new(CpalStream {
            stream,
            format: StreamFormat {
                sample_rate: rate,
                buffer_size,
                channels,
                sample_format: kind,
            },
        }))
    }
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
