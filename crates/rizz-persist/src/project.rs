//! In-memory encode/decode of whole projects: `.rizz` containers and
//! `.rizz.json` debug exports (SPEC §5.2, R-FILE-01, R-FILE-04).

use std::path::Path;
use std::sync::Arc;

use rizz_core::Document;
use serde_json::Value;

use crate::container;
use crate::dto::ProjectFileV1;
use crate::error::{LoadWarning, PersistError};
use crate::mapping::{Extensions, ParamCodec, SCHEMA_VERSION, from_dto, to_dto};
use crate::migrate::{detect_version, migrate};

pub(crate) mod score_bounds;

/// On-disk encoding of a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileFormat {
    /// `.rizz`: the compressed, hashed container (§5.2).
    Rizz,
    /// `.rizz.json`: uncompressed pretty JSON, same schema (debug export).
    Json,
}

impl FileFormat {
    /// Picks the format from a path: `*.rizz.json` / `*.json` → JSON,
    /// anything else → `.rizz`.
    #[must_use]
    pub fn from_path(path: &Path) -> Self {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if name.ends_with(".json") {
            Self::Json
        } else {
            Self::Rizz
        }
    }
}

/// A successfully loaded project.
#[derive(Debug, Clone)]
pub struct LoadedProject {
    /// The document snapshot.
    pub document: Arc<Document>,
    /// Compatibility view; the snapshot itself carries the passthrough data.
    pub extensions: Extensions,
    /// The schema version found in the file (before migration).
    pub source_schema_version: u32,
    /// `true` if the file was written by a newer schema: show the banner
    /// "Created with a newer RizzDAW; saving is disabled." (R-FILE-04).
    pub read_only: bool,
    /// Non-fatal findings to show the user.
    pub warnings: Vec<LoadWarning>,
}

/// The read-only banner text (R-FILE-04).
pub const READ_ONLY_BANNER: &str = "Created with a newer RizzDAW; saving is disabled.";

/// Serializes a document to its v1 JSON value.
///
/// # Errors
/// See [`to_dto`].
pub fn to_json_value(
    doc: &Document,
    ext: &Extensions,
    codec: &dyn ParamCodec,
) -> Result<Value, PersistError> {
    let dto = to_dto(doc, ext, codec)?;
    serde_json::to_value(dto).map_err(|e| PersistError::Schema(e.to_string()))
}

/// Serializes a document to UTF-8 JSON bytes (`pretty` for `.rizz.json`).
///
/// # Errors
/// See [`to_dto`].
pub fn to_json_bytes(
    doc: &Document,
    ext: &Extensions,
    codec: &dyn ParamCodec,
    pretty: bool,
) -> Result<Vec<u8>, PersistError> {
    let dto = to_dto(doc, ext, codec)?;
    let r = if pretty {
        serde_json::to_vec_pretty(&dto)
    } else {
        serde_json::to_vec(&dto)
    };
    let bytes = r.map_err(|e| PersistError::Schema(e.to_string()))?;
    score_bounds::for_save(bytes, doc)
}

/// Encodes a document as a `.rizz` container (compact JSON, zstd level 9).
///
/// # Errors
/// See [`to_dto`]; compression failures map to [`PersistError::Schema`].
pub fn encode_rizz(
    doc: &Document,
    ext: &Extensions,
    codec: &dyn ParamCodec,
) -> Result<Vec<u8>, PersistError> {
    let json = to_json_bytes(doc, ext, codec, false)?;
    container::encode(&json).map_err(|e| PersistError::Schema(format!("compression failed: {e}")))
}

/// Encodes a document in the given format.
///
/// # Errors
/// See [`encode_rizz`].
pub fn encode(
    doc: &Document,
    ext: &Extensions,
    codec: &dyn ParamCodec,
    format: FileFormat,
) -> Result<Vec<u8>, PersistError> {
    match format {
        FileFormat::Rizz => encode_rizz(doc, ext, codec),
        FileFormat::Json => to_json_bytes(doc, ext, codec, true),
    }
}

/// Decodes a parsed JSON root: detects the schema version, migrates older
/// files, opens newer ones read-only, and maps to a document.
///
/// # Errors
/// [`PersistError`] naming what failed; nothing is partially loaded.
pub fn decode_json_value(
    root: Value,
    codec: &dyn ParamCodec,
) -> Result<LoadedProject, PersistError> {
    if !root.is_object() {
        return Err(PersistError::NotAProject);
    }
    let is_v1_shape = root.get("rizz").is_some();
    if is_v1_shape && root.get("rizz").and_then(Value::as_str) != Some("project") {
        return Err(PersistError::NotAProject);
    }
    let version = match detect_version(&root) {
        Some(v) => v,
        None if is_v1_shape => return Err(PersistError::MissingSchemaVersion),
        None => return Err(PersistError::NotAProject),
    };
    let (root, read_only) = if version < SCHEMA_VERSION {
        (migrate(root, version, SCHEMA_VERSION)?, false)
    } else {
        (root, version > SCHEMA_VERSION)
    };
    let dto: ProjectFileV1 = match serde_json::from_value(root) {
        Ok(d) => d,
        Err(_) if read_only => {
            return Err(PersistError::UnsupportedNewerSchema {
                found: version,
                supported: SCHEMA_VERSION,
            });
        }
        Err(e) => return Err(PersistError::Schema(e.to_string())),
    };
    // Preserve the actual schema version so the snapshot itself stays read-only.
    let decoded = match from_dto(dto, codec) {
        Ok(d) => d,
        Err(_) if read_only => {
            return Err(PersistError::UnsupportedNewerSchema {
                found: version,
                supported: SCHEMA_VERSION,
            });
        }
        Err(e) => return Err(e),
    };
    Ok(LoadedProject {
        document: Arc::new(decoded.document),
        extensions: decoded.extensions,
        source_schema_version: version,
        read_only,
        warnings: decoded.warnings,
    })
}

/// Decodes `.rizz.json` bytes.
///
/// # Errors
/// [`PersistError::Json`] for invalid JSON, else see [`decode_json_value`].
pub fn decode_json(bytes: &[u8], codec: &dyn ParamCodec) -> Result<LoadedProject, PersistError> {
    let root: Value =
        serde_json::from_slice(bytes).map_err(|e| PersistError::Json(e.to_string()))?;
    let checked = score_bounds::CheckedCodec::new(bytes, &root, codec)?;
    let mut loaded = decode_json_value(root, &checked)?;
    checked.restore(&mut loaded)?;
    Ok(loaded)
}

/// Decodes `.rizz` container bytes (all container checks first).
///
/// # Errors
/// [`PersistError::Container`] naming the failed check, else see [`decode_json`].
pub fn decode_rizz(bytes: &[u8], codec: &dyn ParamCodec) -> Result<LoadedProject, PersistError> {
    let json = container::decode(bytes)?;
    decode_json(&json, codec)
}

/// Decodes either format, sniffing the container magic (so `open` and
/// `validate` accept both `.rizz` and `.rizz.json`, R-FILE-01).
///
/// # Errors
/// See [`decode_rizz`] and [`decode_json`].
pub fn decode_any(bytes: &[u8], codec: &dyn ParamCodec) -> Result<LoadedProject, PersistError> {
    if container::has_magic(bytes) {
        decode_rizz(bytes, codec)
    } else {
        let trimmed = bytes.trim_ascii_start();
        let trimmed = trimmed.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(trimmed);
        // A UTF-8 marker can precede the JSON document's own whitespace.
        // Leave that whitespace for the parser to validate.
        if trimmed.trim_ascii_start().first() == Some(&b'{') {
            decode_json(trimmed, codec)
        } else {
            // Neither a container nor JSON: report the container check.
            Err(container::decode(bytes)
                .err()
                .map_or(PersistError::NotAProject, PersistError::Container))
        }
    }
}

/// Errors from [`open_project`].
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// Reading the file failed.
    #[error("could not read {path}: {source}")]
    Io {
        /// The path.
        path: String,
        /// The I/O error.
        source: std::io::Error,
    },
    /// The contents are invalid.
    #[error(transparent)]
    Persist(#[from] PersistError),
}

/// Reads and decodes a `.rizz` or `.rizz.json` file.
///
/// # Errors
/// [`OpenError`].
pub fn open_project(path: &Path, codec: &dyn ParamCodec) -> Result<LoadedProject, OpenError> {
    Ok(decode_any(&read_project(path)?, codec)?)
}

/// Decode a project and return the BLAKE3 hex digest of the same snapshot.
/// Editors use this digest to guard subsequent saves against sibling writers.
///
/// # Errors
/// [`OpenError`] as for [`open_project`].
pub fn open_project_with_digest(
    path: &Path,
    codec: &dyn ParamCodec,
) -> Result<(LoadedProject, String), OpenError> {
    let bytes = read_project(path)?;
    Ok((decode_any(&bytes, codec)?, blake3::hash(&bytes).to_string()))
}

fn read_project(path: &Path) -> Result<Vec<u8>, OpenError> {
    std::fs::read(path).map_err(|source| OpenError::Io {
        path: path.display().to_string(),
        source,
    })
}
