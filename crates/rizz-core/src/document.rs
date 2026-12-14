//! Document model, Phase 1 subset (SPEC §3.2, §2.1, R-DOC-01).
//!
//! # Immutability (R-DOC-01)
//!
//! The document is an immutable tree of `Arc`s. There are **no public
//! mutable accessors**: values are built with validating constructors and
//! changed with builder-style `with_*` methods that consume `self` and return
//! a new value. Unchanged subtrees keep their `Arc`s, so snapshots for undo
//! are cheap (structural sharing, §3.4). Inside `rizz-core`, the edit module
//! (T-17) may use `Arc::make_mut` on the crate-visible fields.
//!
//! # Validation
//!
//! Constructors enforce the per-value invariants of §3.2 (e.g. clip
//! `length > 0`, `fade_in + fade_out <= length`). Deserialized documents
//! bypass constructors, so whole-document invariants (unique IDs, media
//! references, source ranges) are checked by [`crate::validate::validate`].
//!
//! # Serde
//!
//! Types derive `serde` with RizzDAW-internal field names. The on-disk
//! `.rizz` JSON mapping (§5.2, e.g. `start` → `start_ticks`) is owned by
//! T-12 (`rizz-persist`).

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::ids::{ClipId, DeviceId, MediaId, PluginInstanceId, ProjectId, TrackId};
use crate::time::{Samples, TempoBpm, Ticks};

/// Errors from document constructors and `with_*` methods.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum DocError {
    /// Clip length must be > 0 (§3.2).
    #[error("clip length must be greater than zero (got {0} ticks)")]
    InvalidLength(i64),
    /// Fades must be >= 0 and `fade_in + fade_out <= length` (§3.2).
    #[error("fades ({fade_in} + {fade_out} ticks) do not fit the clip length {length}")]
    InvalidFades {
        /// Fade-in length in ticks.
        fade_in: i64,
        /// Fade-out length in ticks.
        fade_out: i64,
        /// Clip length in ticks.
        length: i64,
    },
    /// `source_offset` must be >= 0 (§3.2).
    #[error("source offset must be >= 0 (got {0})")]
    NegativeSourceOffset(i64),
    /// A gain/volume outside its allowed dB range, or NaN.
    #[error("{what} {value} dB is outside [-inf, {max}]")]
    GainOutOfRange {
        /// Which value.
        what: &'static str,
        /// Rejected value.
        value: f32,
        /// Maximum allowed dB.
        max: f32,
    },
    /// Pan outside `[-1, 1]` or NaN.
    #[error("pan {0} is outside [-1, 1]")]
    PanOutOfRange(f32),
    /// Clip start must be >= 0.
    #[error("clip start must be >= 0 (got {0} ticks)")]
    NegativeStart(i64),
    /// Loop range must satisfy `0 <= start < end`.
    #[error("loop range [{0}, {1}) is invalid")]
    InvalidLoop(i64, i64),
    /// A BLAKE3 hex string that is not 64 lowercase hex digits.
    #[error("invalid BLAKE3 hex digest {0:?}")]
    InvalidHash(String),
    /// Media with zero channels or zero sample rate.
    #[error("media must have at least one channel and a non-zero rate")]
    InvalidMedia,
    /// A colour string that is not `#RRGGBB`.
    #[error("invalid colour {0:?}; expected #RRGGBB")]
    InvalidColor(String),
}

// ---------------------------------------------------------------------------
// Small value types
// ---------------------------------------------------------------------------

/// A gain/level in decibels; `-inf` dB means silence (linear 0).
///
/// Serializes as a JSON number when finite and as the string `"-inf"` for
/// negative infinity (JSON has no infinity literal). NaN and `+inf` are
/// rejected on deserialization.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Db(f32);

impl Db {
    /// 0 dB (unity).
    pub const UNITY: Self = Self(0.0);
    /// `-inf` dB (silence).
    pub const NEG_INF: Self = Self(f32::NEG_INFINITY);

    /// Wraps a dB value, rejecting NaN and `+inf`.
    #[must_use]
    pub fn new(db: f32) -> Option<Self> {
        (!db.is_nan() && db != f32::INFINITY).then_some(Self(db))
    }

    /// The value in dB (may be `-inf`).
    #[must_use]
    pub const fn get(self) -> f32 {
        self.0
    }

    /// Linear amplitude `10^(dB/20)`; `-inf` dB → 0.0 (R-ENG-02).
    #[must_use]
    pub fn to_linear(self) -> f32 {
        if self.0 == f32::NEG_INFINITY {
            0.0
        } else {
            10f32.powf(self.0 / 20.0)
        }
    }

    fn check_max(self, what: &'static str, max: f32) -> Result<Self, DocError> {
        if self.0 <= max {
            Ok(self)
        } else {
            Err(DocError::GainOutOfRange {
                what,
                value: self.0,
                max,
            })
        }
    }
}

impl Default for Db {
    fn default() -> Self {
        Self::UNITY
    }
}

impl Serialize for Db {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.0 == f32::NEG_INFINITY {
            s.serialize_str("-inf")
        } else {
            s.serialize_f32(self.0)
        }
    }
}

impl<'de> Deserialize<'de> for Db {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Num(f32),
            Str(String),
        }
        match Repr::deserialize(d)? {
            Repr::Num(v) => Db::new(v).ok_or_else(|| serde::de::Error::custom("invalid dB value")),
            Repr::Str(s) if s == "-inf" => Ok(Db::NEG_INF),
            Repr::Str(s) => Err(serde::de::Error::custom(format!("invalid dB value {s:?}"))),
        }
    }
}

/// Maximum track/master volume in dB (§3.2).
pub const MAX_VOLUME_DB: f32 = 6.0;
/// Maximum clip gain in dB (§3.2).
pub const MAX_CLIP_GAIN_DB: f32 = 24.0;

/// An sRGB colour, serialized as `"#RRGGBB"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
}

impl Rgb {
    /// Creates a colour.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

impl FromStr for Rgb {
    type Err = DocError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let bad = || DocError::InvalidColor(s.to_owned());
        let hex = s.strip_prefix('#').ok_or_else(bad)?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad());
        }
        let p = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| bad());
        Ok(Self::new(p(0)?, p(2)?, p(4)?))
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// A BLAKE3 digest as 64 lowercase hex characters (`content_hash`, §3.2).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Blake3Hex(String);

impl Blake3Hex {
    /// Validates a digest string (64 hex digits; uppercase is normalized).
    ///
    /// # Errors
    /// [`DocError::InvalidHash`] for anything else.
    pub fn new(hex: impl Into<String>) -> Result<Self, DocError> {
        let hex: String = hex.into();
        if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            Ok(Self(hex.to_ascii_lowercase()))
        } else {
            Err(DocError::InvalidHash(hex))
        }
    }

    /// The digest as lowercase hex.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Blake3Hex {
    type Error = DocError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<Blake3Hex> for String {
    fn from(value: Blake3Hex) -> Self {
        value.0
    }
}

/// An immutable, cheaply clonable byte blob (plugin state, §3.2).
/// Persisted as base64 by T-12.
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Blob(Arc<[u8]>);

impl Blob {
    /// Wraps bytes.
    #[must_use]
    pub fn new(bytes: impl Into<Arc<[u8]>>) -> Self {
        Self(bytes.into())
    }

    /// The bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for Blob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Blob({} bytes)", self.0.len())
    }
}

/// Opaque persisted data this build does not interpret (R-FILE-04, CR-002).
///
/// Empty by default. Clones share the text, so edits, clipboard copies and
/// undo snapshots carry the data with the entity even when its ID changes.
/// `rizz-persist` owns the JSON representation and validation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Passthrough(Option<Arc<str>>);

impl Passthrough {
    /// Wraps canonical JSON object text without parsing it. An empty object
    /// is equivalent to the default value.
    #[must_use]
    pub fn from_json(json: impl Into<Arc<str>>) -> Self {
        let json = json.into();
        Self((json.as_ref() != "{}").then_some(json))
    }

    /// The stored text, if any.
    #[must_use]
    pub fn as_json(&self) -> Option<&str> {
        self.0.as_deref()
    }

    /// Whether this node has no passthrough data.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }
}

macro_rules! passthrough_accessors {
    () => {
        /// Opaque persisted data attached to this node (R-FILE-04).
        #[must_use]
        pub fn passthrough(&self) -> &Passthrough {
            &self.passthrough
        }

        /// Returns a copy with this node's opaque persisted data replaced.
        #[must_use]
        pub fn with_passthrough(mut self, passthrough: Passthrough) -> Self {
            self.passthrough = passthrough;
            self
        }
    };
}

/// Fade curve (§3.2, R-ENG-02).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FadeShape {
    /// `g(x) = x`.
    Linear,
    /// `g(x) = sin(x·π/2)` in, `cos(x·π/2)` out.
    #[default]
    EqualPower,
}

/// Persisted parameter values of a device: stable key (§3.3) → plain value.
///
/// Enumerated parameters store the choice index (see
/// [`crate::params::ParamDesc::choices`]). Keys not known to the device are
/// preserved untouched (forward compatibility).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ParamValues(BTreeMap<String, f32>);

impl ParamValues {
    /// Empty set (the device uses its descriptor defaults).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a copy with `key` set to `value`.
    #[must_use]
    pub fn with(mut self, key: impl Into<String>, value: f32) -> Self {
        self.0.insert(key.into(), value);
        self
    }

    /// Returns a copy without `key`.
    #[must_use]
    pub fn without(mut self, key: &str) -> Self {
        self.0.remove(key);
        self
    }

    /// Value of `key`, if set.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<f32> {
        self.0.get(key).copied()
    }

    /// Iterates in key order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, f32)> {
        self.0.iter().map(|(k, v)| (k.as_str(), *v))
    }

    /// Number of stored values.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether no values are stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl FromIterator<(String, f32)> for ParamValues {
    fn from_iter<T: IntoIterator<Item = (String, f32)>>(iter: T) -> Self {
        Self(iter.into_iter().collect())
    }
}

// ---------------------------------------------------------------------------
// Devices
// ---------------------------------------------------------------------------

/// Built-in device types (§3.2, R-DSP).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuiltinKind {
    /// Gain and pan.
    GainPan,
    /// Filter.
    Filter,
    /// Compressor.
    Compressor,
    /// Eight-band parametric equalizer.
    Equalizer,
    /// Algorithmic space.
    Reverb,
    /// Stereo echo.
    Delay,
    /// Modulated ensemble.
    Chorus,
    /// Modulated comb filter.
    Flanger,
    /// Swept phase cancellation.
    Phaser,
    /// Harmonic coloration.
    Saturation,
    /// Waveshaping.
    Distortion,
    /// Three-band dynamics.
    Multiband,
    /// Noise gate.
    Gate,
    /// Sibilance control.
    DeEsser,
    /// Lookahead peak limiting.
    Limiter,
    /// Stereo image control.
    Imager,
    /// Three-band upward and downward compression.
    Squash,
    /// Oversampled waveshaping.
    Shaper,
    /// Bit-depth and sample-rate reduction.
    Crush,
    /// Transport and envelope driven filter.
    AutoFilter,
    /// Beat-synchronous gain shaping.
    Pump,
    /// Single-sideband frequency shifting and ring modulation.
    FreqShift,
    /// Attack and sustain shaping.
    Transient,
    /// Vowel resonator bank.
    Formant,
}

impl BuiltinKind {
    /// All wire identities in menu order, including reserved CR-016 kinds.
    /// Hosts filter by processor availability before offering an insert.
    pub const ALL: [Self; 24] = [
        Self::GainPan,
        Self::Filter,
        Self::Compressor,
        Self::Equalizer,
        Self::Reverb,
        Self::Delay,
        Self::Chorus,
        Self::Flanger,
        Self::Phaser,
        Self::Saturation,
        Self::Distortion,
        Self::Multiband,
        Self::Gate,
        Self::DeEsser,
        Self::Limiter,
        Self::Imager,
        Self::Squash,
        Self::Shaper,
        Self::Crush,
        Self::AutoFilter,
        Self::Pump,
        Self::FreqShift,
        Self::Transient,
        Self::Formant,
    ];

    /// Human-readable picker label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::GainPan => "Gain/Pan",
            Self::Filter => "Filter",
            Self::Compressor => "Compressor",
            Self::Equalizer => "Equalizer",
            Self::Reverb => "Reverb",
            Self::Delay => "Delay",
            Self::Chorus => "Chorus",
            Self::Flanger => "Flanger",
            Self::Phaser => "Phaser",
            Self::Saturation => "Saturation",
            Self::Distortion => "Distortion",
            Self::Multiband => "Multiband",
            Self::Gate => "Noise Gate",
            Self::DeEsser => "De-Esser",
            Self::Limiter => "Limiter",
            Self::Imager => "Stereo Imager",
            Self::Squash => "Squash",
            Self::Shaper => "Shaper",
            Self::Crush => "Crush",
            Self::AutoFilter => "Auto Filter",
            Self::Pump => "Pump",
            Self::FreqShift => "Frequency Shifter",
            Self::Transient => "Transient",
            Self::Formant => "Formant",
        }
    }

    /// Resolve a palette name or stable identifier.
    pub fn from_label(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| {
            k.label().eq_ignore_ascii_case(name)
                || k.type_str() == name
                || k.type_str().strip_prefix("builtin.") == Some(name)
        })
    }

    /// Persisted device type string (§5.2).
    #[must_use]
    pub const fn type_str(self) -> &'static str {
        match self {
            Self::GainPan => "builtin.gain_pan",
            Self::Filter => "builtin.filter",
            Self::Compressor => "builtin.compressor",
            Self::Equalizer => "builtin.equalizer",
            Self::Reverb => "builtin.reverb",
            Self::Delay => "builtin.delay",
            Self::Chorus => "builtin.chorus",
            Self::Flanger => "builtin.flanger",
            Self::Phaser => "builtin.phaser",
            Self::Saturation => "builtin.saturation",
            Self::Distortion => "builtin.distortion",
            Self::Multiband => "builtin.multiband",
            Self::Gate => "builtin.gate",
            Self::DeEsser => "builtin.de_esser",
            Self::Limiter => "builtin.limiter",
            Self::Imager => "builtin.imager",
            Self::Squash => "builtin.squash",
            Self::Shaper => "builtin.shaper",
            Self::Crush => "builtin.crush",
            Self::AutoFilter => "builtin.auto_filter",
            Self::Pump => "builtin.pump",
            Self::FreqShift => "builtin.freq_shift",
            Self::Transient => "builtin.transient",
            Self::Formant => "builtin.formant",
        }
    }

    /// Inverse of [`Self::type_str`].
    #[must_use]
    pub fn from_type_str(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.type_str() == s)
    }
}

/// What a device slot contains (§3.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    /// A built-in processor.
    Builtin(BuiltinKind),
    /// A hosted CLAP plugin (§3.6, R-PLUG-04).
    Clap {
        /// The plugin's CLAP id (e.g. `com.example.gain`).
        plugin_id: String,
        /// Display name at insert time; shown for a missing plugin (refinement, §5.2 `plugin_name`).
        plugin_name: String,
        /// Instance identity.
        instance: PluginInstanceId,
        /// Saved plugin state; preserved untouched if the plugin is missing.
        state: Option<Blob>,
    },
}

/// One slot in a device chain (§3.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceSlot {
    pub(crate) id: DeviceId,
    pub(crate) enabled: bool,
    pub(crate) kind: DeviceKind,
    pub(crate) params: ParamValues,
    #[serde(default, skip_serializing_if = "Passthrough::is_empty")]
    passthrough: Passthrough,
}

impl DeviceSlot {
    passthrough_accessors!();

    /// Creates an enabled slot with no stored parameter values (defaults apply).
    #[must_use]
    pub fn new(id: DeviceId, kind: DeviceKind) -> Self {
        Self {
            id,
            enabled: true,
            kind,
            params: ParamValues::new(),
            passthrough: Passthrough::default(),
        }
    }

    /// Device id.
    #[must_use]
    pub fn id(&self) -> DeviceId {
        self.id
    }
    /// Whether the device processes audio (disabled = bypass).
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    /// Device kind.
    #[must_use]
    pub fn kind(&self) -> &DeviceKind {
        &self.kind
    }
    /// Stored parameter values.
    #[must_use]
    pub fn params(&self) -> &ParamValues {
        &self.params
    }

    /// Returns a copy with `enabled` changed.
    #[must_use]
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    /// Returns a copy with a different kind (e.g. updated plugin state).
    #[must_use]
    pub fn with_kind(mut self, kind: DeviceKind) -> Self {
        self.kind = kind;
        self
    }
    /// Returns a copy with different parameter values.
    #[must_use]
    pub fn with_params(mut self, params: ParamValues) -> Self {
        self.params = params;
        self
    }
}

// ---------------------------------------------------------------------------
// Media
// ---------------------------------------------------------------------------

/// A referenced audio file in the project media pool (§3.2, R-FILE-05).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaRef {
    pub(crate) id: MediaId,
    pub(crate) path_relative: Option<String>,
    pub(crate) path_absolute: String,
    pub(crate) content_hash: Blake3Hex,
    pub(crate) channels: u16,
    pub(crate) native_rate: u32,
    pub(crate) length_frames: u64,
    #[serde(default, skip_serializing_if = "Passthrough::is_empty")]
    passthrough: Passthrough,
}

impl MediaRef {
    passthrough_accessors!();

    /// Creates a media reference.
    ///
    /// # Errors
    /// [`DocError::InvalidMedia`] if `channels == 0` or `native_rate == 0`.
    pub fn new(
        id: MediaId,
        path_absolute: impl Into<String>,
        content_hash: Blake3Hex,
        channels: u16,
        native_rate: u32,
        length_frames: u64,
    ) -> Result<Self, DocError> {
        if channels == 0 || native_rate == 0 {
            return Err(DocError::InvalidMedia);
        }
        Ok(Self {
            id,
            path_relative: None,
            path_absolute: path_absolute.into(),
            content_hash,
            channels,
            native_rate,
            length_frames,
            passthrough: Passthrough::default(),
        })
    }

    /// Media id.
    #[must_use]
    pub fn id(&self) -> MediaId {
        self.id
    }
    /// Path relative to the project file, if known.
    #[must_use]
    pub fn path_relative(&self) -> Option<&str> {
        self.path_relative.as_deref()
    }
    /// Absolute path.
    #[must_use]
    pub fn path_absolute(&self) -> &str {
        &self.path_absolute
    }
    /// BLAKE3 digest of the file contents.
    #[must_use]
    pub fn content_hash(&self) -> &Blake3Hex {
        &self.content_hash
    }
    /// Channel count of the file.
    #[must_use]
    pub fn channels(&self) -> u16 {
        self.channels
    }
    /// Native sample rate in Hz.
    #[must_use]
    pub fn native_rate(&self) -> u32 {
        self.native_rate
    }
    /// Length in frames at the native rate.
    #[must_use]
    pub fn length_frames(&self) -> u64 {
        self.length_frames
    }

    /// Returns a copy with a relative path.
    #[must_use]
    pub fn with_path_relative(mut self, rel: Option<String>) -> Self {
        self.path_relative = rel;
        self
    }
    /// Returns a copy with a new absolute path.
    #[must_use]
    pub fn with_path_absolute(mut self, abs: impl Into<String>) -> Self {
        self.path_absolute = abs.into();
        self
    }
}

// ---------------------------------------------------------------------------
// Clips
// ---------------------------------------------------------------------------

/// An audio clip on a track (§3.2, R-ENG-01, R-ENG-02).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub(crate) id: ClipId,
    pub(crate) media: MediaId,
    pub(crate) start: Ticks,
    pub(crate) length: Ticks,
    /// At the media's native rate.
    pub(crate) source_offset: Samples,
    pub(crate) gain_db: Db,
    pub(crate) fade_in: Ticks,
    pub(crate) fade_out: Ticks,
    pub(crate) fade_shape: FadeShape,
    pub(crate) name: String,
    pub(crate) color: Option<Rgb>,
    #[serde(default, skip_serializing_if = "Passthrough::is_empty")]
    passthrough: Passthrough,
}

impl Clip {
    passthrough_accessors!();

    /// Creates a clip with zero source offset, 0 dB gain, no fades,
    /// equal-power fade shape, empty name and no colour override.
    ///
    /// # Errors
    /// [`DocError::InvalidLength`] if `length <= 0`;
    /// [`DocError::NegativeStart`] if `start < 0`.
    pub fn new(id: ClipId, media: MediaId, start: Ticks, length: Ticks) -> Result<Self, DocError> {
        if length.get() <= 0 {
            return Err(DocError::InvalidLength(length.get()));
        }
        if start.get() < 0 {
            return Err(DocError::NegativeStart(start.get()));
        }
        Ok(Self {
            id,
            media,
            start,
            length,
            source_offset: Samples::ZERO,
            gain_db: Db::UNITY,
            fade_in: Ticks::ZERO,
            fade_out: Ticks::ZERO,
            fade_shape: FadeShape::default(),
            name: String::new(),
            color: None,
            passthrough: Passthrough::default(),
        })
    }

    /// Clip id.
    #[must_use]
    pub fn id(&self) -> ClipId {
        self.id
    }
    /// Referenced media.
    #[must_use]
    pub fn media(&self) -> MediaId {
        self.media
    }
    /// Start position on the timeline.
    #[must_use]
    pub fn start(&self) -> Ticks {
        self.start
    }
    /// Length on the timeline (> 0).
    #[must_use]
    pub fn length(&self) -> Ticks {
        self.length
    }
    /// `start + length` (exclusive end).
    #[must_use]
    pub fn end(&self) -> Ticks {
        self.start + self.length
    }
    /// Offset into the media, in frames at the media's native rate.
    #[must_use]
    pub fn source_offset(&self) -> Samples {
        self.source_offset
    }
    /// Clip gain (`[-inf, +24]` dB).
    #[must_use]
    pub fn gain_db(&self) -> Db {
        self.gain_db
    }
    /// Fade-in length.
    #[must_use]
    pub fn fade_in(&self) -> Ticks {
        self.fade_in
    }
    /// Fade-out length.
    #[must_use]
    pub fn fade_out(&self) -> Ticks {
        self.fade_out
    }
    /// Fade curve.
    #[must_use]
    pub fn fade_shape(&self) -> FadeShape {
        self.fade_shape
    }
    /// Display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Colour override (None = track colour).
    #[must_use]
    pub fn color(&self) -> Option<Rgb> {
        self.color
    }

    /// Returns a copy at a new start position.
    ///
    /// # Errors
    /// [`DocError::NegativeStart`] if `start < 0`.
    pub fn with_start(mut self, start: Ticks) -> Result<Self, DocError> {
        if start.get() < 0 {
            return Err(DocError::NegativeStart(start.get()));
        }
        self.start = start;
        Ok(self)
    }

    /// Returns a copy with a new length.
    ///
    /// # Errors
    /// [`DocError::InvalidLength`] if `length <= 0`;
    /// [`DocError::InvalidFades`] if the current fades no longer fit.
    pub fn with_length(mut self, length: Ticks) -> Result<Self, DocError> {
        if length.get() <= 0 {
            return Err(DocError::InvalidLength(length.get()));
        }
        check_fades(self.fade_in, self.fade_out, length)?;
        self.length = length;
        Ok(self)
    }

    /// Returns a copy with a new source offset.
    ///
    /// # Errors
    /// [`DocError::NegativeSourceOffset`] if `offset < 0`. (Exceeding the media
    /// length is a validation warning, clamped at plan compile time, §3.2.)
    pub fn with_source_offset(mut self, offset: Samples) -> Result<Self, DocError> {
        if offset.get() < 0 {
            return Err(DocError::NegativeSourceOffset(offset.get()));
        }
        self.source_offset = offset;
        Ok(self)
    }

    /// Returns a copy with new clip gain.
    ///
    /// # Errors
    /// [`DocError::GainOutOfRange`] if above +24 dB.
    pub fn with_gain_db(mut self, gain: Db) -> Result<Self, DocError> {
        self.gain_db = gain.check_max("clip gain", MAX_CLIP_GAIN_DB)?;
        Ok(self)
    }

    /// Returns a copy with new fades.
    ///
    /// # Errors
    /// [`DocError::InvalidFades`] unless `fade_in, fade_out >= 0` and
    /// `fade_in + fade_out <= length` (§3.2).
    pub fn with_fades(
        mut self,
        fade_in: Ticks,
        fade_out: Ticks,
        shape: FadeShape,
    ) -> Result<Self, DocError> {
        check_fades(fade_in, fade_out, self.length)?;
        self.fade_in = fade_in;
        self.fade_out = fade_out;
        self.fade_shape = shape;
        Ok(self)
    }

    /// Returns a copy with a new name.
    #[must_use]
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// Returns a copy with a colour override.
    #[must_use]
    pub fn with_color(mut self, color: Option<Rgb>) -> Self {
        self.color = color;
        self
    }

    /// Returns a copy with a new id (used by duplicate/paste, T-17).
    #[must_use]
    pub fn with_id(mut self, id: ClipId) -> Self {
        self.id = id;
        self
    }
}

pub(crate) fn check_fades(fade_in: Ticks, fade_out: Ticks, length: Ticks) -> Result<(), DocError> {
    let ok = fade_in.get() >= 0
        && fade_out.get() >= 0
        && fade_in
            .get()
            .checked_add(fade_out.get())
            .is_some_and(|sum| sum <= length.get());
    if ok {
        Ok(())
    } else {
        Err(DocError::InvalidFades {
            fade_in: fade_in.get(),
            fade_out: fade_out.get(),
            length: length.get(),
        })
    }
}

// ---------------------------------------------------------------------------
// Tracks and master
// ---------------------------------------------------------------------------

/// Track type. Phase 1 has audio tracks only; MIDI/instrument tracks come later.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    /// Audio track.
    #[default]
    Audio,
}

/// The native source before a track's insert chain (CR-014). The core
/// preserves the patch, while the compiler interprets its parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeInstrumentSlot {
    /// Stable across patch edits; in the same namespace as insert devices.
    pub id: DeviceId,
    /// Disabled sources play the compatibility print.
    pub enabled: bool,
    /// Forge v1 patch, in UTF-8. The file adapter embeds it as a JSON object.
    pub patch_json: String,
}

impl NativeInstrumentSlot {
    /// Maximum encoded patch size before parsing.
    pub const MAX_PATCH_BYTES: usize = 128 * 1024;

    pub(crate) fn bounded(&self) -> bool {
        (1..=Self::MAX_PATCH_BYTES).contains(&self.patch_json.len())
    }
}

/// A track (§3.2).
///
/// Clips are kept sorted by `start` (stable: among equal starts, insertion
/// order is kept). Overlaps are allowed; the later clip in sort order wins
/// (R-ENG-01).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub(crate) id: TrackId,
    pub(crate) name: String,
    pub(crate) color: Rgb,
    pub(crate) kind: TrackKind,
    pub(crate) clips: Vec<Arc<Clip>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) native_instrument: Option<Arc<NativeInstrumentSlot>>,
    pub(crate) devices: Vec<Arc<DeviceSlot>>,
    pub(crate) volume_db: Db,
    pub(crate) pan: f32,
    pub(crate) mute: bool,
    pub(crate) solo: bool,
    #[serde(default, skip_serializing_if = "Passthrough::is_empty")]
    passthrough: Passthrough,
}

impl Track {
    passthrough_accessors!();

    /// Creates an empty audio track at 0 dB, centre pan, not muted or soloed.
    #[must_use]
    pub fn new(id: TrackId, name: impl Into<String>, color: Rgb) -> Self {
        Self {
            id,
            name: name.into(),
            color,
            kind: TrackKind::Audio,
            clips: Vec::new(),
            native_instrument: None,
            devices: Vec::new(),
            volume_db: Db::UNITY,
            pan: 0.0,
            mute: false,
            solo: false,
            passthrough: Passthrough::default(),
        }
    }

    /// Track id.
    #[must_use]
    pub fn id(&self) -> TrackId {
        self.id
    }
    /// Display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Track colour.
    #[must_use]
    pub fn color(&self) -> Rgb {
        self.color
    }
    /// Track kind.
    #[must_use]
    pub fn kind(&self) -> TrackKind {
        self.kind
    }
    /// Clips sorted by start.
    #[must_use]
    pub fn clips(&self) -> &[Arc<Clip>] {
        &self.clips
    }
    /// Optional native source, independent of the track's insert chain.
    #[must_use]
    pub fn native_instrument(&self) -> Option<&NativeInstrumentSlot> {
        self.native_instrument.as_deref()
    }

    /// Sets or removes the native source. Use the edit command for undoable edits.
    #[must_use]
    pub fn with_native_instrument(mut self, slot: Option<NativeInstrumentSlot>) -> Self {
        self.native_instrument = slot.map(Arc::new);
        self
    }

    /// Device chain in processing order.
    #[must_use]
    pub fn devices(&self) -> &[Arc<DeviceSlot>] {
        &self.devices
    }
    /// Fader volume (`[-inf, +6]` dB).
    #[must_use]
    pub fn volume_db(&self) -> Db {
        self.volume_db
    }
    /// Pan (`[-1, 1]`).
    #[must_use]
    pub fn pan(&self) -> f32 {
        self.pan
    }
    /// Mute.
    #[must_use]
    pub fn mute(&self) -> bool {
        self.mute
    }
    /// Solo.
    #[must_use]
    pub fn solo(&self) -> bool {
        self.solo
    }
    /// Finds a clip by id.
    #[must_use]
    pub fn clip(&self, id: ClipId) -> Option<&Arc<Clip>> {
        self.clips.iter().find(|c| c.id == id)
    }

    /// Returns a copy with a new name.
    #[must_use]
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }
    /// Returns a copy with a new colour.
    #[must_use]
    pub fn with_color(mut self, color: Rgb) -> Self {
        self.color = color;
        self
    }
    /// Returns a copy with these clips, stably sorted by start.
    #[must_use]
    pub fn with_clips(mut self, mut clips: Vec<Arc<Clip>>) -> Self {
        clips.sort_by_key(|c| c.start);
        self.clips = clips;
        self
    }
    /// Returns a copy with `clip` inserted after any clips with the same or
    /// an earlier start (so it wins overlaps with them).
    #[must_use]
    pub fn with_clip(mut self, clip: Arc<Clip>) -> Self {
        let at = self.clips.partition_point(|c| c.start <= clip.start);
        self.clips.insert(at, clip);
        self
    }
    /// Returns a copy with this device chain.
    #[must_use]
    pub fn with_devices(mut self, devices: Vec<Arc<DeviceSlot>>) -> Self {
        self.devices = devices;
        self
    }
    /// Returns a copy with a new volume.
    ///
    /// # Errors
    /// [`DocError::GainOutOfRange`] if above +6 dB.
    pub fn with_volume_db(mut self, volume: Db) -> Result<Self, DocError> {
        self.volume_db = volume.check_max("track volume", MAX_VOLUME_DB)?;
        Ok(self)
    }
    /// Returns a copy with a new pan.
    ///
    /// # Errors
    /// [`DocError::PanOutOfRange`] unless `-1 <= pan <= 1`.
    pub fn with_pan(mut self, pan: f32) -> Result<Self, DocError> {
        if !(-1.0..=1.0).contains(&pan) {
            return Err(DocError::PanOutOfRange(pan));
        }
        self.pan = pan;
        Ok(self)
    }
    /// Returns a copy with mute changed.
    #[must_use]
    pub fn with_mute(mut self, mute: bool) -> Self {
        self.mute = mute;
        self
    }
    /// Returns a copy with solo changed.
    #[must_use]
    pub fn with_solo(mut self, solo: bool) -> Self {
        self.solo = solo;
        self
    }
}

/// The master bus (§3.2).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MasterBus {
    pub(crate) devices: Vec<Arc<DeviceSlot>>,
    pub(crate) volume_db: Db,
    #[serde(default, skip_serializing_if = "Passthrough::is_empty")]
    passthrough: Passthrough,
}

impl MasterBus {
    passthrough_accessors!();

    /// Master at 0 dB with no devices.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// Device chain.
    #[must_use]
    pub fn devices(&self) -> &[Arc<DeviceSlot>] {
        &self.devices
    }
    /// Master volume (`[-inf, +6]` dB, same range as tracks).
    #[must_use]
    pub fn volume_db(&self) -> Db {
        self.volume_db
    }
    /// Returns a copy with this device chain.
    #[must_use]
    pub fn with_devices(mut self, devices: Vec<Arc<DeviceSlot>>) -> Self {
        self.devices = devices;
        self
    }
    /// Returns a copy with a new volume.
    ///
    /// # Errors
    /// [`DocError::GainOutOfRange`] if above +6 dB.
    pub fn with_volume_db(mut self, volume: Db) -> Result<Self, DocError> {
        self.volume_db = volume.check_max("master volume", MAX_VOLUME_DB)?;
        Ok(self)
    }
}

// ---------------------------------------------------------------------------
// Document
// ---------------------------------------------------------------------------

/// Project metadata (§3.2).
///
/// Timestamps are RFC 3339 UTC strings (e.g. `2026-12-11T10:00:00Z`);
/// `rizz-core` does no I/O or clock access, so callers supply them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectMeta {
    /// Project identity (refinement: §5.2 `project.id`, R-FILE-03 recovery key).
    pub id: ProjectId,
    /// Title.
    pub title: String,
    /// Creation time, RFC 3339 UTC.
    pub created_utc: String,
    /// Last modification time, RFC 3339 UTC.
    pub modified_utc: String,
    /// Version of RizzDAW that last wrote the project.
    pub app_version: String,
}

impl ProjectMeta {
    /// Creates metadata with `modified_utc == created_utc`.
    #[must_use]
    pub fn new(
        id: ProjectId,
        title: impl Into<String>,
        created_utc: impl Into<String>,
        app_version: impl Into<String>,
    ) -> Self {
        let created = created_utc.into();
        Self {
            id,
            title: title.into(),
            modified_utc: created.clone(),
            created_utc: created,
            app_version: app_version.into(),
        }
    }
}

/// A RizzDAW project document: the single source of truth (§2.1, §3.2).
///
/// Immutable; see the module docs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub(crate) meta: ProjectMeta,
    pub(crate) tempo: TempoBpm,
    pub(crate) sample_rate_hint: u32,
    pub(crate) loop_range: Option<(Ticks, Ticks)>,
    pub(crate) loop_enabled: bool,
    pub(crate) tracks: Vec<Arc<Track>>,
    pub(crate) master: Arc<MasterBus>,
    pub(crate) media: BTreeMap<MediaId, Arc<MediaRef>>,
    #[serde(default, skip_serializing_if = "Passthrough::is_empty")]
    passthrough: Passthrough,
}

impl Document {
    passthrough_accessors!();

    /// An empty project: 120 BPM, 48 kHz hint, no loop, no tracks, empty master.
    #[must_use]
    pub fn new(meta: ProjectMeta) -> Self {
        Self {
            meta,
            tempo: TempoBpm::DEFAULT,
            sample_rate_hint: 48_000,
            loop_range: None,
            loop_enabled: false,
            tracks: Vec::new(),
            master: Arc::new(MasterBus::new()),
            media: BTreeMap::new(),
            passthrough: Passthrough::default(),
        }
    }

    /// Project metadata.
    #[must_use]
    pub fn meta(&self) -> &ProjectMeta {
        &self.meta
    }
    /// Project tempo.
    #[must_use]
    pub fn tempo(&self) -> TempoBpm {
        self.tempo
    }
    /// Last engine sample rate (informational only).
    #[must_use]
    pub fn sample_rate_hint(&self) -> u32 {
        self.sample_rate_hint
    }
    /// Loop range `[start, end)`, if set.
    #[must_use]
    pub fn loop_range(&self) -> Option<(Ticks, Ticks)> {
        self.loop_range
    }
    /// Whether looping is enabled.
    #[must_use]
    pub fn loop_enabled(&self) -> bool {
        self.loop_enabled
    }
    /// Tracks in display order.
    #[must_use]
    pub fn tracks(&self) -> &[Arc<Track>] {
        &self.tracks
    }
    /// Master bus.
    #[must_use]
    pub fn master(&self) -> &Arc<MasterBus> {
        &self.master
    }
    /// Media pool.
    #[must_use]
    pub fn media(&self) -> &BTreeMap<MediaId, Arc<MediaRef>> {
        &self.media
    }
    /// Finds a track by id.
    #[must_use]
    pub fn track(&self, id: TrackId) -> Option<&Arc<Track>> {
        self.tracks.iter().find(|t| t.id == id)
    }

    /// Returns a copy with new metadata.
    #[must_use]
    pub fn with_meta(mut self, meta: ProjectMeta) -> Self {
        self.meta = meta;
        self
    }
    /// Returns a copy with a new tempo.
    #[must_use]
    pub fn with_tempo(mut self, tempo: TempoBpm) -> Self {
        self.tempo = tempo;
        self
    }
    /// Returns a copy with a new sample-rate hint.
    #[must_use]
    pub fn with_sample_rate_hint(mut self, rate: u32) -> Self {
        self.sample_rate_hint = rate;
        self
    }
    /// Returns a copy with a new loop setting.
    ///
    /// # Errors
    /// [`DocError::InvalidLoop`] unless `0 <= start < end`.
    pub fn with_loop(
        mut self,
        range: Option<(Ticks, Ticks)>,
        enabled: bool,
    ) -> Result<Self, DocError> {
        if let Some((s, e)) = range
            && (s.get() < 0 || s >= e)
        {
            return Err(DocError::InvalidLoop(s.get(), e.get()));
        }
        self.loop_range = range;
        self.loop_enabled = enabled;
        Ok(self)
    }
    /// Returns a copy with these tracks.
    #[must_use]
    pub fn with_tracks(mut self, tracks: Vec<Arc<Track>>) -> Self {
        self.tracks = tracks;
        self
    }
    /// Returns a copy with `track` appended.
    #[must_use]
    pub fn with_track(mut self, track: Arc<Track>) -> Self {
        self.tracks.push(track);
        self
    }
    /// Returns a copy with a new master bus.
    #[must_use]
    pub fn with_master(mut self, master: Arc<MasterBus>) -> Self {
        self.master = master;
        self
    }
    /// Returns a copy with `media` added to (or replaced in) the pool.
    #[must_use]
    pub fn with_media(mut self, media: Arc<MediaRef>) -> Self {
        self.media.insert(media.id, media);
        self
    }
    /// Returns a copy without the given media entry.
    #[must_use]
    pub fn without_media(mut self, id: MediaId) -> Self {
        self.media.remove(&id);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash() -> Blake3Hex {
        Blake3Hex::new("ab".repeat(32)).unwrap()
    }

    #[test]
    fn passthrough_is_optional_in_core_serde_and_part_of_equality() {
        let doc = Document::new(ProjectMeta::new(ProjectId::new(), "x", "t", "0.1.0"));
        let old = serde_json::to_value(&doc).unwrap();
        assert!(old.get("passthrough").is_none());
        assert_eq!(serde_json::from_value::<Document>(old).unwrap(), doc);
        assert_eq!(doc.passthrough(), &Passthrough::from_json("{}"));

        let data = Passthrough::from_json(r#"{"root":{"unknown":true}}"#);
        let changed = doc.clone().with_passthrough(data.clone());
        assert_ne!(changed, doc);
        assert!(std::ptr::eq(
            changed.passthrough().as_json().unwrap(),
            data.as_json().unwrap()
        ));
        let json = serde_json::to_string(&changed).unwrap();
        assert_eq!(serde_json::from_str::<Document>(&json).unwrap(), changed);
    }

    #[test]
    fn clip_constructor_invariants() {
        let m = MediaId::new();
        assert_eq!(
            Clip::new(ClipId::new(), m, Ticks(0), Ticks(0)),
            Err(DocError::InvalidLength(0))
        );
        assert_eq!(
            Clip::new(ClipId::new(), m, Ticks(0), Ticks(-5)),
            Err(DocError::InvalidLength(-5))
        );
        assert!(Clip::new(ClipId::new(), m, Ticks(-1), Ticks(10)).is_err());
        let c = Clip::new(ClipId::new(), m, Ticks(0), Ticks(100)).unwrap();
        assert!(
            c.clone()
                .with_fades(Ticks(60), Ticks(40), FadeShape::Linear)
                .is_ok()
        );
        assert!(matches!(
            c.clone()
                .with_fades(Ticks(60), Ticks(41), FadeShape::Linear),
            Err(DocError::InvalidFades { .. })
        ));
        assert!(
            c.clone()
                .with_fades(Ticks(-1), Ticks(0), FadeShape::Linear)
                .is_err()
        );
        let faded = c
            .clone()
            .with_fades(Ticks(50), Ticks(50), FadeShape::Linear)
            .unwrap();
        assert!(faded.clone().with_length(Ticks(99)).is_err());
        assert!(faded.with_length(Ticks(100)).is_ok());
        assert!(c.clone().with_length(Ticks(0)).is_err());
        assert_eq!(
            c.clone().with_source_offset(Samples(-1)),
            Err(DocError::NegativeSourceOffset(-1))
        );
        assert!(c.clone().with_gain_db(Db::new(24.0).unwrap()).is_ok());
        assert!(c.clone().with_gain_db(Db::new(24.1).unwrap()).is_err());
        assert!(c.with_gain_db(Db::NEG_INF).is_ok());
    }

    #[test]
    fn track_mix_ranges() {
        let t = Track::new(TrackId::new(), "T", Rgb::new(1, 2, 3));
        assert!(t.clone().with_volume_db(Db::new(6.0).unwrap()).is_ok());
        assert!(t.clone().with_volume_db(Db::new(6.5).unwrap()).is_err());
        assert!(t.clone().with_volume_db(Db::NEG_INF).is_ok());
        assert!(t.clone().with_pan(-1.0).is_ok());
        assert!(t.clone().with_pan(1.01).is_err());
        assert!(t.with_pan(f32::NAN).is_err());
        assert!(Db::new(f32::NAN).is_none());
        assert!(Db::new(f32::INFINITY).is_none());
        assert!(
            MasterBus::new()
                .with_volume_db(Db::new(7.0).unwrap())
                .is_err()
        );
    }

    #[test]
    fn track_clips_stay_sorted_and_later_wins() {
        let m = MediaId::new();
        let a = Arc::new(Clip::new(ClipId::new(), m, Ticks(100), Ticks(10)).unwrap());
        let b = Arc::new(Clip::new(ClipId::new(), m, Ticks(0), Ticks(10)).unwrap());
        let c = Arc::new(Clip::new(ClipId::new(), m, Ticks(100), Ticks(10)).unwrap());
        let t = Track::new(TrackId::new(), "T", Rgb::new(0, 0, 0))
            .with_clip(a.clone())
            .with_clip(b.clone())
            .with_clip(c.clone());
        let ids: Vec<_> = t.clips().iter().map(|x| x.id()).collect();
        assert_eq!(ids, vec![b.id(), a.id(), c.id()]);
        let t2 = t.with_clips(vec![c.clone(), b.clone()]);
        assert_eq!(t2.clips()[0].id(), b.id());
    }

    #[test]
    fn loop_validation() {
        let d = Document::new(ProjectMeta::new(ProjectId::new(), "x", "t", "0.1.0"));
        assert!(
            d.clone()
                .with_loop(Some((Ticks(0), Ticks(3840))), true)
                .is_ok()
        );
        assert!(
            d.clone()
                .with_loop(Some((Ticks(10), Ticks(10))), true)
                .is_err()
        );
        assert!(
            d.clone()
                .with_loop(Some((Ticks(-1), Ticks(10))), true)
                .is_err()
        );
        assert!(d.with_loop(None, false).is_ok());
    }

    #[test]
    fn builtin_wire_identity_order_and_labels_are_unambiguous() {
        let tokens = [
            "gain_pan",
            "filter",
            "compressor",
            "equalizer",
            "reverb",
            "delay",
            "chorus",
            "flanger",
            "phaser",
            "saturation",
            "distortion",
            "multiband",
            "gate",
            "de_esser",
            "limiter",
            "imager",
            "squash",
            "shaper",
            "crush",
            "auto_filter",
            "pump",
            "freq_shift",
            "transient",
            "formant",
        ];
        assert_eq!(BuiltinKind::ALL.len(), tokens.len());
        for (kind, token) in BuiltinKind::ALL.into_iter().zip(tokens) {
            let ty = format!("builtin.{token}");
            assert_eq!(serde_json::to_value(kind).unwrap(), token);
            assert_eq!(kind.type_str(), ty);
            assert_eq!(BuiltinKind::from_type_str(&ty), Some(kind));
            for name in [kind.label(), &ty, token] {
                assert_eq!(BuiltinKind::from_label(name), Some(kind));
            }
        }
        assert_eq!(BuiltinKind::AutoFilter.label(), "Auto Filter");
        assert_eq!(BuiltinKind::FreqShift.label(), "Frequency Shifter");
        assert_eq!(BuiltinKind::from_type_str("builtin.unknown"), None);
    }

    #[test]
    fn value_types() {
        assert_eq!(
            "#FF4D8D".parse::<Rgb>().unwrap(),
            Rgb::new(0xFF, 0x4D, 0x8D)
        );
        assert_eq!(Rgb::new(0xFF, 0x4D, 0x8D).to_string(), "#FF4D8D");
        assert!("FF4D8D".parse::<Rgb>().is_err());
        assert!("#FF4D8".parse::<Rgb>().is_err());
        assert!(Blake3Hex::new("xyz").is_err());
        assert_eq!(Blake3Hex::new("AB".repeat(32)).unwrap(), hash());
        assert_eq!(Db::NEG_INF.to_linear(), 0.0);
        assert!((Db::new(-6.0).unwrap().to_linear() - 0.501_187).abs() < 1e-5);
        assert_eq!(serde_json::to_string(&Db::NEG_INF).unwrap(), "\"-inf\"");
        assert_eq!(serde_json::from_str::<Db>("\"-inf\"").unwrap(), Db::NEG_INF);
        assert!(serde_json::from_str::<Db>("\"inf\"").is_err());
        assert_eq!(BuiltinKind::Filter.type_str(), "builtin.filter");
        assert_eq!(
            BuiltinKind::from_type_str("builtin.compressor"),
            Some(BuiltinKind::Compressor)
        );
        assert!(MediaRef::new(MediaId::new(), "a.wav", hash(), 0, 48_000, 1).is_err());
        assert!(MediaRef::new(MediaId::new(), "a.wav", hash(), 2, 0, 1).is_err());
        let pv = ParamValues::new().with("freq_hz", 1000.0).with("q", 0.7);
        assert_eq!(pv.get("q"), Some(0.7));
        assert_eq!(pv.clone().without("q").len(), 1);
    }

    #[test]
    fn with_methods_share_untouched_subtrees() {
        let t1 = Arc::new(Track::new(TrackId::new(), "A", Rgb::new(0, 0, 0)));
        let t2 = Arc::new(Track::new(TrackId::new(), "B", Rgb::new(0, 0, 0)));
        let d = Document::new(ProjectMeta::new(ProjectId::new(), "x", "t", "0.1.0"))
            .with_track(t1.clone())
            .with_track(t2.clone());
        let renamed = Arc::new((*d.tracks()[0]).clone().with_name("A2"));
        let d2 = d.clone().with_tracks(vec![renamed, d.tracks()[1].clone()]);
        assert!(Arc::ptr_eq(&d.tracks()[1], &d2.tracks()[1]));
        assert!(Arc::ptr_eq(d.master(), d2.master()));
        assert_eq!(d.tracks()[0].name(), "A");
    }
}
