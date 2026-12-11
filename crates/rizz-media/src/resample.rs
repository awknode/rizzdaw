//! Sample-rate conversion to the engine rate with rubato's sinc resampler
//! (R-MEDIA-01).

use rubato::audioadapter_buffers::direct::SequentialSliceOfVecs;
use rubato::{
    Async, FixedAsync, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};

use crate::buffer::DecodedBuffer;
use crate::error::MediaError;

/// Input chunk size fed to the resampler.
const CHUNK: usize = 1024;

/// Sinc filter settings: 256 taps, Blackman-Harris² window, automatic cutoff,
/// 256× oversampled table with cubic interpolation ("high quality").
fn sinc_params() -> SincInterpolationParameters {
    SincInterpolationParameters::new(256, WindowFunction::BlackmanHarris2)
        .oversampling_factor(256)
        .interpolation(SincInterpolationType::Cubic)
}

/// Resamples planar channels from `from_rate` to `to_rate`.
///
/// The output length is `ceil(frames * to_rate / from_rate)` and the
/// resampler's group delay is compensated, so output sample `n` lines up with
/// input time `n / to_rate`. Equal rates return a copy.
///
/// # Errors
/// [`MediaError::Resample`] if a rate is zero, channels differ in length, or
/// rubato reports an error.
pub fn resample_planar(
    channels: &[Vec<f32>],
    from_rate: u32,
    to_rate: u32,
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
    let ratio = f64::from(to_rate) / f64::from(from_rate);
    let err = |e: &dyn std::fmt::Display| MediaError::Resample(e.to_string());
    let mut resampler =
        Async::<f32>::new_sinc(ratio, 1.0, &sinc_params(), CHUNK, nch, FixedAsync::Input)
            .map_err(|e| err(&e))?;
    let input = SequentialSliceOfVecs::new(channels, nch, frames).map_err(|e| err(&e))?;
    let out_cap = resampler.process_all_needed_output_len(frames);
    let mut out = vec![vec![0.0f32; out_cap]; nch];
    let produced = {
        let mut output =
            SequentialSliceOfVecs::new_mut(&mut out, nch, out_cap).map_err(|e| err(&e))?;
        let (_, produced) = resampler
            .process_all_into_buffer(&input, &mut output, frames, None)
            .map_err(|e| err(&e))?;
        produced
    };
    for ch in &mut out {
        ch.truncate(produced);
    }
    Ok(out)
}

/// Resamples a buffer to `to_rate` (returns a clone if already at that rate).
///
/// # Errors
/// See [`resample_planar`].
pub fn resample_buffer(buffer: &DecodedBuffer, to_rate: u32) -> Result<DecodedBuffer, MediaError> {
    if buffer.sample_rate() == to_rate {
        return Ok(buffer.clone());
    }
    let planar: Vec<Vec<f32>> = buffer.channels().iter().map(|c| c.to_vec()).collect();
    let out = resample_planar(&planar, buffer.sample_rate(), to_rate)?;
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
