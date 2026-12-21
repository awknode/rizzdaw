//! CR-014. The only wire representation of a native instrument is a track
//! extension. A reader without a compatible renderer plays its backing WAV.

use super::{Extensions, JsonMap, ParamCodec, PersistError, passthrough};
use rizz_core::{DeviceId, Document, NativeInstrumentSlot, Track, validate};
use serde_json::{Value, json};
use std::sync::Arc;

const KEY: &str = "org.rizzdaw.forge";

fn decode(value: &Value) -> Option<NativeInstrumentSlot> {
    let fields = value.as_object()?;
    if fields.len() != 4 || fields.get("version")?.as_u64()? != 1 {
        return None;
    }
    let id = fields.get("id")?.as_str()?.parse::<DeviceId>().ok()?;
    let enabled = fields.get("enabled")?.as_bool()?;
    let patch = fields.get("patch")?;
    if patch.get("version")?.as_u64()? != 1 || !patch.get("set")?.is_object() {
        return None;
    }
    let patch_json = serde_json::to_string(patch).ok()?;
    (patch_json.len() <= NativeInstrumentSlot::MAX_PATCH_BYTES).then_some(NativeInstrumentSlot {
        id,
        enabled,
        patch_json,
    })
}

pub(super) fn store(
    doc: &Document,
    track: &Track,
    slot: &NativeInstrumentSlot,
    codec: &dyn ParamCodec,
    extra: &mut JsonMap,
) -> Result<(), PersistError> {
    let invalid =
        || PersistError::InvalidValue(format!("Cannot safely save Forge on {}", track.name()));
    if extra.contains_key(KEY) || slot.patch_json.len() > NativeInstrumentSlot::MAX_PATCH_BYTES {
        return Err(invalid());
    }
    let patch: Value = serde_json::from_str(&slot.patch_json).map_err(|_| invalid())?;
    let value = json!({"version": 1, "id": slot.id, "enabled": slot.enabled, "patch": patch});
    // A non-canonical or duplicate-key patch would not reproduce the exact
    // modeled snapshot when the newly written file is read back.
    if decode(&value).as_ref() != Some(slot) || !codec.accepts_forge(doc, track, slot) {
        return Err(invalid());
    }
    extra.insert(KEY.into(), value);
    Ok(())
}

pub(super) fn lift(
    doc: Document,
    ext: &mut Extensions,
    codec: &dyn ParamCodec,
) -> Result<Document, PersistError> {
    let mut changes = Vec::new();
    for (i, track) in doc.tracks().iter().enumerate() {
        let Some(slot) = ext
            .tracks
            .get(&track.id())
            .and_then(|fields| fields.get(KEY))
            .and_then(decode)
        else {
            continue;
        };
        if codec.accepts_forge(&doc, track, &slot) {
            changes.push((i, slot));
        }
    }
    if changes.is_empty() {
        return Ok(doc);
    }
    let mut tracks = doc.tracks().to_vec();
    for (i, slot) in &changes {
        let track = &tracks[*i];
        let mut fields = ext.tracks[&track.id()].clone();
        fields.remove(KEY);
        let modeled = (**track)
            .clone()
            .with_native_instrument(Some(slot.clone()))
            .with_passthrough(passthrough::pack(&fields)?);
        tracks[*i] = Arc::new(modeled);
    }
    // Check global identity once, across *all* new slots and existing IDs.
    // Ambiguous identity leaves the entire set as inert passthrough; never
    // select a winner based on the document's display order.
    let candidate = doc.clone().with_tracks(tracks);
    if rizz_core::validate::has_errors(&validate(&candidate)) {
        return Ok(doc);
    }
    for (i, _) in changes {
        let id = doc.tracks()[i].id();
        if let Some(fields) = ext.tracks.get_mut(&id) {
            fields.remove(KEY);
            if fields.is_empty() {
                ext.tracks.remove(&id);
            }
        }
    }
    Ok(candidate)
}
