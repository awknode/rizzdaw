//! Audio device I/O for RizzDAW (SPEC §4.8, task T-14).
//!
//! This crate bridges an output device (cpal, ALSA on Linux and WASAPI on
//! Windows) to the engine's single real-time entry point. It provides:
//!
//! - device enumeration with supported rates and buffer ranges (R-IO-01):
//!   [`AudioIo::output_devices`], [`DeviceInfo`];
//! - opening and closing output streams with a requested rate and buffer size
//!   (64–2048 frames), reporting the actual format: [`AudioIo::open`],
//!   [`StreamFormat`];
//! - conversion between cpal's interleaved buffers (f32, f64, i8, i16, i24,
//!   i32, u8, u16, u32) and the engine's planar `f32` buffers using
//!   preallocated scratch space, with no allocation in the callback (R-RT-01):
//!   [`convert`], [`Bridge`];
//! - xrun reporting into the shared [`rizz_core::engine_api::EngineStatus`]
//!   (R-RT-04);
//! - the device state machine Running / Lost / Null with device-loss,
//!   default-device-change, and rate-change handling (R-IO-02, R-IO-03):
//!   [`AudioIo`], [`IoState`], [`AudioEvent`];
//! - a Null driver that keeps calling the renderer from a timer thread at the
//!   device cadence (§2.3 `NullAudioIo`): [`NullDriver`];
//! - a backend abstraction ([`AudioBackend`]) with the real cpal
//!   implementation ([`CpalBackend`]) and a scriptable fake for tests
//!   ([`fake::FakeBackend`]);
//! - serializable settings ([`AudioSettings`]).
//!
//! The engine (T-13) is not a dependency yet; it will implement
//! [`AudioRenderer`] by forwarding to `Engine::process_block` (§3.5).

mod backend;
mod bridge;
pub mod convert;
mod cpal_backend;
mod error;
pub mod fake;
mod io;
mod null;
pub mod periods;
mod renderer;
mod settings;
mod timing;
#[cfg(windows)]
pub mod windows_process;
pub use timing::{CallbackSummary, CallbackTiming, FRAME_BIN_MAX, NullTimerResets};

pub use backend::{
    AudioBackend, BackendStream, DeviceInfo, DeviceState, STANDARD_RATES, StreamCallbacks,
    StreamFault, StreamRequest,
};
pub use bridge::{Bridge, RenderSlot};
pub use convert::{OutputSample, SampleFormatKind};
pub use cpal_backend::CpalBackend;
pub use error::AudioIoError;
pub use io::{AudioEvent, AudioIo, AudioIoConfig, IoState, LostReason};
pub use null::NullDriver;
pub use renderer::{AudioRenderer, ENGINE_CHANNELS};
pub use settings::{
    AudioSettings, BUFFER_MAX, BUFFER_MIN, DEFAULT_BUFFER, DEFAULT_RATE, StreamFormat, clamp_buffer,
};
