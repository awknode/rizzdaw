//! Small shared helpers.

use rizz_core::params::ParamDesc;
use rizz_core::processor::ParamBlock;

/// Decibels to linear amplitude: `10^(db/20)`. `-inf` gives `0`.
#[inline]
#[must_use]
pub fn db_to_lin(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Linear amplitude to decibels: `20·log10(|x|)`, with `-inf` for `0`.
#[inline]
#[must_use]
pub fn lin_to_db(lin: f32) -> f32 {
    20.0 * lin.abs().log10()
}

/// Reads slot `index` and clamps it to its descriptor's range (RT-safe).
/// Missing slots or descriptors give the descriptor default or `0`.
#[inline]
pub(crate) fn read_param(params: &ParamBlock, descs: &[ParamDesc], index: usize) -> f32 {
    match (descs.get(index), params.try_get(index)) {
        (Some(d), Some(v)) => d.clamp(v),
        (Some(d), None) => d.default,
        _ => 0.0,
    }
}

/// Smoothing ramp length in samples for `ms` at `sample_rate`.
#[inline]
pub(crate) fn ramp_samples(ms: f32, sample_rate: u32) -> u32 {
    let n = (f64::from(ms) * f64::from(sample_rate) / 1000.0).round();
    if n.is_finite() && n > 0.0 {
        n as u32
    } else {
        0
    }
}

/// Default sample rate assumed by `new()` constructors before
/// `set_sample_rate` is called.
pub(crate) const DEFAULT_SAMPLE_RATE: u32 = 48_000;

/// Two-state discrete choices used for boolean parameters.
pub(crate) const BOOL_CHOICES: &[&str] = &["off", "on"];
