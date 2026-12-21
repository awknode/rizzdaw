//! CR-002. Only the persistence boundary interprets this text. Single-object
//! nodes store their extra fields directly. Document and device nodes need
//! separate namespaces for the multiple JSON objects they represent. None of
//! these internal envelopes appear in the file.

use std::sync::Arc;

use rizz_core::{DeviceSlot, Document, Passthrough};
use serde::{Deserialize, Serialize};

use super::{Extensions, JsonMap, PersistError};

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct DocumentData {
    #[serde(skip_serializing_if = "JsonMap::is_empty")]
    root: JsonMap,
    #[serde(skip_serializing_if = "JsonMap::is_empty")]
    project: JsonMap,
    #[serde(skip_serializing_if = "JsonMap::is_empty")]
    extensions: JsonMap,
    #[serde(rename = "loop", skip_serializing_if = "JsonMap::is_empty")]
    loop_: JsonMap,
    #[serde(skip_serializing_if = "Option::is_none")]
    newer_schema: Option<u32>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct DeviceData {
    #[serde(skip_serializing_if = "JsonMap::is_empty")]
    extra: JsonMap,
    #[serde(skip_serializing_if = "JsonMap::is_empty")]
    params: JsonMap,
}

fn invalid(e: serde_json::Error) -> PersistError {
    PersistError::InvalidValue(format!("invalid passthrough: {e}"))
}

pub(super) fn pack(data: &impl Serialize) -> Result<Passthrough, PersistError> {
    let mut value = serde_json::to_value(data).map_err(invalid)?;
    if value.as_object().is_some_and(JsonMap::is_empty) {
        return Ok(Passthrough::default());
    }
    value.sort_all_objects();
    serde_json::to_string(&value)
        .map(Passthrough::from_json)
        .map_err(invalid)
}

fn unpack<T: serde::de::DeserializeOwned + Default>(data: &Passthrough) -> Result<T, PersistError> {
    match data.as_json() {
        None => Ok(T::default()),
        Some(text) => {
            let map: JsonMap = serde_json::from_str(text).map_err(invalid)?;
            serde_json::from_value(map.into()).map_err(invalid)
        }
    }
}

impl Extensions {
    /// Transfer one `project.extensions` key to the caller's side map before
    /// creating an editor. Use for data managed outside arrangement undo.
    /// The embedded value wins on transfer, just as it would on save. All
    /// other opaque fields and the embedded schema guard stay on the document.
    /// **Pass this map on every subsequent save** of the returned document.
    ///
    /// # Errors
    /// Returns [`PersistError::InvalidValue`] for malformed passthrough data.
    pub fn detach_project_extension(
        &mut self,
        doc: Arc<Document>,
        key: &str,
    ) -> Result<Arc<Document>, PersistError> {
        let mut data: DocumentData = unpack(doc.passthrough())?;
        let Some(value) = data.extensions.remove(key) else {
            return Ok(doc);
        };
        let remaining = pack(&data)?;
        self.extensions.insert(key.to_owned(), value);
        Ok(Arc::new(
            Arc::unwrap_or_clone(doc).with_passthrough(remaining),
        ))
    }
}

// Never let a flattened map inject duplicate (or omitted optional) DTO
// fields. The model owns these keys. Embedded data wins over a stale side
// map; legacy callers can still supply additional, non-conflicting fields.
fn merge(
    mut data: JsonMap,
    legacy: Option<&JsonMap>,
    modeled: &[&str],
) -> Result<JsonMap, PersistError> {
    if let Some(legacy) = legacy {
        for (key, value) in legacy {
            if !data.contains_key(key) {
                data.insert(key.clone(), value.clone());
            }
        }
    }
    if let Some(key) = data.keys().find(|k| modeled.contains(&k.as_str())) {
        return Err(PersistError::InvalidValue(format!(
            "passthrough conflicts with modeled field {key:?}"
        )));
    }
    Ok(data)
}

fn project_data(doc: &Document, legacy: &Extensions) -> Result<DocumentData, PersistError> {
    if legacy.newer_schema.is_some() {
        return Err(PersistError::ReadOnly);
    }
    let data: DocumentData = unpack(doc.passthrough())?;
    if data.newer_schema.is_some() {
        return Err(PersistError::ReadOnly);
    }
    Ok(DocumentData {
        root: merge(
            data.root,
            Some(&legacy.root),
            &["rizz", "schema_version", "app_version", "project"],
        )?,
        project: merge(
            data.project,
            Some(&legacy.project),
            &[
                "id",
                "title",
                "created_utc",
                "modified_utc",
                "tempo_bpm",
                "ppq",
                "sample_rate_hint",
                "loop",
                "media",
                "tracks",
                "master",
                "extensions",
            ],
        )?,
        extensions: merge(data.extensions, Some(&legacy.extensions), &[])?,
        loop_: merge(
            data.loop_,
            Some(&legacy.loop_),
            &["enabled", "start_ticks", "end_ticks"],
        )?,
        newer_schema: None,
    })
}

fn device_data(slot: &DeviceSlot, legacy: &Extensions) -> Result<DeviceData, PersistError> {
    let data: DeviceData = unpack(slot.passthrough())?;
    let id = slot.id();
    let mut params = merge(data.params, legacy.params.get(&id), &[])?;
    // A SetParam edit supersedes an earlier uninterpretable token/value.
    // Keep the original in the undo snapshot, never in the saved file.
    params.retain(|key, _| slot.params().get(key).is_none());
    Ok(DeviceData {
        extra: merge(
            data.extra,
            legacy.devices.get(&id),
            &[
                "id",
                "enabled",
                "type",
                "plugin_id",
                "plugin_name",
                "instance",
                "state_b64",
                "params",
            ],
        )?,
        params,
    })
}

pub(super) fn for_save(doc: &Document, legacy: &Extensions) -> Result<Extensions, PersistError> {
    let data = project_data(doc, legacy)?;
    let mut ext = Extensions {
        root: data.root,
        project: data.project,
        extensions: data.extensions,
        loop_: data.loop_,
        master: merge(
            unpack(doc.master().passthrough())?,
            Some(&legacy.master),
            &["volume_db", "devices"],
        )?,
        ..Extensions::default()
    };
    for m in doc.media().values() {
        let fields = merge(
            unpack(m.passthrough())?,
            legacy.media.get(&m.id()),
            &[
                "id", "rel_path", "abs_path", "blake3", "channels", "rate", "frames",
            ],
        )?;
        if !fields.is_empty() {
            ext.media.insert(m.id(), fields);
        }
    }
    for t in doc.tracks() {
        let fields = merge(
            unpack(t.passthrough())?,
            legacy.tracks.get(&t.id()),
            &[
                "id",
                "name",
                "color",
                "kind",
                "volume_db",
                "pan",
                "mute",
                "solo",
                "clips",
                "devices",
            ],
        )?;
        if !fields.is_empty() {
            ext.tracks.insert(t.id(), fields);
        }
        for c in t.clips() {
            let fields = merge(
                unpack(c.passthrough())?,
                legacy.clips.get(&c.id()),
                &[
                    "id",
                    "media",
                    "name",
                    "color",
                    "start_ticks",
                    "length_ticks",
                    "source_offset_frames",
                    "gain_db",
                    "fade_in_ticks",
                    "fade_out_ticks",
                    "fade_shape",
                ],
            )?;
            if !fields.is_empty() {
                ext.clips.insert(c.id(), fields);
            }
        }
    }
    for d in doc
        .tracks()
        .iter()
        .flat_map(|t| t.devices())
        .chain(doc.master().devices())
    {
        let fields = device_data(d, legacy)?;
        if !fields.extra.is_empty() {
            ext.devices.insert(d.id(), fields.extra);
        }
        if !fields.params.is_empty() {
            ext.params.insert(d.id(), fields.params);
        }
    }
    Ok(ext)
}

fn attach_devices(
    devices: &[Arc<DeviceSlot>],
    ext: &Extensions,
) -> Result<Vec<Arc<DeviceSlot>>, PersistError> {
    devices
        .iter()
        .map(|d| {
            let extra = ext.devices.get(&d.id());
            let params = ext.params.get(&d.id());
            if extra.is_none() && params.is_none() && d.passthrough().is_empty() {
                return Ok(Arc::clone(d));
            }
            let data = pack(&DeviceData {
                extra: extra.cloned().unwrap_or_default(),
                params: params.cloned().unwrap_or_default(),
            })?;
            Ok(Arc::new((**d).clone().with_passthrough(data)))
        })
        .collect()
}

/// Attach just the opaque parts of the file to an otherwise intact snapshot.
/// Also used to compute the comparison snapshot for legacy supplements or
/// shadowed raw parameters, without round-tripping modeled data through JSON.
pub(super) fn attach(mut doc: Document, ext: &Extensions) -> Result<Document, PersistError> {
    let project = pack(&DocumentData {
        root: ext.root.clone(),
        project: ext.project.clone(),
        extensions: ext.extensions.clone(),
        loop_: ext.loop_.clone(),
        newer_schema: ext.newer_schema,
    })?;
    doc = doc.with_passthrough(project);
    for (id, fields) in &ext.media {
        if let Some(media) = doc.media().get(id) {
            let updated = (**media).clone().with_passthrough(pack(fields)?);
            doc = doc.with_media(Arc::new(updated));
        }
    }
    let mut tracks = Vec::with_capacity(doc.tracks().len());
    for track in doc.tracks() {
        let mut updated = (**track).clone();
        if let Some(fields) = ext.tracks.get(&track.id()) {
            let data =
                crate::project::score_bounds::repack_track(track.passthrough(), pack(fields)?)?;
            updated = updated.with_passthrough(data);
        }
        if !ext.clips.is_empty() {
            let mut clips = Vec::with_capacity(track.clips().len());
            for c in track.clips() {
                clips.push(match ext.clips.get(&c.id()) {
                    Some(fields) => {
                        let data =
                            crate::project::score_bounds::repack(c.passthrough(), pack(fields)?)?;
                        Arc::new((**c).clone().with_passthrough(data))
                    }
                    None => Arc::clone(c),
                });
            }
            updated = updated.with_clips(clips);
        }
        tracks.push(Arc::new(
            updated.with_devices(attach_devices(track.devices(), ext)?),
        ));
    }
    let master = (**doc.master())
        .clone()
        .with_passthrough(pack(&ext.master)?)
        .with_devices(attach_devices(doc.master().devices(), ext)?);
    Ok(doc.with_tracks(tracks).with_master(Arc::new(master)))
}
