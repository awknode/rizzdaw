//! Shared on-disk DTOs for `schema_version` 1 and draft 2 (SPEC §5.2).
//!
//! These structs mirror the JSON exactly and are deliberately separate from
//! the `rizz-core` document types, so the file schema stays stable while the
//! in-memory model evolves. [`crate::mapping`] converts in both directions.
//!
//! Every object carries a `#[serde(flatten)] extra` map that captures fields
//! this build does not know; they are attached to the corresponding document
//! nodes on load and written back on save (R-FILE-04 unknown-field passthrough).
//!
//! Refinements beyond the §5.2 example (documented in
//! `docs/schema/rizz-project-v1.schema.json`):
//! - `project.sample_rate_hint` (u32, default 48000);
//! - `loop.start_ticks`/`loop.end_ticks` are omitted when no loop range is set;
//! - clip `name` (omitted when empty) and `color` (omitted when none);
//! - CLAP device `instance` (UUID of the plugin instance) and optional
//!   `params` on any device type;
//! - media `rel_path` omitted when unknown.

use rizz_core::Db;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

/// A JSON object of unknown/passthrough fields.
pub type JsonMap = Map<String, Value>;

/// The value of `"rizz"` in a project file.
pub const ROOT_TAG: &str = "project";
/// The only PPQ supported by Phase 1 (D-9).
pub const PPQ_V1: u32 = 960;
/// Default `sample_rate_hint` when the field is absent.
pub const DEFAULT_SAMPLE_RATE_HINT: u32 = 48_000;

fn default_rate_hint() -> u32 {
    DEFAULT_SAMPLE_RATE_HINT
}
fn default_ppq() -> u32 {
    PPQ_V1
}
fn default_true() -> bool {
    true
}

/// JSON root (§5.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectFileV1 {
    /// Always `"project"`.
    pub rizz: String,
    /// Written as SCHEMA_VERSION; newer files are read best-effort, read-only.
    pub schema_version: u32,
    /// Version of RizzDAW that wrote the file.
    pub app_version: String,
    /// The project body.
    pub project: ProjectV1,
    /// Unknown root fields.
    #[serde(flatten)]
    pub extra: JsonMap,
}

/// `project` object (§5.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectV1 {
    /// Project UUID.
    pub id: Uuid,
    /// Title.
    pub title: String,
    /// RFC 3339 creation time.
    pub created_utc: String,
    /// RFC 3339 modification time.
    pub modified_utc: String,
    /// Tempo in BPM, `[20, 999]`.
    pub tempo_bpm: f64,
    /// Ticks per quarter note; must be 960.
    #[serde(default = "default_ppq")]
    pub ppq: u32,
    /// Last engine sample rate (informational; refinement of §5.2).
    #[serde(default = "default_rate_hint")]
    pub sample_rate_hint: u32,
    /// Loop settings.
    #[serde(rename = "loop", default)]
    pub loop_: LoopV1,
    /// Media pool.
    #[serde(default)]
    pub media: Vec<MediaV1>,
    /// Tracks in display order.
    #[serde(default)]
    pub tracks: Vec<TrackV1>,
    /// Master bus.
    #[serde(default)]
    pub master: MasterV1,
    /// Free-form extension object, preserved verbatim.
    #[serde(default)]
    pub extensions: JsonMap,
    /// Unknown project fields.
    #[serde(flatten)]
    pub extra: JsonMap,
}

/// `loop` object.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LoopV1 {
    /// Whether looping is enabled.
    #[serde(default)]
    pub enabled: bool,
    /// Loop start (omitted when there is no loop range).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_ticks: Option<i64>,
    /// Loop end, exclusive (omitted when there is no loop range).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_ticks: Option<i64>,
    /// Unknown loop fields.
    #[serde(flatten)]
    pub extra: JsonMap,
}

/// One media pool entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaV1 {
    /// Media UUID.
    pub id: Uuid,
    /// Path relative to the project file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rel_path: Option<String>,
    /// Absolute path.
    pub abs_path: String,
    /// BLAKE3 hex digest of the file contents.
    pub blake3: String,
    /// Channel count.
    pub channels: u16,
    /// Native sample rate.
    pub rate: u32,
    /// Length in frames.
    pub frames: u64,
    /// Unknown fields.
    #[serde(flatten)]
    pub extra: JsonMap,
}

/// One track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackV1 {
    /// Track UUID.
    pub id: Uuid,
    /// Name.
    pub name: String,
    /// `#RRGGBB`.
    pub color: String,
    /// Always `"audio"` in Phase 1.
    pub kind: String,
    /// Fader in dB (number, or `"-inf"`).
    pub volume_db: Db,
    /// Pan `[-1, 1]`.
    pub pan: f32,
    /// Mute.
    #[serde(default)]
    pub mute: bool,
    /// Solo.
    #[serde(default)]
    pub solo: bool,
    /// Clips sorted by start.
    #[serde(default)]
    pub clips: Vec<ClipV1>,
    /// Device chain.
    #[serde(default)]
    pub devices: Vec<DeviceV1>,
    /// Unknown fields.
    #[serde(flatten)]
    pub extra: JsonMap,
}

/// One clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipV1 {
    /// Clip UUID.
    pub id: Uuid,
    /// Media UUID.
    pub media: Uuid,
    /// Display name (omitted when empty).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Colour override `#RRGGBB` (omitted when none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Start in ticks.
    pub start_ticks: i64,
    /// Length in ticks.
    pub length_ticks: i64,
    /// Offset into the media in native-rate frames.
    #[serde(default)]
    pub source_offset_frames: i64,
    /// Clip gain in dB (number, or `"-inf"`).
    #[serde(default)]
    pub gain_db: Db,
    /// Fade-in in ticks.
    #[serde(default)]
    pub fade_in_ticks: i64,
    /// Fade-out in ticks.
    #[serde(default)]
    pub fade_out_ticks: i64,
    /// `"linear"` or `"equal_power"`.
    pub fade_shape: String,
    /// Unknown fields.
    #[serde(flatten)]
    pub extra: JsonMap,
}

/// A persisted parameter value: a number, an enum token, or anything else
/// (preserved untouched).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ParamValueV1 {
    /// A modeled value. Do not let untagged deserialization narrow arbitrary
    /// JSON numbers before the device type and key are available (R-FILE-04).
    Num(#[serde(serialize_with = "write_f32", deserialize_with = "exact_f32")] f32),
    /// Enumerated choice token (via [`crate::ParamCodec`]).
    Token(String),
    /// Anything else (preserved, not interpreted).
    Other(Value),
}

// ParamValues also supports arbitrary caller-defined numeric keys. Encode
// their exact value just as serde_json::to_value does, even with a text
// serializer, so they can round-trip without a registered descriptor.
fn write_f32<S: serde::Serializer>(value: &f32, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_f64(f64::from(*value))
}

fn exact_f32<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    let number = serde_json::Number::deserialize(deserializer)?;
    if number.is_f64()
        && let Some(value) = number.as_f64()
        && f64::from(value as f32) == value
    {
        return Ok(value as f32);
    }
    // Includes *all* integers: keep integer representation and all bits.
    // Untagged deserialization retries as Other(Value::Number(...)).
    Err(serde::de::Error::custom("not a lossless f32"))
}

/// One device slot (built-in or CLAP).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceV1 {
    /// Device UUID.
    pub id: Uuid,
    /// Enabled (false = bypass).
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// `builtin.gain_pan`, `builtin.filter`, `builtin.compressor`, or `clap`.
    #[serde(rename = "type")]
    pub device_type: String,
    /// CLAP plugin id (CLAP only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    /// CLAP plugin display name (CLAP only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_name: Option<String>,
    /// Plugin instance UUID (CLAP only; refinement of §5.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<Uuid>,
    /// Plugin state blob, standard base64 (CLAP only, R-PLUG-04).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_b64: Option<String>,
    /// Parameter values keyed by stable parameter key (§3.3).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub params: std::collections::BTreeMap<String, ParamValueV1>,
    /// Unknown fields.
    #[serde(flatten)]
    pub extra: JsonMap,
}

/// The master bus.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MasterV1 {
    /// Master volume in dB.
    #[serde(default)]
    pub volume_db: Db,
    /// Device chain.
    #[serde(default)]
    pub devices: Vec<DeviceV1>,
    /// Unknown fields.
    #[serde(flatten)]
    pub extra: JsonMap,
}
