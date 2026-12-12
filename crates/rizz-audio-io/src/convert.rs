//! Sample-format and layout conversion between device buffers (interleaved,
//! any supported sample type) and engine buffers (planar `f32`).
//!
//! Every function here works on caller-provided slices and never allocates,
//! so it is safe on the audio thread (R-RT-01).
//!
//! # Scaling convention
//! Integer formats map full scale to `[-1.0, 1.0)`: a signed `N`-bit value
//! `v` converts to `v / 2^(N-1)`, and `x` converts back to
//! `round(x * 2^(N-1))`, clamped to the integer range. So `1.0` maps to the
//! maximum positive value (`i16::MAX`), `-1.0` to the minimum, and
//! `0.5` to `2^(N-2)`. Unsigned formats are offset by `2^(N-1)` (the origin).
//! Floats are passed through unclamped (`f64` widened/narrowed).

use serde::{Deserialize, Serialize};

/// Device sample formats this crate can drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SampleFormatKind {
    /// 32-bit float.
    F32,
    /// 64-bit float.
    F64,
    /// Signed 8-bit.
    I8,
    /// Signed 16-bit.
    I16,
    /// Signed 24-bit in a 32-bit container.
    I24,
    /// Signed 32-bit.
    I32,
    /// Unsigned 8-bit (origin 128).
    U8,
    /// Unsigned 16-bit (origin 32768).
    U16,
    /// Unsigned 32-bit (origin 2^31).
    U32,
}

impl SampleFormatKind {
    /// Preference when choosing among device formats (lower is better):
    /// float first, then the widest integers.
    #[must_use]
    pub fn preference(self) -> u8 {
        match self {
            Self::F32 => 0,
            Self::F64 => 1,
            Self::I32 => 2,
            Self::I24 => 3,
            Self::I16 => 4,
            Self::U32 => 5,
            Self::U16 => 6,
            Self::I8 => 7,
            Self::U8 => 8,
        }
    }
}

/// A device sample type that converts to and from engine `f32` samples.
pub trait OutputSample: Copy + Send + 'static {
    /// The matching format tag.
    const FORMAT: SampleFormatKind;
    /// The value written for silence (the origin of the format).
    fn silence() -> Self;
    /// Converts an engine sample to the device format (clamped for integers).
    fn from_f32(x: f32) -> Self;
    /// Converts a device sample to an engine sample.
    fn to_f32(self) -> f32;
}

#[inline]
fn quantize(x: f32, scale: f64, min: f64, max: f64) -> f64 {
    let v = (f64::from(x) * scale).round();
    // NaN maps to the origin so a broken upstream sample cannot produce noise.
    if v.is_nan() { 0.0 } else { v.clamp(min, max) }
}

impl OutputSample for f32 {
    const FORMAT: SampleFormatKind = SampleFormatKind::F32;
    #[inline]
    fn silence() -> Self {
        0.0
    }
    #[inline]
    fn from_f32(x: f32) -> Self {
        x
    }
    #[inline]
    fn to_f32(self) -> f32 {
        self
    }
}

impl OutputSample for f64 {
    const FORMAT: SampleFormatKind = SampleFormatKind::F64;
    #[inline]
    fn silence() -> Self {
        0.0
    }
    #[inline]
    fn from_f32(x: f32) -> Self {
        f64::from(x)
    }
    #[inline]
    #[allow(clippy::cast_possible_truncation)]
    fn to_f32(self) -> f32 {
        self as f32
    }
}

macro_rules! signed_impl {
    ($t:ty, $kind:ident, $bits:expr) => {
        impl OutputSample for $t {
            const FORMAT: SampleFormatKind = SampleFormatKind::$kind;
            #[inline]
            fn silence() -> Self {
                0
            }
            #[inline]
            #[allow(clippy::cast_possible_truncation)]
            fn from_f32(x: f32) -> Self {
                const SCALE: f64 = (1u64 << ($bits - 1)) as f64;
                quantize(x, SCALE, <$t>::MIN as f64, <$t>::MAX as f64) as $t
            }
            #[inline]
            #[allow(clippy::cast_possible_truncation)]
            fn to_f32(self) -> f32 {
                const SCALE: f64 = (1u64 << ($bits - 1)) as f64;
                (self as f64 / SCALE) as f32
            }
        }
    };
}

macro_rules! unsigned_impl {
    ($t:ty, $kind:ident, $bits:expr) => {
        impl OutputSample for $t {
            const FORMAT: SampleFormatKind = SampleFormatKind::$kind;
            #[inline]
            fn silence() -> Self {
                1 << ($bits - 1)
            }
            #[inline]
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            fn from_f32(x: f32) -> Self {
                const SCALE: f64 = (1u64 << ($bits - 1)) as f64;
                (quantize(x, SCALE, -SCALE, SCALE - 1.0) + SCALE) as $t
            }
            #[inline]
            #[allow(clippy::cast_possible_truncation)]
            fn to_f32(self) -> f32 {
                const SCALE: f64 = (1u64 << ($bits - 1)) as f64;
                ((self as f64 - SCALE) / SCALE) as f32
            }
        }
    };
}

signed_impl!(i8, I8, 8);
signed_impl!(i16, I16, 16);
signed_impl!(i32, I32, 32);
unsigned_impl!(u8, U8, 8);
unsigned_impl!(u16, U16, 16);
unsigned_impl!(u32, U32, 32);

impl OutputSample for cpal::I24 {
    const FORMAT: SampleFormatKind = SampleFormatKind::I24;
    #[inline]
    fn silence() -> Self {
        cpal::I24::new_unchecked(0)
    }
    #[inline]
    #[allow(clippy::cast_possible_truncation)]
    fn from_f32(x: f32) -> Self {
        const SCALE: f64 = (1u64 << 23) as f64;
        cpal::I24::new_unchecked(quantize(x, SCALE, -SCALE, SCALE - 1.0) as i32)
    }
    #[inline]
    #[allow(clippy::cast_possible_truncation)]
    fn to_f32(self) -> f32 {
        const SCALE: f64 = (1u64 << 23) as f64;
        (f64::from(self.inner()) / SCALE) as f32
    }
}

/// Splits an interleaved buffer into planar `f32` channels.
///
/// `planar.len()` channels are read from an interleaved buffer with
/// `channels` samples per frame; planar channels beyond `channels` are
/// zeroed, and interleaved channels beyond `planar.len()` are ignored. At
/// most `min(input.len() / channels, shortest planar slice)` frames are
/// converted; that count is returned. Allocation-free (R-RT-01).
pub fn deinterleave<T: OutputSample>(
    input: &[T],
    channels: usize,
    planar: &mut [&mut [f32]],
) -> usize {
    if channels == 0 {
        return 0;
    }
    let mut frames = input.len() / channels;
    for ch in planar.iter() {
        frames = frames.min(ch.len());
    }
    for (c, dst) in planar.iter_mut().enumerate() {
        let dst = &mut dst[..frames];
        if c < channels {
            for (d, frame) in dst.iter_mut().zip(input.chunks_exact(channels)) {
                *d = frame[c].to_f32();
            }
        } else {
            dst.fill(0.0);
        }
    }
    frames
}

/// Writes stereo planar engine output into an interleaved device buffer with
/// `channels` samples per frame.
///
/// Channel mapping: a mono device receives `(l + r) / 2`; otherwise device
/// channel 0 gets `l`, channel 1 gets `r`, and any further channels get
/// silence. Writes `min(l.len(), r.len(), out.len() / channels)` frames and
/// returns that count. Allocation-free (R-RT-01).
pub fn interleave_stereo<T: OutputSample>(
    left: &[f32],
    right: &[f32],
    out: &mut [T],
    channels: usize,
) -> usize {
    if channels == 0 {
        return 0;
    }
    let frames = left.len().min(right.len()).min(out.len() / channels);
    let frames_out = out[..frames * channels].chunks_exact_mut(channels);
    for ((frame, &l), &r) in frames_out.zip(left).zip(right) {
        if channels == 1 {
            frame[0] = T::from_f32((l + r) * 0.5);
        } else {
            frame[0] = T::from_f32(l);
            frame[1] = T::from_f32(r);
            for s in &mut frame[2..] {
                *s = T::silence();
            }
        }
    }
    frames
}

/// Fills a device buffer with silence (the origin value of the format).
pub fn fill_silence<T: OutputSample>(out: &mut [T]) {
    out.fill(T::silence());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn i16_scaling() {
        assert_eq!(i16::from_f32(0.0), 0);
        assert_eq!(i16::from_f32(0.5), 16_384);
        assert_eq!(i16::from_f32(-0.5), -16_384);
        assert_eq!(i16::from_f32(1.0), i16::MAX);
        assert_eq!(i16::from_f32(-1.0), i16::MIN);
        assert_eq!(i16::from_f32(2.0), i16::MAX);
        assert_eq!(i16::from_f32(f32::NAN), 0);
        assert_eq!(16_384i16.to_f32(), 0.5);
        assert_eq!(i16::MIN.to_f32(), -1.0);
    }

    #[test]
    fn i32_scaling() {
        assert_eq!(i32::from_f32(0.5), 1 << 30);
        assert_eq!(i32::from_f32(-1.0), i32::MIN);
        assert_eq!(i32::from_f32(1.0), i32::MAX);
        assert_eq!((1i32 << 30).to_f32(), 0.5);
        assert_eq!((-(1i32 << 30)).to_f32(), -0.5);
    }

    #[test]
    fn i24_and_unsigned_scaling() {
        assert_eq!(cpal::I24::from_f32(0.5).inner(), 1 << 22);
        assert_eq!(cpal::I24::from_f32(1.0).inner(), (1 << 23) - 1);
        assert_eq!(cpal::I24::from_f32(-1.0).inner(), -(1 << 23));
        assert_eq!(u16::from_f32(0.0), 32_768);
        assert_eq!(u16::from_f32(-1.0), 0);
        assert_eq!(u16::from_f32(1.0), u16::MAX);
        assert_eq!(u8::from_f32(0.5), 192);
        assert_eq!(u8::silence(), 128);
        assert_eq!(192u8.to_f32(), 0.5);
        assert_eq!(u32::from_f32(0.0), 1 << 31);
        assert_eq!(i8::from_f32(0.5), 64);
    }

    #[test]
    fn integer_roundtrip_is_exact() {
        for v in [i16::MIN, -12_345, -1, 0, 1, 12_345, i16::MAX] {
            assert_eq!(i16::from_f32(v.to_f32()), v);
        }
    }

    #[test]
    fn deinterleave_stereo_f32() {
        let input = [0.1f32, -0.1, 0.2, -0.2, 0.3, -0.3];
        let (mut l, mut r) = ([9.0f32; 3], [9.0f32; 3]);
        let n = deinterleave(&input, 2, &mut [&mut l, &mut r]);
        assert_eq!(n, 3);
        assert_eq!(l, [0.1, 0.2, 0.3]);
        assert_eq!(r, [-0.1, -0.2, -0.3]);
    }

    #[test]
    fn deinterleave_mono_i16_zeroes_missing_channel() {
        let input = [16_384i16, -16_384, 0];
        let (mut l, mut r) = ([9.0f32; 3], [9.0f32; 3]);
        let n = deinterleave(&input, 1, &mut [&mut l, &mut r]);
        assert_eq!(n, 3);
        assert_eq!(l, [0.5, -0.5, 0.0]);
        assert_eq!(r, [0.0; 3]);
    }

    #[test]
    fn deinterleave_stereo_i32_limited_by_planar_len() {
        let input = [1i32 << 30, -(1 << 30), 0, 0, 5, 5];
        let (mut l, mut r) = ([9.0f32; 1], [9.0f32; 1]);
        let n = deinterleave(&input, 2, &mut [&mut l, &mut r]);
        assert_eq!(n, 1);
        assert_eq!((l[0], r[0]), (0.5, -0.5));
    }

    #[test]
    fn interleave_stereo_formats() {
        let l = [0.5f32, -0.5];
        let r = [0.25f32, 1.0];
        let mut f = [0.0f32; 4];
        assert_eq!(interleave_stereo(&l, &r, &mut f, 2), 2);
        assert_eq!(f, [0.5, 0.25, -0.5, 1.0]);
        let mut s = [0i16; 4];
        interleave_stereo(&l, &r, &mut s, 2);
        assert_eq!(s, [16_384, 8_192, -16_384, i16::MAX]);
        let mut w = [0i32; 4];
        interleave_stereo(&l, &r, &mut w, 2);
        assert_eq!(w, [1 << 30, 1 << 29, -(1 << 30), i32::MAX]);
    }

    #[test]
    fn interleave_to_mono_and_multichannel() {
        let l = [0.5f32, 1.0];
        let r = [0.25f32, 0.0];
        let mut mono = [0.0f32; 2];
        assert_eq!(interleave_stereo(&l, &r, &mut mono, 1), 2);
        assert_eq!(mono, [0.375, 0.5]);
        let mut quad = [7i16; 8];
        interleave_stereo(&l, &r, &mut quad, 4);
        assert_eq!(quad, [16_384, 8_192, 0, 0, i16::MAX, 0, 0, 0]);
    }

    #[test]
    fn silence_uses_format_origin() {
        let mut u = [0u16; 3];
        fill_silence(&mut u);
        assert_eq!(u, [32_768; 3]);
    }
}
