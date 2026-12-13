//! Timeline edits on the current recipe snapshot. All positions are ticks
//! except source offsets, which stay in the media's native frame domain.

use std::sync::Arc;

use rizz_core::edit::{EditCommand, TrimEdge, apply};
use rizz_core::{Clip, ClipId, ConstantTempoMap, Document, Passthrough, Ticks, TimeMap, Track};
use serde_json::{Map, Value, json};

use super::{catalog::LAST_TICK, clip_index, message, text};

pub(super) fn check_offset(doc: &Document, clip: &Clip) -> Result<(), String> {
    let media = doc
        .media()
        .get(&clip.media())
        .ok_or("missing media reference")?;
    if clip.source_offset().get() as u64 >= media.length_frames() {
        return Err("source_offset_frames must start inside the media".into());
    }
    Ok(())
}

fn end(clip: &Clip) -> Result<i64, String> {
    clip.start()
        .get()
        .checked_add(clip.length().get())
        .filter(|&n| n <= LAST_TICK)
        .ok_or_else(|| format!("clip: end exceeds tick {LAST_TICK}"))
}

pub(super) fn trim(doc: &Document, track: &Track, a: &Value) -> Result<Document, String> {
    let old = &track.clips()[clip_index(track, text(a, "clip")?)?];
    end(old)?;
    let edge = match text(a, "edge")? {
        "start" => TrimEdge::Start,
        "end" => TrimEdge::End,
        _ => return Err("trim: expected start or end".into()),
    };
    let delta = Ticks(a["delta_ticks"].as_i64().ok_or("expected delta_ticks")?);
    let cmd = EditCommand::TrimClip {
        clip: old.id(),
        edge,
        delta,
    };
    let next = apply(&Arc::new(doc.clone()), &cmd).map_err(message)?;
    let trimmed = next
        .tracks()
        .iter()
        .find_map(|t| t.clip(old.id()))
        .ok_or("missing trimmed clip")?;
    end(trimmed)?;
    if edge == TrimEdge::Start {
        check_offset(doc, trimmed)?;
    }
    Ok(Arc::unwrap_or_clone(next))
}

const LINK: &str = "org.rizzdaw.crossfade.v1";

pub(in crate::agent) fn inspect_crossfade(fields: &Value, item: &mut Value) {
    if let Some(v) = fields.get(LINK) {
        match v.as_str().and_then(|s| s.parse::<ClipId>().ok()) {
            Some(id) => item["crossfade_from"] = json!(id),
            None => item["crossfade_error"] = json!("Invalid crossfade link"),
        }
    }
}

fn fields(clip: &Clip) -> Result<Map<String, Value>, String> {
    serde_json::from_str(clip.passthrough().as_json().unwrap_or("{}")).map_err(message)
}

fn replace(track: &Track, index: usize, clip: Clip, data: Map<String, Value>) -> Track {
    let mut clips = track.clips().to_vec();
    let extra = if data.is_empty() {
        Passthrough::default()
    } else {
        Passthrough::from_json(Value::Object(data).to_string())
    };
    clips[index] = clip.with_passthrough(extra).into();
    track.clone().with_clips(clips)
}

pub(super) fn uncrossfade(track: &Track, a: &Value) -> Result<Track, String> {
    let i = clip_index(track, text(a, "clip")?)?;
    let clip = &track.clips()[i];
    let mut data = fields(clip)?;
    data.remove(LINK).ok_or("uncrossfade: no incoming link")?;
    Ok(replace(track, i, (**clip).clone(), data))
}

// A timeline overlap can lie entirely past the end of the underlying WAV.
// Check the known native ranges without opening any project-supplied path.
fn has_audio_past(doc: &Document, clip: &Clip, ticks: i64) -> Result<bool, String> {
    let media = doc
        .media()
        .get(&clip.media())
        .ok_or("missing media reference")?;
    let map = ConstantTempoMap::new(doc.tempo(), media.native_rate()).map_err(message)?;
    let frame = clip
        .source_offset()
        .get()
        .saturating_add(map.ticks_to_samples(Ticks(ticks)).get());
    Ok((frame as u64) < media.length_frames())
}

pub(super) fn crossfade(doc: &Document, track: &Track, a: &Value) -> Result<Track, String> {
    let i = clip_index(track, text(a, "left")?)?;
    let j = clip_index(track, text(a, "right")?)?;
    let clips = track.clips();
    let (left, right) = (&clips[i], &clips[j]);
    let join = end(left)?;
    if j != i + 1
        || left.start() >= right.start()
        || join >= end(right)?
        || right.start().get() > join
    {
        return Err(
            "crossfade: select consecutive touching or partially overlapping clips in time order"
                .into(),
        );
    }
    let overlap = a["length_ticks"]
        .as_i64()
        .unwrap_or(join - right.start().get());
    if overlap <= 0 || overlap >= left.length().get().min(right.length().get()) {
        return Err("crossfade: need a positive overlap shorter than either clip; supply length_ticks for touching clips".into());
    }
    let start = join - overlap;
    if clips[..i]
        .iter()
        .any(|c| c.start().get().saturating_add(c.length().get()) > start)
        || clips.get(j + 1).is_some_and(|c| c.start().get() < join)
    {
        return Err("crossfade: another clip occupies this transition".into());
    }
    let mut data = fields(right)?;
    if data.contains_key("org.rizzdaw.pattern") || fields(left)?.contains_key("org.rizzdaw.pattern")
    {
        return Err("crossfade: select audio clips, not MIDI patterns".into());
    }
    if !has_audio_past(doc, left, start - left.start().get())?
        || !has_audio_past(doc, right, overlap)?
    {
        return Err("crossfade: insufficient source audio for this overlap".into());
    }
    if data
        .get(LINK)
        .is_some_and(|v| v.as_str().and_then(|s| s.parse().ok()) != Some(left.id()))
    {
        return Err("crossfade: remove the existing link with uncrossfade first".into());
    }
    data.insert(LINK.into(), json!(left.id()));
    let incoming = (**right)
        .clone()
        .with_start(Ticks(start))
        .map_err(message)?;
    end(&incoming)?;
    Ok(replace(track, j, incoming, data))
}
