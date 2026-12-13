//! Schema migration pipeline (R-FILE-04).
//!
//! [`migrate`] applies ordered, pure `Value -> Value` steps. Each step
//! upgrades exactly one schema version and has fixture tests
//! (`tests/migration.rs`, fixtures in `tests/fixtures/projects/`).
//!
//! # Synthetic schema v0
//!
//! RizzDAW never shipped a v0. T-12 defines a deliberately different v0 shape
//! purely to prove the pipeline end to end (R-FILE-04 verification):
//!
//! ```json
//! { "format": "rizzdaw-project", "version": 0, "writer": "0.0.1",
//!   "song": { "uuid": "…", "name": "…", "created": "RFC3339", "modified": "RFC3339",
//!             "bpm": 128.0, "loop_beats": [0.0, 16.0] | null, "looping": true,
//!             "pool": { "<uuid>": { "file": "abs", "relative": "rel"|null, "digest": "hex",
//!                                   "ch": 2, "hz": 44100, "length": 1000 } },
//!             "lanes": [ { "uuid", "title", "rgb": [r, g, b], "fader_db": -3.0 | null,
//!                          "balance": 0.25, "muted": false, "soloed": true,
//!                          "regions": [ { "uuid", "source", "at_beats": 4.0, "beats": 8.0,
//!                                         "offset": 100, "gain": 0.0,
//!                                         "fades": { "in": 0.5, "out": 1.0, "curve": "lin"|"eqp" } } ],
//!                          "fx": [ { "uuid", "on": true, "kind": "gainpan"|"filter"|"comp",
//!                                    "settings": { "key": number } } ] } ],
//!             "main_out": { "fader_db": 0.0, "fx": [] } } }
//! ```
//!
//! Differences from v1: no `rizz`/`schema_version` (detected by `format` +
//! `version`), positions in beats (f64) instead of ticks, the media pool is
//! an object keyed by id, colours are `[r, g, b]` arrays, a `null` fader
//! means `-inf` dB, short enum strings, and renamed fields throughout.

use serde_json::{Map, Value, json};

use crate::mapping::SCHEMA_VERSION;

/// The `format` tag of synthetic v0 files.
pub const V0_FORMAT_TAG: &str = "rizzdaw-project";

/// A migration failure.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MigrationError {
    /// No step chain exists between the versions.
    #[error("no migration path from schema {from} to {to}")]
    NoPath {
        /// Source version.
        from: u32,
        /// Target version.
        to: u32,
    },
    /// The input does not have the expected shape for its version.
    #[error("migration from schema {from} failed: {reason}")]
    BadInput {
        /// Source version of the failing step.
        from: u32,
        /// What was wrong.
        reason: String,
    },
}

/// One migration step: upgrades a document from version `n` to `n + 1`.
pub type Step = fn(Value) -> Result<Value, MigrationError>;

/// Ordered steps: `(from_version, step)`.
pub const STEPS: &[(u32, Step)] = &[(0, v0_to_v1), (1, v1_to_v2)];

/// T-164 promotes namespaced fields in place. Do not deserialize/rewrite
/// extensions here: that would drop unsupported revisions and unknown keys.
/// In particular a missing render key stays unknown, never assumed fresh.
fn v1_to_v2(mut root: Value) -> Result<Value, MigrationError> {
    if detect_version(&root) != Some(1)
        || root.get("rizz").and_then(Value::as_str) != Some("project")
        || !root.get("project").is_some_and(Value::is_object)
    {
        return Err(MigrationError::BadInput {
            from: 1,
            reason: "expected a schema v1 project".into(),
        });
    }
    root["schema_version"] = json!(2);
    Ok(root)
}

/// Detects the schema version of a JSON root: `schema_version` for v1+, or
/// the synthetic v0 shape (`"format": "rizzdaw-project", "version": 0`).
#[must_use]
pub fn detect_version(root: &Value) -> Option<u32> {
    if let Some(v) = root.get("schema_version") {
        return v.as_u64().and_then(|v| u32::try_from(v).ok());
    }
    if root.get("format").and_then(Value::as_str) == Some(V0_FORMAT_TAG) {
        return root
            .get("version")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());
    }
    None
}

/// Applies the ordered steps to upgrade `json` from `from` to `to`.
/// `from == to` returns the input unchanged.
///
/// # Errors
/// [`MigrationError::NoPath`] if `from > to` or a step is missing;
/// [`MigrationError::BadInput`] if a step rejects its input.
pub fn migrate(mut json: Value, from: u32, to: u32) -> Result<Value, MigrationError> {
    if from > to || to > SCHEMA_VERSION {
        return Err(MigrationError::NoPath { from, to });
    }
    for v in from..to {
        let step = STEPS
            .iter()
            .find(|(f, _)| *f == v)
            .map(|(_, s)| *s)
            .ok_or(MigrationError::NoPath { from, to })?;
        json = step(json)?;
    }
    Ok(json)
}

fn bad(reason: impl Into<String>) -> MigrationError {
    MigrationError::BadInput {
        from: 0,
        reason: reason.into(),
    }
}

fn obj<'a>(v: &'a Value, what: &str) -> Result<&'a Map<String, Value>, MigrationError> {
    v.as_object()
        .ok_or_else(|| bad(format!("{what} is not an object")))
}

fn field<'a>(o: &'a Map<String, Value>, key: &str) -> Result<&'a Value, MigrationError> {
    o.get(key).ok_or_else(|| bad(format!("missing {key:?}")))
}

fn str_field(o: &Map<String, Value>, key: &str) -> Result<Value, MigrationError> {
    match field(o, key)? {
        v @ Value::String(_) => Ok(v.clone()),
        _ => Err(bad(format!("{key:?} is not a string"))),
    }
}

fn num_field(o: &Map<String, Value>, key: &str) -> Result<f64, MigrationError> {
    field(o, key)?
        .as_f64()
        .ok_or_else(|| bad(format!("{key:?} is not a number")))
}

fn beats_to_ticks(beats: f64) -> Result<i64, MigrationError> {
    if !beats.is_finite() {
        return Err(bad("non-finite beat position"));
    }
    // 960 PPQ (D-9); nearest tick, half away from zero.
    Ok((beats * 960.0).round() as i64)
}

fn rgb_to_hex(v: &Value) -> Result<Value, MigrationError> {
    let a = v
        .as_array()
        .filter(|a| a.len() == 3)
        .ok_or_else(|| bad("rgb must be [r, g, b]"))?;
    let mut s = String::from("#");
    for c in a {
        let c = c
            .as_u64()
            .filter(|c| *c <= 255)
            .ok_or_else(|| bad("rgb component out of range"))?;
        s.push_str(&format!("{c:02X}"));
    }
    Ok(Value::String(s))
}

fn fader(v: Option<&Value>) -> Result<Value, MigrationError> {
    match v {
        None | Some(Value::Null) => Ok(Value::String("-inf".into())),
        Some(n @ Value::Number(_)) => Ok(n.clone()),
        Some(_) => Err(bad("fader_db must be a number or null")),
    }
}

fn fx_to_device(fx: &Value) -> Result<Value, MigrationError> {
    let o = obj(fx, "fx entry")?;
    let ty = match field(o, "kind")?.as_str() {
        Some("gainpan") => "builtin.gain_pan",
        Some("filter") => "builtin.filter",
        Some("comp") => "builtin.compressor",
        other => return Err(bad(format!("unknown fx kind {other:?}"))),
    };
    let params = o.get("settings").cloned().unwrap_or_else(|| json!({}));
    if !params.is_object() {
        return Err(bad("fx settings must be an object"));
    }
    Ok(json!({
        "id": str_field(o, "uuid")?,
        "enabled": o.get("on").and_then(Value::as_bool).unwrap_or(true),
        "type": ty,
        "params": params,
    }))
}

fn fx_list(o: &Map<String, Value>) -> Result<Vec<Value>, MigrationError> {
    match o.get("fx") {
        None => Ok(Vec::new()),
        Some(Value::Array(a)) => a.iter().map(fx_to_device).collect(),
        Some(_) => Err(bad("fx must be an array")),
    }
}

fn region_to_clip(r: &Value) -> Result<Value, MigrationError> {
    let o = obj(r, "region")?;
    let (fade_in, fade_out, curve) = match o.get("fades") {
        None | Some(Value::Null) => (0, 0, "equal_power"),
        Some(f) => {
            let f = obj(f, "fades")?;
            let curve = match f.get("curve").and_then(Value::as_str) {
                Some("lin") => "linear",
                Some("eqp") | None => "equal_power",
                Some(other) => return Err(bad(format!("unknown fade curve {other:?}"))),
            };
            (
                beats_to_ticks(num_field(f, "in")?)?,
                beats_to_ticks(num_field(f, "out")?)?,
                curve,
            )
        }
    };
    Ok(json!({
        "id": str_field(o, "uuid")?,
        "media": str_field(o, "source")?,
        "start_ticks": beats_to_ticks(num_field(o, "at_beats")?)?,
        "length_ticks": beats_to_ticks(num_field(o, "beats")?)?,
        "source_offset_frames": field(o, "offset")?.as_i64().ok_or_else(|| bad("offset must be an integer"))?,
        "gain_db": fader(o.get("gain"))?,
        "fade_in_ticks": fade_in,
        "fade_out_ticks": fade_out,
        "fade_shape": curve,
    }))
}

fn lane_to_track(l: &Value) -> Result<Value, MigrationError> {
    let o = obj(l, "lane")?;
    let clips = match o.get("regions") {
        None => Vec::new(),
        Some(Value::Array(a)) => a.iter().map(region_to_clip).collect::<Result<_, _>>()?,
        Some(_) => return Err(bad("regions must be an array")),
    };
    Ok(json!({
        "id": str_field(o, "uuid")?,
        "name": str_field(o, "title")?,
        "color": rgb_to_hex(field(o, "rgb")?)?,
        "kind": "audio",
        "volume_db": fader(o.get("fader_db"))?,
        "pan": o.get("balance").and_then(Value::as_f64).unwrap_or(0.0),
        "mute": o.get("muted").and_then(Value::as_bool).unwrap_or(false),
        "solo": o.get("soloed").and_then(Value::as_bool).unwrap_or(false),
        "clips": clips,
        "devices": fx_list(o)?,
    }))
}

/// Synthetic v0 → v1 (see the module docs for the v0 shape).
///
/// # Errors
/// [`MigrationError::BadInput`] if the input is not a well-formed v0 file.
pub fn v0_to_v1(root: Value) -> Result<Value, MigrationError> {
    let r = obj(&root, "root")?;
    if r.get("format").and_then(Value::as_str) != Some(V0_FORMAT_TAG) {
        return Err(bad("not a v0 project (format tag)"));
    }
    let song = obj(field(r, "song")?, "song")?;

    let mut media = Vec::new();
    for (id, m) in obj(field(song, "pool")?, "pool")? {
        let m = obj(m, "pool entry")?;
        let mut entry = Map::new();
        entry.insert("id".into(), Value::String(id.clone()));
        if let Some(rel @ Value::String(_)) = m.get("relative") {
            entry.insert("rel_path".into(), rel.clone());
        }
        entry.insert("abs_path".into(), str_field(m, "file")?);
        entry.insert("blake3".into(), str_field(m, "digest")?);
        entry.insert("channels".into(), field(m, "ch")?.clone());
        entry.insert("rate".into(), field(m, "hz")?.clone());
        entry.insert("frames".into(), field(m, "length")?.clone());
        media.push(Value::Object(entry));
    }

    let mut lp = Map::new();
    lp.insert(
        "enabled".into(),
        Value::Bool(
            song.get("looping")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        ),
    );
    match song.get("loop_beats") {
        None | Some(Value::Null) => {}
        Some(Value::Array(a)) if a.len() == 2 => {
            let s = a[0].as_f64().ok_or_else(|| bad("loop_beats start"))?;
            let e = a[1].as_f64().ok_or_else(|| bad("loop_beats end"))?;
            lp.insert("start_ticks".into(), json!(beats_to_ticks(s)?));
            lp.insert("end_ticks".into(), json!(beats_to_ticks(e)?));
        }
        Some(_) => return Err(bad("loop_beats must be [start, end] or null")),
    }

    let tracks = match song.get("lanes") {
        None => Vec::new(),
        Some(Value::Array(a)) => a.iter().map(lane_to_track).collect::<Result<_, _>>()?,
        Some(_) => return Err(bad("lanes must be an array")),
    };
    let main = match song.get("main_out") {
        Some(m) => {
            let m = obj(m, "main_out")?;
            json!({ "volume_db": fader(m.get("fader_db"))?, "devices": fx_list(m)? })
        }
        None => json!({ "volume_db": 0.0, "devices": [] }),
    };

    Ok(json!({
        "rizz": "project",
        "schema_version": 1,
        "app_version": r.get("writer").cloned().unwrap_or_else(|| json!("0.0.0")),
        "project": {
            "id": str_field(song, "uuid")?,
            "title": str_field(song, "name")?,
            "created_utc": str_field(song, "created")?,
            "modified_utc": str_field(song, "modified")?,
            "tempo_bpm": num_field(song, "bpm")?,
            "ppq": 960,
            "sample_rate_hint": 48000,
            "loop": Value::Object(lp),
            "media": media,
            "tracks": tracks,
            "master": main,
            "extensions": {},
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect() {
        assert_eq!(detect_version(&json!({"schema_version": 1})), Some(1));
        assert_eq!(detect_version(&json!({"schema_version": 7})), Some(7));
        assert_eq!(
            detect_version(&json!({"format": "rizzdaw-project", "version": 0})),
            Some(0)
        );
        assert_eq!(detect_version(&json!({"schema_version": "1"})), None);
        assert_eq!(detect_version(&json!({})), None);
    }

    #[test]
    fn identity_and_bad_paths() {
        let v = json!({"x": 1});
        assert_eq!(migrate(v.clone(), 1, 1).unwrap(), v);
        assert_eq!(
            migrate(v.clone(), 1, 0),
            Err(MigrationError::NoPath { from: 1, to: 0 })
        );
        assert_eq!(
            migrate(v, 0, 5),
            Err(MigrationError::NoPath { from: 0, to: 5 })
        );
    }

    #[test]
    fn beats_conversion() {
        assert_eq!(beats_to_ticks(4.0).unwrap(), 3840);
        assert_eq!(beats_to_ticks(0.5).unwrap(), 480);
        assert_eq!(beats_to_ticks(1.0 / 960.0 * 2.5).unwrap(), 3);
        assert!(beats_to_ticks(f64::NAN).is_err());
    }

    #[test]
    fn rejects_malformed_v0() {
        assert!(v0_to_v1(json!({"format": "other"})).is_err());
        assert!(v0_to_v1(json!({"format": "rizzdaw-project", "version": 0})).is_err());
        assert!(rgb_to_hex(&json!([1, 2])).is_err());
        assert!(rgb_to_hex(&json!([1, 2, 300])).is_err());
        assert_eq!(
            rgb_to_hex(&json!([255, 77, 141])).unwrap(),
            json!("#FF4D8D")
        );
    }
}
