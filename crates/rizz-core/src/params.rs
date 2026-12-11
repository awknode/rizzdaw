//! Parameter descriptors (SPEC §3.3).
//!
//! Each built-in device publishes a `&'static [ParamDesc]`. The **index** of a
//! descriptor in that slice is the slot index in the device's
//! [`crate::processor::ParamBlock`]; the **key** is the stable, persisted
//! identifier. Parameter keys are part of the file format and must never be
//! renamed without a migration (R-FILE-04).

use serde::{Deserialize, Serialize};

/// Display/semantic unit of a parameter (SPEC §3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamUnit {
    /// Decibels.
    Db,
    /// Hertz.
    Hz,
    /// Ratio (e.g. compressor ratio `n:1`).
    Ratio,
    /// Milliseconds.
    Ms,
    /// Percent.
    Percent,
    /// Stereo pan position, -1 (left) .. +1 (right).
    Pan,
    /// Unitless (including enumerated choices).
    None,
}

/// Mapping between a parameter's plain value and its normalized `[0, 1]`
/// control position (SPEC §3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamScale {
    /// Linear between `min` and `max`.
    Linear,
    /// Logarithmic (geometric) between `min` and `max`; requires `min > 0`.
    Log,
    /// Decibel scale: linear in dB between `min` and `max` dB.
    /// (Plain values are already in dB; this marks the control taper.)
    Db,
}

/// Static description of one device parameter (SPEC §3.3).
///
/// Refinement of §3.3: `choices` is added so enumerated parameters (for example
/// a filter `mode`) can be described. When `choices` is non-empty the
/// parameter is discrete: its plain value is the choice index as `f32`
/// (`min = 0`, `max = choices.len() - 1`), and `choices[i]` is the stable,
/// persisted snake_case token for index `i`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParamDesc {
    /// Stable snake_case key, persisted in project files. Never rename
    /// without a migration.
    pub key: &'static str,
    /// Human-readable display name.
    pub name: &'static str,
    /// Unit.
    pub unit: ParamUnit,
    /// Minimum plain value (inclusive).
    pub min: f32,
    /// Maximum plain value (inclusive).
    pub max: f32,
    /// Default plain value.
    pub default: f32,
    /// Control taper.
    pub scale: ParamScale,
    /// Audio-thread smoothing time for value changes, in milliseconds
    /// (0 = no smoothing; discrete parameters should use 0).
    pub smoothing_ms: f32,
    /// Choice tokens for enumerated parameters; empty for continuous ones.
    pub choices: &'static [&'static str],
}

/// Problems found by [`ParamDesc::check`].
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ParamDescError {
    /// Key is empty or not snake_case ASCII.
    #[error("parameter key {0:?} is not snake_case")]
    BadKey(&'static str),
    /// `min >= max` or non-finite bounds.
    #[error("parameter {0:?} has an invalid range")]
    BadRange(&'static str),
    /// Default outside `[min, max]`.
    #[error("parameter {0:?} default is outside its range")]
    BadDefault(&'static str),
    /// Log scale with `min <= 0`.
    #[error("parameter {0:?} uses a log scale with a non-positive minimum")]
    BadLogRange(&'static str),
    /// Choices inconsistent with the range.
    #[error("parameter {0:?} choices do not match its range")]
    BadChoices(&'static str),
    /// Negative or non-finite smoothing.
    #[error("parameter {0:?} has invalid smoothing")]
    BadSmoothing(&'static str),
}

impl ParamDesc {
    /// Whether this is an enumerated (discrete) parameter.
    #[must_use]
    pub const fn is_discrete(&self) -> bool {
        !self.choices.is_empty()
    }

    /// Clamps a plain value to `[min, max]` (rounding to an index for discrete
    /// parameters). Non-finite input yields the default.
    #[must_use]
    pub fn clamp(&self, value: f32) -> f32 {
        if !value.is_finite() {
            return self.default;
        }
        let v = value.clamp(self.min, self.max);
        if self.is_discrete() { v.round() } else { v }
    }

    /// Plain value → normalized `[0, 1]` control position.
    #[must_use]
    pub fn normalize(&self, value: f32) -> f32 {
        let v = self.clamp(value);
        let n = match self.scale {
            ParamScale::Linear | ParamScale::Db => (v - self.min) / (self.max - self.min),
            ParamScale::Log => (v / self.min).ln() / (self.max / self.min).ln(),
        };
        n.clamp(0.0, 1.0)
    }

    /// Normalized `[0, 1]` control position → plain value.
    #[must_use]
    pub fn denormalize(&self, normalized: f32) -> f32 {
        let n = if normalized.is_finite() {
            normalized.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let v = match self.scale {
            ParamScale::Linear | ParamScale::Db => self.min + n * (self.max - self.min),
            ParamScale::Log => self.min * (self.max / self.min).powf(n),
        };
        self.clamp(v)
    }

    /// Looks up the choice index of a persisted token.
    #[must_use]
    pub fn choice_index(&self, token: &str) -> Option<usize> {
        self.choices.iter().position(|c| *c == token)
    }

    /// Checks the descriptor for internal consistency (used by tests of every
    /// device's descriptor table).
    ///
    /// # Errors
    /// The first [`ParamDescError`] found.
    pub fn check(&self) -> Result<(), ParamDescError> {
        if !is_snake_case(self.key) {
            return Err(ParamDescError::BadKey(self.key));
        }
        if !(self.min.is_finite() && self.max.is_finite() && self.min < self.max) {
            return Err(ParamDescError::BadRange(self.key));
        }
        if !(self.default.is_finite() && (self.min..=self.max).contains(&self.default)) {
            return Err(ParamDescError::BadDefault(self.key));
        }
        if self.scale == ParamScale::Log && self.min <= 0.0 {
            return Err(ParamDescError::BadLogRange(self.key));
        }
        if self.is_discrete()
            && (self.min != 0.0
                || self.max != (self.choices.len() - 1) as f32
                || self.choices.iter().any(|c| !is_snake_case(c)))
        {
            return Err(ParamDescError::BadChoices(self.key));
        }
        if !(self.smoothing_ms.is_finite() && self.smoothing_ms >= 0.0) {
            return Err(ParamDescError::BadSmoothing(self.key));
        }
        Ok(())
    }
}

/// Whether `s` is non-empty lowercase ASCII snake_case (`[a-z][a-z0-9_]*`).
#[must_use]
pub fn is_snake_case(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some('a'..='z'))
        && chars.all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_'))
        && !s.ends_with('_')
        && !s.contains("__")
}

/// Looks up a descriptor by key in a descriptor table.
#[must_use]
pub fn find_param<'a>(descs: &'a [ParamDesc], key: &str) -> Option<(usize, &'a ParamDesc)> {
    descs.iter().enumerate().find(|(_, d)| d.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREQ: ParamDesc = ParamDesc {
        key: "freq_hz",
        name: "Frequency",
        unit: ParamUnit::Hz,
        min: 20.0,
        max: 20_000.0,
        default: 1000.0,
        scale: ParamScale::Log,
        smoothing_ms: 20.0,
        choices: &[],
    };
    const MODE: ParamDesc = ParamDesc {
        key: "mode",
        name: "Mode",
        unit: ParamUnit::None,
        min: 0.0,
        max: 2.0,
        default: 0.0,
        scale: ParamScale::Linear,
        smoothing_ms: 0.0,
        choices: &["low_pass", "high_pass", "band_pass"],
    };

    #[test]
    fn descriptors_check() {
        assert_eq!(FREQ.check(), Ok(()));
        assert_eq!(MODE.check(), Ok(()));
        let bad = ParamDesc {
            key: "FreqHz",
            ..FREQ
        };
        assert!(matches!(bad.check(), Err(ParamDescError::BadKey(_))));
        let bad = ParamDesc { min: 0.0, ..FREQ };
        assert!(matches!(bad.check(), Err(ParamDescError::BadLogRange(_))));
        let bad = ParamDesc {
            default: 1e6,
            ..FREQ
        };
        assert!(matches!(bad.check(), Err(ParamDescError::BadDefault(_))));
        let bad = ParamDesc { max: 3.0, ..MODE };
        assert!(matches!(bad.check(), Err(ParamDescError::BadChoices(_))));
    }

    #[test]
    fn normalize_round_trip() {
        for v in [20.0f32, 100.0, 1000.0, 20_000.0] {
            let back = FREQ.denormalize(FREQ.normalize(v));
            assert!((back - v).abs() / v < 1e-4, "{v} -> {back}");
        }
        assert!((FREQ.normalize(632.455_5) - 0.5).abs() < 1e-4);
        assert_eq!(MODE.clamp(1.4), 1.0);
        assert_eq!(MODE.clamp(f32::NAN), 0.0);
        assert_eq!(MODE.choice_index("band_pass"), Some(2));
    }

    #[test]
    fn snake_case_rule() {
        assert!(is_snake_case("freq_hz"));
        assert!(is_snake_case("q"));
        assert!(!is_snake_case(""));
        assert!(!is_snake_case("_x"));
        assert!(!is_snake_case("x__y"));
        assert!(!is_snake_case("Gain"));
        assert_eq!(find_param(&[FREQ, MODE], "mode").map(|(i, _)| i), Some(1));
    }
}
