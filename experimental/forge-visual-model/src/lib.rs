//! Pure graphical model for the Forge curved ADSR law.
//!
//! This crate is presentation mathematics only. It has no audio callback,
//! mutable voice state, GUI dependency or host ABI. Release geometry is always
//! relative to gate-off because the note-off time is host state, not an
//! envelope property.

/// Forge envelope instances exposed by the stable parameter catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvelopeId {
    Env1,
    Env2,
    Env3,
}

impl EnvelopeId {
    pub const ALL: [Self; 3] = [Self::Env1, Self::Env2, Self::Env3];

    pub const fn stem(self) -> &'static str {
        match self {
            Self::Env1 => "env1",
            Self::Env2 => "env2",
            Self::Env3 => "env3",
        }
    }

    pub fn control_key(self, field: ControlField) -> String {
        format!("{}.{}", self.stem(), field.suffix())
    }

    pub fn control_descriptors(self) -> [ControlDescriptor; 8] {
        [
            self.descriptor(ControlField::Attack),
            self.descriptor(ControlField::Decay),
            self.descriptor(ControlField::Sustain),
            self.descriptor(ControlField::Release),
            self.descriptor(ControlField::AttackCurve),
            self.descriptor(ControlField::DecayCurve),
            self.descriptor(ControlField::ReleaseCurve),
            self.descriptor(ControlField::Retrigger),
        ]
    }

    fn descriptor(self, field: ControlField) -> ControlDescriptor {
        let (unit, minimum, maximum, default, taper) = match field {
            ControlField::Attack => ("s", 0.0, 10.0, 0.005, ControlTaper::Linear),
            ControlField::Decay => ("s", 0.001, 20.0, 0.2, ControlTaper::Log),
            ControlField::Sustain => ("r", 0.0, 1.0, 0.8, ControlTaper::Linear),
            ControlField::Release => ("s", 0.001, 20.0, 0.2, ControlTaper::Log),
            ControlField::AttackCurve | ControlField::DecayCurve | ControlField::ReleaseCurve => {
                ("%", -100.0, 100.0, 0.0, ControlTaper::Linear)
            }
            ControlField::Retrigger => {
                ("", 0.0, 2.0, 0.0, ControlTaper::Choice(&RETRIGGER_CHOICES))
            }
        };
        ControlDescriptor {
            key: self.control_key(field),
            field,
            unit,
            minimum,
            maximum,
            default,
            taper,
            smoothing_ms: match taper {
                ControlTaper::Linear | ControlTaper::Log => 5.0,
                ControlTaper::Choice(_) => 0.0,
            },
        }
    }
}

/// Forge parameter taper metadata relevant to presentation/gesture mapping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlTaper {
    Linear,
    Log,
    Choice(&'static [&'static str]),
}

/// Retrigger choice labels in stable catalog order.
pub const RETRIGGER_CHOICES: [&str; 3] = ["restart", "legato", "reset-to-zero"];

/// Stable envelope control field. Numeric ordering matches the catalog rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlField {
    Attack,
    Decay,
    Sustain,
    Release,
    AttackCurve,
    DecayCurve,
    ReleaseCurve,
    Retrigger,
}

impl ControlField {
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Attack => "attack",
            Self::Decay => "decay",
            Self::Sustain => "sustain",
            Self::Release => "release",
            Self::AttackCurve => "attack_curve",
            Self::DecayCurve => "decay_curve",
            Self::ReleaseCurve => "release_curve",
            Self::Retrigger => "retrigger",
        }
    }
}

/// Stable control metadata needed by presentation code. `Retrigger` choices
/// are `restart`, `legato`, `reset-to-zero` at indices 0, 1 and 2.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlDescriptor {
    pub key: String,
    pub field: ControlField,
    pub unit: &'static str,
    pub minimum: f32,
    pub maximum: f32,
    pub default: f32,
    pub taper: ControlTaper,
    pub smoothing_ms: f32,
}

/// Plain control values using stable descriptor units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdsrControlValues {
    pub attack_s: f32,
    pub decay_s: f32,
    pub sustain: f32,
    pub release_s: f32,
    pub attack_curve_percent: f32,
    pub decay_curve_percent: f32,
    pub release_curve_percent: f32,
}

impl Default for AdsrControlValues {
    fn default() -> Self {
        Self {
            attack_s: 0.005,
            decay_s: 0.2,
            sustain: 0.8,
            release_s: 0.2,
            attack_curve_percent: 0.0,
            decay_curve_percent: 0.0,
            release_curve_percent: 0.0,
        }
    }
}

/// Timed curved segments. Sustain is intentionally absent: it has constant
/// level while gated and no mathematical endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvelopeStage {
    Attack,
    Decay,
    Release,
}

impl EnvelopeStage {
    pub const fn domain(self) -> (f32, f32) {
        match self {
            Self::Attack => (0.0, 10.0),
            Self::Decay | Self::Release => (0.001, 20.0),
        }
    }

    pub const fn control_field(self) -> ControlField {
        match self {
            Self::Attack => ControlField::Attack,
            Self::Decay => ControlField::Decay,
            Self::Release => ControlField::Release,
        }
    }

    pub const fn curve_field(self) -> ControlField {
        match self {
            Self::Attack => ControlField::AttackCurve,
            Self::Decay => ControlField::DecayCurve,
            Self::Release => ControlField::ReleaseCurve,
        }
    }
}

fn sanitize(value: f32, minimum: f32, maximum: f32) -> f32 {
    if value.is_finite() {
        value.clamp(minimum, maximum)
    } else {
        minimum
    }
}

fn sanitize_unit(value: f32) -> f32 {
    sanitize(value, 0.0, 1.0)
}

fn sanitize_curve(value: f32) -> f32 {
    sanitize(value, -100.0, 100.0)
}

impl AdsrControlValues {
    /// Values after the exact Forge envelope input sanitation/clamping law.
    pub fn sanitized(self) -> Self {
        Self {
            attack_s: sanitize(self.attack_s, 0.0, 10.0),
            decay_s: sanitize(self.decay_s, 0.001, 20.0),
            sustain: sanitize_unit(self.sustain),
            release_s: sanitize(self.release_s, 0.001, 20.0),
            attack_curve_percent: sanitize_curve(self.attack_curve_percent),
            decay_curve_percent: sanitize_curve(self.decay_curve_percent),
            release_curve_percent: sanitize_curve(self.release_curve_percent),
        }
    }

    pub fn seconds(self, stage: EnvelopeStage) -> f32 {
        match stage {
            EnvelopeStage::Attack => self.attack_s,
            EnvelopeStage::Decay => self.decay_s,
            EnvelopeStage::Release => self.release_s,
        }
    }

    pub fn curve_percent(self, stage: EnvelopeStage) -> f32 {
        match stage {
            EnvelopeStage::Attack => self.attack_curve_percent,
            EnvelopeStage::Decay => self.decay_curve_percent,
            EnvelopeStage::Release => self.release_curve_percent,
        }
    }
}

/// Integer frame count after Forge's seconds sanitation and nearest-frame
/// rounding law. A zero sample rate produces zero frames, as in direct use of
/// the underlying arithmetic, but point geometry requiring seconds returns
/// `None` for that rate.
pub fn segment_frame_count(stage: EnvelopeStage, seconds: f32, sample_rate_hz: u32) -> u64 {
    let (minimum, maximum) = stage.domain();
    let seconds = f64::from(sanitize(seconds, minimum, maximum));
    (seconds * f64::from(sample_rate_hz)).round().max(0.0) as u64
}

pub fn frame_count_for_values(
    stage: EnvelopeStage,
    values: AdsrControlValues,
    sample_rate_hz: u32,
) -> u64 {
    segment_frame_count(stage, values.seconds(stage), sample_rate_hz)
}

/// Exact rational curve warp: percent `-100` is logarithmic/fast-start, zero
/// linear, and percent `+100` exponential/slow-start.
pub fn shape(progress: f64, curve_percent: f32) -> f64 {
    let x = progress.clamp(0.0, 1.0);
    let c = f64::from(sanitize_curve(curve_percent)) / 100.0;
    if c == 0.0 {
        return x;
    }
    let s = 1.0 + 3.0 * c.abs();
    if c > 0.0 {
        x / (s + (1.0 - s) * x)
    } else {
        s * x / (1.0 + (s - 1.0) * x)
    }
}

/// Exact algebraic inverse of [`shape`] for normalized shape output. Inputs
/// outside `[0,1]` are clamped in the same way as the upstream inverse helper.
pub fn shape_inverse(normalized_level: f64, curve_percent: f32) -> f64 {
    let y = normalized_level.clamp(0.0, 1.0);
    let c = f64::from(sanitize_curve(curve_percent)) / 100.0;
    if c == 0.0 {
        return y;
    }
    let s = 1.0 + 3.0 * c.abs();
    let x = if c > 0.0 {
        s * y / (1.0 + (s - 1.0) * y)
    } else {
        y / (s - (s - 1.0) * y)
    };
    x.clamp(0.0, 1.0)
}

fn endpoint_level(stage: EnvelopeStage, values: AdsrControlValues) -> f32 {
    match stage {
        EnvelopeStage::Attack => 1.0,
        EnvelopeStage::Decay => values.sanitized().sustain,
        EnvelopeStage::Release => 0.0,
    }
}

fn curve_for(stage: EnvelopeStage, values: AdsrControlValues) -> f32 {
    values.sanitized().curve_percent(stage)
}

/// Forward normalized interpolation coordinate before endpoint mapping.
pub fn normalized_segment_level(
    stage: EnvelopeStage,
    values: AdsrControlValues,
    start_level: f32,
    level: f32,
) -> Option<f64> {
    if !start_level.is_finite() || !level.is_finite() {
        return None;
    }
    let start = f64::from(sanitize_unit(start_level));
    let level = f64::from(level);
    let end = f64::from(endpoint_level(stage, values));
    let normalized = match stage {
        EnvelopeStage::Attack | EnvelopeStage::Decay => {
            let span = end - start;
            if span == 0.0 {
                return None;
            }
            (level - start) / span
        }
        EnvelopeStage::Release => {
            if start == 0.0 {
                return None;
            }
            1.0 - level / start
        }
    };
    (normalized.is_finite() && (0.0..=1.0).contains(&normalized)).then_some(normalized)
}

/// Forward level at a segment-local normalized progress. Attack and decay use
/// linear endpoint interpolation of the shaped coordinate; release is
/// multiplicative (`start * (1-shaped)`) exactly as in Forge.
pub fn segment_level(
    stage: EnvelopeStage,
    values: AdsrControlValues,
    start_level: f32,
    progress: f64,
) -> f32 {
    let start = f64::from(sanitize_unit(start_level));
    let shaped = shape(progress, curve_for(stage, values));
    let level = match stage {
        EnvelopeStage::Attack => start + (1.0 - start) * shaped,
        EnvelopeStage::Decay => {
            let end = f64::from(endpoint_level(stage, values));
            start + (end - start) * shaped
        }
        EnvelopeStage::Release => start * (1.0 - shaped),
    };
    if level.is_finite() {
        level.clamp(0.0, 1.0) as f32
    } else {
        0.0
    }
}

/// One mathematical time/level output point. `time_s` is segment-local and
/// uses the integer-rounded frame duration divided by sample rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapedLevelPoint {
    pub progress: f64,
    pub time_s: f64,
    pub level: f32,
}

pub fn shaped_level_point(
    stage: EnvelopeStage,
    values: AdsrControlValues,
    start_level: f32,
    progress: f64,
    sample_rate_hz: u32,
) -> Option<ShapedLevelPoint> {
    if sample_rate_hz == 0 || !progress.is_finite() || !(0.0..=1.0).contains(&progress) {
        return None;
    }
    let frames = frame_count_for_values(stage, values, sample_rate_hz);
    let duration_s = frames as f64 / f64::from(sample_rate_hz);
    Some(ShapedLevelPoint {
        progress,
        time_s: progress * duration_s,
        level: segment_level(stage, values, start_level, progress),
    })
}

/// Canonical geometry for one envelope. Attack/decay times are relative to
/// note-on; release times are independently relative to gate-off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnvelopeGeometry {
    pub attack_end: TimeLevelPoint,
    pub decay_end: TimeLevelPoint,
    pub sustain_level: f32,
    pub release_start: TimeLevelPoint,
    pub release_end: TimeLevelPoint,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeLevelPoint {
    pub time_s: f64,
    pub level: f32,
}

pub fn envelope_geometry(
    values: AdsrControlValues,
    sample_rate_hz: u32,
    release_start_level: f32,
) -> Option<EnvelopeGeometry> {
    if sample_rate_hz == 0 || !release_start_level.is_finite() {
        return None;
    }
    let values = values.sanitized();
    let rate = f64::from(sample_rate_hz);
    let attack_s =
        frame_count_for_values(EnvelopeStage::Attack, values, sample_rate_hz) as f64 / rate;
    let decay_s =
        frame_count_for_values(EnvelopeStage::Decay, values, sample_rate_hz) as f64 / rate;
    let release_s =
        frame_count_for_values(EnvelopeStage::Release, values, sample_rate_hz) as f64 / rate;
    Some(EnvelopeGeometry {
        attack_end: TimeLevelPoint {
            time_s: attack_s,
            level: 1.0,
        },
        decay_end: TimeLevelPoint {
            time_s: attack_s + decay_s,
            level: values.sustain,
        },
        sustain_level: values.sustain,
        release_start: TimeLevelPoint {
            time_s: 0.0,
            level: sanitize_unit(release_start_level),
        },
        release_end: TimeLevelPoint {
            time_s: release_s,
            level: 0.0,
        },
    })
}

/// Strict inverse of a normalized horizontal gesture. Coordinates outside the
/// visible normalized window, non-finite values and times outside the stage's
/// Forge domain are unavailable rather than silently clamped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InverseTimeGesture {
    pub requested_s: f64,
    pub dsp_seconds: f32,
    pub frames: u64,
    pub effective_time_s: f64,
}

pub fn inverse_time_gesture(
    stage: EnvelopeStage,
    normalized_x: f64,
    visible_window_s: f64,
    sample_rate_hz: u32,
) -> Option<InverseTimeGesture> {
    if sample_rate_hz == 0
        || !normalized_x.is_finite()
        || !visible_window_s.is_finite()
        || !(0.0..=1.0).contains(&normalized_x)
        || visible_window_s < 0.0
    {
        return None;
    }
    let requested_s = normalized_x * visible_window_s;
    let (minimum, maximum) = stage.domain();
    if requested_s < f64::from(minimum) || requested_s > f64::from(maximum) {
        return None;
    }
    let dsp_seconds = requested_s as f32;
    let frames = segment_frame_count(stage, dsp_seconds, sample_rate_hz);
    Some(InverseTimeGesture {
        requested_s,
        dsp_seconds,
        frames,
        effective_time_s: frames as f64 / f64::from(sample_rate_hz),
    })
}

/// Strict inverse of a normalized mathematical (upward-positive) vertical
/// gesture for sustain or any unit-level control coordinate.
pub fn inverse_unit_level(normalized_y: f64) -> Option<f32> {
    (normalized_y.is_finite() && (0.0..=1.0).contains(&normalized_y)).then_some(normalized_y as f32)
}

/// Strict inverse of segment progress at an observed level. Returns `None`
/// when endpoint mapping is flat, the level lies outside the endpoints, or the
/// curve has no unique mathematical progress for that request.
pub fn inverse_stage_progress(
    stage: EnvelopeStage,
    values: AdsrControlValues,
    start_level: f32,
    level: f32,
) -> Option<f64> {
    let normalized = normalized_segment_level(stage, values, start_level, level)?;
    Some(shape_inverse(normalized, curve_for(stage, values)))
}

/// Invert the curve parameter at fixed interior normalized progress.
///
/// `normalized_shape_output` is the rational warp coordinate before endpoint
/// mapping. At progress endpoints 0 or 1 every curve gives the same output, so
/// no unique curve exists. Returns percent in `[-100,100]`.
pub fn inverse_curve_percent(progress: f64, normalized_shape_output: f64) -> Option<f32> {
    if !progress.is_finite()
        || !normalized_shape_output.is_finite()
        || progress <= 0.0
        || progress >= 1.0
        || !(0.0..=1.0).contains(&normalized_shape_output)
    {
        return None;
    }
    let x = progress;
    let y = normalized_shape_output;
    if (y - x).abs() <= f64::EPSILON {
        return Some(0.0);
    }
    let c = if y < x {
        let s = x * (1.0 - y) / (y * (1.0 - x));
        (s - 1.0) / 3.0
    } else {
        let s = y * (1.0 - x) / (x * (1.0 - y));
        -(s - 1.0) / 3.0
    };
    (c.is_finite() && (-1.0 - 1e-12..=1.0 + 1e-12).contains(&c))
        .then_some((c.clamp(-1.0, 1.0) * 100.0) as f32)
}

/// Forge gate retrigger modes in catalog choice order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetriggerMode {
    Restart,
    Legato,
    ResetToZero,
}

/// Visual attack start state after a retrigger. Legato carries an exact
/// inverse-progress frame position; restart carries the current level; reset
/// starts at zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RetriggerVisualState {
    pub start_level: f32,
    pub legato_initial_frame: Option<u64>,
}

pub fn retrigger_visual_state(
    mode: RetriggerMode,
    current_level: f32,
    attack_s: f32,
    attack_curve_percent: f32,
    sample_rate_hz: u32,
) -> RetriggerVisualState {
    let current = sanitize_unit(current_level);
    match mode {
        RetriggerMode::Restart => RetriggerVisualState {
            start_level: current,
            legato_initial_frame: None,
        },
        RetriggerMode::ResetToZero => RetriggerVisualState {
            start_level: 0.0,
            legato_initial_frame: None,
        },
        RetriggerMode::Legato => {
            let frames = segment_frame_count(EnvelopeStage::Attack, attack_s, sample_rate_hz);
            let initial = (shape_inverse(f64::from(current), attack_curve_percent) * frames as f64)
                .round()
                .max(0.0) as u64;
            RetriggerVisualState {
                start_level: 0.0,
                legato_initial_frame: Some(initial),
            }
        }
    }
}

#[cfg(test)]
mod tests;
