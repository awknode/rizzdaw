//! Compatibility audio provenance (draft T-164). Stamp only a successful
//! render, never a migration, note edit, load or save. The media owns the
//! key so independently edited clips sharing one WAV can disagree safely.
use crate::LoadWarning;
use rizz_core::{Document, MediaRef, Passthrough, TempoBpm};
use serde_json::{Map, Value};

const KEY: &str = "org.rizzdaw.render-key.v1";
const LIVE: &str = "org.rizzdaw.pattern";
const FROZEN: &str = "org.rizzdaw.freeze";

fn digest(media: &MediaRef, tempo: TempoBpm, mut recipe: Value) -> String {
    recipe.sort_all_objects();
    let mut key = blake3::Hasher::new_derive_key("org.rizzdaw.native-backing.v1");
    key.update(media.content_hash().as_str().as_bytes());
    key.update(&media.native_rate().to_le_bytes());
    key.update(&tempo.get().to_le_bytes());
    key.update(recipe.to_string().as_bytes());
    key.finalize().to_hex().to_string()
}

/// Associate the full native pattern (including instrument and patch) with
/// a freshly generated WAV. Clip position, gain, trims and FX are downstream.
///
/// # Errors
/// The new media has invalid metadata or already carries a render key.
pub fn rendered(media: &MediaRef, tempo: TempoBpm, recipe: Value) -> Result<MediaRef, String> {
    let mut data: Map<String, Value> =
        serde_json::from_str(media.passthrough().as_json().unwrap_or("{}"))
            .map_err(|e| e.to_string())?;
    if data.contains_key(KEY) {
        return Err("Expected newly rendered media, not an existing backing".into());
    }
    data.insert(KEY.into(), Value::String(digest(media, tempo, recipe)));
    let mut data = Value::Object(data);
    data.sort_all_objects();
    Ok(media
        .clone()
        .with_passthrough(Passthrough::from_json(data.to_string())))
}

/// Detect changes without reading files. The media resolver separately
/// checks the actual bytes against `MediaRef::content_hash` (R-MEDIA-02).
#[must_use]
pub fn warnings(doc: &Document) -> Vec<LoadWarning> {
    let mut result = Vec::new();
    for clip in doc.tracks().iter().flat_map(|t| t.clips()) {
        let Some(text) = clip.passthrough().as_json() else {
            continue;
        };
        let Ok(mut data) = serde_json::from_str::<Map<String, Value>>(text) else {
            continue;
        };
        let Some(recipe) = data.remove(LIVE).or_else(|| data.remove(FROZEN)) else {
            continue;
        };
        let Some(media) = doc.media().get(&clip.media()) else {
            continue;
        };
        let binding: Value =
            serde_json::from_str(media.passthrough().as_json().unwrap_or("{}")).unwrap_or_default();
        let missing = binding.get(KEY).is_none();
        if missing
            || data.contains_key(FROZEN)
            || binding[KEY] != digest(media, doc.tempo(), recipe)
        {
            result.push(LoadWarning::Backing {
                clip: clip.id(),
                unverified: missing,
            });
        }
    }
    result
}

/// Shared CLI/desktop wording; aggregate legacy findings on the desktop.
#[must_use]
pub fn message(clip: rizz_core::ClipId, unverified: bool) -> String {
    let reason = if unverified {
        "unverified (no render key)"
    } else {
        "stale or invalid"
    };
    format!(
        "Clip {clip}: compatibility WAV is {reason}. Audio fallback may differ from the MIDI instrument. Re-render before sharing."
    )
}
