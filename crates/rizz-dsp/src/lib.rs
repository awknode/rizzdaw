//! Built-in allocation-free DSP processors (SPEC §4.3, task T-10).
//!
//! Every built-in device implements [`rizz_core::processor::Processor`] and
//! publishes a `&'static [ParamDesc]` with stable snake_case keys (§3.3):
//!
//! - [`GainPan`] (R-DSP-01): gain, constant-power pan or balance (R-ENG-03),
//!   per-side phase invert, and mono sum.
//! - [`Filter`] (R-DSP-02): RBJ-cookbook biquad in transposed direct form II,
//!   with 7 modes and a 12 or 24 dB/oct slope. Parameters are interpolated
//!   and coefficients are recomputed at most every 16 samples.
//! - [`Compressor`] (R-DSP-03): feed-forward, stereo-linked, soft-knee
//!   compressor with a gain-reduction meter slot.
//!
//! Supporting pieces:
//!
//! - [`Smoother`] and [`LogSmoother`] (R-DSP-05): per-sample linear ramps.
//! - [`meter`] (R-DSP-06): peak, RMS (300 ms), and clip-latch helpers.
//! - [`Bypass`] and [`BypassDelay`] (R-DSP-04): bypassing a device keeps its
//!   reported latency.
//!
//! # Determinism (R-ENG-06)
//!
//! All processing is per sample. The internal state (smoother ramps, the
//! 16-sample coefficient-update phase, envelopes) carries across `process`
//! calls, so splitting a stream into blocks of any size gives bit-identical
//! output, provided parameter targets change only at the same block
//! boundaries.

#[cfg(test)]
#[path = "../tests/common/alloc_guard.rs"]
mod alloc_guard;
pub mod auto_filter;
pub mod chains;
pub mod chorus;
pub mod clocked;
mod compressor;
pub mod crush;
pub mod de_esser;
pub mod delay;
pub mod distortion;
pub mod equalizer;
mod filter;
pub mod flanger;
pub mod forge;
#[cfg(feature = "nl2-effects")]
pub mod formant;
#[cfg(feature = "nl2-effects")]
pub mod freq_shift;
mod gain_pan;
pub mod gate;
pub mod imager;
pub mod key;
mod latency;
pub mod limiter;
pub mod meter;
pub mod motion;
pub mod multiband;
pub mod oversample;
pub mod phaser;
pub mod pump;
pub mod reverb;
pub mod saturation;
pub mod shaper;
mod smoother;
pub mod squash;
pub mod template_effect;
#[cfg(feature = "nl2-effects")]
pub mod transient;
mod util;
pub mod zdf;

pub use compressor::{Compressor, Detector, compressor_params, static_curve_gain_db};
pub use filter::{
    BiquadCoeffs, COEFF_UPDATE_INTERVAL, DEFAULT_Q, Filter, FilterMode, FilterSettings, Slope,
    filter_params,
};
pub use gain_pan::{GainPan, gain_pan_params, pan_gains};
#[cfg(any(test, feature = "test-devices"))]
pub use latency::LatencyTestDevice;
pub use latency::{Bypass, BypassDelay, BypassState};
pub use smoother::{LogSmoother, Smoother};
pub use util::{db_to_lin, lin_to_db};

use rizz_core::BuiltinKind;
use rizz_core::params::ParamDesc;
use rizz_core::processor::Processor;

/// Built-ins with a registered processor, in device menu order. Wire IDs
/// reserved for future releases must not appear in an insertion menu.
pub fn available_builtins() -> impl Iterator<Item = BuiltinKind> {
    BuiltinKind::ALL
        .into_iter()
        .filter(|&k| !builtin_params(k).is_empty())
}

/// The parameter table of a built-in device kind (§3.3). Empty for reserved IDs.
#[must_use]
pub fn builtin_params(kind: BuiltinKind) -> &'static [ParamDesc] {
    match kind {
        BuiltinKind::GainPan => gain_pan_params(),
        BuiltinKind::Filter => filter_params(),
        BuiltinKind::Compressor => compressor_params(),
        BuiltinKind::Equalizer => equalizer::params(),
        BuiltinKind::Reverb => reverb::params(),
        BuiltinKind::Delay => delay::params(),
        BuiltinKind::Chorus => chorus::params(),
        BuiltinKind::Flanger => flanger::params(),
        BuiltinKind::Phaser => phaser::params(),
        BuiltinKind::Saturation => saturation::params(),
        BuiltinKind::Distortion => distortion::params(),
        BuiltinKind::Multiband => multiband::params(),
        BuiltinKind::Gate => gate::params(),
        BuiltinKind::DeEsser => de_esser::params(),
        BuiltinKind::Limiter => limiter::params(),
        BuiltinKind::Imager => imager::params(),
        BuiltinKind::Pump => pump::params(),
        BuiltinKind::Shaper => shaper::params(),
        BuiltinKind::Crush => crush::params(),
        BuiltinKind::Squash => squash::params(),
        BuiltinKind::AutoFilter => auto_filter::params(),
        #[cfg(feature = "nl2-effects")]
        BuiltinKind::FreqShift => freq_shift::params(),
        #[cfg(feature = "nl2-effects")]
        BuiltinKind::Transient => transient::params(),
        #[cfg(feature = "nl2-effects")]
        BuiltinKind::Formant => formant::params(),
        #[cfg(not(feature = "nl2-effects"))]
        BuiltinKind::FreqShift | BuiltinKind::Transient | BuiltinKind::Formant => &[],
    }
}

/// Creates a built-in device instance (non-RT; allocates). Call
/// [`Processor::set_sample_rate`] before processing.
///
/// # Errors
/// Timed effects require [`clocked::Effect::new`] and a transport clock.
/// A reserved type has no processor yet. The host reports a missing device
/// rather than presenting a successful but silent or unity processor.
pub fn create_builtin(kind: BuiltinKind) -> Result<Box<dyn Processor>, &'static str> {
    Ok(match kind {
        BuiltinKind::GainPan => Box::new(GainPan::new()),
        BuiltinKind::Filter => Box::new(Filter::new()),
        BuiltinKind::Compressor => Box::new(Compressor::new()),
        BuiltinKind::Equalizer => equalizer::create(),
        BuiltinKind::Reverb => reverb::create(),
        BuiltinKind::Delay => delay::create(),
        BuiltinKind::Chorus => chorus::create(),
        BuiltinKind::Flanger => flanger::create(),
        BuiltinKind::Phaser => phaser::create(),
        BuiltinKind::Saturation => saturation::create(),
        BuiltinKind::Distortion => distortion::create(),
        BuiltinKind::Multiband => multiband::create(),
        BuiltinKind::Gate => gate::create(),
        BuiltinKind::DeEsser => de_esser::create(),
        BuiltinKind::Limiter => limiter::create(),
        BuiltinKind::Imager => imager::create(),
        BuiltinKind::Pump => return Err("Pump requires the transport-aware processor factory"),
        BuiltinKind::Shaper => shaper::create(),
        BuiltinKind::Crush => crush::create(),
        BuiltinKind::Squash => squash::create(),
        BuiltinKind::AutoFilter => {
            return Err("Auto Filter requires the transport-aware processor factory");
        }
        #[cfg(feature = "nl2-effects")]
        BuiltinKind::FreqShift => freq_shift::create(),
        #[cfg(feature = "nl2-effects")]
        BuiltinKind::Transient => transient::create(),
        #[cfg(feature = "nl2-effects")]
        BuiltinKind::Formant => formant::create(),
        #[cfg(not(feature = "nl2-effects"))]
        BuiltinKind::FreqShift | BuiltinKind::Transient | BuiltinKind::Formant => {
            return Err("This effect is not available in this build");
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rune_pedal_keys_match_the_processing_registry() {
        let enabled = cfg!(feature = "nl2-effects");
        assert_eq!(available_builtins().count(), if enabled { 24 } else { 21 });
        for (kind, keys) in [
            (
                BuiltinKind::FreqShift,
                "mode shift_hz fine_hz carrier_hz feedback mix",
            ),
            (BuiltinKind::Transient, "attack_db sustain_db mix output_db"),
            (
                BuiltinKind::Formant,
                "mode morph shift_st resonance tuning frequency_hz note feedback",
            ),
        ] {
            assert_eq!(available_builtins().any(|k| k == kind), enabled);
            if !enabled {
                assert!(builtin_params(kind).is_empty());
                assert!(create_builtin(kind).is_err());
                continue;
            }
            let mut effect = create_builtin(kind).unwrap();
            assert!(
                effect
                    .params()
                    .iter()
                    .map(|d| d.key)
                    .eq(keys.split_ascii_whitespace())
            );
            for (rate, delay) in [(48000, 128), (192000, 256), (96000, 128)] {
                effect.set_sample_rate(rate, 480);
                assert_eq!(
                    effect.latency_samples(),
                    if kind == BuiltinKind::FreqShift {
                        delay
                    } else {
                        0
                    }
                );
            }
        }
    }

    #[test]
    fn all_descriptor_tables_are_valid() {
        assert!(
            available_builtins()
                .take(16)
                .eq(BuiltinKind::ALL.into_iter().take(16))
        );
        for kind in BuiltinKind::ALL {
            let descs = builtin_params(kind);
            if descs.is_empty() {
                assert!(
                    create_builtin(kind).is_err(),
                    "unlisted processor: {kind:?}"
                );
                continue;
            }
            for d in descs {
                assert_eq!(d.check(), Ok(()), "{kind:?} {}", d.key);
            }
            let mut keys: Vec<_> = descs.iter().map(|d| d.key).collect();
            keys.sort_unstable();
            keys.dedup();
            assert_eq!(keys.len(), descs.len(), "duplicate keys in {kind:?}");
            if let Some(mut effect) = clocked::Effect::new(kind) {
                assert!(create_builtin(kind).is_err());
                assert_eq!(effect.processor().params(), descs);
            } else {
                assert_eq!(create_builtin(kind).unwrap().params(), descs);
            }
        }
    }
}
