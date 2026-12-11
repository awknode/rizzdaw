//! Musical and sample time (SPEC §3.1, D-9, R-ENG-01).
//!
//! - [`Ticks`]: musical time at [`PPQ`] = 960 ticks per quarter note.
//! - [`Samples`]: time in sample frames at the engine rate (or, for
//!   `Clip::source_offset`, at the media's native rate).
//! - [`TempoBpm`]: a validated tempo in `[20.0, 999.0]`, default 120.0.
//! - [`TimeMap`]: tick/sample conversion. Phase 1 only has [`ConstantTempoMap`];
//!   the tempo map arrives in Phase 2 (R-P2-03) behind the same trait.
//!
//! # Conversion rule (SPEC §3.1)
//!
//! `samples = ticks * 60 * sample_rate / (bpm * 960)`, rounded to the nearest
//! sample with ties rounded **away from zero**, always computed from an
//! absolute position (never accumulated). [`ConstantTempoMap`] evaluates this
//! formula exactly using rational integer arithmetic on the exact binary value
//! of the `f64` tempo, so rounding is deterministic and tie cases are exact.

use std::fmt;
use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};

use serde::{Deserialize, Serialize};

/// Ticks per quarter note (beat) (D-9).
pub const PPQ: i64 = 960;
/// Beats per bar in Phase 1 (4/4 meter only, SPEC §3.1).
pub const BEATS_PER_BAR: i64 = 4;
/// Ticks per bar in Phase 1: 4 × 960 = 3840 (SPEC §3.1).
pub const TICKS_PER_BAR: i64 = PPQ * BEATS_PER_BAR;

macro_rules! time_newtype {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub i64);

        impl $name {
            /// Zero.
            pub const ZERO: Self = Self(0);

            /// Returns the raw value.
            #[must_use]
            pub const fn get(self) -> i64 {
                self.0
            }
        }

        impl Add for $name {
            type Output = Self;
            fn add(self, rhs: Self) -> Self {
                Self(self.0 + rhs.0)
            }
        }
        impl Sub for $name {
            type Output = Self;
            fn sub(self, rhs: Self) -> Self {
                Self(self.0 - rhs.0)
            }
        }
        impl AddAssign for $name {
            fn add_assign(&mut self, rhs: Self) {
                self.0 += rhs.0;
            }
        }
        impl SubAssign for $name {
            fn sub_assign(&mut self, rhs: Self) {
                self.0 -= rhs.0;
            }
        }
        impl Neg for $name {
            type Output = Self;
            fn neg(self) -> Self {
                Self(-self.0)
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    };
}

time_newtype!(
    /// Musical time in ticks at 960 PPQ (SPEC §3.1, D-9).
    Ticks
);
time_newtype!(
    /// Time in sample frames (SPEC §3.1).
    Samples
);

impl Ticks {
    /// One beat (quarter note) = 960 ticks.
    pub const BEAT: Self = Self(PPQ);
    /// One 4/4 bar = 3840 ticks.
    pub const BAR: Self = Self(TICKS_PER_BAR);
}

/// Errors from constructing time values.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum TimeError {
    /// Tempo outside `[20.0, 999.0]` or not finite.
    #[error("tempo {0} BPM is outside the allowed range [20, 999]")]
    TempoOutOfRange(f64),
    /// Sample rate of zero.
    #[error("sample rate must be greater than zero")]
    ZeroSampleRate,
}

/// Tempo in beats per minute, validated to `[20.0, 999.0]`; default 120.0 (SPEC §3.1).
///
/// Deserialization validates the range too.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(try_from = "f64", into = "f64")]
pub struct TempoBpm(f64);

impl TempoBpm {
    /// Minimum tempo (inclusive).
    pub const MIN: f64 = 20.0;
    /// Maximum tempo (inclusive).
    pub const MAX: f64 = 999.0;
    /// Default tempo, 120 BPM.
    pub const DEFAULT: Self = Self(120.0);

    /// Validates and wraps a tempo.
    ///
    /// # Errors
    /// [`TimeError::TempoOutOfRange`] if `bpm` is not finite or outside `[20, 999]`.
    pub fn new(bpm: f64) -> Result<Self, TimeError> {
        if bpm.is_finite() && (Self::MIN..=Self::MAX).contains(&bpm) {
            Ok(Self(bpm))
        } else {
            Err(TimeError::TempoOutOfRange(bpm))
        }
    }

    /// Returns the tempo in BPM.
    #[must_use]
    pub const fn get(self) -> f64 {
        self.0
    }
}

impl Default for TempoBpm {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl TryFrom<f64> for TempoBpm {
    type Error = TimeError;
    fn try_from(value: f64) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<TempoBpm> for f64 {
    fn from(value: TempoBpm) -> Self {
        value.0
    }
}

/// Conversion between musical time and sample time (SPEC §3.1).
///
/// Implementations must compute every conversion from the absolute position
/// (never by accumulating deltas) and round to nearest, ties away from zero.
/// Phase 2's tempo map (R-P2-03) implements this same trait.
pub trait TimeMap {
    /// The sample rate the map converts to/from, in Hz.
    fn sample_rate(&self) -> u32;
    /// Absolute tick position → absolute sample position.
    fn ticks_to_samples(&self, ticks: Ticks) -> Samples;
    /// Absolute sample position → absolute tick position (the inverse
    /// conversion, with the same rounding rule).
    fn samples_to_ticks(&self, samples: Samples) -> Ticks;
}

/// Phase 1 time map: one constant tempo (D-9, SPEC §3.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConstantTempoMap {
    tempo: TempoBpm,
    sample_rate: u32,
    /// Exact binary decomposition of the tempo: `tempo = mant * 2^exp`.
    mant: i128,
    exp: i32,
}

impl ConstantTempoMap {
    /// Creates a constant-tempo map.
    ///
    /// # Errors
    /// [`TimeError::ZeroSampleRate`] if `sample_rate == 0`.
    pub fn new(tempo: TempoBpm, sample_rate: u32) -> Result<Self, TimeError> {
        if sample_rate == 0 {
            return Err(TimeError::ZeroSampleRate);
        }
        let (mant, exp) = decompose_positive(tempo.get());
        Ok(Self {
            tempo,
            sample_rate,
            mant,
            exp,
        })
    }

    /// The tempo of this map.
    #[must_use]
    pub const fn tempo(&self) -> TempoBpm {
        self.tempo
    }

    /// Exact `ticks * 60 * sr / (bpm * 960)`, or `None` on overflow.
    fn exact_ticks_to_samples(&self, ticks: i64) -> Option<i64> {
        // bpm = mant * 2^exp
        let mut num = i128::from(ticks).checked_mul(60 * i128::from(self.sample_rate))?;
        let mut den = self.mant.checked_mul(i128::from(PPQ))?;
        if self.exp >= 0 {
            den = checked_shl(den, self.exp)?;
        } else {
            num = checked_shl(num, -self.exp)?;
        }
        i64::try_from(div_round_half_away(num, den)).ok()
    }

    /// Exact `samples * bpm * 960 / (60 * sr)`, or `None` on overflow.
    fn exact_samples_to_ticks(&self, samples: i64) -> Option<i64> {
        let mut num = i128::from(samples)
            .checked_mul(self.mant)?
            .checked_mul(i128::from(PPQ))?;
        let mut den = 60 * i128::from(self.sample_rate);
        if self.exp >= 0 {
            num = checked_shl(num, self.exp)?;
        } else {
            den = checked_shl(den, -self.exp)?;
        }
        i64::try_from(div_round_half_away(num, den)).ok()
    }
}

impl TimeMap for ConstantTempoMap {
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn ticks_to_samples(&self, ticks: Ticks) -> Samples {
        Samples(self.exact_ticks_to_samples(ticks.0).unwrap_or_else(|| {
            // Only reachable for positions far beyond any realistic project
            // length; fall back to f64 with the same rounding rule.
            let v = ticks.0 as f64 * 60.0 * f64::from(self.sample_rate)
                / (self.tempo.get() * PPQ as f64);
            v.round() as i64
        }))
    }

    fn samples_to_ticks(&self, samples: Samples) -> Ticks {
        Ticks(self.exact_samples_to_ticks(samples.0).unwrap_or_else(|| {
            let v = samples.0 as f64 * self.tempo.get() * PPQ as f64
                / (60.0 * f64::from(self.sample_rate));
            v.round() as i64
        }))
    }
}

/// Decomposes a positive, finite `f64` into `(mant, exp)` with
/// `value == mant * 2^exp` exactly and `mant` odd.
fn decompose_positive(value: f64) -> (i128, i32) {
    debug_assert!(value.is_finite() && value > 0.0);
    let bits = value.to_bits();
    let raw_exp = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    let (mut mant, mut exp) = if raw_exp == 0 {
        (frac, -1074)
    } else {
        (frac | (1u64 << 52), raw_exp - 1075)
    };
    let tz = mant.trailing_zeros();
    mant >>= tz;
    exp += tz as i32;
    (i128::from(mant), exp)
}

/// `v * 2^shift` with overflow detection (`shift >= 0`).
fn checked_shl(v: i128, shift: i32) -> Option<i128> {
    let shift = u32::try_from(shift).ok()?;
    if shift >= 127 {
        return if v == 0 { Some(0) } else { None };
    }
    v.checked_mul(1i128 << shift)
}

/// Integer division rounding to nearest, ties away from zero (`den > 0`).
fn div_round_half_away(num: i128, den: i128) -> i128 {
    debug_assert!(den > 0);
    let q = num / den;
    let r = num % den;
    // |r| < den <= i128::MAX / 2 in all reachable cases; use checked to be safe.
    let twice = r.unsigned_abs().saturating_mul(2);
    if twice >= den.unsigned_abs() {
        q + num.signum()
    } else {
        q
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(bpm: f64, sr: u32) -> ConstantTempoMap {
        ConstantTempoMap::new(TempoBpm::new(bpm).unwrap(), sr).unwrap()
    }

    #[test]
    fn constants() {
        assert_eq!(PPQ, 960);
        assert_eq!(TICKS_PER_BAR, 3840);
        assert_eq!(Ticks::BAR, Ticks(3840));
        assert_eq!(Ticks::BEAT, Ticks(960));
    }

    #[test]
    fn one_beat_at_120_48k_is_24000_samples() {
        // SPEC T-02 acceptance and R-ENG-01 example.
        assert_eq!(
            map(120.0, 48_000).ticks_to_samples(Ticks(960)),
            Samples(24_000)
        );
    }

    #[test]
    fn one_tick_at_120_44k1_rounds_to_23() {
        // 22.96875 samples -> 23 (SPEC T-02 acceptance).
        assert_eq!(map(120.0, 44_100).ticks_to_samples(Ticks(1)), Samples(23));
    }

    #[test]
    fn r_eng_01_block_example() {
        // Clip at tick 960 starts at sample 24000; block 512 -> block 46, offset 448.
        let s = map(120.0, 48_000).ticks_to_samples(Ticks(960)).get();
        assert_eq!(s / 512, 46);
        assert_eq!(s % 512, 448);
        assert_eq!(46 * 512, 23_552);
    }

    #[test]
    fn rounding_is_half_away_from_zero() {
        // 120 BPM @ 44.1 kHz: 1 tick = 22.96875 samples; 16 ticks = 367.5 exactly.
        let m = map(120.0, 44_100);
        assert_eq!(m.ticks_to_samples(Ticks(16)), Samples(368));
        assert_eq!(m.ticks_to_samples(Ticks(-16)), Samples(-368));
        assert_eq!(m.ticks_to_samples(Ticks(-1)), Samples(-23));
        assert_eq!(m.ticks_to_samples(Ticks(0)), Samples(0));
        // 15 ticks = 344.53125 -> 345 (nearest), 17 ticks = 390.46875 -> 390.
        assert_eq!(m.ticks_to_samples(Ticks(15)), Samples(345));
        assert_eq!(m.ticks_to_samples(Ticks(17)), Samples(390));
    }

    #[test]
    fn conversion_is_absolute_not_accumulated() {
        let m = map(120.0, 44_100);
        let accumulated: i64 = (0..1000).map(|_| m.ticks_to_samples(Ticks(1)).get()).sum();
        assert_eq!(accumulated, 23_000);
        // 1000 ticks * 22.96875 = 22968.75 -> 22969
        assert_eq!(m.ticks_to_samples(Ticks(1000)), Samples(22_969));
    }

    #[test]
    fn non_integer_tempo_is_exact() {
        // 90.5 BPM @ 48 kHz: one beat = 60*48000/90.5 = 31823.204... -> 31823
        assert_eq!(
            map(90.5, 48_000).ticks_to_samples(Ticks(960)),
            Samples(31_823)
        );
        // 100 BPM @ 48 kHz: one tick = 30 samples exactly.
        assert_eq!(map(100.0, 48_000).ticks_to_samples(Ticks(7)), Samples(210));
    }

    #[test]
    fn samples_to_ticks_inverse() {
        let m = map(120.0, 48_000);
        assert_eq!(m.samples_to_ticks(Samples(24_000)), Ticks(960));
        // 1 tick = 25 samples: 12 samples = 0.48 tick -> 0; 13 = 0.52 -> 1.
        assert_eq!(m.samples_to_ticks(Samples(12)), Ticks(0));
        assert_eq!(m.samples_to_ticks(Samples(13)), Ticks(1));
        assert_eq!(m.samples_to_ticks(Samples(-13)), Ticks(-1));
        // Tie: 120 BPM @ 48 kHz -> samples*960*120/(60*48000) = samples/25;
        // never a tie for integers; at 100 BPM @ 48 kHz, 15 samples = 0.5 tick -> 1.
        let m100 = map(100.0, 48_000);
        assert_eq!(m100.samples_to_ticks(Samples(15)), Ticks(1));
        assert_eq!(m100.samples_to_ticks(Samples(-15)), Ticks(-1));
        // A tick spans more than one sample at these rates, so
        // ticks -> samples -> ticks is the identity.
        for (bpm, sr) in [
            (120.0, 48_000),
            (120.0, 44_100),
            (999.0, 44_100),
            (20.0, 48_000),
            (133.33, 44_100),
        ] {
            let m = map(bpm, sr);
            for t in (-5000..5000).chain([1_000_000, 123_456_789]) {
                let s = m.ticks_to_samples(Ticks(t));
                assert_eq!(m.samples_to_ticks(s), Ticks(t), "bpm {bpm} sr {sr} t {t}");
            }
        }
    }

    #[test]
    fn huge_positions_do_not_panic() {
        let m = map(133.33, 44_100);
        let s = m.ticks_to_samples(Ticks(i64::MAX / 4));
        assert!(s.get() > 0);
        let t = m.samples_to_ticks(Samples(i64::MIN / 4));
        assert!(t.get() < 0);
    }

    #[test]
    fn tempo_validation() {
        assert_eq!(TempoBpm::default().get(), 120.0);
        assert!(TempoBpm::new(20.0).is_ok());
        assert!(TempoBpm::new(999.0).is_ok());
        assert!(TempoBpm::new(19.99).is_err());
        assert!(TempoBpm::new(999.01).is_err());
        assert!(TempoBpm::new(f64::NAN).is_err());
        assert!(TempoBpm::new(f64::INFINITY).is_err());
        assert!(serde_json::from_str::<TempoBpm>("5.0").is_err());
        assert_eq!(
            serde_json::from_str::<TempoBpm>("140.0").unwrap().get(),
            140.0
        );
        assert_eq!(
            ConstantTempoMap::new(TempoBpm::DEFAULT, 0),
            Err(TimeError::ZeroSampleRate)
        );
    }
}
