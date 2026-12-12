//! Filter device (R-DSP-02): RBJ "Audio EQ Cookbook" biquads in transposed
//! direct form II.

use std::f64::consts::PI;

use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};

use crate::smoother::{LogSmoother, Smoother};
use crate::util::{DEFAULT_SAMPLE_RATE, read_param};

/// Filter response type (R-DSP-02). The discriminant is the `mode`
/// parameter's choice index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FilterMode {
    /// Low-pass.
    LowPass = 0,
    /// High-pass.
    HighPass = 1,
    /// Band-pass with a constant 0 dB peak gain.
    BandPass = 2,
    /// Notch.
    Notch = 3,
    /// Peaking EQ (uses `gain_db`).
    Peak = 4,
    /// Low shelf (uses `gain_db`).
    LowShelf = 5,
    /// High shelf (uses `gain_db`).
    HighShelf = 6,
}

impl FilterMode {
    /// All modes in choice-index order.
    pub const ALL: [Self; 7] = [
        Self::LowPass,
        Self::HighPass,
        Self::BandPass,
        Self::Notch,
        Self::Peak,
        Self::LowShelf,
        Self::HighShelf,
    ];

    /// The mode for a (rounded, clamped) choice index.
    #[must_use]
    pub fn from_index(value: f32) -> Self {
        let i = if value.is_finite() {
            value.round().clamp(0.0, 6.0) as usize
        } else {
            0
        };
        Self::ALL[i]
    }
}

/// Filter slope (R-DSP-02). 24 dB/oct is two identical cascaded sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slope {
    /// One section (12 dB/oct for low/high-pass).
    Db12 = 0,
    /// Two identical cascaded sections (24 dB/oct for low/high-pass).
    Db24 = 1,
}

impl Slope {
    /// The slope for a choice index.
    #[must_use]
    pub fn from_index(value: f32) -> Self {
        if value >= 0.5 { Self::Db24 } else { Self::Db12 }
    }

    /// Number of cascaded sections.
    #[must_use]
    pub const fn sections(self) -> usize {
        match self {
            Self::Db12 => 1,
            Self::Db24 => 2,
        }
    }
}

/// Normalised biquad coefficients (`a0 = 1`), in `f64`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BiquadCoeffs {
    /// Feed-forward coefficients.
    pub b0: f64,
    /// Feed-forward coefficient 1.
    pub b1: f64,
    /// Feed-forward coefficient 2.
    pub b2: f64,
    /// Feedback coefficient 1.
    pub a1: f64,
    /// Feedback coefficient 2.
    pub a2: f64,
}

impl BiquadCoeffs {
    /// The identity (pass-through) filter.
    pub const IDENTITY: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    /// RBJ cookbook coefficients. `freq_hz` is clamped to
    /// `[1, 0.49·sample_rate]` (the upper bound wins at sub-audio rates)
    /// and `q` to `[0.01, 100]`, so every in-range
    /// parameter value gives a stable filter (poles inside the unit circle).
    #[must_use]
    pub fn rbj(mode: FilterMode, freq_hz: f64, q: f64, gain_db: f64, sample_rate: f64) -> Self {
        let sr = if sample_rate.is_finite() && sample_rate > 0.0 {
            sample_rate
        } else {
            f64::from(DEFAULT_SAMPLE_RATE)
        };
        let f = if freq_hz.is_finite() { freq_hz } else { 1000.0 }
            .max(1.0)
            .min(0.49 * sr);
        let q = if q.is_finite() {
            q
        } else {
            std::f64::consts::FRAC_1_SQRT_2
        }
        .clamp(0.01, 100.0);
        let g = if gain_db.is_finite() { gain_db } else { 0.0 };
        let w0 = 2.0 * PI * f / sr;
        let (sn, cs) = w0.sin_cos();
        let alpha = sn / (2.0 * q);
        let a = 10f64.powf(g / 40.0);
        let (b0, b1, b2, a0, a1, a2) = match mode {
            FilterMode::LowPass => (
                (1.0 - cs) / 2.0,
                1.0 - cs,
                (1.0 - cs) / 2.0,
                1.0 + alpha,
                -2.0 * cs,
                1.0 - alpha,
            ),
            FilterMode::HighPass => (
                (1.0 + cs) / 2.0,
                -(1.0 + cs),
                (1.0 + cs) / 2.0,
                1.0 + alpha,
                -2.0 * cs,
                1.0 - alpha,
            ),
            FilterMode::BandPass => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cs, 1.0 - alpha),
            FilterMode::Notch => (1.0, -2.0 * cs, 1.0, 1.0 + alpha, -2.0 * cs, 1.0 - alpha),
            FilterMode::Peak => (
                1.0 + alpha * a,
                -2.0 * cs,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cs,
                1.0 - alpha / a,
            ),
            FilterMode::LowShelf => {
                let k = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cs + k),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cs),
                    a * ((a + 1.0) - (a - 1.0) * cs - k),
                    (a + 1.0) + (a - 1.0) * cs + k,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cs),
                    (a + 1.0) + (a - 1.0) * cs - k,
                )
            }
            FilterMode::HighShelf => {
                let k = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cs + k),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cs),
                    a * ((a + 1.0) + (a - 1.0) * cs - k),
                    (a + 1.0) - (a - 1.0) * cs + k,
                    2.0 * ((a - 1.0) - (a + 1.0) * cs),
                    (a + 1.0) - (a - 1.0) * cs - k,
                )
            }
        };
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }

    /// Magnitude response of one section at `freq_hz`, in dB.
    #[must_use]
    pub fn magnitude_db(&self, freq_hz: f64, sample_rate: f64) -> f64 {
        let w = 2.0 * PI * freq_hz / sample_rate;
        // H(z) at z = e^{jw}: (b0 + b1 z^-1 + b2 z^-2) / (1 + a1 z^-1 + a2 z^-2)
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = -(self.b1 * s1 + self.b2 * s2);
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = -(self.a1 * s1 + self.a2 * s2);
        let num = nr * nr + ni * ni;
        let den = (dr * dr + di * di).max(f64::MIN_POSITIVE);
        10.0 * (num / den).max(1e-30).log10()
    }
}

/// A complete filter configuration, used by the Filter UI curve
/// (`magnitude_db`) without needing the audio-thread instance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilterSettings {
    /// Response type.
    pub mode: FilterMode,
    /// Cutoff or centre frequency in Hz.
    pub freq_hz: f32,
    /// Quality factor.
    pub q: f32,
    /// Gain in dB (peak and shelf modes only).
    pub gain_db: f32,
    /// 12 or 24 dB/oct.
    pub slope: Slope,
}

impl Default for FilterSettings {
    fn default() -> Self {
        Self {
            mode: FilterMode::LowPass,
            freq_hz: 1000.0,
            q: DEFAULT_Q,
            gain_db: 0.0,
            slope: Slope::Db12,
        }
    }
}

impl FilterSettings {
    /// Reads settings from a parameter block laid out as [`filter_params`].
    #[must_use]
    pub fn from_params(params: &ParamBlock) -> Self {
        Self {
            mode: FilterMode::from_index(read_param(params, &PARAMS, idx::MODE)),
            freq_hz: read_param(params, &PARAMS, idx::FREQ_HZ),
            q: read_param(params, &PARAMS, idx::Q),
            gain_db: read_param(params, &PARAMS, idx::GAIN_DB),
            slope: Slope::from_index(read_param(params, &PARAMS, idx::SLOPE)),
        }
    }

    /// Coefficients of one section.
    #[must_use]
    pub fn coeffs(&self, sample_rate: u32) -> BiquadCoeffs {
        BiquadCoeffs::rbj(
            self.mode,
            f64::from(self.freq_hz),
            f64::from(self.q),
            f64::from(self.gain_db),
            f64::from(sample_rate),
        )
    }

    /// Total magnitude response at `freq_hz`, in dB, including the slope
    /// (cascade).
    #[must_use]
    pub fn magnitude_db(&self, freq_hz: f32, sample_rate: u32) -> f32 {
        let one = self
            .coeffs(sample_rate)
            .magnitude_db(f64::from(freq_hz), f64::from(sample_rate));
        (one * self.slope.sections() as f64) as f32
    }
}

/// Default `q` exactly as written in R-DSP-02 (0.7071, the Butterworth Q
/// rounded to 4 places). The literal is kept so the persisted default
/// matches the spec.
#[allow(clippy::approx_constant)]
pub const DEFAULT_Q: f32 = 0.7071;

/// Slot indices of [`filter_params`].
pub mod idx {
    /// `mode`
    pub const MODE: usize = 0;
    /// `freq_hz`
    pub const FREQ_HZ: usize = 1;
    /// `q`
    pub const Q: usize = 2;
    /// `gain_db`
    pub const GAIN_DB: usize = 3;
    /// `slope`
    pub const SLOPE: usize = 4;
}

static PARAMS: [ParamDesc; 5] = [
    ParamDesc {
        key: "mode",
        name: "Mode",
        unit: ParamUnit::None,
        min: 0.0,
        max: 6.0,
        default: 0.0,
        scale: ParamScale::Linear,
        smoothing_ms: 0.0,
        choices: &[
            "low_pass",
            "high_pass",
            "band_pass",
            "notch",
            "peak",
            "low_shelf",
            "high_shelf",
        ],
    },
    ParamDesc {
        key: "freq_hz",
        name: "Frequency",
        unit: ParamUnit::Hz,
        min: 20.0,
        max: 20_000.0,
        default: 1000.0,
        scale: ParamScale::Log,
        smoothing_ms: 30.0,
        choices: &[],
    },
    ParamDesc {
        key: "q",
        name: "Q",
        unit: ParamUnit::None,
        min: 0.1,
        max: 18.0,
        default: DEFAULT_Q,
        scale: ParamScale::Log,
        smoothing_ms: 20.0,
        choices: &[],
    },
    ParamDesc {
        key: "gain_db",
        name: "Gain",
        unit: ParamUnit::Db,
        min: -24.0,
        max: 24.0,
        default: 0.0,
        scale: ParamScale::Db,
        smoothing_ms: 20.0,
        choices: &[],
    },
    ParamDesc {
        key: "slope",
        name: "Slope",
        unit: ParamUnit::None,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        scale: ParamScale::Linear,
        smoothing_ms: 0.0,
        choices: &["db_12", "db_24"],
    },
];

/// Parameter table of [`Filter`] (§3.3).
#[must_use]
pub fn filter_params() -> &'static [ParamDesc] {
    &PARAMS
}

/// Coefficients are recomputed at most once per this many samples (R-DSP-02).
pub const COEFF_UPDATE_INTERVAL: u32 = 16;

/// Per-channel TDF-II state for up to two sections: `[section][z1, z2]`.
type State = [[f64; 2]; 2];

/// Filter device (R-DSP-02).
///
/// - `freq_hz` is smoothed in the log domain over 30 ms; `q` and `gain_db`
///   are smoothed linearly over 20 ms (R-DSP-05). These are parameter
///   interpolations, not coefficient interpolations.
/// - Coefficients are recomputed from the smoothed parameters at most every
///   [`COEFF_UPDATE_INTERVAL`] samples, and only when the parameters differ
///   from the last computation. The update phase carries across blocks, so
///   output does not depend on block size (R-ENG-06).
/// - `mode` and `slope` are read once per block and take effect at the next
///   coefficient update point. Switching to 24 dB/oct starts the second
///   section from zero state.
/// - The state is kept in `f64`. Non-finite state (for example after a NaN
///   input) is cleared at the end of the block.
#[derive(Debug, Clone)]
pub struct Filter {
    sample_rate: u32,
    freq: LogSmoother,
    q: Smoother,
    gain: Smoother,
    mode: FilterMode,
    slope: Slope,
    active_sections: usize,
    coeffs: BiquadCoeffs,
    /// Parameters the current coefficients were computed from.
    computed: Option<(FilterMode, f32, f32, f32)>,
    countdown: u32,
    state_l: State,
    state_r: State,
}

impl Default for Filter {
    fn default() -> Self {
        Self::new()
    }
}

impl Filter {
    /// A new instance at the default sample rate (48 kHz).
    #[must_use]
    pub fn new() -> Self {
        let mut f = Self {
            sample_rate: DEFAULT_SAMPLE_RATE,
            freq: LogSmoother::new(PARAMS[idx::FREQ_HZ].default, 0),
            q: Smoother::new(PARAMS[idx::Q].default, 0),
            gain: Smoother::new(PARAMS[idx::GAIN_DB].default, 0),
            mode: FilterMode::LowPass,
            slope: Slope::Db12,
            active_sections: 1,
            coeffs: BiquadCoeffs::IDENTITY,
            computed: None,
            countdown: 0,
            state_l: [[0.0; 2]; 2],
            state_r: [[0.0; 2]; 2],
        };
        f.configure();
        f
    }

    fn configure(&mut self) {
        let sr = self.sample_rate;
        self.freq.set_ramp_ms(PARAMS[idx::FREQ_HZ].smoothing_ms, sr);
        self.q.set_ramp_ms(PARAMS[idx::Q].smoothing_ms, sr);
        self.gain.set_ramp_ms(PARAMS[idx::GAIN_DB].smoothing_ms, sr);
    }

    /// The settings the current coefficients were computed from (smoothed
    /// values, not the targets).
    #[must_use]
    pub fn current_settings(&self) -> FilterSettings {
        let (mode, freq_hz, q, gain_db) = self.computed.unwrap_or((
            self.mode,
            self.freq.current(),
            self.q.current(),
            self.gain.current(),
        ));
        let slope = if self.active_sections == 2 {
            Slope::Db24
        } else {
            Slope::Db12
        };
        FilterSettings {
            mode,
            freq_hz,
            q,
            gain_db,
            slope,
        }
    }

    /// Magnitude response of the filter as currently running, in dB at
    /// `freq_hz`, including the slope cascade (for the Filter UI curve).
    /// Before the first `process` this is the identity (0 dB).
    #[must_use]
    pub fn magnitude_db(&self, freq_hz: f32) -> f32 {
        let one = self
            .coeffs
            .magnitude_db(f64::from(freq_hz), f64::from(self.sample_rate));
        (one * self.active_sections as f64) as f32
    }

    #[inline]
    fn tick(c: &BiquadCoeffs, z: &mut [f64; 2], x: f64) -> f64 {
        let y = c.b0 * x + z[0];
        z[0] = c.b1 * x - c.a1 * y + z[1];
        z[1] = c.b2 * x - c.a2 * y;
        y
    }

    fn sanitize(state: &mut State) {
        if state.iter().flatten().any(|z| !z.is_finite()) {
            *state = [[0.0; 2]; 2];
            return;
        }
        for z in state.iter_mut().flatten() {
            if z.abs() < 1e-30 {
                *z = 0.0; // flush denormal-range values
            }
        }
    }
}

impl Processor for Filter {
    fn params(&self) -> &'static [ParamDesc] {
        &PARAMS
    }

    fn set_sample_rate(&mut self, sample_rate: u32, _max_block: usize) {
        self.sample_rate = sample_rate.max(1);
        self.configure();
        self.reset();
    }

    fn reset(&mut self) {
        self.freq.reset();
        self.q.reset();
        self.gain.reset();
        self.coeffs = BiquadCoeffs::IDENTITY;
        self.computed = None;
        self.countdown = 0;
        self.active_sections = self.slope.sections();
        self.state_l = [[0.0; 2]; 2];
        self.state_r = [[0.0; 2]; 2];
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, params: &ParamBlock) {
        let frames = frames.min(left.len()).min(right.len());
        let s = FilterSettings::from_params(params);
        self.mode = s.mode;
        self.slope = s.slope;
        self.freq.set_target(s.freq_hz);
        self.q.set_target(s.q);
        self.gain.set_target(s.gain_db);
        let sr = f64::from(self.sample_rate);

        for (l, r) in left[..frames].iter_mut().zip(right[..frames].iter_mut()) {
            let f = self.freq.next_value();
            let q = self.q.next_value();
            let g = self.gain.next_value();
            if self.countdown == 0 {
                self.countdown = COEFF_UPDATE_INTERVAL;
                let key = (self.mode, f, q, g);
                if self.computed != Some(key) {
                    self.coeffs =
                        BiquadCoeffs::rbj(self.mode, f64::from(f), f64::from(q), f64::from(g), sr);
                    self.computed = Some(key);
                }
                let sections = self.slope.sections();
                if sections != self.active_sections {
                    if sections == 2 {
                        self.state_l[1] = [0.0; 2];
                        self.state_r[1] = [0.0; 2];
                    }
                    self.active_sections = sections;
                }
            }
            self.countdown -= 1;

            let c = self.coeffs;
            let mut yl = f64::from(*l);
            let mut yr = f64::from(*r);
            for k in 0..self.active_sections {
                yl = Self::tick(&c, &mut self.state_l[k], yl);
                yr = Self::tick(&c, &mut self.state_r[k], yr);
            }
            *l = yl as f32;
            *r = yr as f32;
        }
        Self::sanitize(&mut self.state_l);
        Self::sanitize(&mut self.state_r);
    }
}

#[cfg(test)]
#[allow(clippy::approx_constant)] // spec literals (0.7071)
mod tests {
    use super::*;

    #[test]
    fn cookbook_magnitudes() {
        let sr = 48_000.0;
        let lp = BiquadCoeffs::rbj(FilterMode::LowPass, 1000.0, 0.7071, 0.0, sr);
        assert!((lp.magnitude_db(1000.0, sr) + 3.01).abs() < 0.02);
        assert!(lp.magnitude_db(10.0, sr).abs() < 0.01);
        let bp = BiquadCoeffs::rbj(FilterMode::BandPass, 1000.0, 2.0, 0.0, sr);
        assert!(bp.magnitude_db(1000.0, sr).abs() < 1e-6);
        let ls = BiquadCoeffs::rbj(FilterMode::LowShelf, 1000.0, 0.7071, 6.0, sr);
        assert!((ls.magnitude_db(20.0, sr) - 6.0).abs() < 0.05);
        let hs = BiquadCoeffs::rbj(FilterMode::HighShelf, 1000.0, 0.7071, -6.0, sr);
        assert!((hs.magnitude_db(20_000.0, sr) + 6.0).abs() < 0.1);
        let notch = BiquadCoeffs::rbj(FilterMode::Notch, 1000.0, 1.0, 0.0, sr);
        assert!(notch.magnitude_db(1000.0, sr) < -100.0);
        let s24 = FilterSettings {
            slope: Slope::Db24,
            ..FilterSettings::default()
        };
        assert!((s24.magnitude_db(1000.0, 48_000) + 6.02).abs() < 0.05);
    }
}
