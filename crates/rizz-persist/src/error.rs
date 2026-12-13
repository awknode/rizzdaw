//! Load/encode errors and load warnings (SPEC §5.2, §8, R-FILE-01, R-FILE-04).

use rizz_core::document::DocError;
use rizz_core::validate::Issue;

use crate::container::ContainerError;
use crate::migrate::MigrationError;

/// Errors from decoding or encoding a project (not I/O; see
/// [`crate::save::SaveError`] for the save procedure).
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PersistError {
    /// The binary container failed a check (names the check, §5.2).
    #[error(transparent)]
    Container(#[from] ContainerError),
    /// The payload is not valid UTF-8 JSON.
    #[error("Invalid or damaged project: payload is not valid JSON ({0})")]
    Json(String),
    /// The JSON root is not a RizzDAW project (`"rizz" != "project"`).
    #[error("Invalid or damaged project: not a RizzDAW project file")]
    NotAProject,
    /// `schema_version` missing or not an unsigned integer.
    #[error("Invalid or damaged project: missing or invalid schema_version")]
    MissingSchemaVersion,
    /// A newer-schema file could not be read even in read-only mode.
    #[error(
        "project schema_version {found} is newer than supported ({supported}) and cannot be read"
    )]
    UnsupportedNewerSchema {
        /// Version in the file.
        found: u32,
        /// Highest supported version.
        supported: u32,
    },
    /// The JSON does not match the v1 schema (missing field, wrong type...).
    #[error("Invalid or damaged project: schema mismatch ({0})")]
    Schema(String),
    /// A migration step failed.
    #[error(transparent)]
    Migration(#[from] MigrationError),
    /// A value violates a document invariant.
    #[error("Invalid or damaged project: {context}: {source}")]
    Document {
        /// Where (e.g. `clip 6f1c…`).
        context: String,
        /// The violated invariant.
        source: DocError,
    },
    /// A field has an invalid value (unknown enum string, bad UUID...).
    #[error("Invalid or damaged project: {0}")]
    InvalidValue(String),
    /// The document has §3.2 invariant errors (persistence refuses to open it).
    #[error("Invalid or damaged project: {} invariant error(s), first: {}", .0.len(), .0.first().map(ToString::to_string).unwrap_or_default())]
    Invalid(Vec<Issue>),
    /// A parameter value is NaN or infinite; such values are never written.
    #[error("cannot save non-finite parameter value for {key:?} on device {device}")]
    NonFiniteParam {
        /// Device id.
        device: String,
        /// Parameter key.
        key: String,
    },
    /// The document was loaded from a newer schema and is read-only (R-FILE-04).
    #[error("Created with a newer RizzDAW; saving is disabled.")]
    ReadOnly,
}

/// Non-fatal findings while loading (shown to the user; the document opens).
#[derive(Debug, Clone, PartialEq)]
pub enum LoadWarning {
    /// A compatibility WAV has missing or mismatched pattern provenance.
    Backing {
        /// The source clip, which may share media with a different pattern.
        clip: rizz_core::ClipId,
        /// Legacy media with no key, rather than a known mismatch.
        unverified: bool,
    },
    /// A parameter value was non-finite (or overflowed f32) and was dropped;
    /// consumers fall back to the descriptor default (decision T-12/4).
    NonFiniteParam {
        /// Device id.
        device: String,
        /// Parameter key.
        key: String,
    },
    /// A parameter value could not be interpreted (unknown enum token or a
    /// non-numeric value); it is preserved verbatim for re-save.
    UninterpretedParam {
        /// Device id.
        device: String,
        /// Parameter key.
        key: String,
    },
    /// A CLAP device had no `instance` id; a fresh one was assigned.
    MissingPluginInstance {
        /// Device id.
        device: String,
    },
    /// A §3.2 validation warning (for example a source range exceeding the media).
    Validation(Issue),
}
