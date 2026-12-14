//! The device controller and its state machine Running / Lost / Null
//! (R-IO-01..03).
//!
//! # States
//! - [`IoState::Running`]: a device stream is open and drives the renderer.
//! - [`IoState::Lost`]: the device failed, disappeared, or the followed
//!   default device changed. The stream is closed and the [`NullDriver`]
//!   keeps the renderer running; with `auto_reconnect` the controller
//!   reopens the device when it is available again (R-IO-02).
//! - [`IoState::Null`]: no device by choice (`--null-audio`, or after
//!   [`AudioIo::close`]); the [`NullDriver`] runs.
//!
//! # Transitions (all performed in [`AudioIo::poll`] or an API call, on the
//! caller's non-real-time thread, so streams are never closed on the audio
//! thread)
//!
//! | From | Trigger | To | Event |
//! |---|---|---|---|
//! | Null/Lost/Running | [`AudioIo::open`] succeeds | Running | `RateChanged` if the rate changed |
//! | Null/Lost/Running | [`AudioIo::open`] fails | Lost (`OpenFailed`) | — (error returned) |
//! | Running | stream reports `DeviceNotAvailable`, or the device is no longer listed | Lost (`Disappeared`) | `DeviceLost` |
//! | Running | stream reports `Invalidated`/`Other` and reopening fails, or enumeration fails after a fault | Lost (`Failed`) | `DeviceLost` |
//! | Running | stream reports `Invalidated`/`Other` and reopening succeeds | Running | `RateChanged` if the rate changed |
//! | Running (following default) | the system default device changes | Lost (`DefaultChanged`) | `DeviceChanged` |
//! | Running | the device's native rate changes | Running (reopened) | `RateChanged` if the stream rate changed (R-IO-03) |
//! | Lost | target device available (auto or [`AudioIo::reconnect`]) | Running | `RateChanged` if needed, then `Restored` |
//! | Running/Lost | [`AudioIo::close`] | Null | — |
//!
//! Xruns do not change state; they increment `EngineStatus::xrun_count`
//! on the audio thread (R-RT-04).
//!
//! On `DeviceLost`/`DeviceChanged` the app stops the transport and shows the
//! "Audio device lost — Reconnect / Choose device" banner; on `RateChanged`
//! it re-resamples media, recompiles the plan, and reactivates plugins while
//! keeping the position in ticks (R-IO-02/03). The renderer has already been
//! re-prepared at the new rate when `RateChanged` is delivered.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use rizz_core::engine_api::EngineStatus;

use crate::backend::{
    AudioBackend, BackendStream, DeviceInfo, DeviceState, StreamCallbacks, StreamFault,
    StreamRequest, StreamSignals,
};
use crate::bridge::RenderSlot;
use crate::cpal_backend::CpalBackend;
use crate::error::AudioIoError;
use crate::null::NullDriver;
use crate::renderer::AudioRenderer;
use crate::settings::{AudioSettings, DEFAULT_BUFFER, DEFAULT_RATE, StreamFormat};

/// Why the device was lost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LostReason {
    /// The device was unplugged or is no longer listed.
    Disappeared,
    /// The stream failed and could not be rebuilt (backend message).
    Failed(String),
    /// The followed system default device changed.
    DefaultChanged,
    /// Opening the selected device failed (backend message).
    OpenFailed(String),
}

/// The controller state (R-IO-02).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IoState {
    /// A device stream is running.
    Running {
        /// Device id.
        device_id: String,
        /// Device name.
        device_name: String,
        /// Actual stream format.
        format: StreamFormat,
    },
    /// The device is unavailable; the Null driver runs meanwhile.
    Lost {
        /// The lost device's id, if known.
        device_id: Option<String>,
        /// The lost device's name, if known.
        device_name: Option<String>,
        /// Why it was lost.
        reason: LostReason,
    },
    /// No device by choice; the Null driver runs ("Null audio device").
    Null,
}

/// Notifications for the app, read with [`AudioIo::try_event`] or the
/// receiver from [`AudioIo::events`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioEvent {
    /// The running device failed or disappeared (R-IO-02).
    DeviceLost {
        /// Device id.
        device_id: String,
        /// Device name.
        device_name: String,
        /// Why.
        reason: LostReason,
    },
    /// The followed system default device changed (R-IO-02).
    DeviceChanged {
        /// Previous device id.
        from: Option<String>,
        /// New default device id (`None` if there is no default now).
        to: Option<String>,
    },
    /// The engine sample rate changed; the renderer is already prepared at
    /// `new` (R-IO-03).
    RateChanged {
        /// Previous rate in Hz.
        old: u32,
        /// New rate in Hz.
        new: u32,
    },
    /// A device is running again after a loss.
    Restored {
        /// Device id.
        device_id: String,
        /// Device name.
        device_name: String,
        /// Actual stream format.
        format: StreamFormat,
    },
}

/// Controller policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioIoConfig {
    /// Minimum time between device checks in [`AudioIo::poll`] (device
    /// enumeration is not free). Faults reported by the stream are handled
    /// on the next poll regardless.
    pub monitor_interval: Duration,
    /// In `Lost`, reopen the target device automatically once available.
    pub auto_reconnect: bool,
    /// Null driver rate when no device has run yet.
    pub null_sample_rate: u32,
    /// Null driver block size when no device has run yet.
    pub null_block: u32,
}

impl Default for AudioIoConfig {
    fn default() -> Self {
        Self {
            monitor_interval: Duration::from_millis(500),
            auto_reconnect: true,
            null_sample_rate: DEFAULT_RATE,
            null_block: DEFAULT_BUFFER,
        }
    }
}

/// The audio device controller (R-IO-01..03). Owned by the app; call
/// [`AudioIo::poll`] regularly (e.g. every UI frame) from a non-real-time
/// thread.
pub struct AudioIo {
    // Field order matters for drop: the stream closes before the null driver
    // and the slot go away.
    stream: Option<Box<dyn BackendStream>>,
    null: Option<NullDriver>,
    backend: Box<dyn AudioBackend>,
    slot: Arc<RenderSlot>,
    status: Arc<EngineStatus>,
    config: AudioIoConfig,
    settings: AudioSettings,
    state: IoState,
    /// Native rate of the running device when it was opened.
    opened_device_rate: Option<u32>,
    /// `(rate, block)` of the last running format; used by the Null driver.
    last_format: (u32, u32),
    signals: Option<Arc<StreamSignals>>,
    event_tx: Sender<AudioEvent>,
    event_rx: Receiver<AudioEvent>,
    last_check: Option<Instant>,
}

impl Drop for AudioIo {
    fn drop(&mut self) {
        self.close_stream();
    }
}

impl AudioIo {
    /// Install instrumentation between callbacks. A busy bridge must be retried
    /// by the caller; allocate a fresh probe before attempting installation.
    /// A previously installed probe cannot be reused. Reopening even at the
    /// same rate interrupts the measurement; the next driver needs a new one.
    pub fn try_measure(&self, timing: Arc<crate::CallbackTiming>) -> bool {
        self.try_measure_with_baseline(timing, || ()).is_some()
    }

    /// On the control thread, take the baseline while the render slot is still
    /// held. Only read atomics here. Backend events race independently: their
    /// boundary is the baseline counter load, not a particular engine call.
    pub fn try_measure_with_baseline<T>(
        &self,
        timing: Arc<crate::CallbackTiming>,
        baseline: impl FnOnce() -> T,
    ) -> Option<T> {
        let signals = self
            .signals
            .as_ref()
            .or_else(|| self.null.as_ref().map(|n| &n.signals))?;
        self.slot
            .try_with(|b| {
                if !timing.bind(
                    b.generation,
                    b.sample_rate(),
                    self.null.is_some(),
                    signals.clone(),
                ) {
                    return None;
                }
                if let Some(old) = b.timing.replace(timing) {
                    old.interrupt();
                }
                Some(baseline())
            })
            .flatten()
    }

    /// Creates a controller in the `Null` state with the Null driver
    /// running. Call [`AudioIo::open`] to start a device.
    #[must_use]
    pub fn new(
        backend: Box<dyn AudioBackend>,
        renderer: Box<dyn AudioRenderer>,
        status: Arc<EngineStatus>,
        config: AudioIoConfig,
    ) -> Self {
        let (event_tx, event_rx) = crossbeam_channel::unbounded();
        let mut io = Self {
            stream: None,
            null: None,
            backend,
            slot: Arc::new(RenderSlot::new(renderer)),
            status,
            config,
            settings: AudioSettings::default(),
            state: IoState::Null,
            opened_device_rate: None,
            last_format: (config.null_sample_rate, config.null_block),
            signals: None,
            event_tx,
            event_rx,
            last_check: None,
        };
        io.ensure_null();
        io
    }

    /// Creates a controller on the platform's cpal host (WASAPI on Windows).
    ///
    /// # Errors
    /// [`AudioIoError::Backend`] if the host is unavailable.
    pub fn with_cpal(
        renderer: Box<dyn AudioRenderer>,
        status: Arc<EngineStatus>,
        config: AudioIoConfig,
    ) -> Result<Self, AudioIoError> {
        Ok(Self::new(
            Box::new(CpalBackend::new()?),
            renderer,
            status,
            config,
        ))
    }

    /// The current state.
    #[must_use]
    pub fn state(&self) -> &IoState {
        &self.state
    }

    /// The settings last passed to [`AudioIo::open`].
    #[must_use]
    pub fn settings(&self) -> &AudioSettings {
        &self.settings
    }

    /// The running stream's actual format, if a device is running.
    #[must_use]
    pub fn format(&self) -> Option<StreamFormat> {
        match &self.state {
            IoState::Running { format, .. } => Some(*format),
            _ => None,
        }
    }

    /// Lists output devices for the settings UI (R-IO-01).
    ///
    /// # Errors
    /// The backend error if enumeration fails.
    pub fn output_devices(&self) -> Result<Vec<DeviceInfo>, AudioIoError> {
        self.backend.output_devices()
    }

    /// A receiver for [`AudioEvent`]s (clone it into the app's event loop).
    #[must_use]
    pub fn events(&self) -> Receiver<AudioEvent> {
        self.event_rx.clone()
    }

    /// Takes the next pending event, if any.
    #[must_use]
    pub fn try_event(&self) -> Option<AudioEvent> {
        self.event_rx.try_recv().ok()
    }

    /// Opens the device described by `settings` (closing any current
    /// stream) and returns the actual format (R-IO-01).
    ///
    /// # Errors
    /// If no matching device exists or it cannot be opened; the controller
    /// is then `Lost` (`OpenFailed`) with the Null driver running, and
    /// reconnects automatically if `auto_reconnect` is set.
    pub fn open(&mut self, settings: AudioSettings) -> Result<StreamFormat, AudioIoError> {
        self.settings = settings;
        self.close_stream();
        self.ensure_null();
        let snapshot = match self.backend.device_states() {
            Ok(s) => s,
            Err(e) => {
                self.enter_lost(None, None, LostReason::OpenFailed(e.to_string()));
                return Err(e);
            }
        };
        let Some(target) = self.resolve_target(&snapshot) else {
            let err = match &self.settings.device_id {
                Some(id) => AudioIoError::DeviceNotFound(id.clone()),
                None => match &self.settings.device_name {
                    Some(n) => AudioIoError::DeviceNotFound(n.clone()),
                    None => AudioIoError::NoDevice,
                },
            };
            let (id, name) = (
                self.settings.device_id.clone(),
                self.settings.device_name.clone(),
            );
            self.enter_lost(id, name, LostReason::OpenFailed(err.to_string()));
            return Err(err);
        };
        match self.open_target(&target) {
            Ok(fmt) => Ok(fmt),
            Err(e) => {
                self.enter_lost(
                    Some(target.id),
                    Some(target.name),
                    LostReason::OpenFailed(e.to_string()),
                );
                Err(e)
            }
        }
    }

    /// Explicitly retries the target device from `Lost` or `Null` (the
    /// banner's "Reconnect"). Emits `Restored` on success from `Lost`.
    ///
    /// # Errors
    /// If the device is still unavailable; the state is unchanged.
    pub fn reconnect(&mut self) -> Result<StreamFormat, AudioIoError> {
        if let IoState::Running { format, .. } = &self.state {
            return Ok(*format);
        }
        let snapshot = self.backend.device_states()?;
        let target = self
            .resolve_target(&snapshot)
            .ok_or(AudioIoError::NoDevice)?;
        self.restore_to(&target)
    }

    /// Closes the device stream and switches to the Null driver (`Null`).
    pub fn close(&mut self) {
        self.close_stream();
        self.ensure_null();
        self.state = IoState::Null;
    }

    /// Force a non-RT prepare at the current format after a rendering fault,
    /// even if the device has not changed. The renderer can retire its engine
    /// here, with exclusive access. Returns false (retry next UI poll) if a
    /// callback owns the slot. Never wait for a callback to return.
    #[must_use]
    pub fn try_reprepare(&mut self) -> bool {
        self.slot
            .try_with(|bridge| {
                bridge.next_generation();
                bridge.prepare(bridge.sample_rate(), bridge.max_block());
                // Acknowledge the old backend fault before releasing the slot;
                // a fault from the next invocation must stay observable.
                self.status.set_fault_reset(false);
            })
            .is_some()
    }

    /// Handles stream faults and checks the device list (at most every
    /// `monitor_interval`), performing the state transitions in the module
    /// docs. Call regularly from a non-real-time thread.
    pub fn poll(&mut self) {
        let mut fatal = None;
        if let (Some(signals), IoState::Running { format, .. }) = (&self.signals, &mut self.state) {
            fatal = signals.take_fault();
            let frames = signals.frames();
            if frames != 0 && frames != format.buffer_size {
                format.buffer_size = frames;
                self.status.set_stream_format(format.sample_rate, frames);
            }
        }
        let due = self
            .last_check
            .is_none_or(|t| t.elapsed() >= self.config.monitor_interval);
        match self.state {
            IoState::Running { .. } if fatal.is_some() || due => {
                self.last_check = Some(Instant::now());
                self.check_running(fatal);
            }
            IoState::Lost { .. } if due && self.config.auto_reconnect => {
                self.last_check = Some(Instant::now());
                if let Ok(snapshot) = self.backend.device_states()
                    && let Some(target) = self.resolve_target(&snapshot)
                {
                    let _ = self.restore_to(&target);
                }
            }
            _ => {}
        }
    }

    fn check_running(&mut self, fatal: Option<StreamFault>) {
        let IoState::Running {
            device_id,
            device_name,
            ..
        } = self.state.clone()
        else {
            return;
        };
        let snapshot = match self.backend.device_states() {
            Ok(s) => s,
            Err(e) => {
                if fatal.is_some() {
                    self.lose(device_id, device_name, LostReason::Failed(e.to_string()));
                }
                return;
            }
        };
        let Some(dev) = snapshot.iter().find(|d| d.id == device_id).cloned() else {
            self.lose(device_id, device_name, LostReason::Disappeared);
            return;
        };
        if self.settings.follows_default() {
            let default = snapshot.iter().find(|d| d.is_default).map(|d| d.id.clone());
            if default.as_deref() != Some(device_id.as_str()) {
                self.close_stream();
                self.ensure_null();
                self.state = IoState::Lost {
                    device_id: Some(device_id.clone()),
                    device_name: Some(device_name),
                    reason: LostReason::DefaultChanged,
                };
                self.emit(AudioEvent::DeviceChanged {
                    from: Some(device_id),
                    to: default,
                });
                return;
            }
        }
        match fatal {
            Some(StreamFault::DeviceNotAvailable) => {
                self.lose(device_id, device_name, LostReason::Disappeared);
            }
            Some(_) => self.restart(&dev),
            None => {
                if dev.current_rate.is_some() && dev.current_rate != self.opened_device_rate {
                    self.restart(&dev);
                }
            }
        }
    }

    /// Closes and reopens the running device (rate change or invalidation).
    fn restart(&mut self, dev: &DeviceState) {
        self.close_stream();
        if let Err(e) = self.open_target(dev) {
            self.lose(
                dev.id.clone(),
                dev.name.clone(),
                LostReason::Failed(e.to_string()),
            );
        }
    }

    fn restore_to(&mut self, target: &DeviceState) -> Result<StreamFormat, AudioIoError> {
        let was_lost = matches!(self.state, IoState::Lost { .. });
        let fmt = self.open_target(target)?;
        if was_lost {
            self.emit(AudioEvent::Restored {
                device_id: target.id.clone(),
                device_name: target.name.clone(),
                format: fmt,
            });
        }
        Ok(fmt)
    }

    /// Finds the device the settings point at: by id, then by name, then
    /// (only when following the default) the system default.
    fn resolve_target(&self, snapshot: &[DeviceState]) -> Option<DeviceState> {
        if let Some(id) = &self.settings.device_id
            && let Some(d) = snapshot.iter().find(|d| &d.id == id)
        {
            return Some(d.clone());
        }
        if let Some(name) = &self.settings.device_name
            && let Some(d) = snapshot.iter().find(|d| &d.name == name)
        {
            return Some(d.clone());
        }
        if self.settings.follows_default() {
            return snapshot.iter().find(|d| d.is_default).cloned();
        }
        None
    }

    /// Builds the stream, swaps the Null driver out, prepares the renderer,
    /// and starts playback. On failure the Null driver keeps (or resumes)
    /// running and the state is unchanged.
    fn open_target(&mut self, dev: &DeviceState) -> Result<StreamFormat, AudioIoError> {
        let signals = Arc::new(StreamSignals::default());
        let callbacks = StreamCallbacks::new(
            Arc::clone(&self.slot),
            Arc::clone(&self.status),
            Arc::clone(&signals),
        );
        let request = StreamRequest {
            device_id: dev.id.clone(),
            sample_rate: self.settings.sample_rate,
            buffer_size: self.settings.requested_buffer(),
        };
        let mut stream = self.backend.open_output(&request, callbacks)?;
        let fmt = stream.format();
        // Match EngineConfig's supported range. Check what was negotiated,
        // not just the preference: a rejected rate cannot be allowed to run
        // the existing engine against a different clock, including on retry.
        if !(3..=768_000).contains(&fmt.sample_rate) || fmt.buffer_size > 1 << 20 {
            return Err(AudioIoError::UnsupportedFormat(format!(
                "{} Hz, {} frames; choose another audio format or output device",
                fmt.sample_rate, fmt.buffer_size
            )));
        }
        if let Some(null) = self.null.take() {
            null.stop();
        }
        let max_block = fmt.buffer_size.max(request.buffer_size).max(1);
        let old_rate = self.prepare_renderer(fmt.sample_rate, max_block);
        // Attempts start inert, including unsupported formats and open errors.
        signals.active.store(true, Ordering::Release);
        if let Err(e) = stream.play() {
            signals.active.store(false, Ordering::Release);
            drop(stream);
            // A failed play after a rate change must not leave a 44.1 kHz
            // renderer on a 48 kHz null clock, or announce a phantom change.
            self.prepare_renderer(self.last_format.0, self.last_format.1);
            self.ensure_null();
            return Err(e);
        }
        if old_rate != 0 && old_rate != fmt.sample_rate {
            self.emit(AudioEvent::RateChanged {
                old: old_rate,
                new: fmt.sample_rate,
            });
        }
        self.status
            .set_stream_format(fmt.sample_rate, fmt.buffer_size);
        self.stream = Some(stream);
        self.signals = Some(signals);
        self.opened_device_rate = dev.current_rate;
        self.last_format = (fmt.sample_rate, fmt.buffer_size.max(1));
        self.state = IoState::Running {
            device_id: dev.id.clone(),
            device_name: dev.name.clone(),
            format: fmt,
        };
        Ok(fmt)
    }

    /// Re-prepare exclusively and return the previously prepared rate. Only
    /// announce a rate change after the device has started (R-IO-03).
    fn prepare_renderer(&mut self, rate: u32, block: u32) -> u32 {
        let block = block as usize;
        self.slot.with_exclusive(|b| {
            b.next_generation();
            let old = b.sample_rate();
            if (old, b.max_block()) != (rate, block) {
                b.prepare(rate, block);
            }
            old
        })
    }

    fn ensure_null(&mut self) {
        if self.null.is_some() {
            return;
        }
        let (rate, block) = self.last_format;
        self.slot.with_exclusive(|b| {
            b.next_generation();
            if b.sample_rate() == 0 {
                b.prepare(rate, block as usize);
            }
        });
        self.null = Some(NullDriver::start(
            Arc::clone(&self.slot),
            Arc::clone(&self.status),
            rate,
            block,
        ));
    }

    /// Drops the stream on this (non-real-time) thread and invalidates its
    /// pending faults (R-IO-02).
    fn close_stream(&mut self) {
        if let Some(signals) = self.signals.take() {
            signals.active.store(false, Ordering::Release);
        }
        if let Some(stream) = self.stream.take() {
            drop(stream);
        }
        self.opened_device_rate = None;
    }

    fn enter_lost(&mut self, id: Option<String>, name: Option<String>, reason: LostReason) {
        self.close_stream();
        self.ensure_null();
        self.state = IoState::Lost {
            device_id: id,
            device_name: name,
            reason,
        };
    }

    fn lose(&mut self, id: String, name: String, reason: LostReason) {
        self.enter_lost(Some(id.clone()), Some(name.clone()), reason.clone());
        self.emit(AudioEvent::DeviceLost {
            device_id: id,
            device_name: name,
            reason,
        });
    }

    fn emit(&self, event: AudioEvent) {
        let _ = self.event_tx.send(event);
    }
}
