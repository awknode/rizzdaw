//! Backend abstraction: the real cpal backend and the test fake both
//! implement [`AudioBackend`], so the device state machine can be tested
//! without hardware (R-IO-02/03 verification).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};

use rizz_core::engine_api::EngineStatus;

use crate::bridge::RenderSlot;
use crate::convert::{OutputSample, fill_silence};
use crate::error::AudioIoError;
use crate::settings::StreamFormat;

/// Sample rates probed when listing a device's supported rates (R-IO-01).
pub const STANDARD_RATES: [u32; 6] = [44_100, 48_000, 88_200, 96_000, 176_400, 192_000];

/// A full description of an output device for the settings UI (R-IO-01).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    /// Stable backend id (persist this in [`crate::AudioSettings::device_id`]).
    pub id: String,
    /// Human-readable name.
    pub name: String,
    /// True if this is the system default output device.
    pub is_default: bool,
    /// Supported rates among [`STANDARD_RATES`], ascending.
    pub sample_rates: Vec<u32>,
    /// The device's current/preferred rate.
    pub default_rate: u32,
    /// Supported buffer sizes `(min, max)` in frames, if the backend knows them.
    pub buffer_range: Option<(u32, u32)>,
    /// Channel count of the preferred output configuration.
    pub channels: u16,
}

/// A cheap snapshot of one device, polled by the state machine to detect
/// disappearance, default-device changes, and rate changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceState {
    /// Stable backend id.
    pub id: String,
    /// Human-readable name.
    pub name: String,
    /// True if this is the system default output device.
    pub is_default: bool,
    /// The device's current/preferred rate, if it could be queried.
    pub current_rate: Option<u32>,
}

/// What the controller asks a backend to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamRequest {
    /// Device id to open (already resolved; never "default").
    pub device_id: String,
    /// Requested rate; the backend falls back to the device rate if unsupported.
    pub sample_rate: Option<u32>,
    /// Requested buffer in frames, already clamped to 64–2048.
    pub buffer_size: u32,
}

/// A problem reported by a running stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamFault {
    /// Buffer underrun/overrun; counted in `EngineStatus::xrun_count` (R-RT-04).
    Xrun,
    /// The device was disconnected or is no longer available (R-IO-02).
    DeviceNotAvailable,
    /// The stream must be rebuilt (format or route changed) (R-IO-02/03).
    Invalidated,
    /// Any other backend failure.
    Other,
}

/// One mailbox per open attempt. Retired callbacks can never overwrite a
/// new stream's fault or period. An unplug dominates any number of errors.
#[derive(Default)]
pub(crate) struct StreamSignals {
    pub(crate) active: AtomicBool,
    pub(crate) skipped: AtomicU64,
    pub(crate) stream_failed: AtomicBool,
    // Zero is unprepared; live driver generations start at one.
    pub(crate) renderer_failed_generation: AtomicU64,
    fault: AtomicU8,
    frames: AtomicU32,
}

impl StreamSignals {
    pub(crate) fn take_fault(&self) -> Option<StreamFault> {
        match self.fault.swap(0, Ordering::Relaxed) {
            3 => Some(StreamFault::DeviceNotAvailable),
            2 => Some(StreamFault::Invalidated),
            1 => Some(StreamFault::Other),
            _ => None,
        }
    }

    pub(crate) fn frames(&self) -> u32 {
        self.frames.load(Ordering::Relaxed)
    }
}

/// Everything a backend stream needs on its audio thread: the render slot,
/// the shared status, and the mailbox to the controller.
///
/// Both methods are real-time safe: [`StreamCallbacks::render`] does not
/// allocate or lock (R-RT-01), and [`StreamCallbacks::report`] only touches
/// atomics.
#[derive(Clone)]
pub struct StreamCallbacks {
    slot: Arc<RenderSlot>,
    status: Arc<EngineStatus>,
    signals: Arc<StreamSignals>,
}

impl StreamCallbacks {
    pub(crate) fn new(
        slot: Arc<RenderSlot>,
        status: Arc<EngineStatus>,
        signals: Arc<StreamSignals>,
    ) -> Self {
        Self {
            slot,
            status,
            signals,
        }
    }

    /// Device data callback body: fills the interleaved buffer `out` with
    /// `channels` samples per frame.
    ///
    /// Outputs silence if the renderer is busy (being re-prepared) or
    /// panics; a panic also sets `EngineStatus::fault_reset` (§8).
    pub fn render<T: OutputSample>(&self, out: &mut [T], channels: usize) {
        if !self.signals.active.load(Ordering::Acquire) {
            fill_silence(out);
            return;
        }
        // Measure before the bridge splits a large callback into engine blocks.
        if let Some(frames) = out.len().checked_div(channels)
            && let Ok(frames @ 1..) = u32::try_from(frames)
        {
            self.signals.frames.store(frames, Ordering::Relaxed);
        }
        let result = self.slot.try_with(|bridge| {
            // Check again inside the slot: a retained callback must not enter
            // a replacement stream's renderer.
            if !self.signals.active.load(Ordering::Acquire) {
                fill_silence(out);
                return;
            }
            if catch_unwind(AssertUnwindSafe(|| {
                bridge.render_interleaved(out, channels)
            }))
            .is_err()
            {
                // Publish both before releasing the slot. A reprepare can then
                // acknowledge this panic without racing the next generation.
                self.signals
                    .renderer_failed_generation
                    .store(bridge.generation, Ordering::Relaxed);
                self.status.set_fault_reset(true);
                fill_silence(out);
            }
        });
        if result.is_none() {
            self.signals.skipped.fetch_add(1, Ordering::Relaxed);
            fill_silence(out);
        }
    }

    /// Device error callback body. Xruns increment `xrun_count` directly
    /// (R-RT-04); other faults are forwarded to the controller, which handles
    /// them off the audio thread (R-IO-02).
    pub fn report(&self, fault: StreamFault) {
        if !self.signals.active.load(Ordering::Acquire) {
            return;
        }
        let priority = match fault {
            StreamFault::Xrun => {
                self.status.add_xrun();
                return;
            }
            StreamFault::Other => 1,
            StreamFault::Invalidated => 2,
            StreamFault::DeviceNotAvailable => 3,
        };
        self.signals.stream_failed.store(true, Ordering::Relaxed);
        self.signals.fault.fetch_max(priority, Ordering::Relaxed);
    }
}

/// An open output stream. Dropping it closes the stream; the controller
/// always drops streams on its own (non-real-time) thread (R-IO-02).
pub trait BackendStream: Send {
    /// The actual format the stream runs with.
    fn format(&self) -> StreamFormat;
    /// Starts the stream.
    ///
    /// # Errors
    /// The backend error if the stream cannot start.
    fn play(&mut self) -> Result<(), AudioIoError>;
}

/// An audio host: device enumeration and stream creation.
pub trait AudioBackend: Send {
    /// Lists output devices with their capabilities (R-IO-01). May be slow.
    ///
    /// # Errors
    /// The backend error if enumeration fails.
    fn output_devices(&self) -> Result<Vec<DeviceInfo>, AudioIoError>;

    /// A cheap snapshot of output devices for change detection.
    ///
    /// # Errors
    /// The backend error if enumeration fails.
    fn device_states(&self) -> Result<Vec<DeviceState>, AudioIoError>;

    /// Builds (but does not start) an output stream. The backend chooses a
    /// supported configuration closest to `request` and reports it through
    /// [`BackendStream::format`].
    ///
    /// # Errors
    /// [`AudioIoError`] if the device is missing, busy, or has no usable format.
    fn open_output(
        &self,
        request: &StreamRequest,
        callbacks: StreamCallbacks,
    ) -> Result<Box<dyn BackendStream>, AudioIoError>;
}

/// Picks the format for a device given candidate `(format, channels)` pairs:
/// prefer stereo, then more than two channels, then mono; within that, the
/// best sample format by [`crate::SampleFormatKind::preference`].
pub(crate) fn channel_rank(channels: u16) -> u8 {
    match channels {
        2 => 0,
        c if c > 2 => 1,
        _ => 2,
    }
}
