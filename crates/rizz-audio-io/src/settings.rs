//! Persisted audio settings and the negotiated stream format (R-IO-01).

use serde::{Deserialize, Serialize};

use crate::convert::SampleFormatKind;

/// Smallest buffer size the app requests, in frames (R-IO-01).
pub const BUFFER_MIN: u32 = 64;
/// Largest buffer size the app requests, in frames (R-IO-01).
pub const BUFFER_MAX: u32 = 2048;
/// Buffer size used when settings do not specify one.
pub const DEFAULT_BUFFER: u32 = 512;
/// Sample rate used by the Null driver when nothing else is known.
pub const DEFAULT_RATE: u32 = 48_000;

/// Clamps a requested buffer size to `[BUFFER_MIN, BUFFER_MAX]` (R-IO-01).
#[must_use]
pub fn clamp_buffer(frames: u32) -> u32 {
    frames.clamp(BUFFER_MIN, BUFFER_MAX)
}

/// Audio settings persisted in app settings (R-IO-01).
///
/// `None` fields mean "use the default": the system default output device
/// (followed when it changes, R-IO-02), the device's preferred rate, and
/// [`DEFAULT_BUFFER`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    /// Backend device id (stable across restarts), or `None` for the default device.
    pub device_id: Option<String>,
    /// Human-readable device name, used to find the device if its id changed.
    pub device_name: Option<String>,
    /// Requested sample rate in Hz.
    pub sample_rate: Option<u32>,
    /// Requested buffer size in frames (clamped to 64–2048).
    pub buffer_size: Option<u32>,
}

impl AudioSettings {
    /// True when the settings follow the system default device.
    #[must_use]
    pub fn follows_default(&self) -> bool {
        self.device_id.is_none() && self.device_name.is_none()
    }

    /// The requested buffer size after clamping, or [`DEFAULT_BUFFER`].
    #[must_use]
    pub fn requested_buffer(&self) -> u32 {
        self.buffer_size.map_or(DEFAULT_BUFFER, clamp_buffer)
    }
}

/// The format a stream actually runs with (R-IO-01: the UI shows the actual size).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamFormat {
    /// Actual sample rate in Hz.
    pub sample_rate: u32,
    /// Negotiated frames at open, updated to the last observed callback
    /// size by `AudioIo::poll` for variable-period devices.
    pub buffer_size: u32,
    /// Device channel count.
    pub channels: u16,
    /// Device sample format.
    pub sample_format: SampleFormatKind,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_is_clamped_to_64_2048() {
        assert_eq!(clamp_buffer(16), 64);
        assert_eq!(clamp_buffer(64), 64);
        assert_eq!(clamp_buffer(256), 256);
        assert_eq!(clamp_buffer(2048), 2048);
        assert_eq!(clamp_buffer(4096), 2048);
    }

    #[test]
    fn settings_roundtrip_json() {
        let s = AudioSettings {
            device_id: Some("wasapi:{0.0.0.00000000}.{abc}".into()),
            device_name: Some("Speakers".into()),
            sample_rate: Some(44_100),
            buffer_size: Some(256),
        };
        let json = serde_json::to_string(&s).unwrap();
        let back: AudioSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back, s);
        assert!(!back.follows_default());
        assert_eq!(back.requested_buffer(), 256);
    }

    #[test]
    fn missing_fields_default() {
        let s: AudioSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(s, AudioSettings::default());
        assert!(s.follows_default());
        assert_eq!(s.requested_buffer(), DEFAULT_BUFFER);
    }
}
