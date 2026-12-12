//! Error type for audio I/O operations (non-real-time paths only).

/// Errors returned by device enumeration and stream management.
///
/// Messages state what happened and, where known, why (§8).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AudioIoError {
    /// There is no output device at all (no default device).
    #[error("no audio output device is available")]
    NoDevice,
    /// The requested device id is not present.
    #[error("audio device not found: {0}")]
    DeviceNotFound(String),
    /// The device offers no output configuration this crate can drive.
    #[error("audio device has no usable output format: {0}")]
    UnsupportedFormat(String),
    /// The device is in use by another application.
    #[error("audio device is busy: {0}")]
    DeviceBusy(String),
    /// Any other backend failure, with the backend's message.
    #[error("audio backend error: {0}")]
    Backend(String),
}
