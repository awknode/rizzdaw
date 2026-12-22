//! Each direct MIDI clip owns an editable pattern and a silent WAV. Only
//! the track's native slot should sound, even after later note edits.
use super::{Arc, Document, Track, Value, catalog, message, name, riser::Asset, text, track_name};
use rizz_core::{
    Clip, ClipId, DeviceId, MediaId, NativeInstrumentSlot, Passthrough, Rgb, Ticks, TrackId,
    time::TICKS_PER_BAR,
};
use rizz_engine::forge_score::LIVE_MIDI_KEY;
use rizzdaw_cli::forge_edit;
use serde_json::json;

// The action catalog bounds both bar counts and one-based placement.
fn pattern(name: &str, start: Ticks, bars: i64) -> Result<Arc<Clip>, String> {
    let pattern = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
        "version":1,"tone":"Silk","bars":bars,"step":240,"root":0,"scale":"Chromatic","notes":[]
    }}});
    let clip = Clip::new(
        ClipId::new(),
        MediaId::new(),
        start,
        Ticks(bars * TICKS_PER_BAR),
    )
    .map_err(message)?
    .with_name(name)
    .with_passthrough(Passthrough::from_json(pattern.to_string()));
    Ok(Arc::new(clip))
}

pub(in crate::agent) fn add_clip(track: &Track, a: &Value) -> Result<(Track, Asset), String> {
    let label = name(text(a, "name")?)?;
    if label.parse::<ClipId>().is_ok() || track.clips().iter().any(|c| c.name() == label) {
        return Err("name: choose a unique clip name on this track distinct from a UUID".into());
    }
    let first = a["at_bar"].as_i64().ok_or("Missing at_bar")?;
    let bars = a["bars"].as_i64().ok_or("Missing bars")?;
    let clip = pattern(label, Ticks((first - 1) * TICKS_PER_BAR), bars)?;
    if clip.end().get() > catalog::LAST_TICK {
        return Err("bars: end exceeds project timeline".into());
    }
    // Reserve the whole pattern, including rests, but allow touching edges.
    if let Some(other) = track
        .clips()
        .iter()
        .find(|c| c.start() < clip.end() && clip.start() < c.end())
    {
        return Err(format!(
            "midi_clip: overlaps clip {:?} ({})",
            other.name(),
            other.id()
        ));
    }
    Ok((
        track.clone().with_clip(clip.clone()),
        Asset::live(track.id(), clip),
    ))
}

pub(in crate::agent) fn prepare(doc: &Document, a: &Value) -> Result<(Track, Asset), String> {
    let name = track_name(doc, text(a, "name")?, None)?;
    let patch_json = match (a.get("preset"), a.get("patch")) {
        (Some(preset), None) => forge_edit::patch(None, &json!({"preset":preset}))?,
        (None, Some(patch)) => forge_edit::original_patch(patch)?,
        _ => return Err("live_forge: supply exactly one of preset or patch".into()),
    };
    let clip = pattern(name, Ticks::ZERO, a["bars"].as_i64().unwrap_or(8))?;
    let owner = TrackId::new();
    let track = Track::new(owner, name, Rgb::new(102, 154, 240))
        .with_clip(clip.clone())
        .with_passthrough(Passthrough::from_json(
            json!({(LIVE_MIDI_KEY):1}).to_string(),
        ))
        .with_native_instrument(Some(NativeInstrumentSlot {
            id: DeviceId::new(),
            enabled: true,
            patch_json,
        }));
    Ok((track, Asset::live(owner, clip)))
}
