//! Sample-rate conversion to the engine rate with rubato's sinc resampler
//! (R-MEDIA-01).

use rubato::audioadapter_buffers::direct::SequentialSliceOfVecs;
use rubato::{
    Async, FixedAsync, Indexing, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};

use crate::buffer::DecodedBuffer;
use crate::error::MediaError;

/// Input chunk size fed to the resampler.
const CHUNK: usize = 1024;
/// Sinc filter length (a multiple of 8, so rubato uses it unchanged).
const SINC_LEN: usize = 256;

/// Sinc filter settings: 256 taps, Blackman-Harris² window, automatic cutoff,
/// 256× oversampled table with cubic interpolation ("high quality").
fn sinc_params() -> SincInterpolationParameters {
    SincInterpolationParameters::new(SINC_LEN, WindowFunction::BlackmanHarris2)
        .oversampling_factor(256)
        .interpolation(SincInterpolationType::Cubic)
}

/// Resamples planar channels from `from_rate` to `to_rate`.
///
/// See [`resample_planar_with_progress`].
///
/// # Errors
/// See [`resample_planar_with_progress`].
pub fn resample_planar(
    channels: &[Vec<f32>],
    from_rate: u32,
    to_rate: u32,
) -> Result<Vec<Vec<f32>>, MediaError> {
    resample_planar_with_progress(channels, from_rate, to_rate, &mut |_| true)
}

/// Resamples planar channels from `from_rate` to `to_rate`, reporting
/// progress in `0..=1`; returning `false` from `progress` cancels.
///
/// The output length is exactly `ceil(frames * to_rate / from_rate)`. The
/// filter's group delay is removed (rounded to the nearest output sample), so
/// output sample `n` lines up with input time `n / to_rate` to within half an
/// output sample. Equal rates return a copy.
///
/// # Errors
/// [`MediaError::Resample`] if a rate is zero, channels differ in length, or
/// rubato reports an error; [`MediaError::Cancelled`] if cancelled.
pub fn resample_planar_with_progress(
    channels: &[Vec<f32>],
    from_rate: u32,
    to_rate: u32,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<Vec<Vec<f32>>, MediaError> {
    if from_rate == 0 || to_rate == 0 {
        return Err(MediaError::Resample("sample rate is zero".to_owned()));
    }
    let nch = channels.len();
    let frames = channels.first().map_or(0, Vec::len);
    if channels.iter().any(|c| c.len() != frames) {
        return Err(MediaError::Resample(
            "channels have different lengths".to_owned(),
        ));
    }
    if from_rate == to_rate || nch == 0 || frames == 0 {
        return Ok(channels.to_vec());
    }
    SincPlan::new(nch, frames, from_rate, to_rate)?.run(channels, progress)
}

// Configure once, before the phrase worker allocates or reads a source
// trim. Charge the actual filter's maximum output, then consume that same
// filter. No duplicate setup or estimate of rubato's private chunk size.
pub(crate) struct SincPlan {
    resampler: Async<f32>,
    nch: usize,
    frames: usize,
    delay: usize,
    total: usize,
    capacity: usize,
    max_out: usize,
}

impl SincPlan {
    #[cfg(test)]
    pub(crate) fn scratch(&self) -> (usize, usize) {
        (self.capacity, self.max_out)
    }

    pub(crate) fn new(
        nch: usize,
        frames: usize,
        from_rate: u32,
        to_rate: u32,
    ) -> Result<Self, MediaError> {
        if nch == 0 || frames == 0 || from_rate == 0 || to_rate == 0 {
            return Err(MediaError::Resample("empty sinc input or zero rate".into()));
        }
        let ratio = f64::from(to_rate) / f64::from(from_rate);
        let err = |e: &dyn std::fmt::Display| MediaError::Resample(e.to_string());
        let resampler =
            Async::<f32>::new_sinc(ratio, 1.0, &sinc_params(), CHUNK, nch, FixedAsync::Input)
                .map_err(|e| err(&e))?;

        // Exact output length, computed in integers.
        let too_large = || MediaError::Resample("output too large".into());
        let exact =
            usize::try_from((frames as u128 * u128::from(to_rate)).div_ceil(u128::from(from_rate)))
                .map_err(|_| too_large())?;
        // Group delay in output samples. Measured for rubato 5.1 sinc resampling:
        // the centre of the filter lies at `SINC_LEN * ratio / 2 - 1` output
        // samples (the resampler's own `output_delay()` truncates
        // `SINC_LEN * ratio / 2`, which leaves up to one sample of misalignment).
        // Guarded by the `resampled_output_is_time_aligned` test.
        let delay = (SINC_LEN as f64 * ratio / 2.0 - 1.0).round().max(0.0) as usize;
        let total = exact.checked_add(delay).ok_or_else(too_large)?;

        let max_out = resampler.output_frames_max();
        let capacity = total.checked_add(max_out).ok_or_else(too_large)?;
        Ok(Self {
            resampler,
            nch,
            frames,
            delay,
            total,
            capacity,
            max_out,
        })
    }

    pub(crate) fn run(
        self,
        channels: &[Vec<f32>],
        progress: &mut dyn FnMut(f32) -> bool,
    ) -> Result<Vec<Vec<f32>>, MediaError> {
        let Self {
            mut resampler,
            nch,
            frames,
            delay,
            total,
            capacity,
            max_out,
        } = self;
        if channels.len() != nch || channels.iter().any(|c| c.len() != frames) {
            return Err(MediaError::Resample("sinc input shape changed".into()));
        }
        let err = |e: &dyn std::fmt::Display| MediaError::Resample(e.to_string());
        let input = SequentialSliceOfVecs::new(channels, nch, frames).map_err(|e| err(&e))?;
        let mut chunk_out = vec![vec![0.0f32; max_out]; nch];
        let mut out: Vec<Vec<f32>> = (0..nch).map(|_| Vec::with_capacity(capacity)).collect();
        let mut in_off = 0usize;
        while out[0].len() < total {
            let need = resampler.input_frames_next();
            let remaining = frames.saturating_sub(in_off);
            let mut indexing = Indexing::new().input_offset(in_off.min(frames));
            if remaining < need {
                indexing = indexing.partial_len(remaining);
            }
            let (consumed, produced) = {
                let mut output = SequentialSliceOfVecs::new_mut(&mut chunk_out, nch, max_out)
                    .map_err(|e| err(&e))?;
                resampler
                    .process_into_buffer(&input, &mut output, Some(&indexing))
                    .map_err(|e| err(&e))?
            };
            in_off += consumed;
            for (dst, src) in out.iter_mut().zip(&chunk_out) {
                dst.extend_from_slice(&src[..produced]);
            }
            let fraction = (out[0].len() as f64 / total as f64).min(1.0) as f32;
            if !progress(fraction) {
                return Err(MediaError::Cancelled);
            }
        }
        // `total` includes the filter delay, but not the overshoot of the
        // final chunk. Use the same planned extent after removing the delay.
        let exact = total - delay;
        for ch in &mut out {
            ch.drain(..delay);
            ch.truncate(exact);
        }
        Ok(out)
    }
}

/// Resamples a buffer to `to_rate` (returns a clone if already at that rate).
///
/// # Errors
/// See [`resample_planar`].
pub fn resample_buffer(buffer: &DecodedBuffer, to_rate: u32) -> Result<DecodedBuffer, MediaError> {
    resample_buffer_with_progress(buffer, to_rate, &mut |_| true)
}

/// [`resample_buffer`] with progress and cancellation (see
/// [`resample_planar_with_progress`]).
///
/// # Errors
/// See [`resample_planar_with_progress`].
pub fn resample_buffer_with_progress(
    buffer: &DecodedBuffer,
    to_rate: u32,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<DecodedBuffer, MediaError> {
    if buffer.sample_rate() == to_rate {
        return Ok(buffer.clone());
    }
    let planar: Vec<Vec<f32>> = buffer.channels().iter().map(|c| c.to_vec()).collect();
    let out = resample_planar_with_progress(&planar, buffer.sample_rate(), to_rate, progress)?;
    DecodedBuffer::new(out, to_rate)
        .ok_or_else(|| MediaError::Resample("resampler produced no channels".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_and_identity() {
        let x = vec![vec![0.0f32; 44_100]; 2];
        let y = resample_planar(&x, 44_100, 48_000).unwrap();
        assert_eq!(y.len(), 2);
        assert_eq!(y[0].len(), 48_000);
        let z = resample_planar(&x, 48_000, 48_000).unwrap();
        assert_eq!(z, x);
        assert!(resample_planar(&x, 0, 48_000).is_err());
    }
}
