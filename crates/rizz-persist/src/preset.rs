//! `.rizzpreset` device presets (SPEC §5.3, R-FILE-06).
//!
//! UTF-8 JSON, uncompressed:
//! `{"rizz":"preset","schema_version":1,"device_type":"builtin.compressor"|"clap",
//!   "plugin_id"?:…, "name":…, "params"?:{…}, "state_b64"?:…}`.
//! Unknown fields are preserved in [`Preset::extra`]. Applying a preset
//! produces a new [`DeviceSlot`]; the caller wraps it in one undoable edit.

use std::collections::BTreeMap;
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use rizz_core::document::Blob;
use rizz_core::{BuiltinKind, DeviceKind, DeviceSlot, ParamValues};
use serde::{Deserialize, Serialize};

use crate::dto::{JsonMap, ParamValueV1};
use crate::error::{LoadWarning, PersistError};
use crate::mapping::{
    CLAP_TYPE, ParamCodec, decode_state, device_type_str, params_from_dto, params_to_dto,
};

/// Preset `schema_version` written by this build.
pub const PRESET_SCHEMA_VERSION: u32 = 1;
/// File extension.
pub const PRESET_EXTENSION: &str = "rizzpreset";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PresetFileV1 {
    rizz: String,
    schema_version: u32,
    device_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plugin_id: Option<String>,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    params: Option<BTreeMap<String, ParamValueV1>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    state_b64: Option<String>,
    #[serde(flatten)]
    extra: JsonMap,
}

/// A device preset.
#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    /// `builtin.*` or `clap`.
    pub device_type: String,
    /// CLAP plugin id (CLAP presets only).
    pub plugin_id: Option<String>,
    /// Preset name.
    pub name: String,
    /// Parameter values, if stored.
    pub params: Option<ParamValues>,
    /// Plugin state blob (CLAP presets only).
    pub state: Option<Blob>,
    /// Unknown fields, preserved on re-save; also holds uninterpretable
    /// parameter values under `"params"` merging rules of the project format.
    pub extra: JsonMap,
    /// Uninterpretable parameter values (written back on save).
    pub raw_params: JsonMap,
}

/// Errors applying a preset to a device.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PresetApplyError {
    /// The preset is for a different device type or plugin.
    #[error("preset is for {preset}, not {device}")]
    Mismatch {
        /// Preset target.
        preset: String,
        /// Device type.
        device: String,
    },
}

impl Preset {
    /// Captures a preset from a device slot (params always; state for CLAP).
    #[must_use]
    pub fn from_device(slot: &DeviceSlot, name: impl Into<String>) -> Self {
        let (plugin_id, state) = match slot.kind() {
            DeviceKind::Builtin(_) => (None, None),
            DeviceKind::Clap {
                plugin_id, state, ..
            } => (Some(plugin_id.clone()), state.clone()),
        };
        Self {
            device_type: device_type_str(slot.kind()).to_owned(),
            plugin_id,
            name: name.into(),
            params: Some(slot.params().clone()),
            state,
            extra: JsonMap::new(),
            raw_params: JsonMap::new(),
        }
    }

    fn target(&self) -> String {
        match &self.plugin_id {
            Some(p) => format!("{} {p}", self.device_type),
            None => self.device_type.clone(),
        }
    }

    /// Returns `slot` with this preset applied (same id and enabled state).
    /// Params replace the slot's params when present; CLAP state replaces
    /// the plugin state when present.
    ///
    /// # Errors
    /// [`PresetApplyError::Mismatch`] if the device type or plugin id differ.
    pub fn apply_to(&self, slot: &DeviceSlot) -> Result<DeviceSlot, PresetApplyError> {
        let mismatch = || PresetApplyError::Mismatch {
            preset: self.target(),
            device: device_type_str(slot.kind()).to_owned(),
        };
        let kind = match slot.kind() {
            DeviceKind::Builtin(b) => {
                if BuiltinKind::from_type_str(&self.device_type) != Some(*b) {
                    return Err(mismatch());
                }
                slot.kind().clone()
            }
            DeviceKind::Clap {
                plugin_id,
                plugin_name,
                instance,
                state,
            } => {
                if self.device_type != CLAP_TYPE || self.plugin_id.as_ref() != Some(plugin_id) {
                    return Err(mismatch());
                }
                DeviceKind::Clap {
                    plugin_id: plugin_id.clone(),
                    plugin_name: plugin_name.clone(),
                    instance: *instance,
                    state: self.state.clone().or_else(|| state.clone()),
                }
            }
        };
        let mut out = slot.clone().with_kind(kind);
        if let Some(p) = &self.params {
            out = out.with_params(p.clone());
        }
        Ok(out)
    }

    /// Serializes to pretty UTF-8 JSON.
    ///
    /// # Errors
    /// [`PersistError::NonFiniteParam`] for NaN/infinite parameter values.
    pub fn to_json(&self, codec: &dyn ParamCodec) -> Result<Vec<u8>, PersistError> {
        let params = match &self.params {
            Some(p) => {
                let mut m = params_to_dto("preset", &self.device_type, p, codec)?;
                for (k, v) in &self.raw_params {
                    m.entry(k.clone())
                        .or_insert_with(|| ParamValueV1::Other(v.clone()));
                }
                Some(m)
            }
            None => None,
        };
        let file = PresetFileV1 {
            rizz: "preset".into(),
            schema_version: PRESET_SCHEMA_VERSION,
            device_type: self.device_type.clone(),
            plugin_id: self.plugin_id.clone(),
            name: self.name.clone(),
            params,
            state_b64: self.state.as_ref().map(|b| B64.encode(b.as_bytes())),
            extra: self.extra.clone(),
        };
        serde_json::to_vec_pretty(&file).map_err(|e| PersistError::Schema(e.to_string()))
    }

    /// Parses preset JSON; returns the preset and non-fatal warnings.
    ///
    /// # Errors
    /// [`PersistError`] for invalid JSON, a wrong root tag, an unsupported
    /// schema version, an unknown device type, or bad base64.
    pub fn from_json(
        bytes: &[u8],
        codec: &dyn ParamCodec,
    ) -> Result<(Self, Vec<LoadWarning>), PersistError> {
        let f: PresetFileV1 =
            serde_json::from_slice(bytes).map_err(|e| PersistError::Json(e.to_string()))?;
        if f.rizz != "preset" {
            return Err(PersistError::InvalidValue("not a RizzDAW preset".into()));
        }
        if f.schema_version != PRESET_SCHEMA_VERSION {
            return Err(PersistError::UnsupportedNewerSchema {
                found: f.schema_version,
                supported: PRESET_SCHEMA_VERSION,
            });
        }
        if f.device_type != CLAP_TYPE && BuiltinKind::from_type_str(&f.device_type).is_none() {
            return Err(PersistError::InvalidValue(format!(
                "unknown device type {:?}",
                f.device_type
            )));
        }
        if f.device_type == CLAP_TYPE && f.plugin_id.is_none() {
            return Err(PersistError::InvalidValue(
                "clap preset without plugin_id".into(),
            ));
        }
        let mut warnings = Vec::new();
        let mut raw = JsonMap::new();
        let params = f
            .params
            .map(|p| params_from_dto("preset", &f.device_type, p, codec, &mut raw, &mut warnings));
        let state = f
            .state_b64
            .as_deref()
            .map(|s| decode_state("preset", s))
            .transpose()?;
        Ok((
            Self {
                device_type: f.device_type,
                plugin_id: f.plugin_id,
                name: f.name,
                params,
                state,
                extra: f.extra,
                raw_params: raw,
            },
            warnings,
        ))
    }

    /// Writes the preset to `path` (atomically via temp file + rename).
    ///
    /// # Errors
    /// Encoding errors or I/O errors (as [`PersistError::Schema`] text).
    pub fn write_file(&self, path: &Path, codec: &dyn ParamCodec) -> Result<(), PersistError> {
        let bytes = self.to_json(codec)?;
        let tmp = path.with_file_name(format!(
            "{}.tmp-{}",
            path.file_name().unwrap_or_default().to_string_lossy(),
            &uuid::Uuid::new_v4().simple().to_string()[..16]
        ));
        let io = |e: std::io::Error| PersistError::Schema(format!("{}: {e}", path.display()));
        let r = (|| {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&bytes)?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&tmp, path)
        })();
        if r.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        r.map_err(io)
    }

    /// Reads a preset file.
    ///
    /// # Errors
    /// I/O errors (as [`PersistError::Schema`] text) or see [`Self::from_json`].
    pub fn read_file(
        path: &Path,
        codec: &dyn ParamCodec,
    ) -> Result<(Self, Vec<LoadWarning>), PersistError> {
        let bytes = std::fs::read(path)
            .map_err(|e| PersistError::Schema(format!("{}: {e}", path.display())))?;
        Self::from_json(&bytes, codec)
    }
}
