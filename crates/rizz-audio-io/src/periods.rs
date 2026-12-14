//! Read-only output preflight. See [`crate::CpalBackend::output_periods`].
//! Period support is neither a stream-open guarantee nor a latency measurement.

use crate::{StreamFormat, StreamRequest};

#[cfg(windows)]
mod native;

/// `GetSharedModeEnginePeriod` results in frames, for one exact format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharedPeriods {
    default: u32,
    fundamental: u32,
    min: u32,
    max: u32,
}

impl SharedPeriods {
    /// Validate the four outputs in Windows API order.
    #[must_use]
    pub fn new(default: u32, fundamental: u32, min: u32, max: u32) -> Option<Self> {
        if min == 0
            || fundamental == 0
            || !(min..=max).contains(&default)
            || max / fundamental < min.div_ceil(fundamental)
        {
            return None;
        }
        Some(Self {
            default,
            fundamental,
            min,
            max,
        })
    }

    /// Default, fundamental, minimum and maximum in frames.
    #[must_use]
    pub fn frames(self) -> [u32; 4] {
        [self.default, self.fundamental, self.min, self.max]
    }

    /// `InitializeSharedAudioStream` takes an absolute multiple, not a
    /// number of steps from the minimum. Never round the requested size.
    #[must_use]
    pub fn supports(self, frames: u32) -> bool {
        (self.min..=self.max).contains(&frames) && frames.is_multiple_of(self.fundamental)
    }
}

/// Why no direct shared-mode capability can be inferred. The ordinary
/// CPAL path does not depend on this query succeeding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unavailable {
    NotWasapi,
    InvalidFormat,
    ClosestMatchOnly,
    InvalidBounds,
    Windows {
        operation: &'static str,
        hresult: i32,
    },
}

/// Control-thread snapshot; the selected rate may differ from the request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodDiagnostic {
    pub request: StreamRequest,
    /// First CPAL attempt, including its **clamped buffer**, not an actual
    /// callback size. CPAL can also retry with the default buffer.
    pub cpal_attempt: StreamFormat,
    /// Applies only to the rate, channel count and encoding in `cpal_attempt`.
    pub shared: Result<SharedPeriods, Unavailable>,
}

pub(crate) fn diagnose(request: &StreamRequest, selected: StreamFormat) -> PeriodDiagnostic {
    #[cfg(windows)]
    return probe(request, selected, native::query);
    #[cfg(not(windows))]
    PeriodDiagnostic {
        request: request.clone(),
        cpal_attempt: selected,
        shared: Err(Unavailable::NotWasapi),
    }
}

#[cfg(any(windows, test))]
fn probe(
    request: &StreamRequest,
    selected: StreamFormat,
    query: impl FnOnce(&str, &WaveFormat) -> Result<SharedPeriods, Unavailable>,
) -> PeriodDiagnostic {
    let shared = wave_format(selected).and_then(|wave| query(&request.device_id, &wave));
    PeriodDiagnostic {
        request: request.clone(),
        cpal_attempt: selected,
        shared,
    }
}

// WAVEFORMATEXTENSIBLE including its 18-byte WAVEFORMATEX prefix. The
// 16-bit valid-bits field fills the gap before the 32-bit speaker mask.
#[cfg(any(windows, test))]
#[derive(Debug, PartialEq, Eq)]
#[repr(C)]
struct WaveFormat {
    tag: u16,
    channels: u16,
    rate: u32,
    bytes_per_second: u32,
    block_align: u16,
    container_bits: u16,
    extra: u16,
    valid_bits: u16,
    mask: u32,
    subtype: [u8; 16],
}

#[cfg(any(windows, test))]
fn wave_format(selected: StreamFormat) -> Result<WaveFormat, Unavailable> {
    use crate::SampleFormatKind::*;
    // Match pinned CPAL WASAPI output, including DIRECTOUT and 24-in-32.
    let (bits, valid, subtype, extended): (u16, u16, u8, bool) = match selected.sample_format {
        F32 => (32, 32, 3, true),
        F64 => (64, 64, 3, true),
        I32 => (32, 32, 1, true),
        I24 => (32, 24, 1, true),
        I16 => (16, 16, 1, false),
        U8 => (8, 8, 1, false),
        I8 | U16 | U32 => return Err(Unavailable::InvalidFormat),
    };
    let channels = selected.channels;
    let rate = selected.sample_rate;
    if channels == 0 || rate == 0 {
        return Err(Unavailable::InvalidFormat);
    }
    let block_align = channels
        .checked_mul(bits / 8)
        .ok_or(Unavailable::InvalidFormat)?;
    let bytes_per_second = rate
        .checked_mul(block_align.into())
        .ok_or(Unavailable::InvalidFormat)?;
    Ok(WaveFormat {
        tag: if extended { 0xfffe } else { 1 },
        channels,
        rate,
        bytes_per_second,
        block_align,
        container_bits: bits,
        extra: if extended { 22 } else { 0 },
        valid_bits: valid,
        mask: 0,
        subtype: [
            subtype, 0, 0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113,
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SampleFormatKind;

    const OUTPUT: StreamFormat = StreamFormat {
        sample_rate: 48_000,
        channels: 2,
        buffer_size: 480,
        sample_format: SampleFormatKind::F32,
    };

    fn request() -> StreamRequest {
        StreamRequest {
            device_id: "wasapi:selected".into(),
            sample_rate: Some(48_000),
            buffer_size: 256,
        }
    }

    #[test]
    fn preflight_sends_exact_endpoint_and_format_despite_buffer_clamp() {
        assert_eq!(size_of::<WaveFormat>(), 40);
        assert_eq!(std::mem::offset_of!(WaveFormat, valid_bits), 18);
        assert_eq!(std::mem::offset_of!(WaveFormat, subtype), 24);
        let report = probe(&request(), OUTPUT, |id, wave| {
            assert_eq!(id, "wasapi:selected");
            assert_eq!(
                *wave,
                WaveFormat {
                    tag: 65534,
                    channels: 2,
                    rate: 48_000,
                    bytes_per_second: 384_000,
                    block_align: 8,
                    container_bits: 32,
                    extra: 22,
                    valid_bits: 32,
                    mask: 0,
                    subtype: [
                        3, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71
                    ],
                }
            );
            Ok(SharedPeriods::new(480, 16, 64, 480).unwrap())
        });
        assert_eq!(report.cpal_attempt.buffer_size, 480);
        assert!(report.shared.unwrap().supports(report.request.buffer_size));
    }

    #[test]
    fn different_rate_and_channels_never_inherit_previous_periods() {
        let selected = StreamFormat {
            sample_rate: 44_100,
            channels: 6,
            sample_format: SampleFormatKind::I24,
            ..OUTPUT
        };
        let report = probe(&request(), selected, |_, wave| {
            assert_eq!((wave.rate, wave.channels), (44_100, 6));
            assert_eq!((wave.block_align, wave.bytes_per_second), (24, 1_058_400));
            assert_eq!(
                (wave.valid_bits, wave.container_bits, wave.subtype[0]),
                (24, 32, 1)
            );
            Err(Unavailable::ClosestMatchOnly)
        });
        assert_eq!(report.shared, Err(Unavailable::ClosestMatchOnly));
        assert_eq!(report.request.sample_rate, Some(48_000));
        assert_eq!(report.cpal_attempt, selected);
    }

    #[test]
    fn invalid_format_does_not_reach_driver() {
        for selected in [
            StreamFormat {
                channels: 0,
                ..OUTPUT
            },
            StreamFormat {
                sample_rate: 0,
                ..OUTPUT
            },
            StreamFormat {
                channels: u16::MAX,
                ..OUTPUT
            },
            StreamFormat {
                sample_rate: u32::MAX,
                ..OUTPUT
            },
            StreamFormat {
                sample_format: SampleFormatKind::U16,
                ..OUTPUT
            },
        ] {
            let report = probe(&request(), selected, |_, _| panic!("driver called"));
            assert_eq!(report.shared, Err(Unavailable::InvalidFormat));
        }
        let pcm = wave_format(StreamFormat {
            sample_format: SampleFormatKind::I16,
            ..OUTPUT
        })
        .unwrap();
        assert_eq!((pcm.tag, pcm.extra, pcm.block_align), (1, 0, 4));
    }
}
