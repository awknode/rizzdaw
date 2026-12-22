//! A new direct instrument owns an ordinary editable MIDI pattern. Its WAV
//! is silent: only the native slot should sound, even after later note edits.
use super::{Arc, Document, Track, Value, message, riser::Asset, text, track_name};
use rizz_core::{
    Clip, ClipId, DeviceId, MediaId, NativeInstrumentSlot, Passthrough, Rgb, Ticks, TrackId,
    time::TICKS_PER_BAR,
};
use rizz_engine::forge_score::LIVE_MIDI_KEY;
use rizzdaw_cli::forge_edit;
use serde_json::json;

pub(in crate::agent) fn prepare(doc: &Document, a: &Value) -> Result<(Track, Asset), String> {
    let name = track_name(doc, text(a, "name")?, None)?;
    let patch_json = match (a.get("preset"), a.get("patch")) {
        (Some(preset), None) => forge_edit::patch(None, &json!({"preset":preset}))?,
        (None, Some(patch)) => forge_edit::original_patch(patch)?,
        _ => return Err("live_forge: supply exactly one of preset or patch".into()),
    };
    // The catalog bounds bars to the same range as compose and notes.
    let bars = a["bars"].as_i64().unwrap_or(8);
    let pattern = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
        "version":1,"tone":"Silk","bars":bars,"step":240,"root":0,"scale":"Chromatic","notes":[]
    }}});
    let clip = Clip::new(
        ClipId::new(),
        MediaId::new(),
        Ticks::ZERO,
        Ticks(bars * TICKS_PER_BAR),
    )
    .map_err(message)?
    .with_name(name)
    .with_passthrough(Passthrough::from_json(pattern.to_string()));
    let clip = Arc::new(clip);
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
