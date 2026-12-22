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

/// Sample rates required for FW4a vector qualification.
pub const FW4A_SAMPLE_RATES: [u32; 3] = [44_100, 48_000, 96_000];

pub use manifold_pack_spectral::pack::EQ8_RESPONSE_BINS;

/// Exact upstream EQ8 meter-bin frequency map: 20 Hz..20 kHz, log-spaced by
/// `1000^(band/(bins-1))`. Returns `None` outside the published meter domain.
pub fn eq8_meter_frequency_hz(band: usize) -> Option<f32> {
    if band >= EQ8_RESPONSE_BINS {
        return None;
    }
    Some(20.0 * 1000.0_f32.powf(band as f32 / (EQ8_RESPONSE_BINS - 1) as f32))
}

/// Machine vector comparing the actual upstream EQ8 factory meter binding to
/// the upstream direct response query at the same frequency. Values are dB.
#[derive(Clone, Debug, PartialEq)]
pub struct Eq8MeterVector {
    pub sample_rate_hz: u32,
    pub meter_db: [f32; EQ8_RESPONSE_BINS],
    pub direct_db: [f32; EQ8_RESPONSE_BINS],
    pub max_abs_direct_delta: f32,
    pub first_frequency_hz: f32,
    pub last_frequency_hz: f32,
    pub min_log_ratio: f32,
    pub max_log_ratio: f32,
    pub all_finite: bool,
    pub meter_at_bin_count_unavailable: bool,
}

/// Measure an actual upstream EQ8 factory node after enabling band1 low shelf
/// at 150 Hz with +12 dB gain and resetting smoothing state to target.
pub fn measure_eq8_meter_vector(sample_rate_hz: u32) -> Option<Eq8MeterVector> {
    use manifold_node::CustomNodeFactory;
    use manifold_pack_spectral::eq8::{self, Eq8};

    let sample_rate = sample_rate_hz as f32;
    let config = manifold_node::CustomNodeConfig::new();
    let factory = manifold_pack_spectral::pack::eq8_factory();
    let mut node = factory.prepare(&config, sample_rate, 128).ok()?;
    for (id, value) in [(0, 1.0), (2, 150.0), (3, 12.0)] {
        if !node.set_parameter(id, value) {
            return None;
        }
    }
    node.reset();

    let mut direct = Eq8::new(sample_rate, eq8::defaults());
    for (id, value) in [(0, 1.0), (2, 150.0), (3, 12.0)] {
        if !direct.set_parameter(id, value) {
            return None;
        }
    }
    direct.reset();

    let mut meter_db = [f32::NAN; EQ8_RESPONSE_BINS];
    let mut direct_db = [f32::NAN; EQ8_RESPONSE_BINS];
    let mut max_abs_direct_delta = 0.0f32;
    let mut all_finite = true;
    for band in 0..EQ8_RESPONSE_BINS {
        let meter = node.meter(band)?;
        let frequency = eq8_meter_frequency_hz(band)?;
        let direct_value = direct.response_db_at(frequency)?;
        meter_db[band] = meter;
        direct_db[band] = direct_value;
        max_abs_direct_delta = max_abs_direct_delta.max((meter - direct_value).abs());
        all_finite &= meter.is_finite() && direct_value.is_finite();
    }
    let mut min_log_ratio = f32::INFINITY;
    let mut max_log_ratio = 0.0f32;
    for band in 1..EQ8_RESPONSE_BINS {
        let ratio = eq8_meter_frequency_hz(band)? / eq8_meter_frequency_hz(band - 1)?;
        min_log_ratio = min_log_ratio.min(ratio);
        max_log_ratio = max_log_ratio.max(ratio);
    }
    Some(Eq8MeterVector {
        sample_rate_hz,
        meter_db,
        direct_db,
        max_abs_direct_delta,
        first_frequency_hz: eq8_meter_frequency_hz(0)?,
        last_frequency_hz: eq8_meter_frequency_hz(EQ8_RESPONSE_BINS - 1)?,
        min_log_ratio,
        max_log_ratio,
        all_finite,
        meter_at_bin_count_unavailable: node.meter(EQ8_RESPONSE_BINS).is_none(),
    })
}

fn dynamics_sign(value: f32) -> i8 {
    if value > 0.0 {
        1
    } else if value < 0.0 {
        -1
    } else {
        0
    }
}

/// Real multiband-dynamics meter vectors for one quiet and one loud 1 kHz
/// stereo sine. Values are signed dB: upward expansion positive, downward
/// compression negative.
#[derive(Clone, Debug, PartialEq)]
pub struct DynamicsMeterVector {
    pub sample_rate_hz: u32,
    pub quiet_db: [f32; 3],
    pub loud_db: [f32; 3],
    pub quiet_signs: [i8; 3],
    pub loud_signs: [i8; 3],
    pub quiet_mid_positive: bool,
    pub loud_mid_negative: bool,
    pub meter_band3_unavailable: bool,
}

fn measure_dynamics_once(sample_rate_hz: u32, amplitude: f32) -> Option<([f32; 3], bool)> {
    use manifold_pack_fx::multiband_dynamics::{
        MultibandDynamics, PARAM_ATTACK_MS, PARAM_DOWN_RATIO, PARAM_RELEASE_MS, PARAM_THRESHOLD_DB,
        PARAM_UP_DEPTH,
    };

    let sample_rate = sample_rate_hz as f32;
    let mut node = MultibandDynamics::new(sample_rate);
    for (id, value) in [
        (PARAM_THRESHOLD_DB, -16.0),
        (PARAM_DOWN_RATIO, 8.0),
        (PARAM_UP_DEPTH, 0.85),
        (PARAM_ATTACK_MS, 1.0),
        (PARAM_RELEASE_MS, 50.0),
    ] {
        if !node.set_parameter(id, value) {
            return None;
        }
    }
    let frames = (sample_rate_hz / 10).max(1) as usize;
    let input: Vec<f32> = (0..frames)
        .map(|index| {
            amplitude * (std::f32::consts::TAU * 1_000.0 * index as f32 / sample_rate).sin()
        })
        .collect();
    let mut left = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    node.process_planar([&input, &input], [&mut left, &mut right]);
    let mut values = [0.0; 3];
    for (band, value) in values.iter_mut().enumerate() {
        *value = node.meter(band)?;
    }
    Some((values, node.meter(3).is_none()))
}

pub fn measure_dynamics_meter_vector(sample_rate_hz: u32) -> Option<DynamicsMeterVector> {
    let (quiet_db, quiet_outside) = measure_dynamics_once(sample_rate_hz, 0.008)?;
    let (loud_db, loud_outside) = measure_dynamics_once(sample_rate_hz, 0.75)?;
    let quiet_signs = quiet_db.map(dynamics_sign);
    let loud_signs = loud_db.map(dynamics_sign);
    Some(DynamicsMeterVector {
        sample_rate_hz,
        quiet_db,
        loud_db,
        quiet_signs,
        loud_signs,
        quiet_mid_positive: quiet_db[1] > 0.0,
        loud_mid_negative: loud_db[1] < 0.0,
        meter_band3_unavailable: quiet_outside && loud_outside,
    })
}

pub const TRANSFER_PLOT_SAMPLE_COUNT: usize = 65;
pub const FW4B_SAMPLE_RATE_HZ: u32 = 48_000;
pub const FW4B_FOLDS: f32 = 2.5;
pub const FW4B_SYMMETRY: f32 = 0.0;
pub const FW4B_DAMP_HZ: f32 = 14_000.0;
pub const FW4B_MIX: f32 = 1.0;
pub const MOUNT_CURVE_DEFAULT_DRIVE: f32 = 0.45;
pub const MOUNT_CURVE_DEFAULT_SYMMETRY: f32 = 0.5;

/// Input x coordinate used by upstream `mountCurve`: 65 points inclusive over
/// `[-1, 1]`.
pub fn transfer_plot_input(index: usize) -> Option<f32> {
    if index >= TRANSFER_PLOT_SAMPLE_COUNT {
        return None;
    }
    Some(-1.0 + 2.0 * index as f32 / (TRANSFER_PLOT_SAMPLE_COUNT - 1) as f32)
}

/// Upstream generic `mountCurve` default sampler mathematics. This is
/// presentation math for comparison only; it is not a wavefolder model.
pub fn mount_curve_default_sample(x: f32, drive: f32, symmetry: f32) -> f32 {
    let driven = 1.0 + drive * 6.0;
    ((x + (symmetry - 0.5) * 0.6) * driven).tanh() / driven.tanh()
}

fn measure_wavefolder_step_sample(topology: usize, x: f32) -> Option<f32> {
    use manifold_pack_fx::wavefolder::{DEFAULTS, NUM_TOPOLOGIES, Wavefolder};

    if topology >= NUM_TOPOLOGIES || !x.is_finite() {
        return None;
    }
    let mut initial = DEFAULTS;
    initial[0] = topology as f32;
    initial[1] = FW4B_FOLDS;
    initial[2] = FW4B_SYMMETRY;
    initial[3] = FW4B_DAMP_HZ;
    initial[4] = FW4B_MIX;
    let mut processor = Wavefolder::new(FW4B_SAMPLE_RATE_HZ as f32, initial);
    processor.reset();
    let input = [0.0, x];
    let mut left = [0.0; 2];
    let mut right = [0.0; 2];
    processor.process_planar([&input, &input], [&mut left, &mut right]);
    Some(left[1])
}

fn measure_wavefolder_ramp_sample(topology: usize, x: f32) -> Option<f32> {
    use manifold_pack_fx::wavefolder::{DEFAULTS, NUM_TOPOLOGIES, Wavefolder};

    if topology >= NUM_TOPOLOGIES || !x.is_finite() {
        return None;
    }
    let mut initial = DEFAULTS;
    initial[0] = topology as f32;
    initial[1] = FW4B_FOLDS;
    initial[2] = FW4B_SYMMETRY;
    initial[3] = FW4B_DAMP_HZ;
    initial[4] = FW4B_MIX;
    let mut processor = Wavefolder::new(FW4B_SAMPLE_RATE_HZ as f32, initial);
    processor.reset();
    const FRAMES: usize = 64;
    let input: Vec<f32> = (0..FRAMES)
        .map(|index| x * index as f32 / (FRAMES - 1) as f32)
        .collect();
    let mut left = vec![0.0; FRAMES];
    let mut right = vec![0.0; FRAMES];
    processor.process_planar([&input, &input], [&mut left, &mut right]);
    left.last().copied()
}

fn sign_nonzero(value: f32) -> i8 {
    if value > 0.0 {
        1
    } else if value < 0.0 {
        -1
    } else {
        0
    }
}

/// Controlled input/output measurements of the real upstream wavefolder at
/// the same sample coordinates used by `mountCurve`. These are not raw
/// memoryless `fold_raw` values: the real processor includes anti-aliasing,
/// DC blocking, tone damping, smoothing and history.
#[derive(Clone, Debug, PartialEq)]
pub struct WavefolderTransferVector {
    pub topology: usize,
    pub sample_rate_hz: u32,
    pub folds: f32,
    pub symmetry: f32,
    pub damp_hz: f32,
    pub mix: f32,
    pub input: [f32; TRANSFER_PLOT_SAMPLE_COUNT],
    pub ui_default_output: [f32; TRANSFER_PLOT_SAMPLE_COUNT],
    pub step_output: [f32; TRANSFER_PLOT_SAMPLE_COUNT],
    pub ramp_output: [f32; TRANSFER_PLOT_SAMPLE_COUNT],
    pub max_abs_ui_step_delta: f32,
    pub ui_step_sign_mismatch_count: usize,
    pub max_abs_step_ramp_delta: f32,
    pub path_dependent_sample_count: usize,
    pub raw_static_transfer_available: bool,
}

pub fn measure_wavefolder_transfer_vector(topology: usize) -> Option<WavefolderTransferVector> {
    if topology >= manifold_pack_fx::wavefolder::NUM_TOPOLOGIES {
        return None;
    }
    let mut input = [0.0; TRANSFER_PLOT_SAMPLE_COUNT];
    let mut ui_default_output = [0.0; TRANSFER_PLOT_SAMPLE_COUNT];
    let mut step_output = [0.0; TRANSFER_PLOT_SAMPLE_COUNT];
    let mut ramp_output = [0.0; TRANSFER_PLOT_SAMPLE_COUNT];
    let mut max_abs_ui_step_delta = 0.0f32;
    let mut ui_step_sign_mismatch_count = 0usize;
    let mut max_abs_step_ramp_delta = 0.0f32;
    let mut path_dependent_sample_count = 0usize;
    for index in 0..TRANSFER_PLOT_SAMPLE_COUNT {
        let x = transfer_plot_input(index)?;
        let ui =
            mount_curve_default_sample(x, MOUNT_CURVE_DEFAULT_DRIVE, MOUNT_CURVE_DEFAULT_SYMMETRY);
        let step = measure_wavefolder_step_sample(topology, x)?;
        let ramp = measure_wavefolder_ramp_sample(topology, x)?;
        input[index] = x;
        ui_default_output[index] = ui;
        step_output[index] = step;
        ramp_output[index] = ramp;
        max_abs_ui_step_delta = max_abs_ui_step_delta.max((ui - step).abs());
        if sign_nonzero(ui) != 0
            && sign_nonzero(step) != 0
            && sign_nonzero(ui) != sign_nonzero(step)
        {
            ui_step_sign_mismatch_count += 1;
        }
        let path_delta = (step - ramp).abs();
        max_abs_step_ramp_delta = max_abs_step_ramp_delta.max(path_delta);
        if path_delta > 0.0001 {
            path_dependent_sample_count += 1;
        }
    }
    Some(WavefolderTransferVector {
        topology,
        sample_rate_hz: FW4B_SAMPLE_RATE_HZ,
        folds: FW4B_FOLDS,
        symmetry: FW4B_SYMMETRY,
        damp_hz: FW4B_DAMP_HZ,
        mix: FW4B_MIX,
        input,
        ui_default_output,
        step_output,
        ramp_output,
        max_abs_ui_step_delta,
        ui_step_sign_mismatch_count,
        max_abs_step_ramp_delta,
        path_dependent_sample_count,
        raw_static_transfer_available: false,
    })
}

pub const OSCILLATOR_CYCLE_SAMPLES: usize = 2048;
pub const CANONICAL_RECIPE_FRAME_COUNT: usize = 9;

/// Exact normalized frame-axis coordinate used by the canonical Forge
/// oscillator waveform preview. Input positions outside the descriptor ratio
/// domain are clamped before frame selection; non-finite input is unavailable
/// in this strict presentation model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OscillatorFrameCoordinate {
    pub requested_position: f32,
    pub effective_position: f32,
    pub frame_position: f32,
    pub first_frame: usize,
    pub second_frame: usize,
    pub frame_mix: f32,
}

pub fn oscillator_frame_coordinate(
    position: f32,
    frame_count: usize,
) -> Option<OscillatorFrameCoordinate> {
    if !position.is_finite() || frame_count == 0 {
        return None;
    }
    let last = frame_count - 1;
    let effective_position = position.clamp(0.0, 1.0);
    let frame_position = effective_position * last as f32;
    let first_frame = frame_position as usize;
    let second_frame = (first_frame + 1).min(last);
    Some(OscillatorFrameCoordinate {
        requested_position: position,
        effective_position,
        frame_position,
        first_frame,
        second_frame,
        frame_mix: frame_position.fract(),
    })
}

/// Sample the linear adjacent-frame waveform preview at one cycle index. The
/// frames are inputs prepared by the canonical recipe/DSP owner; this function
/// owns only presentation interpolation geometry.
pub fn oscillator_waveform_sample(
    frames: &[[f32; OSCILLATOR_CYCLE_SAMPLES]],
    position: f32,
    cycle_index: usize,
) -> Option<f32> {
    if cycle_index >= OSCILLATOR_CYCLE_SAMPLES {
        return None;
    }
    let coordinate = oscillator_frame_coordinate(position, frames.len())?;
    let a = frames.get(coordinate.first_frame)?;
    let b = frames.get(coordinate.second_frame)?;
    Some(a[cycle_index] + coordinate.frame_mix * (b[cycle_index] - a[cycle_index]))
}

/// Geometry summary for one oscillator waveform truth vector.
#[derive(Clone, Debug, PartialEq)]
pub struct OscillatorWaveformVectorSummary {
    pub coordinate: OscillatorFrameCoordinate,
    pub first_sample: f32,
    pub center_sample: f32,
    pub last_sample: f32,
    pub min_sample: f32,
    pub max_sample: f32,
    pub mean_sample: f64,
    pub all_finite: bool,
}

pub fn summarize_oscillator_waveform(
    frames: &[[f32; OSCILLATOR_CYCLE_SAMPLES]],
    position: f32,
) -> Option<OscillatorWaveformVectorSummary> {
    let coordinate = oscillator_frame_coordinate(position, frames.len())?;
    let a = frames.get(coordinate.first_frame)?;
    let b = frames.get(coordinate.second_frame)?;
    let mut min_sample = f32::INFINITY;
    let mut max_sample = f32::NEG_INFINITY;
    let mut sum = 0.0f64;
    let mut all_finite = true;
    let mut first_sample = 0.0;
    let mut center_sample = 0.0;
    let mut last_sample = 0.0;
    for index in 0..OSCILLATOR_CYCLE_SAMPLES {
        let sample = a[index] + coordinate.frame_mix * (b[index] - a[index]);
        if index == 0 {
            first_sample = sample;
        }
        if index == OSCILLATOR_CYCLE_SAMPLES / 2 {
            center_sample = sample;
        }
        if index == OSCILLATOR_CYCLE_SAMPLES - 1 {
            last_sample = sample;
        }
        min_sample = min_sample.min(sample);
        max_sample = max_sample.max(sample);
        sum += f64::from(sample);
        all_finite &= sample.is_finite();
    }
    Some(OscillatorWaveformVectorSummary {
        coordinate,
        first_sample,
        center_sample,
        last_sample,
        min_sample,
        max_sample,
        mean_sample: sum / OSCILLATOR_CYCLE_SAMPLES as f64,
        all_finite,
    })
}

/// Exact bit key for an f32 presentation input. Using bits rather than numeric
/// equality is deliberately conservative: `0.0`/`-0.0` and distinct NaN
/// payloads do not share cache entries.
pub fn f32_input_bits(value: f32) -> u32 {
    value.to_bits()
}

/// Exact bit key for an f64 presentation input.
pub fn f64_input_bits(value: f64) -> u64 {
    value.to_bits()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InvalidationCounters {
    pub hits: usize,
    pub builds: usize,
}

/// Single-current-entry presentation geometry cache. It owns no audio state
/// and performs no invalidation guessing: an exactly equal key is a hit, any
/// different key or explicit invalidation rebuilds exactly once on next use.
#[derive(Clone, Debug)]
pub struct InvalidatingGeometryCache<K, V> {
    key: Option<K>,
    value: Option<V>,
    counters: InvalidationCounters,
}

impl<K, V> Default for InvalidatingGeometryCache<K, V> {
    fn default() -> Self {
        Self {
            key: None,
            value: None,
            counters: InvalidationCounters::default(),
        }
    }
}

impl<K: PartialEq, V> InvalidatingGeometryCache<K, V> {
    pub fn counters(&self) -> InvalidationCounters {
        self.counters
    }

    pub fn invalidate(&mut self) {
        self.key = None;
        self.value = None;
    }

    pub fn get_or_build(&mut self, key: K, build: impl FnOnce() -> V) -> &V {
        if self.key.as_ref() == Some(&key) {
            self.counters.hits += 1;
        } else {
            self.value = Some(build());
            self.key = Some(key);
            self.counters.builds += 1;
        }
        self.value.as_ref().expect("cache value after build")
    }
}

pub const FORGE_MIDI_CHANNELS: u8 = 16;
pub const FORGE_MIDI_PITCHES: u8 = 128;
pub const FORGE_INPUT_LANES: usize = 32;
pub const FORGE_MAX_HOST_EVENTS_PER_BLOCK: usize = 256;

/// Host-neutral MIDI/input event shape used for visual activity and input-lane
/// ownership semantics. `sample` is host block metadata used only to validate
/// deterministic nondecreasing input order; this model does not render audio
/// or schedule DSP events.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MidiInputEvent {
    NoteOn {
        sample: u32,
        channel: u8,
        pitch: u8,
        note_id: i32,
        velocity: f32,
    },
    NoteOff {
        sample: u32,
        channel: u8,
        pitch: u8,
        note_id: i32,
    },
    Sustain {
        sample: u32,
        on: bool,
    },
    Pressure {
        sample: u32,
        value: f32,
    },
    Wheel {
        sample: u32,
        value: f32,
    },
    Bend {
        sample: u32,
        value: f32,
    },
    AllNotesOff {
        sample: u32,
    },
    Panic {
        sample: u32,
    },
}

impl MidiInputEvent {
    pub fn sample(self) -> u32 {
        match self {
            Self::NoteOn { sample, .. }
            | Self::NoteOff { sample, .. }
            | Self::Sustain { sample, .. }
            | Self::Pressure { sample, .. }
            | Self::Wheel { sample, .. }
            | Self::Bend { sample, .. }
            | Self::AllNotesOff { sample }
            | Self::Panic { sample } => sample,
        }
    }

    fn valid(self) -> bool {
        let key = |channel, pitch, id| {
            channel < FORGE_MIDI_CHANNELS && pitch < FORGE_MIDI_PITCHES && id >= 0
        };
        match self {
            Self::NoteOn {
                channel,
                pitch,
                note_id,
                velocity,
                ..
            } => key(channel, pitch, note_id) && (0.0..=1.0).contains(&velocity),
            Self::NoteOff {
                channel,
                pitch,
                note_id,
                ..
            } => key(channel, pitch, note_id),
            Self::Pressure { value, .. } | Self::Wheel { value, .. } => {
                (0.0..=1.0).contains(&value)
            }
            Self::Bend { value, .. } => (-1.0..=1.0).contains(&value),
            _ => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MidiInputError {
    TooManyEvents,
    InvalidEvent,
    NonMonotonicSamples,
}

/// Input-side gate emitted by lane ownership. It is not a rendered voice and
/// does not include envelope-tail lifetime.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MidiVisualGate {
    NoteOn { lane: u8, pitch: u8, velocity: f32 },
    NoteOff { lane: u8 },
    Panic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MidiInputLaneSnapshot {
    pub lane: u8,
    pub key: u16,
    pub note_id: i32,
    pub age: u64,
    pub sustained: bool,
}

/// Snapshot suitable for MIDI activity and voice/lane indicators. Occupancy is
/// input-lane ownership only: held plus sustained/deferred lanes. It is not a
/// count of audible DSP voices or envelope tails.
#[derive(Clone, Debug, PartialEq)]
pub struct MidiVoiceIndicatorSnapshot {
    pub activity_edge: bool,
    pub sustain_pedal: bool,
    pub occupied_lane_count: usize,
    pub active_held_count: usize,
    pub sustained_count: usize,
    pub lane_capacity: usize,
    pub occupied_lanes: Vec<MidiInputLaneSnapshot>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MidiInputTransition {
    pub event_index: usize,
    pub gates: Vec<MidiVisualGate>,
    pub snapshot: MidiVoiceIndicatorSnapshot,
}

/// Strict visual input-state model mirroring the canonical Forge live adapter
/// ownership boundary. Hosts own event capture, visual decay/hold timing and
/// audio rendering. This model intentionally has no wall-clock/frame decay:
/// `activity_edge` is true exactly for a nonempty accepted input batch.
#[derive(Clone, Debug, PartialEq)]
pub struct MidiVoiceIndicatorModel {
    key_lane: [u8; 2048],
    lane_key: [u16; FORGE_INPUT_LANES],
    lane_note_id: [i32; FORGE_INPUT_LANES],
    lane_age: [u64; FORGE_INPUT_LANES],
    sustained: [bool; FORGE_INPUT_LANES],
    sustain: bool,
    serial: u64,
}

impl Default for MidiVoiceIndicatorModel {
    fn default() -> Self {
        Self {
            key_lane: [u8::MAX; 2048],
            lane_key: [u16::MAX; FORGE_INPUT_LANES],
            lane_note_id: [-1; FORGE_INPUT_LANES],
            lane_age: [0; FORGE_INPUT_LANES],
            sustained: [false; FORGE_INPUT_LANES],
            sustain: false,
            serial: 0,
        }
    }
}

impl MidiVoiceIndicatorModel {
    pub fn key(channel: u8, pitch: u8) -> usize {
        usize::from(channel.min(15)) * 128 + usize::from(pitch.min(127))
    }

    fn lane_for(&self, key: usize, note_id: i32) -> u8 {
        (0..FORGE_INPUT_LANES)
            .find(|&lane| {
                self.lane_key[lane] == key as u16
                    && self.lane_note_id[lane] == note_id
                    && !self.sustained[lane]
            })
            .map_or(u8::MAX, |lane| lane as u8)
    }

    fn release_lane(&mut self, lane: u8) {
        let key = self.lane_key[usize::from(lane)];
        if key != u16::MAX {
            let key = usize::from(key).min(2047);
            if self.key_lane[key] == lane {
                self.key_lane[key] = u8::MAX;
            }
        }
        self.lane_key[usize::from(lane)] = u16::MAX;
        self.lane_note_id[usize::from(lane)] = -1;
    }

    fn allocate(&mut self, key: usize, note_id: i32) -> (u8, Option<u8>) {
        self.serial = self.serial.wrapping_add(1);
        let lane = if let Some(free) = self.lane_key.iter().position(|&key| key == u16::MAX) {
            free as u8
        } else {
            self.lane_age
                .iter()
                .enumerate()
                .min_by_key(|(_, age)| **age)
                .map(|(lane, _)| lane as u8)
                .unwrap_or(0)
        };
        let old = (self.lane_key[usize::from(lane)] != u16::MAX).then_some(lane);
        if let Some(old_key) = self
            .lane_key
            .get(usize::from(lane))
            .copied()
            .filter(|&key| key != u16::MAX)
        {
            let old_key = usize::from(old_key).min(2047);
            if self.key_lane[old_key] == lane {
                self.key_lane[old_key] = u8::MAX;
            }
        }
        self.lane_key[usize::from(lane)] = key as u16;
        self.lane_note_id[usize::from(lane)] = note_id;
        self.lane_age[usize::from(lane)] = self.serial;
        self.key_lane[key] = lane;
        (lane, old)
    }

    pub fn snapshot(&self, activity_edge: bool) -> MidiVoiceIndicatorSnapshot {
        let occupied_lanes: Vec<_> = (0..FORGE_INPUT_LANES)
            .filter(|&lane| self.lane_key[lane] != u16::MAX)
            .map(|lane| MidiInputLaneSnapshot {
                lane: lane as u8,
                key: self.lane_key[lane],
                note_id: self.lane_note_id[lane],
                age: self.lane_age[lane],
                sustained: self.sustained[lane],
            })
            .collect();
        let sustained_count = occupied_lanes.iter().filter(|lane| lane.sustained).count();
        MidiVoiceIndicatorSnapshot {
            activity_edge,
            sustain_pedal: self.sustain,
            occupied_lane_count: occupied_lanes.len(),
            active_held_count: occupied_lanes.len() - sustained_count,
            sustained_count,
            lane_capacity: FORGE_INPUT_LANES,
            occupied_lanes,
        }
    }

    fn note_on(
        &mut self,
        channel: u8,
        pitch: u8,
        note_id: i32,
        velocity: f32,
    ) -> Vec<MidiVisualGate> {
        let key = Self::key(channel, pitch);
        let existing = self.lane_for(key, note_id);
        if existing != u8::MAX {
            let lane = existing;
            self.sustained[usize::from(lane)] = false;
            return vec![
                MidiVisualGate::NoteOff { lane },
                MidiVisualGate::NoteOn {
                    lane,
                    pitch,
                    velocity,
                },
            ];
        }
        let (lane, victim) = self.allocate(key, note_id);
        self.sustained[usize::from(lane)] = false;
        let mut gates = Vec::new();
        if victim == Some(lane) {
            gates.push(MidiVisualGate::NoteOff { lane });
        }
        gates.push(MidiVisualGate::NoteOn {
            lane,
            pitch,
            velocity,
        });
        gates
    }

    fn note_off(&mut self, channel: u8, pitch: u8, note_id: i32) -> Vec<MidiVisualGate> {
        let key = Self::key(channel, pitch);
        let lane = self.lane_for(key, note_id);
        if lane == u8::MAX {
            return Vec::new();
        }
        if self.sustain {
            self.sustained[usize::from(lane)] = true;
            if self.key_lane[key] == lane {
                self.key_lane[key] = u8::MAX;
            }
            Vec::new()
        } else {
            self.release_lane(lane);
            vec![MidiVisualGate::NoteOff { lane }]
        }
    }

    fn set_sustain(&mut self, on: bool) -> Vec<MidiVisualGate> {
        self.sustain = on;
        if on {
            return Vec::new();
        }
        let mut gates = Vec::new();
        for lane in 0..FORGE_INPUT_LANES as u8 {
            if !self.sustained[usize::from(lane)] {
                continue;
            }
            self.sustained[usize::from(lane)] = false;
            let key = self.lane_key[usize::from(lane)];
            if key != u16::MAX {
                let key_index = usize::from(key).min(2047);
                if self.key_lane[key_index] == lane {
                    self.key_lane[key_index] = u8::MAX;
                }
                self.lane_key[usize::from(lane)] = u16::MAX;
                self.lane_note_id[usize::from(lane)] = -1;
            }
            gates.push(MidiVisualGate::NoteOff { lane });
        }
        gates
    }

    fn all_notes_off(&mut self) -> Vec<MidiVisualGate> {
        let mut gates = Vec::new();
        for lane in 0..FORGE_INPUT_LANES as u8 {
            if self.lane_key[usize::from(lane)] == u16::MAX {
                continue;
            }
            if self.sustain {
                self.sustained[usize::from(lane)] = true;
                let key = self.lane_key[usize::from(lane)];
                let key_index = usize::from(key).min(2047);
                if self.key_lane[key_index] == lane {
                    self.key_lane[key_index] = u8::MAX;
                }
            } else {
                self.release_lane(lane);
                gates.push(MidiVisualGate::NoteOff { lane });
            }
        }
        gates
    }

    fn panic_state(&mut self) {
        self.key_lane.fill(u8::MAX);
        self.lane_key.fill(u16::MAX);
        self.lane_note_id.fill(-1);
        self.sustained.fill(false);
        self.sustain = false;
    }

    fn panic(&mut self) -> Vec<MidiVisualGate> {
        self.panic_state();
        vec![MidiVisualGate::Panic]
    }

    /// Apply one already validated event in deterministic input order. Zero-
    /// velocity note-on is key-up, matching the canonical Studio event bridge.
    pub fn apply_valid_event(&mut self, event: MidiInputEvent) -> Vec<MidiVisualGate> {
        debug_assert!(event.valid());
        match event {
            MidiInputEvent::NoteOn {
                channel,
                pitch,
                note_id,
                velocity,
                ..
            } if velocity > 0.0 => self.note_on(channel, pitch, note_id, velocity),
            MidiInputEvent::NoteOn {
                channel,
                pitch,
                note_id,
                ..
            }
            | MidiInputEvent::NoteOff {
                channel,
                pitch,
                note_id,
                ..
            } => self.note_off(channel, pitch, note_id),
            MidiInputEvent::Sustain { on, .. } => self.set_sustain(on),
            MidiInputEvent::Pressure { .. }
            | MidiInputEvent::Wheel { .. }
            | MidiInputEvent::Bend { .. } => Vec::new(),
            MidiInputEvent::AllNotesOff { .. } => self.all_notes_off(),
            MidiInputEvent::Panic { .. } => self.panic(),
        }
    }

    /// Validate and apply one host block. Like the canonical Studio boundary,
    /// a malformed or oversized batch is rejected as a whole and panics the
    /// visual input state; no valid prefix is retained.
    pub fn process_batch(
        &mut self,
        events: &[MidiInputEvent],
    ) -> Result<Vec<MidiInputTransition>, MidiInputError> {
        let error = if events.len() > FORGE_MAX_HOST_EVENTS_PER_BLOCK {
            Some(MidiInputError::TooManyEvents)
        } else if events.iter().any(|event| !event.valid()) {
            Some(MidiInputError::InvalidEvent)
        } else if events
            .windows(2)
            .any(|pair| pair[0].sample() > pair[1].sample())
        {
            Some(MidiInputError::NonMonotonicSamples)
        } else {
            None
        };
        if let Some(error) = error {
            self.panic_state();
            return Err(error);
        }
        let activity_edge = !events.is_empty();
        let mut transitions = Vec::new();
        let mut accepted = Self::clone(self);
        for (event_index, event) in events.iter().copied().enumerate() {
            let gates = accepted.apply_valid_event(event);
            transitions.push(MidiInputTransition {
                event_index,
                gates,
                snapshot: accepted.snapshot(activity_edge),
            });
        }
        *self = accepted;
        Ok(transitions)
    }
}

pub const FORGE_ROTARY_START_ANGLE: f32 = std::f32::consts::PI * 0.75;
pub const FORGE_ROTARY_SWEEP_ANGLE: f32 = std::f32::consts::PI * 1.5;
pub const MODULATION_ARC_SEGMENT_RADIANS: f32 = 0.08;

fn rotary_angle(normalized: f64) -> Option<f32> {
    if !normalized.is_finite() || !(0.0..=1.0).contains(&normalized) {
        return None;
    }
    Some(FORGE_ROTARY_START_ANGLE + FORGE_ROTARY_SWEEP_ANGLE * normalized as f32)
}

/// Deterministic y-down logical point for presentation geometry. Hosts own
/// scaling, rasterization and input routing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogicalPoint {
    pub x: f32,
    pub y: f32,
}

/// Rotary modulation-travel overlay. Angles use the canonical Forge rotary
/// contract: normalized zero starts at `3π/4` and normalized one ends after a
/// positive `3π/2` sweep in y-down logical coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct RotaryModulationOverlay {
    pub center: LogicalPoint,
    pub radius: f32,
    pub low: f64,
    pub base: f64,
    pub high: f64,
    pub low_angle: f32,
    pub base_angle: f32,
    pub high_angle: f32,
    pub range_start_angle: f32,
    pub range_end_angle: f32,
    pub range_points: Vec<LogicalPoint>,
    pub base_point: LogicalPoint,
}

fn rotary_point(center: LogicalPoint, radius: f32, angle: f32) -> LogicalPoint {
    LogicalPoint {
        x: center.x + angle.cos() * radius,
        y: center.y + angle.sin() * radius,
    }
}

/// Construct the normalized modulation range overlay for one rotary scalar.
/// Inputs are canonical normalized travel bounds, not live modulation playback.
/// They must be finite, ordered `low <= high` and already inside `0..1`.
/// `base` is the independent unmodulated position and may lie outside the
/// static travel interval when a fixed-offset source such as Constant shifts
/// both endpoints. Unsupported input is unavailable rather than approximated.
pub fn rotary_modulation_overlay(
    center: LogicalPoint,
    radius: f32,
    low: f64,
    base: f64,
    high: f64,
) -> Option<RotaryModulationOverlay> {
    if !center.x.is_finite()
        || !center.y.is_finite()
        || !radius.is_finite()
        || radius <= 0.0
        || low > high
    {
        return None;
    }
    let low_angle = rotary_angle(low)?;
    let base_angle = rotary_angle(base)?;
    let high_angle = rotary_angle(high)?;
    let range_start_angle = low_angle;
    let range_end_angle = high_angle;
    let sweep = range_end_angle - range_start_angle;
    let segments = (sweep.abs() / MODULATION_ARC_SEGMENT_RADIANS)
        .ceil()
        .max(2.0) as usize;
    let range_points = (0..=segments)
        .map(|index| {
            let angle = range_start_angle + sweep * index as f32 / segments as f32;
            rotary_point(center, radius, angle)
        })
        .collect();
    Some(RotaryModulationOverlay {
        center,
        radius,
        low,
        base,
        high,
        low_angle,
        base_angle,
        high_angle,
        range_start_angle,
        range_end_angle,
        range_points,
        base_point: rotary_point(center, radius, base_angle),
    })
}

#[cfg(test)]
mod tests;

/// Exact finite sample extrema. Returns `None` for an empty input or any
/// non-finite sample because display geometry must not silently clamp data.
pub fn finite_min_max(samples: &[f32]) -> Option<(f32, f32)> {
    if samples.is_empty() || !samples.iter().all(|sample| sample.is_finite()) {
        return None;
    }
    let mut minimum = samples[0];
    let mut maximum = samples[0];
    for &sample in &samples[1..] {
        minimum = minimum.min(sample);
        maximum = maximum.max(sample);
    }
    Some((minimum, maximum))
}

/// Extrema-preserving vertical-column reduction for dense waveform geometry.
///
/// The input is partitioned into contiguous non-overlapping sample ranges:
/// column `i` covers `i*len/columns .. (i+1)*len/columns`. This exact partition
/// covers every source sample once, so the union of output min/max pairs always
/// preserves the global source extrema bit-for-bit. The result is display
/// geometry only; it is not a decimated audio or analysis signal.
pub fn reduce_extrema_pairs(samples: &[f32], columns: usize) -> Option<Vec<(f32, f32)>> {
    finite_min_max(samples)?;
    if columns == 0 || columns > samples.len() {
        return None;
    }
    let len = samples.len();
    let mut out = Vec::with_capacity(columns);
    for column in 0..columns {
        let start = column * len / columns;
        let end = (column + 1) * len / columns;
        let (minimum, maximum) = finite_min_max(&samples[start..end])?;
        out.push((minimum, maximum));
    }
    Some(out)
}

/// Uniform endpoint-inclusive sample decimation for comparison against the
/// extrema-preserving display reduction. Column zero is source sample zero and
/// the final column is the final source sample; interior indexes use exact
/// integer floor spacing. This deliberately does not preserve interior peaks.
pub fn reduce_uniform_samples(samples: &[f32], columns: usize) -> Option<Vec<f32>> {
    finite_min_max(samples)?;
    if columns == 0 || columns > samples.len() {
        return None;
    }
    if columns == 1 {
        return Some(vec![samples[0]]);
    }
    let last = samples.len() - 1;
    let steps = columns - 1;
    Some(
        (0..columns)
            .map(|column| {
                let index = ((column as u128 * last as u128) / steps as u128) as usize;
                samples[index]
            })
            .collect(),
    )
}

/// Uniform endpoint-inclusive source indexes used by
/// [`reduce_uniform_samples`]. Exposing the indexes makes the comparison
/// geometry auditable without inferring a rasterizer.
pub fn uniform_sample_indexes(len: usize, columns: usize) -> Option<Vec<usize>> {
    if len == 0 || columns == 0 || columns > len {
        return None;
    }
    if columns == 1 {
        return Some(vec![0]);
    }
    let last = len - 1;
    let steps = columns - 1;
    Some(
        (0..columns)
            .map(|column| ((column as u128 * last as u128) / steps as u128) as usize)
            .collect(),
    )
}

/// How a consumer should supply the immutable preset metadata token on an
/// Apply request body before saving or reopening it.
///
/// The token is patch metadata only. It is deliberately not derived from a
/// track name: users may rename tracks freely without changing the immutable
/// factory/custom identity stored in the instrument patch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RequestPresetTokenDecision {
    /// The canonical draft already supplied a token, normally because a preset
    /// object was selected in this editor session. Keep that token exactly.
    KeepRequestToken(String),
    /// The canonical draft omitted a token, but the patch that opened the
    /// editor carried one. Restore the opening patch token exactly.
    RestoreOpeningPatchToken(String),
    /// Neither the opening patch nor the request carries a token. Do not infer
    /// one from a track title or any other host display string.
    NoPresetToken,
}

/// Decide the exact preset metadata token for an Apply request body.
///
/// This is the reusable consumer-side correction for the FW32 stock-label
/// repro. Consumers that build or patch JSON can use the returned token to
/// preserve immutable patch identity without consulting host-owned track
/// names. A selected preset wins over the opening token because selection is
/// an intentional replacement of identity.
pub fn decide_request_preset_token(
    opening_patch_token: Option<&str>,
    request_token: Option<&str>,
) -> RequestPresetTokenDecision {
    if let Some(token) = request_token {
        RequestPresetTokenDecision::KeepRequestToken(token.to_owned())
    } else if let Some(token) = opening_patch_token {
        RequestPresetTokenDecision::RestoreOpeningPatchToken(token.to_owned())
    } else {
        RequestPresetTokenDecision::NoPresetToken
    }
}

impl RequestPresetTokenDecision {
    /// Exact token to write, or `None` when the corrected body must omit the
    /// metadata key. Empty strings are preserved as explicit patch metadata;
    /// they are not treated as missing labels.
    pub fn token(&self) -> Option<&str> {
        match self {
            Self::KeepRequestToken(token) | Self::RestoreOpeningPatchToken(token) => Some(token),
            Self::NoPresetToken => None,
        }
    }

    /// Machine-readable action key for fixture evidence.
    pub const fn action_key(&self) -> &'static str {
        match self {
            Self::KeepRequestToken(_) => "keep-request-token",
            Self::RestoreOpeningPatchToken(_) => "restore-opening-patch-token",
            Self::NoPresetToken => "no-preset-token",
        }
    }
}

/// Endpoint hit while converting a continuous keyboard/accessibility step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContinuousStepClamp {
    None,
    Lower,
    Upper,
}

/// Exact canonical conversion for one continuous normalized step gesture.
///
/// `canonical_position` is the only value a consumer may write back to the
/// patch. `display_position_f32` is presentation-only for legacy f32 knob
/// geometry; writing it back introduces the FW32 f32 wire drift. Direct typed,
/// drag or automation input is outside this helper and must not be quantized to
/// the step grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContinuousStepConversion {
    pub start_position: f64,
    pub normalized_step: f64,
    pub delta_steps: f64,
    pub unclamped_position: f64,
    pub canonical_position: f64,
    pub display_position_f32: f32,
    pub f32_writeback_position: f64,
    pub f32_writeback_abs_error: f64,
    pub clamp: ContinuousStepClamp,
}

/// Convert continuous keyboard/accessibility step input in the canonical f64
/// normalized domain. This intentionally mirrors the semantic formula of
/// canonical `Gesture::Step`, while keeping a reusable host-side reference for
/// consumers whose widgets store positions as f32. The f32 copy is for display
/// only; precision is maintained by writing `canonical_position` instead.
pub fn continuous_step_conversion(
    start_position: f64,
    normalized_step: f64,
    delta_steps: f64,
) -> Result<ContinuousStepConversion, String> {
    if !start_position.is_finite()
        || !normalized_step.is_finite()
        || !delta_steps.is_finite()
        || !(0.0..=1.0).contains(&start_position)
        || normalized_step <= 0.0
        || normalized_step > 1.0
    {
        return Err("Unsupported continuous Forge step conversion".into());
    }
    let unclamped_position = start_position + delta_steps * normalized_step;
    let canonical_position = unclamped_position.clamp(0.0, 1.0);
    let clamp = if unclamped_position < 0.0 {
        ContinuousStepClamp::Lower
    } else if unclamped_position > 1.0 {
        ContinuousStepClamp::Upper
    } else {
        ContinuousStepClamp::None
    };
    let display_position_f32 = canonical_position as f32;
    let f32_writeback_position = f64::from(display_position_f32);
    Ok(ContinuousStepConversion {
        start_position,
        normalized_step,
        delta_steps,
        unclamped_position,
        canonical_position,
        display_position_f32,
        f32_writeback_position,
        f32_writeback_abs_error: (f32_writeback_position - canonical_position).abs(),
        clamp,
    })
}

/// Whether an oscillator preview is a static table shape or a seeded render
/// over time. This distinction is user-visible semantics, not an implementation detail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OscillatorPreviewSemantics {
    StaticTableCycle,
    TimeVaryingHistory,
}

/// Exact concise disclosure strings a consumer can use for oscillator previews.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OscillatorPreviewDisclosure {
    pub semantics: OscillatorPreviewSemantics,
    pub visual_label: &'static str,
    pub accessibility_label: &'static str,
    pub represents: &'static str,
    pub omits: &'static str,
}

/// Consumer-side disclosure for oscillator preview semantics. The current
/// Studio `Frames` preview is `StaticTableCycle`; it must not be presented as
/// time-varying oscillator output. A future time-history preview may use the
/// second variant only when it really renders explicit seeded oscillator state.
pub fn oscillator_preview_disclosure(
    semantics: OscillatorPreviewSemantics,
) -> OscillatorPreviewDisclosure {
    match semantics {
        OscillatorPreviewSemantics::StaticTableCycle => OscillatorPreviewDisclosure {
            semantics,
            visual_label: "Static table cycle · morph position only",
            accessibility_label: "Static wavetable cycle preview. Shows table morph shape only, not time-varying oscillator output.",
            represents: "table recipe identity and interpolated morph position",
            omits: "warp/sync phase scaling, seeded random phase, unison/detune, curve/spread/blend, pitch/sample-rate timebase and voice retrigger history",
        },
        OscillatorPreviewSemantics::TimeVaryingHistory => OscillatorPreviewDisclosure {
            semantics,
            visual_label: "Time-varying oscillator history · seeded voice render",
            accessibility_label: "Time-varying oscillator history preview rendered from explicit seed and parameter state.",
            represents: "canonical oscillator output over an explicit seeded time history",
            omits: "host transport motion, automation after the captured state and audio-thread voice stealing",
        },
    }
}

/// Invalidation key for the current static table-cycle preview. Position is
/// deliberately absent because all morph frames are baked and position is
/// interpolated live; retrigger and visibility are absent because neither is represented.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaticOscillatorPreviewKey {
    pub recipe: String,
}

pub fn static_oscillator_preview_key(recipe: &str) -> StaticOscillatorPreviewKey {
    StaticOscillatorPreviewKey {
        recipe: recipe.to_owned(),
    }
}

/// Inputs that determine a seeded time-varying oscillator history preview.
/// Floating-point values are keyed by exact bits after validation. Visibility
/// and retrigger count are intentionally absent: a repeated note-on with the
/// same seed and parameters is bit-identical, while the visible time cursor is
/// live playback state rather than cache identity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeVaryingOscillatorPreviewInputs {
    pub pos: f32,
    pub warp_amount: f32,
    pub random: f32,
    pub detune_cents: f32,
    pub curve: f32,
    pub spread: f32,
    pub blend: f32,
    pub unison: u8,
    pub note_tick: u64,
    pub key: u8,
    pub cycles_per_sample: f64,
}

/// Bit-stable invalidation key for a time-varying oscillator history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeVaryingOscillatorPreviewKey {
    pub recipe: String,
    pub warp_mode: String,
    pub pos_bits: u32,
    pub warp_amount_bits: u32,
    pub random_bits: u32,
    pub detune_cents_bits: u32,
    pub curve_bits: u32,
    pub spread_bits: u32,
    pub blend_bits: u32,
    pub unison: u8,
    pub note_tick: u64,
    pub key: u8,
    pub cycles_per_sample_bits: u64,
}

fn nonzero_key_bits32(x: f32) -> u32 {
    if x == 0.0 {
        0.0f32.to_bits()
    } else {
        x.to_bits()
    }
}

fn nonzero_key_bits64(x: f64) -> u64 {
    if x == 0.0 {
        0.0f64.to_bits()
    } else {
        x.to_bits()
    }
}

/// Build a deterministic key for a seeded time-varying oscillator preview.
/// The key is shape-scoped: host gain staging, visibility, focus and pointer
/// state do not belong in it. Seed fields participate only when nonzero random
/// phase makes them affect the deterministic render.
pub fn time_varying_oscillator_preview_key(
    recipe: &str,
    warp_mode: &str,
    input: TimeVaryingOscillatorPreviewInputs,
) -> Result<TimeVaryingOscillatorPreviewKey, String> {
    let finite = [
        input.pos,
        input.warp_amount,
        input.random,
        input.detune_cents,
        input.curve,
        input.spread,
        input.blend,
    ]
    .into_iter()
    .all(f32::is_finite);
    if recipe.is_empty()
        || warp_mode.is_empty()
        || input.unison == 0
        || input.unison > 16
        || input.key > 127
        || !finite
        || !input.cycles_per_sample.is_finite()
        || input.cycles_per_sample <= 0.0
    {
        return Err("Unsupported time-varying oscillator preview key".into());
    }
    Ok(TimeVaryingOscillatorPreviewKey {
        recipe: recipe.to_owned(),
        warp_mode: warp_mode.to_owned(),
        pos_bits: nonzero_key_bits32(input.pos),
        warp_amount_bits: nonzero_key_bits32(input.warp_amount),
        random_bits: nonzero_key_bits32(input.random),
        detune_cents_bits: nonzero_key_bits32(input.detune_cents),
        curve_bits: nonzero_key_bits32(input.curve),
        spread_bits: nonzero_key_bits32(input.spread),
        blend_bits: nonzero_key_bits32(input.blend),
        unison: input.unison,
        note_tick: if input.random == 0.0 {
            0
        } else {
            input.note_tick
        },
        key: if input.random == 0.0 { 0 } else { input.key },
        cycles_per_sample_bits: nonzero_key_bits64(input.cycles_per_sample),
    })
}

/// Explicit compact-text budget returned by the physical formatting helpers.
/// These helpers allocate strings and are control/UI-thread reference code;
/// they are not audio-thread formatting utilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysicalFormatBudget {
    /// Maximum Unicode scalar values permitted in `compact_text`.
    pub max_unicode_scalars: usize,
    /// Exact rounding/precision rule used before unit attachment.
    pub precision_policy: &'static str,
}

/// Compact visual text plus an exact accessible value for one physical-unit
/// number. `compact_text` may round within the returned budget;
/// `accessible_text` is the shortest-round-trip rendering of the input
/// in the same physical unit whenever the compact conversion applies. Fallback never drops the unit: values
/// outside the compact presentation domain remain in the input unit instead
/// of being silently clamped or exposed as a bare normalized number.
#[derive(Clone, Debug, PartialEq)]
pub struct CompactPhysicalText {
    pub compact_text: String,
    pub accessible_text: String,
    pub compact_unit: &'static str,
    pub accessible_unit: &'static str,
    pub fallback_used: bool,
    pub budget: PhysicalFormatBudget,
}

pub const COMPACT_TIME_BUDGET: PhysicalFormatBudget = PhysicalFormatBudget {
    max_unicode_scalars: 8,
    precision_policy: "0..1 s rounds to 0.1 ms; 1..10 s to 0.01 s; 10..=120 s to 0.1 s",
};
pub const COMPACT_FREQUENCY_BUDGET: PhysicalFormatBudget = PhysicalFormatBudget {
    max_unicode_scalars: 9,
    precision_policy: "Hz values use 0.01 Hz below 1 kHz; kHz values use 0.001 kHz below 10 kHz and 0.01 kHz at and above 10 kHz",
};
pub const BIPOLAR_RATIO_BUDGET: PhysicalFormatBudget = PhysicalFormatBudget {
    max_unicode_scalars: 7,
    precision_policy: "signed percent uses 0.1% and signed ratio uses 0.001 within ±1",
};

fn exact_number_text(value: f64) -> String {
    if value == 0.0 {
        "0".into()
    } else {
        format!("{value}")
    }
}

fn finite_nonnegative(value: f64, name: &str) -> Result<(), String> {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        Err(format!("Unsupported compact {name} value"))
    }
}

/// Format a physical time in seconds for compact Forge readouts. Compact
/// conversion covers zero through120 seconds. Positive values outside that
/// domain use the unit-preserving fallback in seconds rather than invented
/// minutes or a bare normalized control position.
pub fn compact_time_format(seconds: f64) -> Result<CompactPhysicalText, String> {
    finite_nonnegative(seconds, "time")?;
    let in_domain = seconds == 0.0 || (0.0005..=120.0).contains(&seconds);
    if !in_domain {
        let exact = exact_number_text(seconds);
        return Ok(CompactPhysicalText {
            compact_text: format!("{exact} s"),
            accessible_text: format!("{exact} s"),
            compact_unit: "s",
            accessible_unit: "s",
            fallback_used: true,
            budget: COMPACT_TIME_BUDGET,
        });
    }
    let (scaled, unit, decimals) = if seconds < 1.0 {
        (seconds * 1000.0, "ms", 1)
    } else if seconds < 10.0 {
        (seconds, "s", 2)
    } else {
        (seconds, "s", 1)
    };
    let compact_number = format!("{scaled:.decimals$}");
    let compact_text = format!("{compact_number} {unit}");
    if compact_text.chars().count() > COMPACT_TIME_BUDGET.max_unicode_scalars {
        let exact = exact_number_text(seconds);
        return Ok(CompactPhysicalText {
            compact_text: format!("{exact} s"),
            accessible_text: format!("{exact} s"),
            compact_unit: "s",
            accessible_unit: "s",
            fallback_used: true,
            budget: COMPACT_TIME_BUDGET,
        });
    }
    let exact = exact_number_text(scaled);
    Ok(CompactPhysicalText {
        compact_text,
        accessible_text: format!("{exact} {unit}"),
        compact_unit: unit,
        accessible_unit: unit,
        fallback_used: false,
        budget: COMPACT_TIME_BUDGET,
    })
}

/// Format a physical frequency in hertz for compact Forge readouts. Compact
/// conversion covers zero and0.01 Hz through20 kHz, the union of the current
/// Forge free-rate/filter presentation domains. Out-of-domain finite values
/// stay in hertz instead of being clamped or hidden.
pub fn compact_frequency_format(hz: f64) -> Result<CompactPhysicalText, String> {
    finite_nonnegative(hz, "frequency")?;
    let in_domain = hz == 0.0 || (0.01..=20_000.0).contains(&hz);
    if !in_domain {
        let exact = exact_number_text(hz);
        return Ok(CompactPhysicalText {
            compact_text: format!("{exact} Hz"),
            accessible_text: format!("{exact} Hz"),
            compact_unit: "Hz",
            accessible_unit: "Hz",
            fallback_used: true,
            budget: COMPACT_FREQUENCY_BUDGET,
        });
    }
    let (scaled, unit, decimals) = if hz >= 1000.0 * (1.0 - 1e-12) {
        (hz / 1000.0, "kHz", if hz >= 10_000.0 { 2 } else { 3 })
    } else {
        (hz, "Hz", 2)
    };
    let compact_text = format!("{scaled:.decimals$} {unit}");
    if compact_text.chars().count() > COMPACT_FREQUENCY_BUDGET.max_unicode_scalars {
        let exact = exact_number_text(hz);
        return Ok(CompactPhysicalText {
            compact_text: format!("{exact} Hz"),
            accessible_text: format!("{exact} Hz"),
            compact_unit: "Hz",
            accessible_unit: "Hz",
            fallback_used: true,
            budget: COMPACT_FREQUENCY_BUDGET,
        });
    }
    let exact = exact_number_text(scaled);
    Ok(CompactPhysicalText {
        compact_text,
        accessible_text: format!("{exact} {unit}"),
        compact_unit: unit,
        accessible_unit: unit,
        fallback_used: false,
        budget: COMPACT_FREQUENCY_BUDGET,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BipolarPolarity {
    Negative,
    Zero,
    Positive,
}

/// Signed ratio/percent text for bipolar Forge controls. Compact percent keeps
/// an explicit sign for nonzero values; exact accessible text carries both the
/// unrounded ratio and percent forms. Finite values outside ±1 are preserved
/// and marked fallback rather than clamped.
#[derive(Clone, Debug, PartialEq)]
pub struct BipolarRatioText {
    pub compact_text: String,
    pub accessible_text: String,
    pub ratio_text: String,
    pub percent_text: String,
    pub polarity: BipolarPolarity,
    pub fallback_used: bool,
    pub budget: PhysicalFormatBudget,
}

fn signed_exact_number(value: f64) -> String {
    if value > 0.0 {
        format!("+{}", exact_number_text(value))
    } else {
        exact_number_text(value)
    }
}

/// Format a bipolar ratio in the Forge `-1..=1` convention. The compact
/// presentation is signed percent; ratio text is signed with three decimals
/// inside the normal domain.
pub fn bipolar_ratio_format(value: f64) -> Result<BipolarRatioText, String> {
    if !value.is_finite() {
        return Err("Unsupported bipolar ratio value".into());
    }
    let polarity = if value < 0.0 {
        BipolarPolarity::Negative
    } else if value > 0.0 {
        BipolarPolarity::Positive
    } else {
        BipolarPolarity::Zero
    };
    let percent = value * 100.0;
    let fallback_used = !(-1.0..=1.0).contains(&value);
    let sign = if value > 0.0 { "+" } else { "" };
    let compact_text = format!("{sign}{percent:.1}%");
    let ratio_text = if fallback_used {
        format!("{} ratio", signed_exact_number(value))
    } else {
        format!("{sign}{value:.3} ratio")
    };
    let percent_text = format!("{}%", signed_exact_number(percent));
    let accessible_text = format!(
        "{} ratio ({}%)",
        signed_exact_number(value),
        signed_exact_number(percent)
    );
    Ok(BipolarRatioText {
        compact_text: if compact_text.chars().count() <= BIPOLAR_RATIO_BUDGET.max_unicode_scalars {
            compact_text
        } else {
            percent_text.clone()
        },
        accessible_text,
        ratio_text,
        percent_text,
        polarity,
        fallback_used,
        budget: BIPOLAR_RATIO_BUDGET,
    })
}

/// Whether a matrix slot is absent/disabled or occupied with zero/nonzero depth.
/// This classification is static patch structure, never live modulation playback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModulationRouteDepthState {
    /// No route occupies the matrix slot, so there is no modulation route to display.
    DisabledNoRoute,
    /// A route exists and its signed depth coefficient is exactly zero. It remains
    /// a real route, but it cannot move the destination.
    ZeroDepthRoute,
    /// A route exists with a nonzero signed depth coefficient.
    ActiveDepthRoute,
}

/// Classify route presence without conflating an absent route with a zero-depth route.
/// `depth_normalized` is required for occupied routes and must be finite within ±1.
pub fn modulation_route_depth_state(
    route_present: bool,
    depth_normalized: Option<f64>,
) -> Result<ModulationRouteDepthState, String> {
    if !route_present {
        return Ok(ModulationRouteDepthState::DisabledNoRoute);
    }
    let depth = depth_normalized.ok_or("Occupied modulation route is missing depth")?;
    if !depth.is_finite() || !(-1.0..=1.0).contains(&depth) {
        return Err("Modulation depth must be finite within ±1".into());
    }
    Ok(if depth == 0.0 {
        ModulationRouteDepthState::ZeroDepthRoute
    } else {
        ModulationRouteDepthState::ActiveDepthRoute
    })
}

fn validate_modulation_descriptor(
    taper: ControlTaper,
    minimum: f64,
    maximum: f64,
) -> Result<(), String> {
    if !minimum.is_finite() || !maximum.is_finite() || minimum >= maximum {
        return Err("Modulation destination range must be finite and increasing".into());
    }
    match taper {
        ControlTaper::Linear => Ok(()),
        ControlTaper::Log if minimum > 0.0 => Ok(()),
        ControlTaper::Log => Err("Log modulation destination range must be positive".into()),
        ControlTaper::Choice(_) => {
            Err("Discrete choices do not have continuous modulation depth units".into())
        }
    }
}

fn denormalize_continuous(taper: ControlTaper, minimum: f64, maximum: f64, normalized: f64) -> f64 {
    match taper {
        ControlTaper::Linear => minimum + (maximum - minimum) * normalized,
        ControlTaper::Log => minimum * (maximum / minimum).powf(normalized),
        ControlTaper::Choice(_) => f64::NAN,
    }
}

/// One endpoint of the static full-depth coefficient excursion around a base value.
/// `raw_normalized` may fall outside 0..=1; `normalized`/`physical` are clamped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModulationDepthEndpoint {
    pub raw_normalized: f64,
    pub normalized: f64,
    pub physical: f64,
    pub delta_physical: f64,
    pub endpoint_clamped: bool,
}

/// Static signed route-depth conversion for one continuous destination. These
/// endpoints are coefficient ranges around the current base, not live modulation,
/// automation output, audio playback or proof that a particular source reaches ±1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModulationDepthEndpoints {
    pub base_normalized: f64,
    pub depth_normalized: f64,
    pub base_physical: f64,
    /// Endpoint for the positive full-depth coefficient direction (`base + depth`).
    pub positive_depth_endpoint: ModulationDepthEndpoint,
    /// Endpoint for the negative full-depth coefficient direction (`base - depth`).
    pub negative_depth_endpoint: ModulationDepthEndpoint,
    /// True when a nonzero route coefficient is present. A zero-depth route is
    /// still a route and must not be rendered as a disabled/missing route.
    pub zero_depth: bool,
}

/// Convert signed normalized matrix depth into destination physical units at a
/// current base value. Linear destinations have a base-independent physical delta;
/// log destinations intentionally expose separate upward/downward physical deltas.
pub fn modulation_depth_endpoints(
    taper: ControlTaper,
    minimum: f64,
    maximum: f64,
    base_normalized: f64,
    depth_normalized: f64,
) -> Result<ModulationDepthEndpoints, String> {
    validate_modulation_descriptor(taper, minimum, maximum)?;
    if !(0.0..=1.0).contains(&base_normalized) {
        return Err("Modulation base position must be normalized within 0..=1".into());
    }
    if !depth_normalized.is_finite() || !(-1.0..=1.0).contains(&depth_normalized) {
        return Err("Modulation depth must be finite within ±1".into());
    }
    let base_physical = denormalize_continuous(taper, minimum, maximum, base_normalized);
    let endpoint = |raw_normalized: f64| {
        let normalized = raw_normalized.clamp(0.0, 1.0);
        let physical = denormalize_continuous(taper, minimum, maximum, normalized);
        ModulationDepthEndpoint {
            raw_normalized,
            normalized,
            physical,
            delta_physical: physical - base_physical,
            endpoint_clamped: raw_normalized < 0.0 || raw_normalized > 1.0,
        }
    };
    Ok(ModulationDepthEndpoints {
        base_normalized,
        depth_normalized,
        base_physical,
        positive_depth_endpoint: endpoint(base_normalized + depth_normalized),
        negative_depth_endpoint: endpoint(base_normalized - depth_normalized),
        zero_depth: depth_normalized == 0.0,
    })
}

/// Conservative clamped static modulation span in normalized and physical units.
/// This is the already-clamped source-range hull (for example from canonical
/// `Draft::modulation_travel`), not live modulation playback or an audio stream.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClampedModulationSpan {
    pub low_normalized: f64,
    pub base_normalized: f64,
    pub high_normalized: f64,
    pub low_physical: f64,
    pub base_physical: f64,
    pub high_physical: f64,
    pub normalized_width: f64,
    pub physical_width: f64,
    pub downward_physical_span: f64,
    pub upward_physical_span: f64,
    pub at_normalized_minimum: bool,
    pub at_normalized_maximum: bool,
    pub zero_width: bool,
}

/// Convert canonical normalized clamped modulation travel into destination units.
/// Inputs must already be clamped and ordered as low <= base <= high.
pub fn clamped_modulation_span(
    taper: ControlTaper,
    minimum: f64,
    maximum: f64,
    low_normalized: f64,
    base_normalized: f64,
    high_normalized: f64,
) -> Result<ClampedModulationSpan, String> {
    validate_modulation_descriptor(taper, minimum, maximum)?;
    for (name, value) in [
        ("low", low_normalized),
        ("base", base_normalized),
        ("high", high_normalized),
    ] {
        if !(0.0..=1.0).contains(&value) {
            return Err(format!(
                "Clamped modulation span {name} must be normalized within 0..=1"
            ));
        }
    }
    if !(low_normalized <= base_normalized && base_normalized <= high_normalized) {
        return Err("Clamped modulation span must be ordered low <= base <= high".into());
    }
    let low_physical = denormalize_continuous(taper, minimum, maximum, low_normalized);
    let base_physical = denormalize_continuous(taper, minimum, maximum, base_normalized);
    let high_physical = denormalize_continuous(taper, minimum, maximum, high_normalized);
    Ok(ClampedModulationSpan {
        low_normalized,
        base_normalized,
        high_normalized,
        low_physical,
        base_physical,
        high_physical,
        normalized_width: high_normalized - low_normalized,
        physical_width: high_physical - low_physical,
        downward_physical_span: base_physical - low_physical,
        upward_physical_span: high_physical - base_physical,
        at_normalized_minimum: low_normalized == 0.0,
        at_normalized_maximum: high_normalized == 1.0,
        zero_width: high_normalized == low_normalized,
    })
}

/// One canonical musical division duration supplied by the caller. Keeping the
/// division list caller-supplied prevents this presentation helper from
/// duplicating the canonical sync table or inventing a second timing law.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoDivisionDuration<'a> {
    pub label: &'a str,
    pub seconds: f64,
}

/// Tempo-reference conversion for a free-running time value. The exact free
/// time is always retained in `free_accessible_text`; a division label is used
/// visually only when it matches within the caller's explicit tolerance.
#[derive(Clone, Debug, PartialEq)]
pub struct TempoTimeLabel {
    pub seconds: f64,
    pub bpm: f64,
    pub beats: f64,
    pub free_compact_text: String,
    pub free_accessible_text: String,
    /// Visual label: exact division when matched, otherwise compact free time.
    pub compact_text: String,
    /// Exact free time plus exact/nearest division explanation.
    pub accessible_text: String,
    pub exact_division_label: Option<String>,
    pub nearest_division_label: String,
    pub nearest_division_seconds: f64,
    /// `seconds - nearest_division_seconds`; positive means the free time is longer.
    pub nearest_error_seconds: f64,
    pub nearest_error_percent_of_division: f64,
    pub exact_tolerance_seconds: f64,
}

/// Convert free-running seconds into a tempo-reference label without hiding
/// the exact free time. This is presentation metadata only: it does not imply
/// that the destination has a tempo-sync mode or alter the stored seconds.
pub fn tempo_time_label(
    seconds: f64,
    bpm: f64,
    divisions: &[TempoDivisionDuration<'_>],
    exact_tolerance_seconds: f64,
) -> Result<TempoTimeLabel, String> {
    if !seconds.is_finite() || seconds < 0.0 {
        return Err("Tempo time conversion requires finite nonnegative seconds".into());
    }
    if !(20.0..=999.0).contains(&bpm) {
        return Err("Tempo time conversion requires BPM within 20..=999".into());
    }
    if !exact_tolerance_seconds.is_finite() || exact_tolerance_seconds < 0.0 {
        return Err("Exact division tolerance must be finite and nonnegative".into());
    }
    if divisions.is_empty() {
        return Err("Tempo time conversion requires at least one division".into());
    }
    let mut nearest: Option<(usize, f64)> = None;
    for (index, division) in divisions.iter().enumerate() {
        if division.label.is_empty() || !division.seconds.is_finite() || division.seconds <= 0.0 {
            return Err(
                "Tempo divisions require nonempty labels and positive finite seconds".into(),
            );
        }
        let error = (seconds - division.seconds).abs();
        if nearest.is_none_or(|(_, best)| error < best) {
            nearest = Some((index, error));
        }
    }
    let (nearest_index, nearest_abs_error) = nearest.expect("nonempty divisions");
    let division = divisions[nearest_index];
    let error_seconds = seconds - division.seconds;
    let exact = nearest_abs_error <= exact_tolerance_seconds;
    let free = compact_time_format(seconds)?;
    let bpm_text = exact_number_text(bpm);
    let compact_text = if exact {
        division.label.to_owned()
    } else {
        free.compact_text.clone()
    };
    let accessible_text = if exact {
        if error_seconds == 0.0 {
            format!(
                "{}, exactly {} at {} BPM",
                free.accessible_text, division.label, bpm_text
            )
        } else {
            format!(
                "{}, matches {} at {} BPM within {} seconds tolerance",
                free.accessible_text,
                division.label,
                bpm_text,
                exact_number_text(exact_tolerance_seconds)
            )
        }
    } else {
        format!(
            "{}, nearest {} at {} BPM, {} seconds error",
            free.accessible_text,
            division.label,
            bpm_text,
            signed_exact_number(error_seconds)
        )
    };
    Ok(TempoTimeLabel {
        seconds,
        bpm,
        beats: seconds * bpm / 60.0,
        free_compact_text: free.compact_text,
        free_accessible_text: free.accessible_text,
        compact_text,
        accessible_text,
        exact_division_label: exact.then(|| division.label.to_owned()),
        nearest_division_label: division.label.to_owned(),
        nearest_division_seconds: division.seconds,
        nearest_error_seconds: error_seconds,
        nearest_error_percent_of_division: nearest_abs_error / division.seconds * 100.0,
        exact_tolerance_seconds,
    })
}

fn cents_text(value: f64) -> String {
    format!("{value:+.2} ct")
}

fn stereo_text(value: f64) -> String {
    if value.abs() < 0.005 {
        "centre".into()
    } else if value < 0.0 {
        format!("L {:.0}%", -value * 100.0)
    } else {
        format!("R {:.0}%", value * 100.0)
    }
}

/// Concise explanatory summary of canonical per-lane unison tuning and stereo
/// positions. Inputs are already canonical lane values; this helper performs
/// no oscillator DSP and does not redefine detune, curve, blend or pan laws.
#[derive(Clone, Debug, PartialEq)]
pub struct UnisonSpreadSummary {
    pub lane_count: usize,
    pub min_detune_cents: f64,
    pub max_detune_cents: f64,
    pub detune_span_cents: f64,
    pub min_pan: f64,
    pub max_pan: f64,
    pub symmetric_detune: bool,
    pub all_centered_pitch: bool,
    pub all_centered_stereo: bool,
    pub compact_text: String,
    pub accessible_text: String,
}

/// Summarize canonical unison lane detunes/pans for compact and accessible
/// readouts. Values are static base-patch presentation state, not live
/// modulation playback. Text rounds cents to 0.01 ct and stereo to whole
/// percent; exact numeric inputs remain in the struct fields.
pub fn unison_spread_summary(
    lane_detunes_cents: &[f64],
    lane_pans: &[f64],
) -> Result<UnisonSpreadSummary, String> {
    if lane_detunes_cents.is_empty() || lane_detunes_cents.len() != lane_pans.len() {
        return Err("Unison summary requires equal nonempty detune and pan lane lists".into());
    }
    if lane_detunes_cents.len() > 16 {
        return Err("Forge unison summary supports at most 16 lanes".into());
    }
    for (index, (&detune, &pan)) in lane_detunes_cents.iter().zip(lane_pans).enumerate() {
        if !detune.is_finite() || !(-100.0..=100.0).contains(&detune) {
            return Err(format!(
                "Unison lane {} detune must be finite within ±100 cents",
                index + 1
            ));
        }
        if !pan.is_finite() || !(-1.0..=1.0).contains(&pan) {
            return Err(format!(
                "Unison lane {} pan must be finite within ±1",
                index + 1
            ));
        }
    }
    let min_detune = lane_detunes_cents
        .iter()
        .copied()
        .fold(f64::INFINITY, f64::min);
    let max_detune = lane_detunes_cents
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let min_pan = lane_pans.iter().copied().fold(f64::INFINITY, f64::min);
    let max_pan = lane_pans.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let lane_count = lane_detunes_cents.len();
    let symmetric_detune = (min_detune + max_detune).abs() < 0.005;
    let all_centered_pitch = min_detune.abs() < 0.005 && max_detune.abs() < 0.005;
    let all_centered_stereo = min_pan.abs() < 0.005 && max_pan.abs() < 0.005;
    let lane_word = if lane_count == 1 { "lane" } else { "lanes" };
    let pitch_compact = if all_centered_pitch {
        "0.00 ct".to_owned()
    } else if symmetric_detune {
        format!("±{:.2} ct", max_detune.abs())
    } else {
        format!("{}..{}", cents_text(min_detune), cents_text(max_detune))
    };
    let stereo_compact = if all_centered_stereo {
        "centre".to_owned()
    } else if (min_pan + max_pan).abs() < 0.005 {
        format!("±{:.0}%", max_pan.abs() * 100.0)
    } else {
        format!("{}..{}", stereo_text(min_pan), stereo_text(max_pan))
    };
    let compact_text = format!("{lane_count} {lane_word} · {pitch_compact} · {stereo_compact}");
    let accessible_text = if lane_count == 1 {
        format!(
            "1 unison lane at {}, pan {}. Static base patch geometry, not live modulation.",
            cents_text(max_detune),
            stereo_text(max_pan)
        )
    } else {
        format!(
            "{lane_count} unison lanes span {} to {} ({:.2} cents total). Stereo positions span {} to {}. Static base patch geometry, not live modulation.",
            cents_text(min_detune),
            cents_text(max_detune),
            max_detune - min_detune,
            stereo_text(min_pan),
            stereo_text(max_pan)
        )
    };
    Ok(UnisonSpreadSummary {
        lane_count,
        min_detune_cents: min_detune,
        max_detune_cents: max_detune,
        detune_span_cents: max_detune - min_detune,
        min_pan,
        max_pan,
        symmetric_detune,
        all_centered_pitch,
        all_centered_stereo,
        compact_text,
        accessible_text,
    })
}

/// Explanation of oscillator phase-warp semantics for compact/accessibility
/// readouts. This is copy/metadata only; no waveform is synthesized or animated.
#[derive(Clone, Debug, PartialEq)]
pub struct WarpPhaseExplanation {
    pub warp_mode: String,
    pub amount: f64,
    /// Exact sync phase-read multiplier `1 + 7 × amount` for sync modes.
    pub sync_phase_scale: Option<f64>,
    pub amount_zero_identity: bool,
    pub anti_aliased_variant: bool,
    pub compact_text: String,
    pub accessible_text: String,
    pub static_preview_disclosure: OscillatorPreviewDisclosure,
}

/// Build truthful explanatory copy for a canonical Forge warp mode. Sync is
/// self-warp phase multiplication, not external hard-sync input. The returned
/// disclosure preserves that the current table-cycle preview is static and not
/// an invented animated time waveform.
pub fn warp_phase_explanation(
    warp_mode: &str,
    amount: f64,
) -> Result<WarpPhaseExplanation, String> {
    if !amount.is_finite() || !(0.0..=1.0).contains(&amount) {
        return Err("Warp amount must be finite within 0..=1".into());
    }
    let amount_text = exact_number_text(amount);
    let (family, anti_aliased_variant, behavior) = match warp_mode {
        "none" => ("none", false, "does not deform oscillator phase"),
        "bend" => ("bend", false, "bends phase nonlinearly around the cycle"),
        "sync" => (
            "sync",
            false,
            "multiplies phase read position before table lookup",
        ),
        "sync-aa" => (
            "sync",
            true,
            "multiplies phase read position before table lookup with anti-aliased seam handling",
        ),
        "mirror" => (
            "mirror",
            false,
            "mirrors phase increasingly around the cycle centre",
        ),
        "mirror-aa" => (
            "mirror",
            true,
            "mirrors phase increasingly around the cycle centre with anti-aliased seam handling",
        ),
        "pulse-width" => (
            "pulse-width",
            false,
            "remaps phase into a variable-duty pulse-width shape",
        ),
        _ => return Err(format!("Unknown Forge warp mode {warp_mode}")),
    };
    let sync_phase_scale = (family == "sync").then_some(1.0 + 7.0 * amount);
    let amount_zero_identity = amount == 0.0;
    let compact_text = if let Some(scale) = sync_phase_scale {
        if amount_zero_identity {
            format!("{warp_mode} ×1.00 phase · amount zero identity")
        } else {
            format!("{warp_mode} ×{scale:.2} phase · static table preview")
        }
    } else if warp_mode == "none" {
        "no phase warp · static table preview".into()
    } else {
        format!("{warp_mode} phase warp · static table preview")
    };
    let accessible_text = if let Some(scale) = sync_phase_scale {
        format!(
            "Warp mode {warp_mode} {behavior}: phase read position is multiplied by {} (1 + 7 × {amount_text}). This is time-varying self-warp, not external hard-sync input, and not an animated waveform. The current static table-cycle preview shows morph shape only; it omits warp phase scaling, seeded random phase, unison/detune and voice history.",
            exact_number_text(scale)
        )
    } else {
        format!(
            "Warp mode {warp_mode} {behavior}. Amount {amount_text} affects the canonical phase warp but no simple constant phase-scale readout applies. This is not an animated waveform. The current static table-cycle preview shows morph shape only; it omits warp phase deformation, seeded random phase, unison/detune and voice history."
        )
    };
    Ok(WarpPhaseExplanation {
        warp_mode: warp_mode.to_owned(),
        amount,
        sync_phase_scale,
        amount_zero_identity,
        anti_aliased_variant,
        compact_text,
        accessible_text,
        static_preview_disclosure: oscillator_preview_disclosure(
            OscillatorPreviewSemantics::StaticTableCycle,
        ),
    })
}

/// Where a displayed preset/sound name came from. The patch token and library
/// object are distinct provenance sources even when their strings match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetDisplayNameSource {
    SelectedLibraryPreset,
    PatchPresetToken,
    HostProvidedDisplayName,
    FallbackCustomPatch,
}

impl PresetDisplayNameSource {
    pub const fn label(self) -> &'static str {
        match self {
            Self::SelectedLibraryPreset => "selected library preset",
            Self::PatchPresetToken => "patch preset token",
            Self::HostProvidedDisplayName => "host-provided display name",
            Self::FallbackCustomPatch => "generated fallback",
        }
    }
}

/// Factory-alias versus user display-name classification. Exact factory lookup
/// is case-sensitive in the canonical preset catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetNameProvenance {
    FactoryAlias,
    UserDisplayName,
    UserDisplayNameFactoryCaseVariant,
    FallbackNoName,
}

impl PresetNameProvenance {
    pub const fn label(self) -> &'static str {
        match self {
            Self::FactoryAlias => "factory alias",
            Self::UserDisplayName => "user display name",
            Self::UserDisplayNameFactoryCaseVariant => {
                "user display name differing only by case from factory"
            }
            Self::FallbackNoName => "no stored display name",
        }
    }
}

/// Presentation provenance for one displayed preset/sound name. A factory
/// alias is metadata and is not evidence that the current patch is unmodified;
/// use the canonical factory-modification comparison for sound identity.
#[derive(Clone, Debug, PartialEq)]
pub struct PresetDisplayNameProvenance {
    pub display_name: String,
    pub patch_preset_token: Option<String>,
    pub selected_library_name: Option<String>,
    pub source: PresetDisplayNameSource,
    pub provenance: PresetNameProvenance,
    pub exact_factory_match: bool,
    pub case_insensitive_factory_match: Option<String>,
    pub display_differs_from_patch_token: bool,
    pub display_differs_from_selected_library: bool,
    pub compact_text: String,
    pub accessible_text: String,
}

/// Classify displayed preset/sound-name provenance without mutating patch or
/// library state. `factory_names` must be canonical exact factory names. A
/// case-only match remains user display metadata because canonical factory
/// lookup is exact/case-sensitive.
pub fn preset_display_name_provenance(
    display_name: &str,
    patch_preset_token: Option<&str>,
    selected_library_name: Option<&str>,
    factory_names: &[&str],
) -> Result<PresetDisplayNameProvenance, String> {
    if display_name.is_empty() {
        return Err("Displayed Forge preset name must be nonempty".into());
    }
    if display_name.contains(['\r', '\n', '\u{2028}', '\u{2029}']) {
        return Err("Displayed Forge preset name cannot contain a line break".into());
    }
    let exact_factory_match = factory_names.contains(&display_name);
    let case_insensitive_factory_match = if exact_factory_match {
        None
    } else {
        factory_names
            .iter()
            .find(|name| name.eq_ignore_ascii_case(display_name))
            .map(|name| (*name).to_owned())
    };
    let source = if selected_library_name == Some(display_name) {
        PresetDisplayNameSource::SelectedLibraryPreset
    } else if patch_preset_token == Some(display_name) {
        PresetDisplayNameSource::PatchPresetToken
    } else if display_name == "Custom patch"
        && patch_preset_token.is_none()
        && selected_library_name.is_none()
    {
        PresetDisplayNameSource::FallbackCustomPatch
    } else {
        PresetDisplayNameSource::HostProvidedDisplayName
    };
    let provenance = if source == PresetDisplayNameSource::FallbackCustomPatch {
        PresetNameProvenance::FallbackNoName
    } else if exact_factory_match {
        PresetNameProvenance::FactoryAlias
    } else if case_insensitive_factory_match.is_some() {
        PresetNameProvenance::UserDisplayNameFactoryCaseVariant
    } else {
        PresetNameProvenance::UserDisplayName
    };
    let display_differs_from_patch_token = patch_preset_token.is_some_and(|v| v != display_name);
    let display_differs_from_selected_library =
        selected_library_name.is_some_and(|v| v != display_name);
    let compact_text = format!("{} · {}", provenance.label(), source.label());
    let mut accessible_text = match provenance {
        PresetNameProvenance::FactoryAlias => format!(
            "{display_name} is an exact factory preset alias from {}. The alias is display metadata, not proof that the current patch is unmodified.",
            source.label()
        ),
        PresetNameProvenance::UserDisplayName => format!(
            "{display_name} is a user display name from {}. It does not identify immutable factory content.",
            source.label()
        ),
        PresetNameProvenance::UserDisplayNameFactoryCaseVariant => format!(
            "{display_name} is a user display name from {}, not a factory alias: canonical factory lookup is exact and case-sensitive. The similarly cased factory preset is {}.",
            source.label(),
            case_insensitive_factory_match.as_deref().unwrap_or("")
        ),
        PresetNameProvenance::FallbackNoName => {
            "Custom patch is generated fallback text because no preset display name is stored."
                .to_owned()
        }
    };
    if display_differs_from_patch_token {
        accessible_text.push_str(" The displayed name differs from the patch preset token; do not silently conflate them.");
    }
    if display_differs_from_selected_library {
        accessible_text.push_str(" The displayed name differs from the selected library preset name; host provenance must be explicit.");
    }
    Ok(PresetDisplayNameProvenance {
        display_name: display_name.to_owned(),
        patch_preset_token: patch_preset_token.map(str::to_owned),
        selected_library_name: selected_library_name.map(str::to_owned),
        source,
        provenance,
        exact_factory_match,
        case_insensitive_factory_match,
        display_differs_from_patch_token,
        display_differs_from_selected_library,
        compact_text,
        accessible_text,
    })
}

/// Comparison context for a reusable patch-difference summary. The helper is
/// presentation logic only; hosts supply descriptor-derived counts/details.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchComparisonContext {
    LoadedDraft,
    PresetSelection,
    UndoRedo,
}

impl PatchComparisonContext {
    pub const fn label(self) -> &'static str {
        match self {
            Self::LoadedDraft => "loaded patch comparison",
            Self::PresetSelection => "preset comparison",
            Self::UndoRedo => "undo comparison",
        }
    }
}

/// One descriptor-visible changed parameter in host-readable units.
#[derive(Clone, Debug, PartialEq)]
pub struct PatchComparisonChangedParameter {
    pub key: String,
    pub before: String,
    pub after: String,
}

/// Reusable concise/accessible patch comparison summary across loaded-draft,
/// preset-selection and undo snapshots. Counts and units remain supplied by
/// canonical descriptor-aware comparison; this helper does not duplicate patch
/// parsing or descriptor conversion.
#[derive(Clone, Debug, PartialEq)]
pub struct PatchComparisonSummary {
    pub context: PatchComparisonContext,
    pub scalar_change_count: usize,
    pub route_change_count: usize,
    pub rate_pattern_change_count: usize,
    pub preset_identity_changed: bool,
    pub changed_parameters: Vec<PatchComparisonChangedParameter>,
    pub omitted_scalar_change_count: usize,
    pub representation_only: bool,
    pub compact_text: String,
    pub accessible_text: String,
}

fn pluralize(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("{count} {singular}")
    } else {
        format!("{count} {plural}")
    }
}

/// Build presentation text for a canonical patch comparison. `scalar_changes`
/// is the bounded detail-row subset, while `scalar_change_count` is the exact
/// total; any difference is exposed as omitted rows rather than hidden.
pub fn patch_comparison_summary(
    context: PatchComparisonContext,
    scalar_change_count: usize,
    route_change_count: usize,
    rate_pattern_change_count: usize,
    preset_identity_changed: bool,
    scalar_changes: &[PatchComparisonChangedParameter],
) -> Result<PatchComparisonSummary, String> {
    if scalar_changes.len() > scalar_change_count {
        return Err("Patch comparison detail rows exceed the scalar change count".into());
    }
    for row in scalar_changes {
        if row.key.is_empty() || row.before.is_empty() || row.after.is_empty() {
            return Err("Patch comparison rows require nonempty key, before and after text".into());
        }
    }
    let omitted_scalar_change_count = scalar_change_count - scalar_changes.len();
    let representation_only = scalar_change_count == 0
        && route_change_count == 0
        && rate_pattern_change_count == 0
        && !preset_identity_changed;
    let mut metric_parts = vec![
        pluralize(scalar_change_count, "scalar", "scalars"),
        pluralize(route_change_count, "route", "routes"),
    ];
    if rate_pattern_change_count > 0 {
        metric_parts.push(pluralize(
            rate_pattern_change_count,
            "rate pattern",
            "rate patterns",
        ));
    }
    let metrics = if representation_only {
        "representation-only difference".to_owned()
    } else if preset_identity_changed {
        format!("preset identity, {} changed", metric_parts.join(" and "))
    } else {
        format!("{} changed", metric_parts.join(" and "))
    };
    let compact_text = format!("{} · {}", context.label(), metrics);
    let mut accessible_text = format!("{}: {}.", context.label(), metrics);
    if representation_only {
        accessible_text.push_str(
            " No audible scalar, route, rate-pattern or preset-identity difference was supplied.",
        );
    }
    if !scalar_changes.is_empty() {
        let rows = scalar_changes
            .iter()
            .take(4)
            .map(|row| format!("{} changed from {} to {}", row.key, row.before, row.after))
            .collect::<Vec<_>>()
            .join("; ");
        accessible_text.push_str(&format!(" Details: {rows}."));
    }
    if scalar_changes.len() > 4 {
        accessible_text.push_str(&format!(
            " {} additional detail rows are present in structured data.",
            scalar_changes.len() - 4
        ));
    }
    if omitted_scalar_change_count > 0 {
        accessible_text.push_str(&format!(
            " {omitted_scalar_change_count} additional scalar changes are omitted from detail rows but included in the count."
        ));
    }
    Ok(PatchComparisonSummary {
        context,
        scalar_change_count,
        route_change_count,
        rate_pattern_change_count,
        preset_identity_changed,
        changed_parameters: scalar_changes.to_vec(),
        omitted_scalar_change_count,
        representation_only,
        compact_text,
        accessible_text,
    })
}

/// Result of labeling one enum-like stored choice with an explicit unknown
/// fallback. Unknown raw data is surfaced as unknown; no nearest canonical
/// label is invented.
#[derive(Clone, Debug, PartialEq)]
pub struct EnumChoiceLabelFallback {
    pub control_label: String,
    pub raw_value: String,
    pub canonical: bool,
    pub compact_text: String,
    pub accessible_text: String,
}

/// Label an enum-like stored value against canonical choices. Exact choices
/// remain verbatim. Unknown choices get explicit compact/accessibility fallback
/// copy rather than a blank, panic or nearest-label substitution. Control and
/// value text must be single-line.
pub fn enum_choice_label_fallback(
    control_label: &str,
    raw_value: &str,
    canonical_choices: &[&str],
) -> Result<EnumChoiceLabelFallback, String> {
    if control_label.is_empty() {
        return Err("Enum choice fallback requires a nonempty control label".into());
    }
    if canonical_choices.is_empty() {
        return Err("Enum choice fallback requires at least one canonical choice".into());
    }
    for (name, text) in [("control label", control_label), ("raw value", raw_value)] {
        if text.contains(['\r', '\n', '\u{2028}', '\u{2029}']) {
            return Err(format!(
                "Enum choice fallback {name} cannot contain a line break"
            ));
        }
    }
    let canonical = canonical_choices.contains(&raw_value);
    let compact_text = if canonical {
        raw_value.to_owned()
    } else {
        format!("unknown choice: {raw_value}")
    };
    let accessible_text = if canonical {
        format!("{control_label} is set to canonical choice {raw_value}.")
    } else {
        format!(
            "{control_label} has unknown stored choice {raw_value}. It is shown as unknown data; no nearest canonical label is invented."
        )
    };
    Ok(EnumChoiceLabelFallback {
        control_label: control_label.to_owned(),
        raw_value: raw_value.to_owned(),
        canonical,
        compact_text,
        accessible_text,
    })
}

/// Host automation edit-lock state for one control. This is presentation copy
/// only; whether automation actually locks editing remains host policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutomationEditLockState {
    Unlocked,
    Locked,
}

/// Explanation for an automation edit lock, including the fallback used when
/// the host cannot supply a more specific reason.
#[derive(Clone, Debug, PartialEq)]
pub struct AutomationLockExplanation {
    pub control_label: String,
    pub state: AutomationEditLockState,
    pub reason: Option<String>,
    pub fallback_reason_used: bool,
    pub compact_text: String,
    pub accessible_text: String,
}

/// Build explicit compact/accessibility copy for host automation locking.
/// Locked controls without a host-supplied reason receive an explicit fallback
/// reason rather than unexplained disabled chrome. This helper does not decide
/// or enforce lock policy.
pub fn automation_lock_explanation(
    control_label: &str,
    locked: bool,
    reason: Option<&str>,
) -> Result<AutomationLockExplanation, String> {
    if control_label.is_empty() {
        return Err("Automation lock explanation requires a nonempty control label".into());
    }
    if control_label.contains(['\r', '\n', '\u{2028}', '\u{2029}']) {
        return Err("Automation lock control label cannot contain a line break".into());
    }
    if let Some(reason) = reason {
        if reason.is_empty() {
            return Err("Automation lock reason must be nonempty when supplied".into());
        }
        if reason.contains(['\r', '\n', '\u{2028}', '\u{2029}']) {
            return Err("Automation lock reason cannot contain a line break".into());
        }
    }
    if !locked && reason.is_some() {
        return Err("Unlocked automation state cannot carry a lock reason".into());
    }
    let state = if locked {
        AutomationEditLockState::Locked
    } else {
        AutomationEditLockState::Unlocked
    };
    let fallback_reason_used = locked && reason.is_none();
    let effective_reason = if locked {
        Some(reason.unwrap_or("the host did not supply a more specific automation-lock reason"))
    } else {
        None
    };
    let compact_text = match (state, effective_reason) {
        (AutomationEditLockState::Unlocked, _) => format!("{control_label} editable"),
        (AutomationEditLockState::Locked, Some(_)) if fallback_reason_used => {
            format!("{control_label} automation locked")
        }
        (AutomationEditLockState::Locked, Some(reason)) => {
            format!("{control_label} locked · {reason}")
        }
        (AutomationEditLockState::Locked, None) => unreachable!(),
    };
    let accessible_text = match (state, effective_reason) {
        (AutomationEditLockState::Unlocked, _) => format!(
            "{control_label} is editable. Host automation is not locking manual editing in the state supplied to this readout."
        ),
        (AutomationEditLockState::Locked, Some(reason)) if fallback_reason_used => format!(
            "{control_label} is temporarily locked by host automation. {reason}. Manual editing is disabled rather than silently overwriting automation."
        ),
        (AutomationEditLockState::Locked, Some(reason)) => format!(
            "{control_label} is temporarily locked by host automation: {reason}. Manual editing is disabled rather than silently overwriting automation."
        ),
        (AutomationEditLockState::Locked, None) => unreachable!(),
    };
    Ok(AutomationLockExplanation {
        control_label: control_label.to_owned(),
        state,
        reason: reason.map(str::to_owned),
        fallback_reason_used,
        compact_text,
        accessible_text,
    })
}

/// Host-supplied visible editor-section ordering for comparison projection.
/// `ordered_keys` are exact canonical descriptor keys in deterministic host
/// navigation order; the helper never invents section membership.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComparisonSectionOrder<'a> {
    pub section_id: &'a str,
    pub visual_title: &'a str,
    pub accessibility_caption: &'a str,
    pub ordered_keys: &'a [&'a str],
}

/// One grouped changed parameter with exact descriptor and section identity.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupedComparisonChange {
    pub key: String,
    pub before: String,
    pub after: String,
    pub section_id: String,
    pub section_visual_title: String,
    pub section_accessibility_caption: String,
    pub section_change_index: usize,
    pub flattened_change_index: usize,
}

/// Changed controls in one visible editor section, in deterministic order.
#[derive(Clone, Debug, PartialEq)]
pub struct ComparisonSectionGroup {
    pub section_id: String,
    pub visual_title: String,
    pub accessibility_caption: String,
    pub changes: Vec<GroupedComparisonChange>,
}

/// Stable section grouping plus flattened deterministic navigation order.
#[derive(Clone, Debug, PartialEq)]
pub struct ComparisonChangeGrouping {
    pub sections: Vec<ComparisonSectionGroup>,
    pub flattened_keys: Vec<String>,
    pub change_count: usize,
}

/// Group descriptor-keyed comparison changes by exact visible editor section.
/// Unknown or duplicated keys are errors rather than silently dropping a real
/// difference. Input change order does not affect output ordering.
pub fn group_changed_parameters_by_section(
    section_orders: &[ComparisonSectionOrder<'_>],
    changes: &[PatchComparisonChangedParameter],
) -> Result<ComparisonChangeGrouping, String> {
    if section_orders.is_empty() {
        return Err("Comparison grouping requires at least one visible section".into());
    }
    let mut owned_keys = std::collections::BTreeSet::new();
    for section in section_orders {
        if section.section_id.is_empty()
            || section.visual_title.is_empty()
            || section.accessibility_caption.is_empty()
        {
            return Err("Comparison sections require nonempty identity and captions".into());
        }
        if section.ordered_keys.is_empty() {
            return Err(format!(
                "Comparison section {} requires ordered descriptor keys",
                section.section_id
            ));
        }
        for key in section.ordered_keys {
            if key.is_empty() {
                return Err(format!(
                    "Comparison section {} contains an empty descriptor key",
                    section.section_id
                ));
            }
            if !owned_keys.insert(*key) {
                return Err(format!(
                    "Comparison section ordering repeats descriptor key {key}"
                ));
            }
        }
    }
    let mut seen_changes = std::collections::BTreeSet::new();
    for change in changes {
        if change.key.is_empty() {
            return Err("Comparison grouping requires nonempty descriptor keys".into());
        }
        if !seen_changes.insert(change.key.as_str()) {
            return Err(format!(
                "Comparison grouping received duplicate changed key {}",
                change.key
            ));
        }
        if !owned_keys.contains(change.key.as_str()) {
            return Err(format!(
                "Changed Forge key {} has no visible editor section mapping",
                change.key
            ));
        }
    }

    let mut sections_out = Vec::new();
    let mut flattened_keys = Vec::new();
    let mut flattened_index = 0usize;
    for section in section_orders {
        let mut grouped = Vec::new();
        for key in section.ordered_keys {
            if let Some(change) = changes.iter().find(|change| change.key == *key) {
                let section_change_index = grouped.len();
                grouped.push(GroupedComparisonChange {
                    key: (*key).to_owned(),
                    before: change.before.clone(),
                    after: change.after.clone(),
                    section_id: section.section_id.to_owned(),
                    section_visual_title: section.visual_title.to_owned(),
                    section_accessibility_caption: section.accessibility_caption.to_owned(),
                    section_change_index,
                    flattened_change_index: flattened_index,
                });
                flattened_keys.push((*key).to_owned());
                flattened_index += 1;
            }
        }
        if !grouped.is_empty() {
            sections_out.push(ComparisonSectionGroup {
                section_id: section.section_id.to_owned(),
                visual_title: section.visual_title.to_owned(),
                accessibility_caption: section.accessibility_caption.to_owned(),
                changes: grouped,
            });
        }
    }
    Ok(ComparisonChangeGrouping {
        sections: sections_out,
        flattened_keys,
        change_count: flattened_index,
    })
}

/// Result of deterministic next/previous navigation through changed controls.
#[derive(Clone, Debug, PartialEq)]
pub struct ChangedControlNavigation {
    pub from_key: Option<String>,
    pub key: String,
    pub flattened_change_index: usize,
    pub change_count: usize,
    pub wrapped: bool,
    pub section_id: String,
    pub section_visual_title: String,
}

/// Deterministically move next (`delta > 0`) or previous (`delta < 0`) through
/// the flattened changed-control order. With no current key, next selects the
/// first change and previous selects the last. If the current key disappeared,
/// next selects the first and previous the last rather than guessing a nearby
/// row. Navigation wraps at the ends so the result is total for any nonempty
/// comparison.
pub fn navigate_changed_control(
    grouping: &ComparisonChangeGrouping,
    current_key: Option<&str>,
    delta: isize,
) -> Result<Option<ChangedControlNavigation>, String> {
    if grouping.change_count != grouping.flattened_keys.len() {
        return Err("Comparison grouping flattened count mismatch".into());
    }
    if grouping.change_count == 0 || delta == 0 {
        return Ok(None);
    }
    let len = grouping.change_count as isize;
    let step = if delta > 0 { 1isize } else { -1isize };
    let (next_index, wrapped) = if let Some(current) = current_key {
        if let Some(index) = grouping
            .flattened_keys
            .iter()
            .position(|key| key == current)
        {
            let raw = index as isize + step;
            (raw.rem_euclid(len), raw < 0 || raw >= len)
        } else if step > 0 {
            (0, false)
        } else {
            (len - 1, false)
        }
    } else if step > 0 {
        (0, false)
    } else {
        (len - 1, false)
    };
    let key = grouping.flattened_keys[next_index as usize].clone();
    let change = grouping
        .sections
        .iter()
        .flat_map(|section| section.changes.iter())
        .find(|change| change.key == key)
        .ok_or("Comparison grouping navigation target missing section identity")?;
    Ok(Some(ChangedControlNavigation {
        from_key: current_key.map(str::to_owned),
        key,
        flattened_change_index: next_index as usize,
        change_count: grouping.change_count,
        wrapped,
        section_id: change.section_id.clone(),
        section_visual_title: change.section_visual_title.clone(),
    }))
}

/// Physical unit family for a continuous before/after comparison readout.
/// Values are supplied in the named base unit: seconds for time, hertz for
/// frequency, or the custom unit itself for plain descriptor values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComparisonReadoutUnit<'a> {
    TimeSeconds,
    FrequencyHz,
    Custom(&'a str),
}

/// Presentation budget for compact before→after comparison rows.
pub const COMPARISON_PAIR_BUDGET: PhysicalFormatBudget = PhysicalFormatBudget {
    max_unicode_scalars: 32,
    precision_policy: "continuous rows use the shortest shared truthful unit candidate with canonical base decimals, increasing decimals only until distinct values remain distinct; exact accessible text uses shortest-round-trip scaled values and base-unit delta",
};

/// Compact/accessibility before→after comparison text. Compact text may use a
/// shared truthful unit even when the individual canonical readouts would use
/// different unit scaling; exact accessible text always preserves the scaled
/// values and base-unit delta.
#[derive(Clone, Debug, PartialEq)]
pub struct ComparisonPairReadout {
    pub compact_text: String,
    pub accessible_text: String,
    pub shared_unit: Option<String>,
    pub exact_before_text: String,
    pub exact_after_text: String,
    pub exact_delta_text: String,
    pub decimals_used: usize,
    pub tiny_delta_preserved: bool,
    pub compact_within_budget: bool,
    pub budget: PhysicalFormatBudget,
}

fn comparison_unit_candidates<'a>(
    unit: ComparisonReadoutUnit<'a>,
) -> Vec<(&'a str, f64, usize, &'a str)> {
    match unit {
        ComparisonReadoutUnit::TimeSeconds => vec![("ms", 1000.0, 1, "s"), ("s", 1.0, 2, "s")],
        ComparisonReadoutUnit::FrequencyHz => vec![("Hz", 1.0, 2, "Hz"), ("kHz", 0.001, 3, "Hz")],
        ComparisonReadoutUnit::Custom(unit) => vec![(unit, 1.0, 3, unit)],
    }
}

fn rounded_pair(before: f64, after: f64, scale: f64, decimals: usize) -> (String, String) {
    (
        format!("{:.*}", decimals, before * scale),
        format!("{:.*}", decimals, after * scale),
    )
}

fn unit_suffix(unit: &str) -> String {
    if unit.is_empty() {
        String::new()
    } else {
        format!(" {unit}")
    }
}

/// Fit a continuous before→after readout using a shared truthful unit
/// candidate. The compact row chooses the shortest candidate within the budget
/// where possible, increasing precision only enough to keep distinct values
/// distinct. It never mutates values or hides a tiny delta in accessibility
/// text. Nonfinite input is rejected for preflight rather than rendered.
pub fn continuous_comparison_readout(
    control_label: &str,
    before: f64,
    after: f64,
    unit: ComparisonReadoutUnit<'_>,
) -> Result<ComparisonPairReadout, String> {
    if control_label.is_empty() {
        return Err("Comparison readout requires a nonempty control label".into());
    }
    if !before.is_finite() || !after.is_finite() {
        return Err("Comparison readout values must be finite".into());
    }
    let candidates = comparison_unit_candidates(unit);
    if candidates.is_empty() {
        return Err("Comparison readout requires a unit candidate".into());
    }
    let mut best: Option<(String, String, String, usize, usize, bool)> = None;
    let mut best_key: Option<(bool, usize, usize)> = None;
    for (unit_name, scale, base_decimals, base_unit) in candidates {
        let mut decimals = base_decimals;
        let (mut before_rounded, mut after_rounded) = rounded_pair(before, after, scale, decimals);
        let canonical_collapsed = before_rounded == after_rounded && before != after;
        while before_rounded == after_rounded && before != after && decimals < 9 {
            decimals += 1;
            (before_rounded, after_rounded) = rounded_pair(before, after, scale, decimals);
        }
        let suffix = unit_suffix(unit_name);
        let compact = format!("{before_rounded} → {after_rounded}{suffix}");
        let len = compact.chars().count();
        let within = len <= COMPARISON_PAIR_BUDGET.max_unicode_scalars;
        let key = (!within, len, decimals);
        if best_key.is_none_or(|current| key < current) {
            best_key = Some(key);
            best = Some((
                compact,
                unit_name.to_owned(),
                base_unit.to_owned(),
                decimals,
                len,
                canonical_collapsed,
            ));
        }
    }
    let (compact_text, shared_unit, base_unit, decimals_used, _, tiny_delta_preserved) =
        best.ok_or("Comparison readout requires a unit candidate")?;
    let scale = match unit {
        ComparisonReadoutUnit::TimeSeconds => {
            if shared_unit == "ms" {
                1000.0
            } else {
                1.0
            }
        }
        ComparisonReadoutUnit::FrequencyHz => {
            if shared_unit == "kHz" {
                0.001
            } else {
                1.0
            }
        }
        ComparisonReadoutUnit::Custom(_) => 1.0,
    };
    let exact_before_scaled = exact_number_text(before * scale);
    let exact_after_scaled = exact_number_text(after * scale);
    let suffix = unit_suffix(&shared_unit);
    let exact_before_text = format!("{exact_before_scaled}{suffix}");
    let exact_after_text = format!("{exact_after_scaled}{suffix}");
    let exact_delta_text = format!(
        "{}{}",
        signed_exact_number(after - before),
        unit_suffix(base_unit.as_str())
    );
    let accessible_text = format!(
        "{control_label} changed from {exact_before_text} to {exact_after_text}; exact change {exact_delta_text}."
    );
    let compact_within_budget =
        compact_text.chars().count() <= COMPARISON_PAIR_BUDGET.max_unicode_scalars;
    Ok(ComparisonPairReadout {
        compact_text,
        accessible_text,
        shared_unit: if shared_unit.is_empty() {
            None
        } else {
            Some(shared_unit)
        },
        exact_before_text,
        exact_after_text,
        exact_delta_text,
        decimals_used,
        tiny_delta_preserved,
        compact_within_budget,
        budget: COMPARISON_PAIR_BUDGET,
    })
}

/// Exact enumerated before→after comparison text. Labels are display facts;
/// no numeric unit or interpolation is invented.
#[derive(Clone, Debug, PartialEq)]
pub struct EnumeratedComparisonReadout {
    pub compact_text: String,
    pub accessible_text: String,
    pub exact_before_text: String,
    pub exact_after_text: String,
    pub compact_within_budget: bool,
    pub budget: PhysicalFormatBudget,
}

/// Fit an enumerated before→after readout while retaining exact labels in
/// accessibility text. Empty or multiline labels are rejected for preflight.
pub fn enumerated_comparison_readout(
    control_label: &str,
    before_label: &str,
    after_label: &str,
) -> Result<EnumeratedComparisonReadout, String> {
    for (name, text) in [
        ("control label", control_label),
        ("before label", before_label),
        ("after label", after_label),
    ] {
        if text.is_empty() {
            return Err(format!("Enumerated comparison requires nonempty {name}"));
        }
        if text.contains(['\r', '\n', '\u{2028}', '\u{2029}']) {
            return Err(format!(
                "Enumerated comparison {name} cannot contain a line break"
            ));
        }
    }
    let compact_text = format!("{before_label} → {after_label}");
    Ok(EnumeratedComparisonReadout {
        compact_within_budget: compact_text.chars().count()
            <= COMPARISON_PAIR_BUDGET.max_unicode_scalars,
        compact_text,
        accessible_text: format!(
            "{control_label} changed from exact choice {before_label} to exact choice {after_label}."
        ),
        exact_before_text: before_label.to_owned(),
        exact_after_text: after_label.to_owned(),
        budget: COMPARISON_PAIR_BUDGET,
    })
}

/// Snapshot of comparison selection by stable parameter/descriptor ID. The
/// selected identity is retained even when the current diff is empty; hosts can
/// reactivate the same row if a later redo/undo transition makes it differ again.
#[derive(Clone, Debug, PartialEq)]
pub struct ComparisonSelectionState {
    pub selected_key: String,
    pub present_in_current_diff: bool,
    pub current_diff_empty: bool,
    pub flattened_change_index: Option<usize>,
    pub section_id: Option<String>,
    pub retained_latent_selection: bool,
    pub compact_text: String,
    pub accessible_text: String,
}

/// Resolve a stored comparison selection against the current grouping without
/// mutating it. Empty diffs retain the selected parameter ID as latent state;
/// nonempty diffs that lack the key report it honestly instead of silently
/// moving selection to another row.
pub fn comparison_selection_state(
    selected_key: &str,
    grouping: &ComparisonChangeGrouping,
) -> Result<ComparisonSelectionState, String> {
    if selected_key.is_empty() {
        return Err("Comparison selection requires a nonempty parameter ID".into());
    }
    let change = grouping
        .sections
        .iter()
        .flat_map(|section| section.changes.iter())
        .find(|change| change.key == selected_key);
    let current_diff_empty = grouping.change_count == 0;
    let present = change.is_some();
    let retained_latent = !present;
    let compact_text = if present {
        format!("selected {selected_key}")
    } else if current_diff_empty {
        "selection retained · no differences".to_owned()
    } else {
        "selection retained · not in current diff".to_owned()
    };
    let accessible_text = if let Some(change) = change {
        format!(
            "Comparison selection is {selected_key}, change {} of {} in {}.",
            change.flattened_change_index + 1,
            grouping.change_count,
            change.section_accessibility_caption
        )
    } else if current_diff_empty {
        format!(
            "Comparison selection {selected_key} is retained even though undo reduced the difference count to zero. It is latent and will not move to another parameter."
        )
    } else {
        format!(
            "Comparison selection {selected_key} is retained but is not present in the current nonzero diff. It is latent and will not move to another parameter."
        )
    };
    Ok(ComparisonSelectionState {
        selected_key: selected_key.to_owned(),
        present_in_current_diff: present,
        current_diff_empty,
        flattened_change_index: change.map(|change| change.flattened_change_index),
        section_id: change.map(|change| change.section_id.clone()),
        retained_latent_selection: retained_latent,
        compact_text,
        accessible_text,
    })
}

/// Host-supplied static route state for comparison. This mirrors canonical
/// route topology fields without parsing patch JSON in the presentation helper.
#[derive(Clone, Debug, PartialEq)]
pub struct ComparisonModulationRoute {
    pub slot: u64,
    pub source: String,
    pub via: Option<String>,
    pub destination: String,
    pub depth: f64,
    pub depth_overridden: bool,
}

/// Independent route-difference dimensions. There is no dedicated canonical
/// Forge mute wire: `mute_state_changed` means the route crossed into or out of
/// effective mute at exactly zero depth.
#[derive(Clone, Debug, PartialEq)]
pub struct ModulationRouteComparison {
    pub slot: u64,
    pub before_present: bool,
    pub after_present: bool,
    pub connection_changed: bool,
    pub mute_state_changed: bool,
    pub depth_changed: bool,
    pub polarity_changed: bool,
    pub depth_override_changed: bool,
    pub compact_text: String,
    pub accessible_text: String,
}

fn validate_comparison_route(route: &ComparisonModulationRoute) -> Result<(), String> {
    if !(1..=16).contains(&route.slot) {
        return Err("Comparison modulation route slot must be within 1..=16".into());
    }
    if route.source.is_empty() || route.destination.is_empty() {
        return Err("Comparison modulation route requires nonempty source and destination".into());
    }
    if route.via.as_deref() == Some("") {
        return Err("Comparison modulation route via must be nonempty when supplied".into());
    }
    if !route.depth.is_finite() || !(-1.0..=1.0).contains(&route.depth) {
        return Err("Comparison modulation route depth must be finite within ±1".into());
    }
    Ok(())
}

fn polarity(depth: f64) -> Option<bool> {
    if depth > 0.0 {
        Some(true)
    } else if depth < 0.0 {
        Some(false)
    } else {
        None
    }
}

/// Compare one optional before/after route in the same matrix slot. Connection,
/// effective mute, depth magnitude/sign, polarity and depth-override dimensions
/// remain independent so one is not hidden by another.
pub fn compare_modulation_route(
    before: Option<&ComparisonModulationRoute>,
    after: Option<&ComparisonModulationRoute>,
) -> Result<ModulationRouteComparison, String> {
    let slot = match (before, after) {
        (Some(before), Some(after)) => {
            validate_comparison_route(before)?;
            validate_comparison_route(after)?;
            if before.slot != after.slot {
                return Err("Before/after comparison route slots differ".into());
            }
            before.slot
        }
        (Some(before), None) => {
            validate_comparison_route(before)?;
            before.slot
        }
        (None, Some(after)) => {
            validate_comparison_route(after)?;
            after.slot
        }
        (None, None) => return Err("Route comparison requires a before or after route".into()),
    };
    let before_present = before.is_some();
    let after_present = after.is_some();
    let connection_changed = match (before, after) {
        (Some(before), Some(after)) => {
            before.source != after.source
                || before.via != after.via
                || before.destination != after.destination
        }
        _ => true,
    };
    let before_muted = before.is_some_and(|route| route.depth == 0.0);
    let after_muted = after.is_some_and(|route| route.depth == 0.0);
    let mute_state_changed = before_present && after_present && before_muted != after_muted;
    let depth_changed = match (before, after) {
        (Some(before), Some(after)) => before.depth != after.depth,
        _ => true,
    };
    let polarity_changed = match (before, after) {
        (Some(before), Some(after)) => {
            polarity(before.depth).is_some()
                && polarity(after.depth).is_some()
                && polarity(before.depth) != polarity(after.depth)
        }
        _ => false,
    };
    let depth_override_changed = match (before, after) {
        (Some(before), Some(after)) => before.depth_overridden != after.depth_overridden,
        _ => false,
    };
    let mut labels = Vec::new();
    if before_present != after_present {
        labels.push(if after_present {
            "connection added"
        } else {
            "connection removed"
        });
    } else if connection_changed {
        labels.push("connection changed");
    }
    if polarity_changed {
        labels.push("polarity changed");
    }
    if before_present && after_present && before_muted != after_muted {
        labels.push(if after_muted {
            "effective mute entered"
        } else {
            "effective mute exited"
        });
    }
    if depth_changed && !polarity_changed && before_present == after_present {
        labels.push("depth changed");
    }
    if depth_override_changed {
        labels.push("depth override changed");
    }
    if labels.is_empty() {
        labels.push("unchanged");
    }
    let compact_text = format!("route {slot}: {}", labels.join(" · "));
    let endpoint = |route: Option<&ComparisonModulationRoute>| {
        route.map_or("absent".to_owned(), |route| {
            format!(
                "{}→{} depth {} ({}effective mute{})",
                route.source,
                route.destination,
                signed_exact_number(route.depth),
                if route.depth == 0.0 { "" } else { "not " },
                route
                    .via
                    .as_deref()
                    .map_or(String::new(), |via| format!(", via {via}"))
            )
        })
    };
    let accessible_text = format!(
        "Modulation route {slot}: {}. Before {}; after {}. Zero depth is effective mute; Forge has no separate canonical mute wire in this comparison input.",
        labels.join(", "),
        endpoint(before),
        endpoint(after)
    );
    Ok(ModulationRouteComparison {
        slot,
        before_present,
        after_present,
        connection_changed,
        mute_state_changed,
        depth_changed,
        polarity_changed,
        depth_override_changed,
        compact_text,
        accessible_text,
    })
}

/// Honest knowledge of whether an oscillator level can be driven externally.
/// Static patch data cannot prove the absence of host automation; callers must
/// choose `Unknown` unless their projection scope really excludes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExternalLevelModulation {
    Absent,
    Present,
    Unknown,
}

/// Static active-path classification for one changed control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivePathActivity {
    /// The control is either the enable control itself or the target module is
    /// statically enabled in the active path.
    Active,
    /// The control is statically bypassed and no supplied external modulation
    /// knowledge makes that conclusion uncertain.
    Inactive,
    /// The control may affect the path, but static inputs are insufficient or
    /// invalid for a truthful active/inactive classification.
    Unknown,
}
impl ActivePathActivity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Active => "active path",
            Self::Inactive => "inactive",
            Self::Unknown => "unknown activity",
        }
    }
}

/// One control's active-path classification with the exact enable-rule reason.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlPathActivity {
    pub key: String,
    pub activity: ActivePathActivity,
    pub enable_control: bool,
    pub reason: String,
    pub compact_text: String,
    pub accessible_text: String,
}

fn nonempty_control_key(key: &str) -> Result<(), String> {
    if key.trim().is_empty() {
        return Err("Active-path comparison requires a nonempty control key".into());
    }
    Ok(())
}

fn oscillator_key_parts(key: &str) -> Result<(u8, &str), String> {
    nonempty_control_key(key)?;
    let (module, field) = key
        .split_once('.')
        .ok_or_else(|| format!("Unknown oscillator control key: {key}"))?;
    let number = match module {
        "osc1" => 1,
        "osc2" => 2,
        _ => return Err(format!("Unknown oscillator control key: {key}")),
    };
    if !matches!(
        field,
        "table"
            | "pos"
            | "level"
            | "warp.amount"
            | "warp.mode"
            | "unison"
            | "detune"
            | "curve"
            | "spread"
            | "blend"
            | "random"
    ) {
        return Err(format!("Unknown oscillator control key: {key}"));
    }
    Ok((number, field))
}

/// Classify oscillator-control activity using only the real render enable
/// rule: oscillator DSP still advances silently when effective level is zero,
/// and non-level oscillator controls are bypassed until the level can become
/// nonzero. `oscN.level` itself is always active-path relevant because it is
/// the enable/mix control. A zero static level is inactive only when external
/// modulation is known absent; otherwise activity is honestly unknown.
pub fn oscillator_control_activity(
    key: &str,
    static_level: f64,
    external_level_modulation: ExternalLevelModulation,
) -> Result<ControlPathActivity, String> {
    let (_, field) = oscillator_key_parts(key)?;
    let enable_control = field == "level";
    let (activity, reason) = if enable_control {
        (
            ActivePathActivity::Active,
            "level is the oscillator enable/mix control itself".to_owned(),
        )
    } else if !static_level.is_finite() || !(0.0..=1.0).contains(&static_level) {
        (
            ActivePathActivity::Unknown,
            format!("static level {static_level} is outside normalized 0..1"),
        )
    } else if static_level > 0.0 {
        (
            ActivePathActivity::Active,
            format!("static oscillator level {static_level} is nonzero"),
        )
    } else {
        match external_level_modulation {
            ExternalLevelModulation::Absent => (
                ActivePathActivity::Inactive,
                "static oscillator level is zero and no external level modulation is present"
                    .to_owned(),
            ),
            ExternalLevelModulation::Present => (
                ActivePathActivity::Unknown,
                "static oscillator level is zero but external level modulation can reactivate it"
                    .to_owned(),
            ),
            ExternalLevelModulation::Unknown => (
                ActivePathActivity::Unknown,
                "static oscillator level is zero and external level modulation is unknown"
                    .to_owned(),
            ),
        }
    };
    let compact = format!("{} · {}", key, activity.label());
    let accessible = format!(
        "{key}: {}. {}.{}",
        activity.label(),
        reason,
        if enable_control {
            " This control can activate or mute the oscillator path."
        } else {
            ""
        }
    );
    Ok(ControlPathActivity {
        key: key.to_owned(),
        activity,
        enable_control,
        reason,
        compact_text: compact,
        accessible_text: accessible,
    })
}

fn filter_key_parts(key: &str) -> Result<(u8, &str), String> {
    nonempty_control_key(key)?;
    let (module, field) = key
        .split_once('.')
        .ok_or_else(|| format!("Unknown filter control key: {key}"))?;
    let number = match module {
        "filter1" => 1,
        "filter2" => 2,
        _ => return Err(format!("Unknown filter control key: {key}")),
    };
    if !matches!(
        field,
        "cutoff" | "resonance" | "drive" | "vowel" | "cascade" | "negative" | "mode"
    ) {
        return Err(format!("Unknown filter control key: {key}"));
    }
    Ok((number, field))
}

/// Classify filter-control activity using the real render rule: `mode=off`
/// bypasses that filter; all other canonical modes participate in the active
/// filter topology. `mode` itself remains active-path relevant because it is
/// the enable control. An unrecognized persisted mode yields unknown activity
/// rather than a false inactive/active claim.
pub fn filter_control_activity(key: &str, mode: &str) -> Result<ControlPathActivity, String> {
    let (_, field) = filter_key_parts(key)?;
    if mode.trim().is_empty() {
        return Err("Filter mode must be nonempty".into());
    }
    let enable_control = field == "mode";
    let canonical_mode = matches!(
        mode,
        "off" | "low" | "band" | "high" | "notch" | "peak" | "ladder" | "comb" | "formant"
    );
    let (activity, reason) = if enable_control {
        (
            ActivePathActivity::Active,
            "mode is the filter enable control itself".to_owned(),
        )
    } else if !canonical_mode {
        (
            ActivePathActivity::Unknown,
            format!("filter mode `{mode}` is not a canonical Forge mode"),
        )
    } else if mode == "off" {
        (
            ActivePathActivity::Inactive,
            "filter mode is off, so the filter stage is bypassed".to_owned(),
        )
    } else {
        (
            ActivePathActivity::Active,
            format!("filter mode `{mode}` enables the filter stage"),
        )
    };
    let compact = format!("{} · {}", key, activity.label());
    let accessible = format!(
        "{key}: {}. {}.{}",
        activity.label(),
        reason,
        if enable_control {
            " This control can enable or bypass the filter stage."
        } else {
            ""
        }
    );
    Ok(ControlPathActivity {
        key: key.to_owned(),
        activity,
        enable_control,
        reason,
        compact_text: compact,
        accessible_text: accessible,
    })
}

/// FW60 comparison-facing annotation. The original difference remains intact;
/// this adds bounded compact and precise accessible active-path presentation.
#[derive(Clone, Debug, PartialEq)]
pub struct ActivityAnnotatedComparisonChange {
    pub key: String,
    pub before: String,
    pub after: String,
    pub activity: ActivePathActivity,
    pub enable_control: bool,
    pub compact_text: String,
    pub accessible_text: String,
}

pub fn annotate_comparison_change_activity(
    change: &PatchComparisonChangedParameter,
    activity: &ControlPathActivity,
) -> Result<ActivityAnnotatedComparisonChange, String> {
    if change.key.trim().is_empty() || change.before.is_empty() || change.after.is_empty() {
        return Err("Comparison change requires nonempty key, before and after".into());
    }
    if change.key != activity.key {
        return Err(format!(
            "Activity key {} does not match comparison key {}",
            activity.key, change.key
        ));
    }
    let compact = format!(
        "{} · {} → {}",
        activity.compact_text, change.before, change.after
    );
    let accessible = format!(
        "{} Comparison change: before {}; after {}.",
        activity.accessible_text, change.before, change.after
    );
    Ok(ActivityAnnotatedComparisonChange {
        key: change.key.clone(),
        before: change.before.clone(),
        after: change.after.clone(),
        activity: activity.activity,
        enable_control: activity.enable_control,
        compact_text: compact,
        accessible_text: accessible,
    })
}

/// Provenance for a patch loaded through the user-preset path. Even an exact
/// factory-looking token is only embedded metadata here: the user-library load
/// itself must not be promoted to factory provenance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserPresetLoadProvenanceKind {
    UserLibraryNamed,
    UserEmbeddedFactoryToken,
    UserEmbeddedCustomToken,
    UserHostDisplayOnly,
    UserMissingMetadata,
}
impl UserPresetLoadProvenanceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::UserLibraryNamed => "user library name",
            Self::UserEmbeddedFactoryToken => "user patch embedded factory-name token",
            Self::UserEmbeddedCustomToken => "user patch embedded custom token",
            Self::UserHostDisplayOnly => "host display name only",
            Self::UserMissingMetadata => "missing preset metadata",
        }
    }
}

/// Factory-name relationship for a user-loaded patch. This is diagnostic only
/// and never factory provenance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserPresetFactoryAssociation {
    None,
    ExactFactoryTokenOnly,
    CaseVariantOnly,
}
impl UserPresetFactoryAssociation {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "no factory association",
            Self::ExactFactoryTokenOnly => "exact factory-name token only",
            Self::CaseVariantOnly => "case-only factory-name similarity",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct UserPresetLoadProvenance {
    pub kind: UserPresetLoadProvenanceKind,
    pub display_name: String,
    pub selected_library_name: Option<String>,
    pub patch_preset_token: Option<String>,
    pub host_display_name: Option<String>,
    pub factory_association: UserPresetFactoryAssociation,
    /// Always false for this user-load projection, including exact token matches.
    pub factory_provenance: bool,
    pub compact_text: String,
    pub accessible_text: String,
}

fn optional_nonempty(field: &str, value: Option<&str>) -> Result<Option<String>, String> {
    value
        .map(|text| {
            if text.trim().is_empty() {
                Err(format!("{field} must be nonempty when supplied"))
            } else {
                Ok(text.to_owned())
            }
        })
        .transpose()
}

/// Map a user-preset load to meaningful provenance without falsely associating
/// it with the factory library. Priority is selected user-library name, then
/// embedded patch token, then host display-only identity, then an explicit
/// missing-metadata fallback. Exact factory-name matches remain token-only
/// because user-library load provenance is not factory provenance.
pub fn user_preset_load_provenance(
    selected_library_name: Option<&str>,
    patch_preset_token: Option<&str>,
    host_display_name: Option<&str>,
    factory_names: &[&str],
) -> Result<UserPresetLoadProvenance, String> {
    let library = optional_nonempty("Selected user preset library name", selected_library_name)?;
    let token = optional_nonempty("Patch preset token", patch_preset_token)?;
    let host = optional_nonempty("Host display name", host_display_name)?;
    if factory_names.iter().any(|name| name.trim().is_empty()) {
        return Err("Factory preset names must be nonempty".into());
    }

    let exact_factory = |candidate: &str| factory_names.contains(&candidate);
    let case_variant = |candidate: &str| {
        !exact_factory(candidate)
            && factory_names
                .iter()
                .any(|name| name.eq_ignore_ascii_case(candidate))
    };
    let token_association =
        token
            .as_deref()
            .map_or(UserPresetFactoryAssociation::None, |candidate| {
                if exact_factory(candidate) {
                    UserPresetFactoryAssociation::ExactFactoryTokenOnly
                } else if case_variant(candidate) {
                    UserPresetFactoryAssociation::CaseVariantOnly
                } else {
                    UserPresetFactoryAssociation::None
                }
            });
    let display_association = if token_association != UserPresetFactoryAssociation::None {
        token_association
    } else if let Some(candidate) = library.as_deref().or(host.as_deref()) {
        if case_variant(candidate) {
            UserPresetFactoryAssociation::CaseVariantOnly
        } else {
            UserPresetFactoryAssociation::None
        }
    } else {
        UserPresetFactoryAssociation::None
    };

    let (kind, display_name) = if let Some(name) = &library {
        (UserPresetLoadProvenanceKind::UserLibraryNamed, name.clone())
    } else if let Some(name) = &token {
        (
            if exact_factory(name) {
                UserPresetLoadProvenanceKind::UserEmbeddedFactoryToken
            } else {
                UserPresetLoadProvenanceKind::UserEmbeddedCustomToken
            },
            name.clone(),
        )
    } else if let Some(name) = &host {
        (
            UserPresetLoadProvenanceKind::UserHostDisplayOnly,
            name.clone(),
        )
    } else {
        (
            UserPresetLoadProvenanceKind::UserMissingMetadata,
            "Unnamed user preset".to_owned(),
        )
    };
    let compact = format!("{display_name} · {}", kind.label());
    let mut accessible = format!(
        "User preset `{display_name}` provenance is {}. Factory association: {}. This is not factory preset provenance.",
        kind.label(),
        display_association.label()
    );
    if kind == UserPresetLoadProvenanceKind::UserMissingMetadata {
        accessible.push_str(
            " Embedded preset metadata is missing, so the display identity is an explicit unnamed-user-preset fallback.",
        );
    }
    if display_association == UserPresetFactoryAssociation::ExactFactoryTokenOnly {
        accessible.push_str(
            " The exact factory-looking name is metadata carried by the user patch, not evidence of factory-library origin.",
        );
    }
    Ok(UserPresetLoadProvenance {
        kind,
        display_name,
        selected_library_name: library,
        patch_preset_token: token,
        host_display_name: host,
        factory_association: display_association,
        factory_provenance: false,
        compact_text: compact,
        accessible_text: accessible,
    })
}

/// Stable named Studio join site for the complete comparison projection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StudioCompareJoinSite {
    pub path: &'static str,
    pub function: &'static str,
    pub readout_key_pattern: &'static str,
}

pub const STUDIO_COMPARE_SURFACE_JOIN_SITE: StudioCompareJoinSite = StudioCompareJoinSite {
    path: "experimental/rune/src/studio/forge/editor.rs",
    function: "compare_surface",
    readout_key_pattern: "forge-compare-row-{key}",
};

/// Hard row bound for one consumable comparison projection. Text inputs are
/// independently length-validated so output cannot grow without bound.
pub const COMPARISON_PROJECTION_MAX_ROWS: usize = 512;
pub const COMPARISON_PROJECTION_MAX_TEXT_SCALARS: usize = 512;

fn bounded_text(field: &str, text: &str) -> Result<(), String> {
    if text.chars().count() > COMPARISON_PROJECTION_MAX_TEXT_SCALARS {
        return Err(format!(
            "{field} exceeds {COMPARISON_PROJECTION_MAX_TEXT_SCALARS} Unicode scalar values"
        ));
    }
    Ok(())
}

/// Inputs already projected from real Draft/ParamBlock-compatible host state.
/// The visual crate deliberately does not mutate drafts or inspect live audio;
/// callers supply canonical comparison rows, section order, optional activity
/// and route rows, provenance, selection and the desired row cap.
#[derive(Clone, Debug)]
pub struct ComparisonProjectionInput<'a> {
    pub changes: &'a [PatchComparisonChangedParameter],
    pub section_orders: &'a [ComparisonSectionOrder<'a>],
    pub activities: &'a [ControlPathActivity],
    pub routes: &'a [ModulationRouteComparison],
    pub provenance: Option<&'a UserPresetLoadProvenance>,
    pub selected_key: Option<&'a str>,
    pub max_rows: usize,
}

/// Section identity for the flattened projection without duplicating rows.
#[derive(Clone, Debug, PartialEq)]
pub struct ComparisonProjectionSection {
    pub section_id: String,
    pub visual_title: String,
    pub accessibility_caption: String,
    pub change_count: usize,
    pub first_flattened_change_index: Option<usize>,
    pub last_flattened_change_index: Option<usize>,
}

/// One stable comparison row ready for direct Studio consumption.
#[derive(Clone, Debug, PartialEq)]
pub struct ComparisonProjectionRow {
    pub key: String,
    pub before: String,
    pub after: String,
    pub section_id: String,
    pub section_visual_title: String,
    pub section_accessibility_caption: String,
    pub section_change_index: usize,
    pub flattened_change_index: usize,
    pub activity: Option<ActivePathActivity>,
    pub activity_reason: Option<String>,
    pub enable_control: bool,
    pub readout_key: String,
    pub compact_text: String,
    pub accessible_text: String,
}

/// Complete bounded, stable-order comparison projection. Consumers can render
/// rows directly at `compare_surface` without re-sorting or inferring identity.
#[derive(Clone, Debug, PartialEq)]
pub struct ForgeComparisonProjection {
    pub join_site: StudioCompareJoinSite,
    pub sections: Vec<ComparisonProjectionSection>,
    pub rows: Vec<ComparisonProjectionRow>,
    pub total_change_count: usize,
    pub emitted_row_count: usize,
    pub omitted_row_count: usize,
    pub bounded_output: bool,
    pub selected: Option<ComparisonSelectionState>,
    pub routes: Vec<ModulationRouteComparison>,
    pub provenance: Option<UserPresetLoadProvenance>,
    pub compact_status: String,
    pub accessible_status: String,
}

/// Build the FW62 end-to-end Studio-consumable projection. Ordering is the
/// explicit visible section/key order; routes are sorted by matrix slot. Rows
/// beyond `max_rows` are omitted only after exact deterministic ordering and
/// counted in `omitted_row_count`.
pub fn build_comparison_projection(
    input: ComparisonProjectionInput<'_>,
) -> Result<ForgeComparisonProjection, String> {
    if input.changes.len() > COMPARISON_PROJECTION_MAX_ROWS {
        return Err(format!(
            "Comparison projection accepts at most {COMPARISON_PROJECTION_MAX_ROWS} input rows"
        ));
    }
    if input.max_rows == 0 || input.max_rows > COMPARISON_PROJECTION_MAX_ROWS {
        return Err(format!(
            "Comparison projection max rows must be 1..={COMPARISON_PROJECTION_MAX_ROWS}"
        ));
    }
    for change in input.changes {
        bounded_text("Comparison change key", &change.key)?;
        bounded_text("Comparison before value", &change.before)?;
        bounded_text("Comparison after value", &change.after)?;
    }
    if input.routes.len() > 16 {
        return Err("Comparison projection accepts at most 16 matrix routes".into());
    }

    let grouping = group_changed_parameters_by_section(input.section_orders, input.changes)?;
    let mut activity_by_key = std::collections::BTreeMap::new();
    for activity in input.activities {
        bounded_text("Activity key", &activity.key)?;
        bounded_text("Activity compact text", &activity.compact_text)?;
        bounded_text("Activity accessible text", &activity.accessible_text)?;
        if activity_by_key
            .insert(activity.key.clone(), activity)
            .is_some()
        {
            return Err(format!(
                "Duplicate comparison activity for {}",
                activity.key
            ));
        }
    }
    let change_keys: std::collections::BTreeSet<_> = input
        .changes
        .iter()
        .map(|change| change.key.as_str())
        .collect();
    if let Some(key) = activity_by_key
        .keys()
        .find(|key| !change_keys.contains(key.as_str()))
    {
        return Err(format!(
            "Comparison activity {key} does not correspond to a changed row"
        ));
    }

    let mut rows = Vec::new();
    for section in &grouping.sections {
        for change in &section.changes {
            let activity = activity_by_key.get(&change.key);
            let activity_label = activity.map(|row| row.activity.label());
            let compact = match activity_label {
                Some(label) => format!(
                    "{} · {} · {} → {}",
                    change.key, label, change.before, change.after
                ),
                None => format!("{} · {} → {}", change.key, change.before, change.after),
            };
            let accessible = match activity {
                Some(row) => format!(
                    "{} Comparison change: before {}; after {}.",
                    row.accessible_text, change.before, change.after
                ),
                None => format!(
                    "Comparison change {}: before {}; after {}. Activity classification was not supplied.",
                    change.key, change.before, change.after
                ),
            };
            rows.push(ComparisonProjectionRow {
                key: change.key.clone(),
                before: change.before.clone(),
                after: change.after.clone(),
                section_id: change.section_id.clone(),
                section_visual_title: change.section_visual_title.clone(),
                section_accessibility_caption: change.section_accessibility_caption.clone(),
                section_change_index: change.section_change_index,
                flattened_change_index: change.flattened_change_index,
                activity: activity.map(|row| row.activity),
                activity_reason: activity.map(|row| row.reason.clone()),
                enable_control: activity.is_some_and(|row| row.enable_control),
                readout_key: STUDIO_COMPARE_SURFACE_JOIN_SITE
                    .readout_key_pattern
                    .replace("{key}", &change.key),
                compact_text: compact,
                accessible_text: accessible,
            });
        }
    }
    rows.sort_by_key(|row| row.flattened_change_index);
    let total = rows.len();
    let omitted = total.saturating_sub(input.max_rows);
    rows.truncate(input.max_rows);

    let sections = grouping
        .sections
        .iter()
        .filter(|section| !section.changes.is_empty())
        .map(|section| ComparisonProjectionSection {
            section_id: section.section_id.clone(),
            visual_title: section.visual_title.clone(),
            accessibility_caption: section.accessibility_caption.clone(),
            change_count: section.changes.len(),
            first_flattened_change_index: section
                .changes
                .first()
                .map(|row| row.flattened_change_index),
            last_flattened_change_index: section
                .changes
                .last()
                .map(|row| row.flattened_change_index),
        })
        .collect::<Vec<_>>();

    let mut routes = input.routes.to_vec();
    routes.sort_by_key(|row| row.slot);
    for pair in routes.windows(2) {
        if pair[0].slot == pair[1].slot {
            return Err(format!("Duplicate comparison route slot {}", pair[0].slot));
        }
    }
    for route in &routes {
        bounded_text("Route compact text", &route.compact_text)?;
        bounded_text("Route accessible text", &route.accessible_text)?;
    }
    if let Some(provenance) = input.provenance {
        bounded_text("Preset provenance compact text", &provenance.compact_text)?;
        bounded_text(
            "Preset provenance accessible text",
            &provenance.accessible_text,
        )?;
    }
    let selected = input
        .selected_key
        .map(|key| comparison_selection_state(key, &grouping))
        .transpose()?;
    let compact_status = if omitted == 0 {
        format!("{total} comparison changes")
    } else {
        format!(
            "{} of {total} comparison changes · {omitted} omitted",
            rows.len()
        )
    };
    let accessible_status = if total == 0 {
        "No comparison changes. Stable empty projection.".to_owned()
    } else if omitted == 0 {
        format!("{total} comparison changes in stable visible-section order.")
    } else {
        format!(
            "{} of {total} comparison changes are shown in stable visible-section order; {omitted} are omitted by the row bound.",
            rows.len()
        )
    };
    Ok(ForgeComparisonProjection {
        join_site: STUDIO_COMPARE_SURFACE_JOIN_SITE,
        sections,
        rows,
        total_change_count: total,
        emitted_row_count: total.saturating_sub(omitted),
        omitted_row_count: omitted,
        bounded_output: true,
        selected,
        routes,
        provenance: input.provenance.cloned(),
        compact_status,
        accessible_status,
    })
}

/// FW63/64 hard bound for the factory-vs-live-draft change adapter.
pub const FACTORY_DRAFT_COMPARISON_MAX_ROWS: usize = 64;

/// Type of one true patch difference in factory/draft comparison order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FactoryDraftChangeKind {
    Scalar,
    Route,
    RatePattern,
    PresetIdentity,
}
impl FactoryDraftChangeKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Scalar => "scalar",
            Self::Route => "route",
            Self::RatePattern => "rate pattern",
            Self::PresetIdentity => "preset identity",
        }
    }
}

/// One ordered true change. Scalar original/draft values are canonical
/// descriptor readouts; route values are compact topology summaries; structural
/// values are bounded exact JSON when they fit the presentation bound.
#[derive(Clone, Debug, PartialEq)]
pub struct FactoryDraftChange {
    pub kind: FactoryDraftChangeKind,
    pub key: String,
    pub original_value: String,
    pub draft_value: String,
    pub stable_order: usize,
    pub compact_text: String,
    pub accessible_text: String,
}

/// Ordered bounded result of comparing one known factory expansion with the
/// live edited draft that was originally loaded from that same expansion.
#[derive(Clone, Debug, PartialEq)]
pub struct FactoryDraftComparison {
    pub factory_name: String,
    pub rows: Vec<FactoryDraftChange>,
    pub total_change_count: usize,
    pub emitted_row_count: usize,
    pub omitted_row_count: usize,
    pub scalar_change_count: usize,
    pub route_change_count: usize,
    pub rate_pattern_change_count: usize,
    pub preset_identity_changed: bool,
    pub draft_modified: bool,
    pub bounded_output: bool,
    pub compact_status: String,
    pub accessible_status: String,
}

/// Typed failure for the FW63/64 adapter so callers can preserve the live
/// draft and choose an explicit fallback when the factory reference is absent
/// or is not the draft's loaded reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FactoryDraftComparisonError {
    UnknownFactory(String),
    FactoryReferenceMismatch(String),
    InvalidRowCap(String),
    Comparison(String),
}
impl std::fmt::Display for FactoryDraftComparisonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownFactory(message)
            | Self::FactoryReferenceMismatch(message)
            | Self::InvalidRowCap(message)
            | Self::Comparison(message) => f.write_str(message),
        }
    }
}
impl std::error::Error for FactoryDraftComparisonError {}

fn structural_value(value: Option<&serde_json::Value>) -> String {
    value.map_or("<absent>".to_owned(), |value| {
        let exact = value.to_string();
        if exact.chars().count() <= COMPARISON_PROJECTION_MAX_TEXT_SCALARS {
            exact
        } else {
            format!(
                "<bounded structural value · {} Unicode scalar values>",
                exact.chars().count()
            )
        }
    })
}

fn route_summary(route: Option<&serde_json::Value>) -> String {
    let Some(route) = route else {
        return "<absent>".to_owned();
    };
    let slot = route["slot"].as_u64().unwrap_or_default();
    let source = route["source"].as_str().unwrap_or("<unknown>");
    let via = route["via"].as_str().unwrap_or("");
    let dest = route["dest"].as_str().unwrap_or("<unknown>");
    let depth = route["depth"].as_f64().unwrap_or_default();
    if via.is_empty() {
        format!("slot {slot}: {source}→{dest} depth {depth:+.6}")
    } else {
        format!("slot {slot}: {source} via {via}→{dest} depth {depth:+.6}")
    }
}

/// Compare a known factory patch expansion against a live edited `Draft`.
/// This is the single FW63/64 Rust callable adapter for Studio. It uses the
/// canonical factory expansion, canonical descriptor table and canonical
/// `ScalarControl` readouts directly; no descriptor table or DSP behavior is
/// duplicated here. Ordering is stable: scalar descriptor order, route slots,
/// canonical rate-pattern key order, then preset identity. The row cap is hard
/// bounded and omissions are counted after ordering.
pub fn compare_factory_patch_to_draft(
    factory_name: &str,
    draft: &rizz_vm::forge::Draft,
    max_rows: usize,
) -> Result<FactoryDraftComparison, FactoryDraftComparisonError> {
    if factory_name.trim().is_empty() {
        return Err(FactoryDraftComparisonError::UnknownFactory(
            "Factory comparison requires a nonempty factory preset name".into(),
        ));
    }
    if max_rows == 0 || max_rows > FACTORY_DRAFT_COMPARISON_MAX_ROWS {
        return Err(FactoryDraftComparisonError::InvalidRowCap(format!(
            "Factory comparison max rows must be 1..={FACTORY_DRAFT_COMPARISON_MAX_ROWS}"
        )));
    }
    let factory = rizz_dsp::forge::presets::find(factory_name).ok_or_else(|| {
        FactoryDraftComparisonError::UnknownFactory(format!(
            "Unknown Forge factory preset: {factory_name}"
        ))
    })?;
    let factory_preset = rizz_vm::forge::Preset::from_factory(factory)
        .map_err(FactoryDraftComparisonError::Comparison)?;
    if draft.original() != &factory_preset.patch {
        return Err(FactoryDraftComparisonError::FactoryReferenceMismatch(
            format!(
                "Draft loaded reference is not the exact factory expansion for {factory_name}; live draft is unchanged"
            ),
        ));
    }

    let original = rizz_vm::forge::Draft::new(draft.target(), draft.original().clone())
        .map_err(FactoryDraftComparisonError::Comparison)?;
    let mut rows = Vec::new();
    macro_rules! push {
        ($kind:expr, $key:expr, $original_value:expr, $draft_value:expr) => {{
            let kind: FactoryDraftChangeKind = $kind;
            let key: String = $key;
            let original_value: String = $original_value;
            let draft_value: String = $draft_value;
            let compact = format!("{} · {} → {}", key, original_value, draft_value);
            let accessible = format!(
                "{} change {}. Original value: {}. Current draft value: {}.",
                kind.label(),
                key,
                original_value,
                draft_value
            );
            rows.push(FactoryDraftChange {
                kind,
                key,
                original_value,
                draft_value,
                stable_order: rows.len(),
                compact_text: compact,
                accessible_text: accessible,
            });
        }};
    }

    for descriptor in rizz_dsp::forge::params::DESCRIPTORS {
        let (Some(loaded), Some(current)) = (
            rizz_vm::forge::control::ScalarControl::bind(&original, descriptor.key),
            rizz_vm::forge::control::ScalarControl::bind(draft, descriptor.key),
        ) else {
            continue;
        };
        if loaded.value() != current.value() {
            push!(
                FactoryDraftChangeKind::Scalar,
                descriptor.key.to_owned(),
                loaded.readout(),
                current.readout()
            );
        }
    }
    let scalar_change_count = rows.len();

    let routes = |patch: &serde_json::Value| {
        patch["route"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row["slot"].as_u64().map(|slot| (slot, row.clone())))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let original_routes = routes(draft.original());
    let draft_routes = routes(draft.patch());
    let route_slots = original_routes
        .keys()
        .chain(draft_routes.keys())
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    let mut route_change_count = 0usize;
    for slot in route_slots {
        let before = original_routes.get(&slot);
        let after = draft_routes.get(&slot);
        if before != after {
            route_change_count += 1;
            push!(
                FactoryDraftChangeKind::Route,
                format!("matrix.{slot}"),
                route_summary(before),
                route_summary(after)
            );
        }
    }

    let mut rate_pattern_change_count = 0usize;
    for key in rizz_dsp::forge::params::RATE_PATTERNS {
        let before = draft.original()["set"].get(key);
        let after = draft.patch()["set"].get(key);
        if before != after {
            rate_pattern_change_count += 1;
            push!(
                FactoryDraftChangeKind::RatePattern,
                (*key).to_owned(),
                structural_value(before),
                structural_value(after)
            );
        }
    }

    let preset_identity_changed = draft.original().get("preset") != draft.patch().get("preset");
    if preset_identity_changed {
        push!(
            FactoryDraftChangeKind::PresetIdentity,
            "preset".to_owned(),
            structural_value(draft.original().get("preset")),
            structural_value(draft.patch().get("preset"))
        );
    }

    let mut canonical_compare = rizz_vm::forge::compare::DraftCompare::new();
    let canonical_view = canonical_compare
        .view(draft)
        .map_err(FactoryDraftComparisonError::Comparison)?;
    let total = rows.len();
    let omitted = total.saturating_sub(max_rows);
    rows.truncate(max_rows);
    let compact_status = if omitted == 0 {
        format!("{total} true factory/draft changes")
    } else {
        format!(
            "{} of {total} true factory/draft changes · {omitted} omitted",
            rows.len()
        )
    };
    let accessible_status = format!(
        "Factory comparison against {factory_name}: {} scalar, {} route, {} rate pattern differences; preset identity {}. {}",
        scalar_change_count,
        route_change_count,
        rate_pattern_change_count,
        if preset_identity_changed {
            "changed"
        } else {
            "unchanged"
        },
        if omitted == 0 {
            "All ordered changes are emitted.".to_owned()
        } else {
            format!(
                "{} ordered changes are emitted and {omitted} are omitted by the row bound.",
                rows.len()
            )
        }
    );
    Ok(FactoryDraftComparison {
        factory_name: factory_name.to_owned(),
        rows,
        total_change_count: total,
        emitted_row_count: total.saturating_sub(omitted),
        omitted_row_count: omitted,
        scalar_change_count,
        route_change_count,
        rate_pattern_change_count,
        preset_identity_changed,
        draft_modified: canonical_view.modified,
        bounded_output: true,
        compact_status,
        accessible_status,
    })
}

/// Authoritative Forge editor page targeted by a reveal action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForgeEditorPage {
    Sound,
    Matrix,
}
impl ForgeEditorPage {
    pub fn key(self) -> &'static str {
        match self {
            Self::Sound => "forge-tab-Sound",
            Self::Matrix => "forge-tab-Matrix",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Sound => "Sound",
            Self::Matrix => "Matrix",
        }
    }
}

/// One host-consumable reveal action for a selected changed control. It only
/// names authoritative page/focus/scroll identities; Studio retains actual
/// focus, scrolling, input routing and document mutation.
#[derive(Clone, Debug, PartialEq)]
pub struct ChangedControlReveal {
    pub navigation: ChangedControlNavigation,
    pub page: ForgeEditorPage,
    pub page_key: String,
    pub focus_key: String,
    pub scroll_key: String,
    pub matrix_slot: Option<u64>,
    pub matrix_row_key: Option<String>,
    pub control_section_title: Option<String>,
    pub baseline_selection: ComparisonSelectionState,
    pub baseline_selection_usable: bool,
    pub compact_text: String,
    pub accessible_text: String,
}

fn matrix_reveal_slot(key: &str) -> Result<Option<(u64, bool)>, String> {
    let Some(rest) = key.strip_prefix("matrix.") else {
        return Ok(None);
    };
    let mut parts = rest.split('.');
    let slot = parts
        .next()
        .and_then(|part| part.parse::<u64>().ok())
        .filter(|slot| (1..=16).contains(slot))
        .ok_or_else(|| format!("Unknown matrix comparison key: {key}"))?;
    match (parts.next(), parts.next()) {
        (None, None) => Ok(Some((slot, false))),
        (Some("depth"), None) => Ok(Some((slot, true))),
        _ => Err(format!("Unknown matrix comparison key: {key}")),
    }
}

/// Project deterministic changed-control navigation into the authoritative
/// Forge editor. Matrix scalar (`matrix.N.depth`) and structural row
/// (`matrix.N`) changes target the Matrix page and exact occupied-row keys;
/// ordinary canonical descriptors target the Sound page's exact deep-control
/// key. The returned baseline selection is resolved against the same grouping
/// so restoring compare leaves the same parameter ID usable instead of moving
/// or dropping it.
pub fn project_changed_control_reveal(
    grouping: &ComparisonChangeGrouping,
    current_key: Option<&str>,
    delta: isize,
) -> Result<Option<ChangedControlReveal>, String> {
    let Some(navigation) = navigate_changed_control(grouping, current_key, delta)? else {
        return Ok(None);
    };
    let key = navigation.key.as_str();
    let (page, focus_key, scroll_key, matrix_slot, matrix_row_key, section_title) =
        if let Some((slot, depth)) = matrix_reveal_slot(key)? {
            let row_key = format!("forge-matrix-row-{slot}");
            (
                ForgeEditorPage::Matrix,
                if depth {
                    format!("forge-matrix-{slot}-depth")
                } else {
                    format!("forge-matrix-{slot}-dest")
                },
                row_key.clone(),
                Some(slot),
                Some(row_key),
                Some("Matrix".to_owned()),
            )
        } else {
            let section = rizz_vm::forge::control::control_section(key).ok_or_else(|| {
                format!("Changed control {key} has no canonical editor reveal mapping")
            })?;
            (
                ForgeEditorPage::Sound,
                format!("forge-deep-{key}"),
                format!("forge-deep-{key}"),
                None,
                None,
                Some(section.title().to_owned()),
            )
        };
    let baseline_selection = comparison_selection_state(key, grouping)?;
    let baseline_selection_usable = baseline_selection.present_in_current_diff;
    let compact = format!(
        "reveal {} · {}{}",
        key,
        page.label(),
        matrix_slot.map_or(String::new(), |slot| format!(" row {slot}"))
    );
    let accessible = format!(
        "Reveal changed control {key} in the Forge {} page using focus key {focus_key} and scroll key {scroll_key}. Baseline selection {} usable after compare restore.",
        page.label(),
        if baseline_selection_usable {
            "remains"
        } else {
            "is not"
        }
    );
    Ok(Some(ChangedControlReveal {
        navigation,
        page,
        page_key: page.key().to_owned(),
        focus_key,
        scroll_key,
        matrix_slot,
        matrix_row_key,
        control_section_title: section_title,
        baseline_selection,
        baseline_selection_usable,
        compact_text: compact,
        accessible_text: accessible,
    }))
}

/// Sound identity participating in temporary A/B audition. These identities
/// remain distinct even when two of them happen to share the same display name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForgeAuditionSoundIdentity {
    AppliedReference,
    CurrentDraft,
    SavedPreset,
}
impl ForgeAuditionSoundIdentity {
    pub fn label(self) -> &'static str {
        match self {
            Self::AppliedReference => "applied reference",
            Self::CurrentDraft => "current draft",
            Self::SavedPreset => "saved preset",
        }
    }
}

/// Reference side that a held keyboard audition can temporarily inspect. The
/// current draft is always the return side and is never consumed or mutated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForgeAuditionBaseline {
    AppliedReference,
    SavedPreset,
}
impl ForgeAuditionBaseline {
    pub fn identity(self) -> ForgeAuditionSoundIdentity {
        match self {
            Self::AppliedReference => ForgeAuditionSoundIdentity::AppliedReference,
            Self::SavedPreset => ForgeAuditionSoundIdentity::SavedPreset,
        }
    }
    pub fn label(self) -> &'static str {
        self.identity().label()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AbPhase {
    Idle,
    Held(ForgeAuditionBaseline),
}

/// Deterministic reason a temporary audition ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForgeAuditionCancelReason {
    KeyRelease,
    Blur,
    ReplacedByNewAudition,
    DraftReplaced,
    AppliedReferenceReplaced,
    SavedPresetReplaced,
}
impl ForgeAuditionCancelReason {
    pub fn label(self) -> &'static str {
        match self {
            Self::KeyRelease => "key release",
            Self::Blur => "blur",
            Self::ReplacedByNewAudition => "replaced by new audition",
            Self::DraftReplaced => "draft replaced",
            Self::AppliedReferenceReplaced => "applied reference replaced",
            Self::SavedPresetReplaced => "saved preset replaced",
        }
    }
}

/// One deterministic state transition. Cancellation generations are monotone,
/// so stale key release/blur events cannot cancel a newer audition.
#[derive(Clone, Debug, PartialEq)]
pub struct ForgeAbAuditionTransition {
    pub generation: u64,
    pub active_identity: ForgeAuditionSoundIdentity,
    pub started_baseline: Option<ForgeAuditionBaseline>,
    pub canceled_baseline: Option<ForgeAuditionBaseline>,
    pub cancel_reason: Option<ForgeAuditionCancelReason>,
    pub returned_to_current_draft: bool,
    pub compact_text: String,
    pub accessible_text: String,
}

/// Keyboard reversible temporary A/B audition state. This is a control-state
/// model only: it does not render audio, mutate the draft, apply patches or
/// make an audition-quality claim. Studio owns key routing, blur detection,
/// render lifecycle and output stream.
#[derive(Clone, Debug, Default)]
pub struct ForgeAbAudition {
    phase: Option<AbPhase>,
    next_generation: u64,
    active_generation: u64,
}
impl ForgeAbAudition {
    pub fn new() -> Self {
        Self {
            phase: Some(AbPhase::Idle),
            next_generation: 1,
            active_generation: 0,
        }
    }

    pub fn active_identity(&self) -> ForgeAuditionSoundIdentity {
        match self.phase {
            Some(AbPhase::Held(baseline)) => baseline.identity(),
            _ => ForgeAuditionSoundIdentity::CurrentDraft,
        }
    }

    pub fn held_baseline(&self) -> Option<ForgeAuditionBaseline> {
        match self.phase {
            Some(AbPhase::Held(baseline)) => Some(baseline),
            _ => None,
        }
    }

    fn transition(
        &self,
        generation: u64,
        started: Option<ForgeAuditionBaseline>,
        canceled: Option<ForgeAuditionBaseline>,
        reason: Option<ForgeAuditionCancelReason>,
    ) -> ForgeAbAuditionTransition {
        let active = self.active_identity();
        let compact = if let Some(baseline) = started {
            format!("audition {} · generation {generation}", baseline.label())
        } else if canceled.is_some() {
            format!(
                "return to current draft · {} · generation {generation}",
                reason.map_or("cancelled", ForgeAuditionCancelReason::label)
            )
        } else {
            "current draft".to_owned()
        };
        let accessible = if let Some(baseline) = started {
            let replaced = if canceled.is_some() {
                format!(
                    " The previous {} audition was cancelled first because it was replaced.",
                    canceled.map_or("previous", ForgeAuditionBaseline::label)
                )
            } else {
                String::new()
            };
            format!(
                "Temporary keyboard audition is inspecting the {0}. The current draft remains the return state and is unchanged.{replaced}",
                baseline.label()
            )
        } else if canceled.is_some() {
            format!(
                "Temporary keyboard audition cancelled by {}. Returned to the current draft; the draft, applied reference and saved preset remain distinct.",
                reason.map_or("cancellation", ForgeAuditionCancelReason::label)
            )
        } else {
            "No temporary audition is active; the current draft is the subject.".to_owned()
        };
        let _ = active;
        ForgeAbAuditionTransition {
            generation,
            active_identity: active,
            started_baseline: started,
            canceled_baseline: canceled,
            cancel_reason: reason,
            returned_to_current_draft: canceled.is_some(),
            compact_text: compact,
            accessible_text: accessible,
        }
    }

    /// Start a held temporary audition. If another audition is already held,
    /// the old one is cancelled first in the same deterministic call and the
    /// vector contains cancellation then replacement start.
    pub fn press(
        &mut self,
        baseline: ForgeAuditionBaseline,
        key_id: &str,
    ) -> Result<Vec<ForgeAbAuditionTransition>, String> {
        if key_id.trim().is_empty() {
            return Err("A/B audition key identity must be nonempty".into());
        }
        let mut out = Vec::new();
        if let Some(AbPhase::Held(old)) = self.phase {
            let generation = self.active_generation;
            self.phase = Some(AbPhase::Idle);
            out.push(self.transition(
                generation,
                None,
                Some(old),
                Some(ForgeAuditionCancelReason::ReplacedByNewAudition),
            ));
        }
        let generation = self.next_generation;
        self.next_generation = self.next_generation.wrapping_add(1).max(1);
        self.active_generation = generation;
        self.phase = Some(AbPhase::Held(baseline));
        out.push(self.transition(generation, Some(baseline), None, None));
        Ok(out)
    }

    fn cancel(&mut self, reason: ForgeAuditionCancelReason) -> Option<ForgeAbAuditionTransition> {
        let Some(AbPhase::Held(baseline)) = self.phase else {
            return None;
        };
        let generation = self.active_generation;
        self.phase = Some(AbPhase::Idle);
        Some(self.transition(generation, None, Some(baseline), Some(reason)))
    }

    /// Release cancels only the active generation. `key_id` is part of host
    /// key routing; the model requires it to be nonempty but does not compare
    /// it to the original press because replacement/blur may occur first.
    pub fn release(&mut self, key_id: &str) -> Result<Option<ForgeAbAuditionTransition>, String> {
        if key_id.trim().is_empty() {
            return Err("A/B audition key identity must be nonempty".into());
        }
        Ok(self.cancel(ForgeAuditionCancelReason::KeyRelease))
    }

    pub fn blur(&mut self) -> Option<ForgeAbAuditionTransition> {
        self.cancel(ForgeAuditionCancelReason::Blur)
    }

    pub fn draft_replaced(&mut self) -> Option<ForgeAbAuditionTransition> {
        self.cancel(ForgeAuditionCancelReason::DraftReplaced)
    }

    pub fn applied_reference_replaced(&mut self) -> Option<ForgeAbAuditionTransition> {
        self.cancel(ForgeAuditionCancelReason::AppliedReferenceReplaced)
    }

    pub fn saved_preset_replaced(&mut self) -> Option<ForgeAbAuditionTransition> {
        self.cancel(ForgeAuditionCancelReason::SavedPresetReplaced)
    }
}

/// Coordinated lock/activity explanation for per-control restore. Rune's
/// cohesive voice contract makes inactive lanes inspectable but inert across
/// every input modality. Studio's mixer automation track lock is a separate
/// automation editing surface; there is no canonical per-control Forge
/// automation lock in the pinned implementation, so this helper reports that
/// absence instead of inventing a block.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlRestoreLockExplanation {
    pub key: String,
    pub voice_lane: bool,
    pub voice_lane_active: bool,
    pub voice_activity_text: Option<String>,
    pub editor_writable: bool,
    pub automation_track_locked: bool,
    pub automation_lock_supported: bool,
    pub can_restore: bool,
    pub compact_text: String,
    pub accessible_text: String,
}

fn voice_lane_state(
    draft: &rizz_vm::forge::Draft,
    key: &str,
) -> Result<Option<(bool, String)>, String> {
    const WIDTH: f32 = 600.;
    let height = rizz_vm::forge::voice::voice_section_required_height(WIDTH).unwrap_or(220.);
    let view = rizz_vm::forge::voice::voice_section_view(draft, WIDTH, height)?;
    for lane in [
        (&view.mode.key, view.mode.enabled, &view.mode.activity_text),
        (
            &view.polyphony.key,
            view.polyphony.enabled,
            &view.polyphony.activity_text,
        ),
        (
            &view.routing.key,
            view.routing.enabled,
            &view.routing.activity_text,
        ),
        (
            &view.glide_time.key,
            view.glide_time.enabled,
            &view.glide_time.activity_text,
        ),
        (
            &view.glide_trigger.key,
            view.glide_trigger.enabled,
            &view.glide_trigger.activity_text,
        ),
        (
            &view.glide_type.key,
            view.glide_type.enabled,
            &view.glide_type.activity_text,
        ),
    ] {
        if lane.0 == key {
            return Ok(Some((lane.1, lane.2.clone())));
        }
    }
    Ok(None)
}

/// Explain whether a host UI may offer restore for one control. This does not
/// mutate the draft. `automation_track_locked` is surfaced as coordination
/// context only: pinned Rune uses it for mixer automation editing, not as a
/// canonical per-control Forge patch lock.
pub fn explain_control_restore_lock(
    draft: &rizz_vm::forge::Draft,
    key: &str,
    editor_writable: bool,
    automation_track_locked: bool,
) -> Result<ControlRestoreLockExplanation, String> {
    if rizz_dsp::forge::params::V1::get(key).is_none() {
        return Err(format!("Unknown Forge control for restore: {key}"));
    }
    let voice = voice_lane_state(draft, key)?;
    let voice_lane = voice.is_some();
    let voice_active = voice.as_ref().is_none_or(|(enabled, _)| *enabled);
    let voice_text = voice.and_then(|(_, text)| (!text.is_empty()).then_some(text));
    let can_restore = editor_writable && voice_active;
    let compact = if can_restore {
        format!("restore {key} available")
    } else if !voice_active {
        format!("restore {key} inactive voice lane")
    } else {
        format!("restore {key} locked")
    };
    let mut accessible = if can_restore {
        format!("Per-control restore for {key} is available.")
    } else if !voice_active {
        format!(
            "Per-control restore for {key} is unavailable because the cohesive voice lane is inactive. Rune keeps inactive lanes keyboard-reachable for inspection but does not mutate latent patch state through any input path."
        )
    } else {
        format!(
            "Per-control restore for {key} is unavailable because the Forge draft is busy or its source changed."
        )
    };
    if let Some(text) = &voice_text {
        accessible.push_str(" Voice activity: ");
        accessible.push_str(text);
        accessible.push('.');
    }
    if automation_track_locked {
        accessible.push_str(" The track automation lock is visible in Rune as 'Unlock the track to edit mixer automation'; pinned Studio has no canonical per-control Forge automation lock, so it is explanatory context rather than a hidden restore block.");
    }
    Ok(ControlRestoreLockExplanation {
        key: key.to_owned(),
        voice_lane,
        voice_lane_active: voice_active,
        voice_activity_text: voice_text,
        editor_writable,
        automation_track_locked,
        automation_lock_supported: false,
        can_restore,
        compact_text: compact,
        accessible_text: accessible,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub enum ControlRestoreError {
    UnknownControl(String),
    InactiveVoiceLane(String),
    InvalidOriginalValue(String),
    Draft(String),
}
impl std::fmt::Display for ControlRestoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownControl(x)
            | Self::InactiveVoiceLane(x)
            | Self::InvalidOriginalValue(x)
            | Self::Draft(x) => f.write_str(x),
        }
    }
}
impl std::error::Error for ControlRestoreError {}

/// Result of one semantic per-control restore. `representation_residue` is
/// true when the semantic value matches the original but the patch wire
/// representation may still differ because canonical `Draft` exposes no
/// per-key omission-removal operation. This is disclosed rather than hidden.
#[derive(Clone, Debug, PartialEq)]
pub struct PerControlRestore {
    pub key: String,
    pub before_value: serde_json::Value,
    pub restored_value: serde_json::Value,
    pub changed: bool,
    pub edit_revision_before: u64,
    pub edit_revision_after: u64,
    pub original_value_matches: bool,
    pub representation_residue: bool,
    pub compact_text: String,
    pub accessible_text: String,
}

/// Restore one canonical descriptor control from the draft's original patch.
/// Only descriptor-known values are used: the original value is resolved
/// through canonical `Draft::value` (including canonical defaults and matrix
/// depth fallback), then committed through validating `Draft::set`. Unknown
/// keys fail closed, inactive cohesive voice lanes fail without mutation, and
/// an already-restored value is a no-op that does not bump edit revision.
pub fn restore_original_control(
    draft: &mut rizz_vm::forge::Draft,
    key: &str,
) -> Result<PerControlRestore, ControlRestoreError> {
    if rizz_dsp::forge::params::V1::get(key).is_none() {
        return Err(ControlRestoreError::UnknownControl(format!(
            "Unknown Forge control for restore: {key}"
        )));
    }
    if let Some((false, text)) = voice_lane_state(draft, key).map_err(ControlRestoreError::Draft)? {
        return Err(ControlRestoreError::InactiveVoiceLane(format!(
            "Cannot restore inactive voice lane {key}: {text}"
        )));
    }
    let before_revision = draft.edit_revision();
    let before = draft.value(key).ok_or_else(|| {
        ControlRestoreError::UnknownControl(format!("Unknown Forge control for restore: {key}"))
    })?;
    let original_probe = rizz_vm::forge::Draft::new(draft.target(), draft.original().clone())
        .map_err(ControlRestoreError::Draft)?;
    let restored = original_probe.value(key).ok_or_else(|| {
        ControlRestoreError::InvalidOriginalValue(format!(
            "Original patch has no descriptor-valid value for {key}"
        ))
    })?;
    let changed = before != restored;
    if changed {
        draft
            .set(key, restored.clone())
            .map_err(ControlRestoreError::Draft)?;
    }
    let after_matches = draft.value(key) == Some(restored.clone());
    if !after_matches {
        return Err(ControlRestoreError::InvalidOriginalValue(format!(
            "Restore for {key} did not produce the descriptor-valid original value"
        )));
    }
    let original_wire = draft.original()["set"].get(key);
    let current_wire = draft.patch()["set"].get(key);
    let representation_residue = current_wire != original_wire;
    let compact = if changed {
        format!("restore {key} · original")
    } else {
        format!("restore {key} · already original")
    };
    let accessible = if changed {
        format!(
            "Restored {key} in the current draft to its descriptor-valid original value. Other edits remain untouched."
        )
    } else {
        format!("{key} already matches its original value; restore changed nothing.")
    };
    Ok(PerControlRestore {
        key: key.to_owned(),
        before_value: before,
        restored_value: restored,
        changed,
        edit_revision_before: before_revision,
        edit_revision_after: draft.edit_revision(),
        original_value_matches: after_matches,
        representation_residue,
        compact_text: compact,
        accessible_text: accessible,
    })
}

/// Verification mirror for the seven append-only scalar VST3 IDs documented
/// for Forge plugin PR #6. Canonical control conversion/order still comes from
/// `rizz-vm`; this table only mirrors stable host IDs so Studio/Plugin drift is
/// visible in tests instead of being silently re-derived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostedScalarIdentity {
    pub key: &'static str,
    pub rotary_host_index: usize,
    pub vst3_param_id: u32,
    pub studio_control_key: &'static str,
    pub param_block_key: &'static str,
}

pub const HOSTED_SCALAR_IDENTITIES: [HostedScalarIdentity; 7] = [
    HostedScalarIdentity {
        key: "filter1.cutoff",
        rotary_host_index: 0,
        vst3_param_id: 0x4647_0001,
        studio_control_key: "forge-deep-filter1.cutoff",
        param_block_key: "forge.filter1.cutoff",
    },
    HostedScalarIdentity {
        key: "filter2.cutoff",
        rotary_host_index: 1,
        vst3_param_id: 0x4647_0002,
        studio_control_key: "forge-deep-filter2.cutoff",
        param_block_key: "forge.filter2.cutoff",
    },
    HostedScalarIdentity {
        key: "osc1.pos",
        rotary_host_index: 2,
        vst3_param_id: 0x4647_0003,
        studio_control_key: "forge-deep-osc1.pos",
        param_block_key: "forge.osc1.pos",
    },
    HostedScalarIdentity {
        key: "osc2.pos",
        rotary_host_index: 3,
        vst3_param_id: 0x4647_0004,
        studio_control_key: "forge-deep-osc2.pos",
        param_block_key: "forge.osc2.pos",
    },
    HostedScalarIdentity {
        key: "osc1.level",
        rotary_host_index: 4,
        vst3_param_id: 0x4647_0005,
        studio_control_key: "forge-deep-osc1.level",
        param_block_key: "forge.osc1.level",
    },
    HostedScalarIdentity {
        key: "osc2.level",
        rotary_host_index: 5,
        vst3_param_id: 0x4647_0006,
        studio_control_key: "forge-deep-osc2.level",
        param_block_key: "forge.osc2.level",
    },
    HostedScalarIdentity {
        key: "glide.time",
        rotary_host_index: 6,
        vst3_param_id: 0x4647_0007,
        studio_control_key: "forge-deep-glide.time",
        param_block_key: "forge.glide.time",
    },
];

/// Resolve one shared scalar identity and verify it is still present at the
/// same index in canonical `ROTARY_HOST_BACKED_KEYS`. This catches drift in
/// the shared key set without duplicating descriptors or conversion law.
pub fn hosted_scalar_identity(key: &str) -> Result<HostedScalarIdentity, String> {
    let identity = HOSTED_SCALAR_IDENTITIES
        .iter()
        .copied()
        .find(|row| row.key == key)
        .ok_or_else(|| format!("No host-backed Forge scalar identity: {key}"))?;
    let canonical = rizz_vm::forge::control::ROTARY_HOST_BACKED_KEYS
        .get(identity.rotary_host_index)
        .copied()
        .ok_or("Canonical host-backed rotary key set is truncated")?;
    if canonical != key {
        return Err(format!(
            "Host-backed scalar identity drift: {key} expects canonical index {}, found {canonical}",
            identity.rotary_host_index
        ));
    }
    if rizz_dsp::forge::params::V1::get(key).is_none() {
        return Err(format!(
            "Host-backed scalar identity lacks canonical descriptor: {key}"
        ));
    }
    Ok(identity)
}

/// Runtime value identity for one edited host-backed scalar. Normalized and
/// physical values are both read through canonical `ScalarControl`/`Draft`;
/// the host ID and Studio key are stable identities, not conversion inputs.
#[derive(Clone, Debug, PartialEq)]
pub struct HostedScalarValueIdentity {
    pub identity: HostedScalarIdentity,
    pub normalized: f64,
    pub physical: f64,
    pub readout: String,
    pub accessibility_label: String,
}

pub fn hosted_scalar_value_identity(
    draft: &rizz_vm::forge::Draft,
    key: &str,
) -> Result<HostedScalarValueIdentity, String> {
    let identity = hosted_scalar_identity(key)?;
    let control = rizz_vm::forge::control::ScalarControl::bind(draft, key)
        .ok_or_else(|| format!("Cannot bind canonical scalar control: {key}"))?;
    Ok(HostedScalarValueIdentity {
        identity,
        normalized: control.normalized(),
        physical: control
            .plain()
            .ok_or_else(|| format!("Host-backed scalar has no physical conversion: {key}"))?,
        readout: control.readout(),
        accessibility_label: control.accessibility_fallback_label(),
    })
}

/// Stable Forge source identity for user patches. `Target.revision` is a
/// document-generation guard, not source identity, so it is deliberately
/// excluded; canonical TrackId/DeviceId are stable across save/load.
pub fn forge_stable_source_identity(target: &rizz_vm::forge::Target) -> String {
    format!("track/{}/device/{}", target.track, target.slot)
}

/// Identity result used when two user-visible preset names are ambiguous.
/// Display names remain presentation metadata; stable source identity decides
/// which instrument instance/draft is being compared.
#[derive(Clone, Debug, PartialEq)]
pub struct AmbiguousUserNameIdentityComparison {
    pub display_name: String,
    pub left_source_identity: String,
    pub right_source_identity: String,
    pub display_names_ambiguous: bool,
    pub stable_sources_distinct: bool,
    pub comparison_identity_key: String,
    pub compact_text: String,
    pub accessible_text: String,
}

pub fn compare_ambiguous_user_names_by_source(
    display_name: &str,
    left_target: &rizz_vm::forge::Target,
    right_target: &rizz_vm::forge::Target,
) -> Result<AmbiguousUserNameIdentityComparison, String> {
    if display_name.trim().is_empty() {
        return Err("Ambiguous user preset display name must be nonempty".into());
    }
    let left = forge_stable_source_identity(left_target);
    let right = forge_stable_source_identity(right_target);
    let distinct = left != right;
    let key = format!("{display_name}::{left}::{right}");
    Ok(AmbiguousUserNameIdentityComparison {
        display_name: display_name.to_owned(),
        left_source_identity: left.clone(),
        right_source_identity: right.clone(),
        display_names_ambiguous: true,
        stable_sources_distinct: distinct,
        comparison_identity_key: key,
        compact_text: if distinct {
            format!("ambiguous {display_name} · compare by stable source")
        } else {
            format!("ambiguous {display_name} · same stable source")
        },
        accessible_text: if distinct {
            format!(
                "Both user-visible names are {display_name}. Compare them by stable source identity: left {left}, right {right}. Display name alone is not identity."
            )
        } else {
            format!(
                "Both user-visible names are {display_name}, but both rows resolve to the same stable source {left}; they are not distinct comparison sources."
            )
        },
    })
}
