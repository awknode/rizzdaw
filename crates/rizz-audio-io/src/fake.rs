//! A scriptable fake backend for tests (R-IO-02/03 verification).
//!
//! The test keeps a clone of [`FakeBackend`] after handing one to
//! [`crate::AudioIo`], then adds/removes devices, changes the default device
//! or a device's rate, injects stream faults, and drives the "device
//! callback" with [`FakeBackend::render`].

use std::sync::{Arc, Mutex, MutexGuard};

use crate::backend::{
    AudioBackend, BackendStream, DeviceInfo, DeviceState, STANDARD_RATES, StreamCallbacks,
    StreamFault, StreamRequest,
};
use crate::convert::SampleFormatKind;
use crate::error::AudioIoError;
use crate::settings::StreamFormat;

/// A simulated output device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeDevice {
    /// Device id.
    pub id: String,
    /// Device name.
    pub name: String,
    /// Supported rates.
    pub rates: Vec<u32>,
    /// Current (native) rate; used when the requested rate is unsupported.
    pub current_rate: u32,
    /// Buffer size range `(min, max)`.
    pub buffer_range: (u32, u32),
    /// Channel count.
    pub channels: u16,
}

impl FakeDevice {
    /// A stereo device supporting 44.1 and 48 kHz, currently at 48 kHz,
    /// with buffers 32–4096.
    #[must_use]
    pub fn new(id: &str, name: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            rates: vec![44_100, 48_000],
            current_rate: 48_000,
            buffer_range: (32, 4096),
            channels: 2,
        }
    }
}

#[derive(Default)]
struct World {
    devices: Vec<FakeDevice>,
    default_id: Option<String>,
    fail_open: Option<AudioIoError>,
    fail_play: bool,
    fail_enumeration: bool,
    open_count: usize,
    next_stream: u64,
    active: Option<Active>,
}

struct Active {
    stream_id: u64,
    device_id: String,
    format: StreamFormat,
    playing: bool,
    callbacks: StreamCallbacks,
}

/// Fake [`AudioBackend`]; clones share the same simulated world.
#[derive(Clone, Default)]
pub struct FakeBackend {
    world: Arc<Mutex<World>>,
}

impl FakeBackend {
    /// An empty world with no devices.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn world(&self) -> MutexGuard<'_, World> {
        self.world
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Adds (plugs in) a device.
    pub fn add_device(&self, device: FakeDevice) {
        self.world().devices.push(device);
    }

    /// Removes (unplugs) a device. An open stream on it reports
    /// `DeviceNotAvailable`, as a real backend would.
    pub fn remove_device(&self, id: &str) {
        let cb = {
            let mut w = self.world();
            w.devices.retain(|d| d.id != id);
            if w.default_id.as_deref() == Some(id) {
                w.default_id = None;
            }
            w.active
                .as_ref()
                .filter(|a| a.device_id == id)
                .map(|a| a.callbacks.clone())
        };
        if let Some(cb) = cb {
            cb.report(StreamFault::DeviceNotAvailable);
        }
    }

    /// Removes a device silently (no error callback), so only polling can
    /// notice that it is gone.
    pub fn remove_device_silently(&self, id: &str) {
        let mut w = self.world();
        w.devices.retain(|d| d.id != id);
        if w.default_id.as_deref() == Some(id) {
            w.default_id = None;
        }
    }

    /// Sets the system default output device.
    pub fn set_default(&self, id: Option<&str>) {
        self.world().default_id = id.map(str::to_owned);
    }

    /// Changes a device's native rate (e.g. in the OS sound settings).
    pub fn set_device_rate(&self, id: &str, rate: u32) {
        let mut w = self.world();
        if let Some(d) = w.devices.iter_mut().find(|d| d.id == id) {
            d.current_rate = rate;
            if !d.rates.contains(&rate) {
                d.rates.push(rate);
                d.rates.sort_unstable();
            }
        }
    }

    /// Makes subsequent opens fail with `err` (`None` to succeed again).
    pub fn set_fail_open(&self, err: Option<AudioIoError>) {
        self.world().fail_open = err;
    }

    /// Fail at stream start, after negotiation and renderer preparation.
    pub fn set_fail_play(&self, fail: bool) {
        self.world().fail_play = fail;
    }

    /// Makes device enumeration fail.
    pub fn set_fail_enumeration(&self, fail: bool) {
        self.world().fail_enumeration = fail;
    }

    /// Delivers `fault` through the active stream's error callback.
    /// Returns false if no stream is open.
    pub fn inject_fault(&self, fault: StreamFault) -> bool {
        let cb = self.world().active.as_ref().map(|a| a.callbacks.clone());
        cb.map(|cb| cb.report(fault)).is_some()
    }

    /// Runs one device callback of `frames` frames (f32, device channels)
    /// and returns the interleaved output, or `None` if no stream is playing.
    #[must_use]
    pub fn render(&self, frames: usize) -> Option<Vec<f32>> {
        let (cb, channels) = {
            let w = self.world();
            let a = w.active.as_ref().filter(|a| a.playing)?;
            (a.callbacks.clone(), usize::from(a.format.channels))
        };
        let mut out = vec![0.0f32; frames * channels];
        cb.render(&mut out, channels);
        Some(out)
    }

    /// A clone of the open stream's callbacks, to drive the real-time
    /// callback path directly (e.g. under an allocation guard).
    #[must_use]
    pub fn callbacks(&self) -> Option<StreamCallbacks> {
        self.world().active.as_ref().map(|a| a.callbacks.clone())
    }

    /// The open stream's device id and format, if any.
    #[must_use]
    pub fn active_stream(&self) -> Option<(String, StreamFormat, bool)> {
        self.world()
            .active
            .as_ref()
            .map(|a| (a.device_id.clone(), a.format, a.playing))
    }

    /// Number of successful opens so far.
    #[must_use]
    pub fn open_count(&self) -> usize {
        self.world().open_count
    }
}

impl AudioBackend for FakeBackend {
    fn output_devices(&self) -> Result<Vec<DeviceInfo>, AudioIoError> {
        let w = self.world();
        if w.fail_enumeration {
            return Err(AudioIoError::Backend("fake enumeration failure".into()));
        }
        Ok(w.devices
            .iter()
            .map(|d| DeviceInfo {
                id: d.id.clone(),
                name: d.name.clone(),
                is_default: w.default_id.as_deref() == Some(d.id.as_str()),
                sample_rates: STANDARD_RATES
                    .iter()
                    .copied()
                    .filter(|r| d.rates.contains(r))
                    .collect(),
                default_rate: d.current_rate,
                buffer_range: Some(d.buffer_range),
                channels: d.channels,
            })
            .collect())
    }

    fn device_states(&self) -> Result<Vec<DeviceState>, AudioIoError> {
        let w = self.world();
        if w.fail_enumeration {
            return Err(AudioIoError::Backend("fake enumeration failure".into()));
        }
        Ok(w.devices
            .iter()
            .map(|d| DeviceState {
                id: d.id.clone(),
                name: d.name.clone(),
                is_default: w.default_id.as_deref() == Some(d.id.as_str()),
                current_rate: Some(d.current_rate),
            })
            .collect())
    }

    fn open_output(
        &self,
        request: &StreamRequest,
        callbacks: StreamCallbacks,
    ) -> Result<Box<dyn BackendStream>, AudioIoError> {
        let mut w = self.world();
        if let Some(e) = w.fail_open.clone() {
            return Err(e);
        }
        let dev = w
            .devices
            .iter()
            .find(|d| d.id == request.device_id)
            .cloned()
            .ok_or_else(|| AudioIoError::DeviceNotFound(request.device_id.clone()))?;
        let sample_rate = request
            .sample_rate
            .filter(|r| dev.rates.contains(r))
            .unwrap_or(dev.current_rate);
        let format = StreamFormat {
            sample_rate,
            buffer_size: request
                .buffer_size
                .clamp(dev.buffer_range.0, dev.buffer_range.1),
            channels: dev.channels,
            sample_format: SampleFormatKind::F32,
        };
        w.next_stream += 1;
        w.open_count += 1;
        let stream_id = w.next_stream;
        w.active = Some(Active {
            stream_id,
            device_id: dev.id,
            format,
            playing: false,
            callbacks,
        });
        Ok(Box::new(FakeStream {
            world: Arc::clone(&self.world),
            stream_id,
            format,
        }))
    }
}

struct FakeStream {
    world: Arc<Mutex<World>>,
    stream_id: u64,
    format: StreamFormat,
}

impl FakeStream {
    fn world(&self) -> MutexGuard<'_, World> {
        self.world
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl BackendStream for FakeStream {
    fn format(&self) -> StreamFormat {
        self.format
    }

    fn play(&mut self) -> Result<(), AudioIoError> {
        let id = self.stream_id;
        let mut world = self.world();
        if world.fail_play {
            return Err(AudioIoError::Backend("fake start failure".into()));
        }
        if let Some(a) = world.active.as_mut().filter(|a| a.stream_id == id) {
            a.playing = true;
        }
        Ok(())
    }
}

impl Drop for FakeStream {
    fn drop(&mut self) {
        let id = self.stream_id;
        let mut w = self.world();
        if w.active.as_ref().is_some_and(|a| a.stream_id == id) {
            w.active = None;
        }
    }
}
