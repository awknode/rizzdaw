//! Compressor device (R-DSP-03).

use std::sync::Arc;
use std::sync::atomic::Ordering;

use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::processor::{AtomicF32, ParamBlock, Processor};

use crate::key::{KeyFilter, KeyedProcessor, StereoKey};
use crate::smoother::Smoother;
use crate::util::{DEFAULT_SAMPLE_RATE, db_to_lin, read_param};

/// Level floor for the detector in dB (avoids `log10(0)`).
const LEVEL_FLOOR_DB: f32 = -200.0;
/// RMS detector window (R-DSP-03: 10 ms).
const RMS_WINDOW_S: f64 = 0.010;

/// Gain computer: the gain change in dB (`<= 0`, before makeup) for
/// detector level `x_db`, threshold `t_db`, ratio `r`, and knee width `w_db`
/// (R-DSP-03, after Giannoulis, Massberg & Reiss, JAES 2012).
///
/// With `y` the static output level:
/// - `2(x−T) < −W`: `y = x`;
/// - `|2(x−T)| ≤ W`: `y = x + (1/R − 1)(x − T + W/2)² / (2W)`;
/// - otherwise: `y = T + (x − T)/R`.
///
/// This returns `y − x`, computed directly so that `R = 1` gives exactly 0.
#[inline]
#[must_use]
pub fn static_curve_gain_db(x_db: f32, t_db: f32, r: f32, w_db: f32) -> f32 {
    let slope = 1.0 / r.max(1.0) - 1.0; // (1/R - 1) <= 0
    let d = x_db - t_db;
    let w = w_db.max(0.0);
    if 2.0 * d < -w {
        0.0
    } else if w > 0.0 && (2.0 * d).abs() <= w {
        let k = d + w / 2.0;
        slope * k * k / (2.0 * w)
    } else {
        slope * d
    }
}

/// Level detector type (R-DSP-03). The discriminant is the `detector`
/// parameter's choice index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Detector {
    /// Sample peak of `max(|L|, |R|)`, with instant attack and a release
    /// over `release_ms`.
    Peak = 0,
    /// RMS of `max(|L|, |R|)` over a 10 ms moving window.
    Rms = 1,
}

impl Detector {
    /// The detector for a choice index.
    #[must_use]
    pub fn from_index(value: f32) -> Self {
        if value >= 0.5 { Self::Rms } else { Self::Peak }
    }
}

/// Slot indices of [`compressor_params`].
pub mod idx {
    /// `threshold_db`
    pub const THRESHOLD_DB: usize = 0;
    /// `ratio`
    pub const RATIO: usize = 1;
    /// `knee_db`
    pub const KNEE_DB: usize = 2;
    /// `attack_ms`
    pub const ATTACK_MS: usize = 3;
    /// `release_ms`
    pub const RELEASE_MS: usize = 4;
    /// `makeup_db`
    pub const MAKEUP_DB: usize = 5;
    /// `mix`
    pub const MIX: usize = 6;
    /// `detector`
    pub const DETECTOR: usize = 7;
    /// `key` (followed by `key_hp` and `key_hp_hz`)
    pub const KEY: usize = 8;
}

const fn cont(
    key: &'static str,
    name: &'static str,
    unit: ParamUnit,
    min: f32,
    max: f32,
    default: f32,
    scale: ParamScale,
) -> ParamDesc {
    ParamDesc {
        key,
        name,
        unit,
        min,
        max,
        default,
        scale,
        smoothing_ms: 20.0,
        choices: &[],
    }
}

static PARAMS: [ParamDesc; 11] = [
    cont(
        "threshold_db",
        "Threshold",
        ParamUnit::Db,
        -60.0,
        0.0,
        -18.0,
        ParamScale::Db,
    ),
    cont(
        "ratio",
        "Ratio",
        ParamUnit::Ratio,
        1.0,
        20.0,
        4.0,
        ParamScale::Log,
    ),
    cont(
        "knee_db",
        "Knee",
        ParamUnit::Db,
        0.0,
        24.0,
        6.0,
        ParamScale::Linear,
    ),
    cont(
        "attack_ms",
        "Attack",
        ParamUnit::Ms,
        0.1,
        200.0,
        10.0,
        ParamScale::Log,
    ),
    cont(
        "release_ms",
        "Release",
        ParamUnit::Ms,
        5.0,
        2000.0,
        120.0,
        ParamScale::Log,
    ),
    cont(
        "makeup_db",
        "Makeup",
        ParamUnit::Db,
        -12.0,
        24.0,
        0.0,
        ParamScale::Db,
    ),
    cont(
        "mix",
        "Mix",
        ParamUnit::Percent,
        0.0,
        100.0,
        100.0,
        ParamScale::Linear,
    ),
    ParamDesc {
        key: "detector",
        name: "Detector",
        unit: ParamUnit::None,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        scale: ParamScale::Linear,
        smoothing_ms: 0.0,
        choices: &["peak", "rms"],
    },
    crate::key::KEY,
    crate::key::HP,
    crate::key::HZ,
];

/// Parameter table of [`Compressor`] (§3.3).
#[must_use]
pub fn compressor_params() -> &'static [ParamDesc] {
    &PARAMS
}

/// One-pole coefficient `exp(-1 / (time_s · sample_rate))` (R-DSP-03).
#[inline]
fn one_pole_coef(time_ms: f32, sample_rate: u32) -> f32 {
    let t = f64::from(time_ms.max(1e-3)) / 1000.0;
    (-1.0 / (t * f64::from(sample_rate))).exp() as f32
}

/// Compressor device (R-DSP-03).
///
/// Per sample:
/// 1. Detector input `d = max(|L|, |R|)` (stereo-linked). The level is a
///    peak follower (instant attack; it decays towards `d` with the release
///    coefficient) or the RMS of `d` over a 10 ms moving window. Both
///    detectors always run, so switching between them is seamless.
/// 2. The gain computer ([`static_curve_gain_db`]) gives the target gain
///    change `g_c <= 0` dB.
/// 3. Ballistics: `g_s = c·g_s + (1−c)·g_c`, with `c` the attack coefficient
///    when `g_c < g_s` (more reduction) and otherwise the release
///    coefficient, `c = exp(-1 / (time_s · sample_rate))`.
/// 4. `wet = x · 10^((g_s + makeup)/20)`, `out = dry·(1−m) + wet·m` with
///    `m = mix/100`.
///
/// All continuous parameters are smoothed linearly over 20 ms (R-DSP-05).
/// Attack and release coefficients are recomputed only while their
/// smoothers are ramping.
///
/// The gain-reduction meter ([`Compressor::gain_reduction_meter`]) holds
/// the current reduction as a **positive** number of dB (`-g_s`), written
/// once per block.
#[derive(Debug)]
pub struct Compressor {
    key_filter: KeyFilter,
    sample_rate: u32,
    threshold: Smoother,
    ratio: Smoother,
    knee: Smoother,
    attack_ms: Smoother,
    release_ms: Smoother,
    makeup: Smoother,
    mix: Smoother,
    attack_coef: f32,
    release_coef: f32,
    coefs_valid: bool,
    peak_env: f32,
    rms_buf: Box<[f32]>,
    rms_pos: usize,
    rms_sum: f64,
    gain_db: f32,
    meter: Arc<AtomicF32>,
}

impl Default for Compressor {
    fn default() -> Self {
        Self::new()
    }
}

impl Compressor {
    /// A new instance at the default sample rate (48 kHz). Allocates the RMS
    /// window.
    #[must_use]
    pub fn new() -> Self {
        let sm = |i: usize| Smoother::new(PARAMS[i].default, 0);
        let mut c = Self {
            key_filter: KeyFilter::default(),
            sample_rate: DEFAULT_SAMPLE_RATE,
            threshold: sm(idx::THRESHOLD_DB),
            ratio: sm(idx::RATIO),
            knee: sm(idx::KNEE_DB),
            attack_ms: sm(idx::ATTACK_MS),
            release_ms: sm(idx::RELEASE_MS),
            makeup: sm(idx::MAKEUP_DB),
            mix: sm(idx::MIX),
            attack_coef: 0.0,
            release_coef: 0.0,
            coefs_valid: false,
            peak_env: 0.0,
            rms_buf: Box::new([]),
            rms_pos: 0,
            rms_sum: 0.0,
            gain_db: 0.0,
            meter: Arc::new(AtomicF32::new(0.0)),
        };
        c.configure();
        c
    }

    /// The gain-reduction meter slot shared with the UI. The value is the
    /// current reduction in dB as a positive number (0 = no reduction).
    #[must_use]
    pub fn gain_reduction_meter(&self) -> Arc<AtomicF32> {
        Arc::clone(&self.meter)
    }

    /// The current gain reduction in dB (positive).
    #[must_use]
    pub fn gain_reduction_db(&self) -> f32 {
        -self.gain_db
    }

    fn smoothers(&mut self) -> [&mut Smoother; 7] {
        [
            &mut self.threshold,
            &mut self.ratio,
            &mut self.knee,
            &mut self.attack_ms,
            &mut self.release_ms,
            &mut self.makeup,
            &mut self.mix,
        ]
    }

    fn configure(&mut self) {
        let sr = self.sample_rate;
        for (i, s) in self.smoothers().into_iter().enumerate() {
            s.set_ramp_ms(PARAMS[i].smoothing_ms, sr);
        }
        let len = (RMS_WINDOW_S * f64::from(sr)).round().max(1.0) as usize;
        if self.rms_buf.len() != len {
            self.rms_buf = vec![0.0; len].into_boxed_slice();
        }
    }

    #[inline]
    fn rms_push(&mut self, sq: f32) -> f32 {
        let len = self.rms_buf.len();
        if len == 0 {
            return sq.sqrt();
        }
        let old = self.rms_buf[self.rms_pos];
        self.rms_buf[self.rms_pos] = sq;
        self.rms_sum += f64::from(sq) - f64::from(old);
        self.rms_pos += 1;
        if self.rms_pos == len {
            self.rms_pos = 0;
            // Recompute exactly once per window to cancel rounding drift.
            self.rms_sum = self.rms_buf.iter().map(|&v| f64::from(v)).sum();
        }
        (self.rms_sum.max(0.0) / len as f64).sqrt() as f32
    }
}

impl Processor for Compressor {
    fn params(&self) -> &'static [ParamDesc] {
        &PARAMS
    }

    fn set_sample_rate(&mut self, sample_rate: u32, _max_block: usize) {
        self.sample_rate = sample_rate.max(1);
        self.configure();
        self.reset();
    }

    fn reset(&mut self) {
        self.key_filter = KeyFilter::default();
        for s in self.smoothers() {
            s.reset();
        }
        self.coefs_valid = false;
        self.peak_env = 0.0;
        self.rms_buf.fill(0.0);
        self.rms_pos = 0;
        self.rms_sum = 0.0;
        self.gain_db = 0.0;
        self.meter.store(0.0, Ordering::Relaxed);
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, params: &ParamBlock) {
        self.process_keyed(left, right, frames, params, None);
    }

    fn process_with_key(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        frames: usize,
        params: &ParamBlock,
        key: Option<(&[f32], &[f32])>,
    ) {
        self.process_keyed(left, right, frames, params, key.map(Into::into));
    }
}

impl KeyedProcessor for Compressor {
    fn process_keyed(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        frames: usize,
        params: &ParamBlock,
        key: Option<StereoKey<'_>>,
    ) {
        let frames = frames.min(left.len()).min(right.len());
        for (i, s) in self.smoothers().into_iter().enumerate() {
            s.set_target(read_param(params, &PARAMS, i));
        }
        let detector = Detector::from_index(read_param(params, &PARAMS, idx::DETECTOR));
        let sr = self.sample_rate;

        let key = self.key_filter.select(key, params, &PARAMS, idx::KEY, sr);
        for (i, (l, r)) in left[..frames]
            .iter_mut()
            .zip(right[..frames].iter_mut())
            .enumerate()
        {
            let times_ramping = self.attack_ms.is_active() || self.release_ms.is_active();
            let thr = self.threshold.next_value();
            let ratio = self.ratio.next_value();
            let knee = self.knee.next_value();
            let att = self.attack_ms.next_value();
            let rel = self.release_ms.next_value();
            let makeup = self.makeup.next_value();
            let mix = self.mix.next_value() * 0.01;
            if times_ramping || !self.coefs_valid {
                self.attack_coef = one_pole_coef(att, sr);
                self.release_coef = one_pole_coef(rel, sr);
                self.coefs_valid = true;
            }

            let (dl, dr) = (*l, *r);
            let d = match key {
                Some(key) => self.key_filter.peak(key, i, sr),
                None => dl.abs().max(dr.abs()),
            };
            let d = if d.is_finite() { d } else { 0.0 };
            // Peak follower: instant attack, release towards `d`.
            self.peak_env = if d >= self.peak_env {
                d
            } else {
                self.release_coef * self.peak_env + (1.0 - self.release_coef) * d
            };
            let rms = self.rms_push(d * d);
            let level = match detector {
                Detector::Peak => self.peak_env,
                Detector::Rms => rms,
            };
            let x_db = if level > 0.0 {
                (20.0 * level.log10()).max(LEVEL_FLOOR_DB)
            } else {
                LEVEL_FLOOR_DB
            };
            let target = static_curve_gain_db(x_db, thr, ratio, knee);
            let c = if target < self.gain_db {
                self.attack_coef
            } else {
                self.release_coef
            };
            self.gain_db = c * self.gain_db + (1.0 - c) * target;
            let g = db_to_lin(self.gain_db + makeup);
            *l = dl * (1.0 - mix) + dl * g * mix;
            *r = dr * (1.0 - mix) + dr * g * mix;
        }
        if !self.gain_db.is_finite() {
            self.gain_db = 0.0;
        }
        if !self.peak_env.is_finite() {
            self.peak_env = 0.0;
        }
        self.meter.store(-self.gain_db, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_curve_regions() {
        // Above the knee: y = T + (x - T)/R.
        assert!((static_curve_gain_db(-10.0, -20.0, 4.0, 0.0) + 7.5).abs() < 1e-6);
        // Knee centre: (1/4 - 1)(3)^2 / 12 = -0.5625.
        assert!((static_curve_gain_db(-20.0, -20.0, 4.0, 6.0) + 0.5625).abs() < 1e-6);
        // Below the knee: no change.
        assert_eq!(static_curve_gain_db(-30.0, -20.0, 4.0, 6.0), 0.0);
        // R = 1: exactly zero everywhere.
        for x in [-80.0, -20.0, -19.0, 0.0] {
            assert_eq!(static_curve_gain_db(x, -20.0, 1.0, 6.0), 0.0);
        }
        // Continuity at the knee edges.
        let lo = static_curve_gain_db(-23.0, -20.0, 4.0, 6.0);
        let hi = static_curve_gain_db(-17.0, -20.0, 4.0, 6.0);
        assert!(lo.abs() < 1e-6 && (hi + 2.25).abs() < 1e-5);
    }
}
