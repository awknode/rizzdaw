//! Gain/Pan device (R-DSP-01) and the pan law (R-ENG-03).

use std::f32::consts::FRAC_PI_4;

use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};

use crate::smoother::Smoother;
use crate::util::{BOOL_CHOICES, DEFAULT_SAMPLE_RATE, db_to_lin, read_param};

/// Constant-power pan law (R-ENG-03): `gL = cos((p+1)·π/4)`,
/// `gR = sin((p+1)·π/4)`. The centre gives 0.7071 per channel (-3 dB),
/// `p = -1` gives `(1, 0)` and `p = +1` gives `(0, 1)`. `p` is clamped to
/// `[-1, 1]`. For stereo input this acts as a balance control: L·gL, R·gR.
#[inline]
#[must_use]
pub fn pan_gains(pan: f32) -> (f32, f32) {
    let p = if pan.is_finite() {
        pan.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let theta = (p + 1.0) * FRAC_PI_4;
    (theta.cos(), theta.sin())
}

/// Slot indices of [`gain_pan_params`].
pub mod idx {
    /// `gain_db`
    pub const GAIN_DB: usize = 0;
    /// `pan`
    pub const PAN: usize = 1;
    /// `phase_invert_l`
    pub const PHASE_INVERT_L: usize = 2;
    /// `phase_invert_r`
    pub const PHASE_INVERT_R: usize = 3;
    /// `mono`
    pub const MONO: usize = 4;
}

static PARAMS: [ParamDesc; 5] = [
    ParamDesc {
        key: "gain_db",
        name: "Gain",
        unit: ParamUnit::Db,
        min: -60.0,
        max: 24.0,
        default: 0.0,
        scale: ParamScale::Db,
        smoothing_ms: 20.0,
        choices: &[],
    },
    ParamDesc {
        key: "pan",
        name: "Pan",
        unit: ParamUnit::Pan,
        min: -1.0,
        max: 1.0,
        default: 0.0,
        scale: ParamScale::Linear,
        smoothing_ms: 20.0,
        choices: &[],
    },
    ParamDesc {
        key: "phase_invert_l",
        name: "Invert L",
        unit: ParamUnit::None,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        scale: ParamScale::Linear,
        smoothing_ms: 0.0,
        choices: BOOL_CHOICES,
    },
    ParamDesc {
        key: "phase_invert_r",
        name: "Invert R",
        unit: ParamUnit::None,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        scale: ParamScale::Linear,
        smoothing_ms: 0.0,
        choices: BOOL_CHOICES,
    },
    ParamDesc {
        key: "mono",
        name: "Mono",
        unit: ParamUnit::None,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        scale: ParamScale::Linear,
        smoothing_ms: 0.0,
        choices: BOOL_CHOICES,
    },
];

/// Parameter table of [`GainPan`] (§3.3). Booleans are 2-choice discrete
/// parameters (`off`/`on`).
#[must_use]
pub fn gain_pan_params() -> &'static [ParamDesc] {
    &PARAMS
}

/// Gain/Pan device (R-DSP-01).
///
/// Per sample, in this order: phase invert (per side), mono sum
/// (`(L+R)·0.5` to both sides), gain, then pan with the R-ENG-03 law.
/// Gain is smoothed as a linear ramp of the *linear* gain over 20 ms, and pan
/// as a linear ramp of the pan position over 20 ms (R-DSP-05).
#[derive(Debug, Clone)]
pub struct GainPan {
    sample_rate: u32,
    gain: Smoother,
    pan: Smoother,
    pan_gl: f32,
    pan_gr: f32,
}

impl Default for GainPan {
    fn default() -> Self {
        Self::new()
    }
}

impl GainPan {
    /// A new instance at the default sample rate (48 kHz).
    #[must_use]
    pub fn new() -> Self {
        let mut s = Self {
            sample_rate: DEFAULT_SAMPLE_RATE,
            gain: Smoother::new(1.0, 0),
            pan: Smoother::new(0.0, 0),
            pan_gl: FRAC_PI_4.cos(),
            pan_gr: FRAC_PI_4.sin(),
        };
        s.configure();
        s
    }

    fn configure(&mut self) {
        self.gain
            .set_ramp_ms(PARAMS[idx::GAIN_DB].smoothing_ms, self.sample_rate);
        self.pan
            .set_ramp_ms(PARAMS[idx::PAN].smoothing_ms, self.sample_rate);
    }
}

impl Processor for GainPan {
    fn params(&self) -> &'static [ParamDesc] {
        &PARAMS
    }

    fn set_sample_rate(&mut self, sample_rate: u32, _max_block: usize) {
        self.sample_rate = sample_rate.max(1);
        self.configure();
        self.reset();
    }

    fn reset(&mut self) {
        self.gain.reset();
        self.pan.reset();
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, params: &ParamBlock) {
        let frames = frames.min(left.len()).min(right.len());
        self.gain
            .set_target(db_to_lin(read_param(params, &PARAMS, idx::GAIN_DB)));
        self.pan.set_target(read_param(params, &PARAMS, idx::PAN));
        if !self.pan.is_active() {
            // Snapped or settled: gains follow the current position.
            (self.pan_gl, self.pan_gr) = pan_gains(self.pan.current());
        }
        let inv_l = if read_param(params, &PARAMS, idx::PHASE_INVERT_L) >= 0.5 {
            -1.0
        } else {
            1.0
        };
        let inv_r = if read_param(params, &PARAMS, idx::PHASE_INVERT_R) >= 0.5 {
            -1.0
        } else {
            1.0
        };
        let mono = read_param(params, &PARAMS, idx::MONO) >= 0.5;

        for (l, r) in left[..frames].iter_mut().zip(right[..frames].iter_mut()) {
            let mut xl = *l * inv_l;
            let mut xr = *r * inv_r;
            if mono {
                let m = (xl + xr) * 0.5;
                xl = m;
                xr = m;
            }
            let g = self.gain.next_value();
            if self.pan.is_active() {
                (self.pan_gl, self.pan_gr) = pan_gains(self.pan.next_value());
            }
            *l = xl * g * self.pan_gl;
            *r = xr * g * self.pan_gr;
        }
    }
}

#[cfg(test)]
#[allow(clippy::approx_constant)] // spec literals (0.7071)
mod tests {
    use super::*;

    #[test]
    fn pan_law_examples() {
        let (l, r) = pan_gains(0.0);
        assert!((l - 0.7071).abs() < 1e-4 && (r - 0.7071).abs() < 1e-4);
        let (l, r) = pan_gains(-1.0);
        assert!((l - 1.0).abs() < 1e-6 && r.abs() < 1e-6);
        let (l, r) = pan_gains(1.0);
        assert!(l.abs() < 1e-6 && (r - 1.0).abs() < 1e-6);
    }
}
