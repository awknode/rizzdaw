//! Explicit mapping between `rizz-core` documents and the v1 DTOs
//! (SPEC §5.2, R-FILE-01, R-FILE-04, R-PLUG-04).
//!
//! - [`to_dto`] converts a [`Document`] (including CR-002 passthrough) to the file DTO.
//! - [`from_dto`] converts back, building the document only through
//!   `rizz-core`'s validating constructors, then running
//!   [`rizz_core::validate`]; documents with invariant errors are refused.

use std::collections::BTreeMap;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use rizz_core::document::{Blake3Hex, Blob, DocError, FadeShape, MediaRef, Rgb};
use rizz_core::validate::{Severity, validate};
use rizz_core::{
    BuiltinKind, Clip, ClipId, DeviceId, DeviceKind, DeviceSlot, Document, MasterBus, MediaId,
    ParamValues, PluginInstanceId, ProjectId, ProjectMeta, TempoBpm, Ticks, Track, TrackId,
    TrackKind,
};

use crate::dto::{
    ClipV1, DeviceV1, JsonMap, LoopV1, MasterV1, MediaV1, PPQ_V1, ParamValueV1, ProjectFileV1,
    ProjectV1, ROOT_TAG, TrackV1,
};
use crate::error::{LoadWarning, PersistError};

mod native;
mod passthrough;

/// The JSON `schema_version` this build writes (R-FILE-04).
pub const SCHEMA_VERSION: u32 = 1;
/// Device type string for CLAP plugins (§5.2).
pub const CLAP_TYPE: &str = "clap";

/// Maps enumerated parameter values between their choice index (in
/// [`ParamValues`]) and their persisted snake_case token (decision T-12/3).
///
/// Wave 2 provides an implementation backed by the `rizz-dsp` descriptors.
/// When no entry is known, values are written as numbers.
pub trait ParamCodec {
    /// CR-014: opt in only after checking the patch registry, source score,
    /// and compatibility print. Older hosts preserve the entire extension.
    /// The supplied track has its score clip but no modeled source yet on load.
    fn accepts_forge(
        &self,
        _doc: &Document,
        _track: &Track,
        _slot: &rizz_core::NativeInstrumentSlot,
    ) -> bool {
        false
    }

    /// Choice tokens for parameter `key` of device type `device_type`
    /// (`builtin.filter`, ...), or `None` for continuous/unknown parameters.
    fn choices(&self, device_type: &str, key: &str) -> Option<&'static [&'static str]>;

    /// Whether the current model interprets this numeric parameter as f32.
    /// Defaults to the v1 built-ins and any additional enum descriptors, so
    /// codecs implementing only `choices` continue to read old projects.
    fn models_number(&self, device_type: &str, key: &str) -> bool {
        match device_type {
            "builtin.gain_pan"
                if matches!(
                    key,
                    "gain_db" | "pan" | "phase_invert_l" | "phase_invert_r" | "mono"
                ) =>
            {
                true
            }
            "builtin.filter" if matches!(key, "mode" | "freq_hz" | "q" | "gain_db" | "slope") => {
                true
            }
            "builtin.compressor"
                if matches!(
                    key,
                    "threshold_db"
                        | "ratio"
                        | "knee_db"
                        | "attack_ms"
                        | "release_ms"
                        | "makeup_db"
                        | "mix"
                        | "detector"
                ) =>
            {
                true
            }
            _ => self.choices(device_type, key).is_some(),
        }
    }
}

/// A codec that knows no enumerated parameters (every value is a number).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoCodec;

impl ParamCodec for NoCodec {
    fn choices(&self, _device_type: &str, _key: &str) -> Option<&'static [&'static str]> {
        None
    }
}

/// A codec backed by `rizz-core` [`rizz_core::params::ParamDesc`] tables,
/// one per built-in kind.
#[derive(Debug, Clone, Copy, Default)]
pub struct DescriptorCodec {
    /// `(BuiltinKind, descriptor table)` pairs.
    pub tables: &'static [(BuiltinKind, &'static [rizz_core::params::ParamDesc])],
}

impl ParamCodec for DescriptorCodec {
    fn models_number(&self, device_type: &str, key: &str) -> bool {
        NoCodec.models_number(device_type, key)
            || self.tables.iter().any(|(kind, table)| {
                Some(*kind) == BuiltinKind::from_type_str(device_type)
                    && table.iter().any(|d| d.key == key)
            })
    }

    fn choices(&self, device_type: &str, key: &str) -> Option<&'static [&'static str]> {
        let kind = BuiltinKind::from_type_str(device_type)?;
        let (_, table) = self.tables.iter().find(|(k, _)| *k == kind)?;
        let d = table.iter().find(|d| d.key == key)?;
        d.is_discrete().then_some(d.choices)
    }
}

/// Compatibility view of unknown JSON fields and the read-only marker
/// (R-FILE-04, CR-002). Both also live on the document, so it is safe to
/// pass `Extensions::default()` on save, even after edits or undo.
///
/// Legacy maps can supplement missing fields. Embedded values take precedence
/// over these maps; modeled parameters supersede raw values. Entries for
/// deleted entities are ignored. Either read-only marker prevents saving.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Extensions {
    /// Unknown fields of the JSON root.
    pub root: JsonMap,
    /// Unknown fields of `project`.
    pub project: JsonMap,
    /// The `project.extensions` object, preserved verbatim.
    pub extensions: JsonMap,
    /// Unknown fields of `project.loop`.
    pub loop_: JsonMap,
    /// Unknown fields of `project.master`.
    pub master: JsonMap,
    /// Unknown fields per media entry.
    pub media: BTreeMap<MediaId, JsonMap>,
    /// Unknown fields per track.
    pub tracks: BTreeMap<TrackId, JsonMap>,
    /// Unknown fields per clip.
    pub clips: BTreeMap<ClipId, JsonMap>,
    /// Unknown fields per device.
    pub devices: BTreeMap<DeviceId, JsonMap>,
    /// Parameter values that could not be interpreted (unknown tokens or
    /// non-numeric values), per device; written back unless the document now
    /// holds a value for the same key.
    pub params: BTreeMap<DeviceId, JsonMap>,
    /// `Some(v)` when the file came from a newer schema `v`; saving is then
    /// refused with [`PersistError::ReadOnly`] (R-FILE-04).
    pub newer_schema: Option<u32>,
}

impl Extensions {
    /// Whether nothing is stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

// ---------------------------------------------------------------------------
// Document -> DTO
// ---------------------------------------------------------------------------

/// Converts a document to the v1 DTO.
///
/// # Errors
/// [`PersistError::ReadOnly`] for newer-schema documents or extensions;
/// [`PersistError::InvalidValue`] for invalid or conflicting passthrough;
/// [`PersistError::NonFiniteParam`] for NaN/infinite parameter values.
pub fn to_dto(
    doc: &Document,
    ext: &Extensions,
    codec: &dyn ParamCodec,
) -> Result<ProjectFileV1, PersistError> {
    let mut ext = passthrough::for_save(doc, ext)?;
    let meta = doc.meta();
    let (start_ticks, end_ticks) = match doc.loop_range() {
        Some((s, e)) => (Some(s.get()), Some(e.get())),
        None => (None, None),
    };
    let media = doc
        .media()
        .values()
        .map(|m| MediaV1 {
            id: m.id().as_uuid(),
            rel_path: m.path_relative().map(str::to_owned),
            abs_path: m.path_absolute().to_owned(),
            blake3: m.content_hash().as_str().to_owned(),
            channels: m.channels(),
            rate: m.native_rate(),
            frames: m.length_frames(),
            extra: ext.media.remove(&m.id()).unwrap_or_default(),
        })
        .collect();
    let mut tracks = Vec::with_capacity(doc.tracks().len());
    for t in doc.tracks() {
        let mut extra = ext.tracks.remove(&t.id()).unwrap_or_default();
        if let Some(slot) = t.native_instrument() {
            native::store(doc, t, slot, codec, &mut extra)?;
        }
        let clips = t
            .clips()
            .iter()
            .map(|c| ClipV1 {
                id: c.id().as_uuid(),
                media: c.media().as_uuid(),
                name: c.name().to_owned(),
                color: c.color().map(|c| c.to_string()),
                start_ticks: c.start().get(),
                length_ticks: c.length().get(),
                source_offset_frames: c.source_offset().get(),
                gain_db: c.gain_db(),
                fade_in_ticks: c.fade_in().get(),
                fade_out_ticks: c.fade_out().get(),
                fade_shape: fade_shape_str(c.fade_shape()).to_owned(),
                extra: ext.clips.remove(&c.id()).unwrap_or_default(),
            })
            .collect();
        tracks.push(TrackV1 {
            id: t.id().as_uuid(),
            name: t.name().to_owned(),
            color: t.color().to_string(),
            kind: track_kind_str(t.kind()).to_owned(),
            volume_db: t.volume_db(),
            pan: t.pan(),
            mute: t.mute(),
            solo: t.solo(),
            clips,
            devices: devices_to_dto(t.devices(), &mut ext, codec)?,
            extra,
        });
    }
    Ok(ProjectFileV1 {
        rizz: ROOT_TAG.to_owned(),
        schema_version: SCHEMA_VERSION,
        app_version: meta.app_version.clone(),
        project: ProjectV1 {
            id: meta.id.as_uuid(),
            title: meta.title.clone(),
            created_utc: meta.created_utc.clone(),
            modified_utc: meta.modified_utc.clone(),
            tempo_bpm: doc.tempo().get(),
            ppq: PPQ_V1,
            sample_rate_hint: doc.sample_rate_hint(),
            loop_: LoopV1 {
                enabled: doc.loop_enabled(),
                start_ticks,
                end_ticks,
                extra: std::mem::take(&mut ext.loop_),
            },
            media,
            tracks,
            master: MasterV1 {
                volume_db: doc.master().volume_db(),
                devices: devices_to_dto(doc.master().devices(), &mut ext, codec)?,
                extra: ext.master,
            },
            extensions: ext.extensions,
            extra: ext.project,
        },
        extra: ext.root,
    })
}

/// Verify against the actual snapshot, including its opaque data. Only when
/// legacy supplements or shadowed raw parameters change the effective data
/// do we need a second comparison, normalizing just the opaque fields.
pub(crate) fn matches_snapshot(
    doc: &Document,
    ext: &Extensions,
    loaded: &Document,
) -> Result<bool, PersistError> {
    if doc == loaded {
        return Ok(true);
    }
    let expected = passthrough::for_save(doc, ext)?;
    Ok(passthrough::attach(doc.clone(), &expected)? == *loaded)
}

fn devices_to_dto(
    devices: &[Arc<DeviceSlot>],
    ext: &mut Extensions,
    codec: &dyn ParamCodec,
) -> Result<Vec<DeviceV1>, PersistError> {
    devices
        .iter()
        .map(|d| device_to_dto(d, ext, codec))
        .collect()
}

/// Converts one device slot (also used by presets).
pub(crate) fn device_type_str(kind: &DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Builtin(b) => b.type_str(),
        DeviceKind::Clap { .. } => CLAP_TYPE,
    }
}

/// Encodes parameter values (index → token where the codec knows choices).
///
/// # Errors
/// [`PersistError::NonFiniteParam`] for NaN/infinite values.
pub(crate) fn params_to_dto(
    device: &str,
    device_type: &str,
    params: &ParamValues,
    codec: &dyn ParamCodec,
) -> Result<BTreeMap<String, ParamValueV1>, PersistError> {
    let mut out = BTreeMap::new();
    for (key, v) in params.iter() {
        if !v.is_finite() {
            return Err(PersistError::NonFiniteParam {
                device: device.to_owned(),
                key: key.to_owned(),
            });
        }
        let token = codec.choices(device_type, key).and_then(|choices| {
            let idx = v as usize;
            (v >= 0.0 && v.fract() == 0.0 && idx < choices.len()).then(|| choices[idx])
        });
        let value = match token {
            Some(t) => ParamValueV1::Token(t.to_owned()),
            None => ParamValueV1::Num(v),
        };
        out.insert(key.to_owned(), value);
    }
    Ok(out)
}

fn device_to_dto(
    d: &DeviceSlot,
    ext: &mut Extensions,
    codec: &dyn ParamCodec,
) -> Result<DeviceV1, PersistError> {
    let device_type = device_type_str(d.kind());
    let mut params = params_to_dto(&d.id().to_string(), device_type, d.params(), codec)?;
    if let Some(raw) = ext.params.remove(&d.id()) {
        for (k, v) in raw {
            params.entry(k).or_insert(ParamValueV1::Other(v));
        }
    }
    let (plugin_id, plugin_name, instance, state_b64) = match d.kind() {
        DeviceKind::Builtin(_) => (None, None, None, None),
        DeviceKind::Clap {
            plugin_id,
            plugin_name,
            instance,
            state,
        } => (
            Some(plugin_id.clone()),
            Some(plugin_name.clone()),
            Some(instance.as_uuid()),
            state.as_ref().map(|b| B64.encode(b.as_bytes())),
        ),
    };
    Ok(DeviceV1 {
        id: d.id().as_uuid(),
        enabled: d.enabled(),
        device_type: device_type.to_owned(),
        plugin_id,
        plugin_name,
        instance,
        state_b64,
        params,
        extra: ext.devices.remove(&d.id()).unwrap_or_default(),
    })
}

/// `"linear"` / `"equal_power"`.
#[must_use]
pub fn fade_shape_str(s: FadeShape) -> &'static str {
    match s {
        FadeShape::Linear => "linear",
        FadeShape::EqualPower => "equal_power",
    }
}

fn track_kind_str(k: TrackKind) -> &'static str {
    match k {
        TrackKind::Audio => "audio",
    }
}

// ---------------------------------------------------------------------------
// DTO -> Document
// ---------------------------------------------------------------------------

/// Result of [`from_dto`].
#[derive(Debug, Clone)]
pub struct Decoded {
    /// The document.
    pub document: Document,
    /// Compatibility view of the document's passthrough state.
    pub extensions: Extensions,
    /// Non-fatal findings.
    pub warnings: Vec<LoadWarning>,
}

fn doc_err(context: impl Into<String>) -> impl FnOnce(DocError) -> PersistError {
    let context = context.into();
    move |source| PersistError::Document { context, source }
}

/// Converts the v1 DTO to a document.
///
/// # Errors
/// [`PersistError`] for wrong root tag, PPQ, enum strings, invariant
/// violations, or base64 errors. The document is never partially returned.
pub fn from_dto(dto: ProjectFileV1, codec: &dyn ParamCodec) -> Result<Decoded, PersistError> {
    if dto.rizz != ROOT_TAG {
        return Err(PersistError::NotAProject);
    }
    let p = dto.project;
    if p.ppq != PPQ_V1 {
        return Err(PersistError::InvalidValue(format!(
            "unsupported ppq {} (expected {PPQ_V1})",
            p.ppq
        )));
    }
    let mut ext = Extensions {
        root: dto.extra,
        project: p.extra,
        extensions: p.extensions,
        loop_: p.loop_.extra,
        master: p.master.extra,
        newer_schema: (dto.schema_version > SCHEMA_VERSION).then_some(dto.schema_version),
        ..Extensions::default()
    };
    let mut warnings = Vec::new();

    let mut meta = ProjectMeta::new(
        ProjectId::from_uuid(p.id),
        p.title,
        p.created_utc,
        dto.app_version,
    );
    meta.modified_utc = p.modified_utc;
    let tempo = TempoBpm::new(p.tempo_bpm)
        .map_err(|e| PersistError::InvalidValue(format!("tempo_bpm: {e}")))?;
    let loop_range = match (p.loop_.start_ticks, p.loop_.end_ticks) {
        (Some(s), Some(e)) => Some((Ticks(s), Ticks(e))),
        (None, None) => None,
        _ => {
            return Err(PersistError::InvalidValue(
                "loop needs both start_ticks and end_ticks".into(),
            ));
        }
    };
    let mut doc = Document::new(meta)
        .with_tempo(tempo)
        .with_sample_rate_hint(p.sample_rate_hint)
        .with_loop(loop_range, p.loop_.enabled)
        .map_err(doc_err("loop"))?;

    for m in p.media {
        let id = MediaId::from_uuid(m.id);
        let ctx = format!("media {id}");
        let hash = Blake3Hex::new(m.blake3).map_err(doc_err(ctx.clone()))?;
        let media = MediaRef::new(id, m.abs_path, hash, m.channels, m.rate, m.frames)
            .map_err(doc_err(ctx.clone()))?
            .with_path_relative(m.rel_path);
        if doc.media().contains_key(&id) {
            return Err(PersistError::InvalidValue(format!("duplicate {ctx}")));
        }
        if !m.extra.is_empty() {
            ext.media.insert(id, m.extra);
        }
        doc = doc.with_media(Arc::new(media));
    }

    let mut tracks = Vec::with_capacity(p.tracks.len());
    for t in p.tracks {
        let id = TrackId::from_uuid(t.id);
        let ctx = format!("track {id}");
        if t.kind != "audio" {
            return Err(PersistError::InvalidValue(format!(
                "{ctx}: unknown track kind {:?}",
                t.kind
            )));
        }
        let color: Rgb = t.color.parse().map_err(doc_err(ctx.clone()))?;
        let mut clips = Vec::with_capacity(t.clips.len());
        for c in t.clips {
            clips.push(Arc::new(clip_from_dto(c, &mut ext)?));
        }
        let devices = devices_from_dto(t.devices, &mut ext, &mut warnings, codec)?;
        let track = Track::new(id, t.name, color)
            .with_volume_db(t.volume_db)
            .map_err(doc_err(ctx.clone()))?
            .with_pan(t.pan)
            .map_err(doc_err(ctx.clone()))?
            .with_mute(t.mute)
            .with_solo(t.solo)
            .with_clips(clips)
            .with_devices(devices);
        if !t.extra.is_empty() {
            ext.tracks.insert(id, t.extra);
        }
        tracks.push(Arc::new(track));
    }
    let master = MasterBus::new()
        .with_volume_db(p.master.volume_db)
        .map_err(doc_err("master"))?
        .with_devices(devices_from_dto(
            p.master.devices,
            &mut ext,
            &mut warnings,
            codec,
        )?);
    let doc = doc.with_tracks(tracks).with_master(Arc::new(master));

    let issues = validate(&doc);
    let (errors, warns): (Vec<_>, Vec<_>) = issues
        .into_iter()
        .partition(|i| i.severity == Severity::Error);
    if !errors.is_empty() {
        return Err(PersistError::Invalid(errors));
    }
    warnings.extend(warns.into_iter().map(LoadWarning::Validation));
    let doc = if ext.is_empty() {
        doc
    } else {
        native::lift(passthrough::attach(doc, &ext)?, &mut ext, codec)?
    };
    Ok(Decoded {
        document: doc,
        extensions: ext,
        warnings,
    })
}

fn clip_from_dto(c: ClipV1, ext: &mut Extensions) -> Result<Clip, PersistError> {
    let id = ClipId::from_uuid(c.id);
    let ctx = format!("clip {id}");
    let shape = match c.fade_shape.as_str() {
        "linear" => FadeShape::Linear,
        "equal_power" => FadeShape::EqualPower,
        other => {
            return Err(PersistError::InvalidValue(format!(
                "{ctx}: unknown fade_shape {other:?}"
            )));
        }
    };
    let color = c
        .color
        .as_deref()
        .map(str::parse::<Rgb>)
        .transpose()
        .map_err(doc_err(ctx.clone()))?;
    let clip = Clip::new(
        id,
        MediaId::from_uuid(c.media),
        Ticks(c.start_ticks),
        Ticks(c.length_ticks),
    )
    .and_then(|cl| cl.with_source_offset(rizz_core::Samples(c.source_offset_frames)))
    .and_then(|cl| cl.with_gain_db(c.gain_db))
    .and_then(|cl| cl.with_fades(Ticks(c.fade_in_ticks), Ticks(c.fade_out_ticks), shape))
    .map_err(doc_err(ctx))?
    .with_name(c.name)
    .with_color(color);
    if !c.extra.is_empty() {
        ext.clips.insert(id, c.extra);
    }
    Ok(clip)
}

fn devices_from_dto(
    devices: Vec<DeviceV1>,
    ext: &mut Extensions,
    warnings: &mut Vec<LoadWarning>,
    codec: &dyn ParamCodec,
) -> Result<Vec<Arc<DeviceSlot>>, PersistError> {
    devices
        .into_iter()
        .map(|d| device_from_dto(d, ext, warnings, codec).map(Arc::new))
        .collect()
}

/// Decodes parameter values; uninterpretable entries go to `raw`.
pub(crate) fn params_from_dto(
    device: &str,
    device_type: &str,
    params: BTreeMap<String, ParamValueV1>,
    codec: &dyn ParamCodec,
    raw: &mut JsonMap,
    warnings: &mut Vec<LoadWarning>,
) -> ParamValues {
    let mut out = ParamValues::new();
    for (key, v) in params {
        // Only known keys may round an integer or higher-precision float.
        // Everything else travels through the same opaque map as objects
        // and unknown tokens, including values beyond the range of f32.
        let v = match v {
            ParamValueV1::Other(serde_json::Value::Number(ref n))
                if codec.models_number(device_type, &key)
                    && let Some(f) = n.as_f64() =>
            {
                ParamValueV1::Num(f as f32)
            }
            value => value,
        };
        match v {
            ParamValueV1::Num(f) if f.is_finite() => out = out.with(key, f),
            ParamValueV1::Num(_) => warnings.push(LoadWarning::NonFiniteParam {
                device: device.to_owned(),
                key,
            }),
            ParamValueV1::Token(tok) => {
                match codec
                    .choices(device_type, &key)
                    .and_then(|c| c.iter().position(|t| *t == tok))
                {
                    Some(i) => out = out.with(key, i as f32),
                    None => {
                        warnings.push(LoadWarning::UninterpretedParam {
                            device: device.to_owned(),
                            key: key.clone(),
                        });
                        raw.insert(key, serde_json::Value::String(tok));
                    }
                }
            }
            ParamValueV1::Other(v) => {
                warnings.push(LoadWarning::UninterpretedParam {
                    device: device.to_owned(),
                    key: key.clone(),
                });
                raw.insert(key, v);
            }
        }
    }
    out
}

/// Decodes a base64 plugin state blob.
pub(crate) fn decode_state(ctx: &str, s: &str) -> Result<Blob, PersistError> {
    B64.decode(s)
        .map(Blob::new)
        .map_err(|e| PersistError::InvalidValue(format!("{ctx}: state_b64 is not base64 ({e})")))
}

fn device_from_dto(
    d: DeviceV1,
    ext: &mut Extensions,
    warnings: &mut Vec<LoadWarning>,
    codec: &dyn ParamCodec,
) -> Result<DeviceSlot, PersistError> {
    let id = DeviceId::from_uuid(d.id);
    let ctx = format!("device {id}");
    let kind = if d.device_type == CLAP_TYPE {
        let plugin_id = d
            .plugin_id
            .ok_or_else(|| PersistError::InvalidValue(format!("{ctx}: clap without plugin_id")))?;
        let instance = match d.instance {
            Some(u) => PluginInstanceId::from_uuid(u),
            None => {
                warnings.push(LoadWarning::MissingPluginInstance {
                    device: id.to_string(),
                });
                PluginInstanceId::new()
            }
        };
        let state = d
            .state_b64
            .as_deref()
            .map(|s| decode_state(&ctx, s))
            .transpose()?;
        DeviceKind::Clap {
            plugin_name: d.plugin_name.unwrap_or_default(),
            plugin_id,
            instance,
            state,
        }
    } else {
        let kind = BuiltinKind::from_type_str(&d.device_type).ok_or_else(|| {
            PersistError::InvalidValue(format!("{ctx}: unknown device type {:?}", d.device_type))
        })?;
        if d.plugin_id.is_some()
            || d.plugin_name.is_some()
            || d.instance.is_some()
            || d.state_b64.is_some()
        {
            return Err(PersistError::InvalidValue(format!(
                "{ctx}: plugin fields on a built-in device"
            )));
        }
        DeviceKind::Builtin(kind)
    };
    let mut raw = JsonMap::new();
    let params = params_from_dto(
        &id.to_string(),
        &d.device_type,
        d.params,
        codec,
        &mut raw,
        warnings,
    );
    if !raw.is_empty() {
        ext.params.insert(id, raw);
    }
    if !d.extra.is_empty() {
        ext.devices.insert(id, d.extra);
    }
    Ok(DeviceSlot::new(id, kind)
        .with_enabled(d.enabled)
        .with_params(params))
}
