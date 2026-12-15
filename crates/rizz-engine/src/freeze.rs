//! Native instrument freeze. Move the *whole* v1 recipe to a sibling key so
//! even readers unaware of freeze schedule ordinary media, not a second voice.
//! No change to the live plan or callback. A track is locked as a unit.

use crate::synth::SynthBudget;
use rizz_core::{Clip, ConstantTempoMap, Passthrough, Track};
use serde_json::Value;

const LIVE: &str = "org.rizzdaw.pattern";
const FROZEN: &str = "org.rizzdaw.freeze";

fn has(clip: &Clip, key: &str) -> bool {
    clip.passthrough().as_json().is_some_and(|s| {
        s.contains(key) && serde_json::from_str::<Value>(s).is_ok_and(|v| v.get(key).is_some())
    })
}

/// True for a track with stored instrument audio, even when the WAV is offline.
#[must_use]
pub fn is_frozen(track: &Track) -> bool {
    track
        .clips()
        .iter()
        .any(|c| has(c, FROZEN) || has(c, "org.rizzdaw.flow-freeze"))
}

/// Gate instrument assignment, MIDI edits and timeline changes, not post-FX.
///
/// # Errors
/// The track must be unfrozen first.
pub fn ensure_editable(track: &Track) -> Result<(), String> {
    if is_frozen(track) {
        return Err(
            "Frozen track · Unfreeze track in Studio before editing clips or instruments.".into(),
        );
    }
    Ok(())
}

/// Native pattern candidates. Actual compatibility is verified by the synth.
#[must_use]
pub fn has_pattern(clip: &Clip) -> bool {
    has(clip, LIVE)
}

fn swap(clip: &Clip, from: &str, to: &str) -> Result<Clip, String> {
    let mut data: Value =
        serde_json::from_str(clip.passthrough().as_json().ok_or("Missing recipe")?)
            .map_err(|e| e.to_string())?;
    let fields = data.as_object_mut().ok_or("Invalid clip metadata")?;
    if fields.contains_key(to) {
        return Err("Conflicting live and frozen recipes. Clip unchanged.".into());
    }
    let recipe = fields.remove(from).ok_or("Missing instrument recipe")?;
    fields.insert(to.into(), recipe);
    data.sort_all_objects();
    Ok(clip
        .clone()
        .with_passthrough(Passthrough::from_json(data.to_string())))
}

/// Render the entire source at its native rate (including material outside
/// trims), before clip gain, fades, routing or FX. A previous fallback WAV
/// may predate note edits or tempo changes. Worker thread only.
///
/// # Errors
/// Unsupported recipe, polyphony or frame budget exceeded.
pub fn render_native(
    clip: &Clip,
    map: &ConstantTempoMap,
    remaining: usize,
) -> Result<Vec<[f32; 2]>, String> {
    render_with_fx(clip, map, remaining, &Default::default())
}

/// Render a native source with the same chain used for live playback.
pub fn render_with_fx(
    clip: &Clip,
    map: &ConstantTempoMap,
    remaining: usize,
    fx: &crate::midi_fx::Resolved,
) -> Result<Vec<[f32; 2]>, String> {
    let synth = SynthBudget::default()
        .compile(clip, map, clip.source_offset().get(), fx)?
        .ok_or("Unsupported native MIDI recipe")?;
    let frames = synth.frames as usize;
    if frames == 0 || frames > remaining.min(12_000_000) {
        return Err("Freeze too large. Shorten the patterns or split the track.".into());
    }
    let mut mono = vec![0.; frames];
    synth.render(0, &mut mono);
    Ok(mono.into_iter().map(|s| [s; 2]).collect())
}

/// Bind a successfully rendered native clip to its new backing WAV. Its
/// native sample rate must match the original, preserving trim units.
///
/// # Errors
/// Missing or conflicting recipe, invalid clip fields.
pub fn store(clip: &Clip, media: rizz_core::MediaId) -> Result<Clip, String> {
    let frozen = swap(clip, LIVE, FROZEN)?;
    Ok(Clip::new(clip.id(), media, clip.start(), clip.length())
        .and_then(|c| c.with_source_offset(clip.source_offset()))
        .and_then(|c| c.with_gain_db(clip.gain_db()))
        .and_then(|c| c.with_fades(clip.fade_in(), clip.fade_out(), clip.fade_shape()))
        .map_err(|e| e.to_string())?
        .with_color(clip.color())
        .with_name(clip.name())
        .with_passthrough(frozen.passthrough().clone()))
}

/// Restore a frozen recipe without reading media. Leave unrelated audio alone.
///
/// # Errors
/// Refuse conflicting or unknown data rather than losing it on a re-save.
pub fn thaw(clip: &Clip, map: &ConstantTempoMap) -> Result<Option<Clip>, String> {
    thaw_with_fx(clip, map, &Default::default())
}

/// Revalidate the current chain before restoring an editable source.
pub fn thaw_with_fx(
    clip: &Clip,
    map: &ConstantTempoMap,
    fx: &crate::midi_fx::Resolved,
) -> Result<Option<Clip>, String> {
    if !has(clip, FROZEN) {
        return Ok(None);
    }
    let live = swap(clip, FROZEN, LIVE)?;
    SynthBudget::default()
        .compile(&live, map, live.source_offset().get(), fx)?
        .ok_or("Unsupported frozen MIDI recipe. Clip unchanged.")?;
    Ok(Some(live))
}
