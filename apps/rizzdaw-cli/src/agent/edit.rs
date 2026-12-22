//! Control-side edits use core constructors and the engine's patch model.

use std::sync::Arc;

use rizz_core::{ClipId, Db, Document, Samples, TempoBpm, Ticks, Track};
use rizz_engine::mix::{Point, v2};
use rizz_persist::Extensions;
use rizzdaw_cli::clip_gain::ClipGain;
use rizzdaw_cli::patch::{bus, device, name, route, text, track_name};
pub(crate) use rizzdaw_cli::patch::{clip_index, track_index};
use serde_json::Value;

use super::catalog;

mod arrangement;
mod audio;
mod automate;
mod forge_rack;
pub(super) mod live_forge;
mod modulate;
pub(super) mod riser;
mod wobble;

pub(super) use arrangement::inspect_crossfade;
pub(super) use audio::AudioInputs;
pub(super) use automate::matrix_depth;
pub(super) use modulate::append as style_motion;
pub(super) use wobble::wobble;

/// Style builds use the same span expansion and lane validation as A7.
pub(crate) fn style_cutoff(track: &Track, action: &Value) -> Result<Track, String> {
    catalog::check("automate", action)?;
    automate::forge(track, action, "filter1.cutoff")
}

fn message(error: impl ToString) -> String {
    error.to_string()
}

fn level(value: &Value) -> Result<Db, String> {
    serde_json::from_value(value.clone()).map_err(message)
}

fn automate(a: &Value, p: &mut v2::Patch) -> Result<(), String> {
    let (lane, min, max) = match text(a, "lane")? {
        "volume" => (&mut p.volume, -60., 12.),
        "pan" => (&mut p.pan, -1., 1.),
        "cutoff" => (&mut p.cutoff, 20., 20000.),
        _ => return Err("invalid lane".into()),
    };
    let points = a["points"].as_array().ok_or("expected points array")?;
    if points.len() > 1024 {
        return Err("points: maximum 1024".into());
    }
    lane.clear();
    for (i, item) in points.iter().enumerate() {
        if !item.is_object()
            || !item["value"]
                .as_f64()
                .is_some_and(|v| (min..=max).contains(&v))
        {
            return Err(format!(
                "points[{i}]: expected object with value in {min}..={max}"
            ));
        }
        let point: Point =
            serde_json::from_value(item.clone()).map_err(|e| format!("points[{i}]: {e}"))?;
        if !(0..=catalog::LAST_TICK).contains(&point.tick)
            || lane.last().is_some_and(|prev| prev.tick >= point.tick)
        {
            return Err(format!(
                "points[{i}]: ticks must increase strictly from 0 through {}",
                catalog::LAST_TICK
            ));
        }
        lane.push(point);
    }
    Ok(())
}

fn mix(doc: &Document, mut t: Track, a: &Value) -> Result<Track, String> {
    if let Some(v) = a["name"].as_str() {
        let new_name = track_name(doc, v, Some(t.id()))?;
        t = t.with_name(new_name);
    }
    if let Some(v) = a["color"].as_str() {
        t = t.with_color(v.parse().map_err(message)?);
    }
    if let Some(v) = a["mute"].as_bool() {
        t = t.with_mute(v);
    }
    if let Some(v) = a["solo"].as_bool() {
        t = t.with_solo(v);
    }
    if let Some(v) = a.get("volume_db") {
        t = t.with_volume_db(level(v)?).map_err(message)?;
    }
    if let Some(v) = a["pan"].as_f64() {
        t = t.with_pan(v as f32).map_err(message)?;
    }
    Ok(t)
}

pub(super) fn clip(doc: &Arc<Document>, a: &Value) -> Result<Arc<Document>, String> {
    let i = track_index(doc, text(a, "track")?)?;
    let track = &doc.tracks()[i];
    let fields = a.as_object().ok_or("expected a clip action")?.len();
    if fields <= 3 {
        return Err("clip: supply a change".into());
    }
    let index = clip_index(track, text(a, "clip")?)?;
    // SetClipGain preserves track and clip order. For a compound action, edit
    // the remaining fields on its private result before validating the step.
    let next = if let Some(value) = a.get("gain_db") {
        let gain = ClipGain::plan(track, track.clips()[index].id(), level(value)?)?;
        let updated = match gain.command() {
            Some(cmd) => rizz_core::edit::apply(doc, &cmd).map_err(message)?,
            None => doc.clone(),
        };
        if fields == 4 {
            return Ok(updated);
        }
        updated
    } else {
        rizz_engine::freeze::ensure_editable(track)?;
        doc.clone()
    };
    let track = &next.tracks()[i];
    let old = &track.clips()[index];
    let ticks = |key: &str, default| a[key].as_i64().map(Ticks).unwrap_or(default);
    let shape = match a.get("fade_shape") {
        Some(v) => serde_json::from_value(v.clone()).map_err(message)?,
        None => old.fade_shape(),
    };
    let start = ticks("start_ticks", old.start());
    let length = ticks("length_ticks", old.length());
    let end = start
        .get()
        .checked_add(length.get())
        .ok_or("clip end overflow")?;
    if end > catalog::LAST_TICK
        && (a.get("start_ticks").is_some() || a.get("length_ticks").is_some())
    {
        return Err(format!("clip: end exceeds tick {}", catalog::LAST_TICK));
    }
    // Validate the requested fades against the *new* length, not an intermediate edit.
    let mut clip = (**old)
        .clone()
        .with_start(start)
        .and_then(|c| c.with_fades(Ticks::ZERO, Ticks::ZERO, shape))
        .and_then(|c| c.with_length(length))
        .and_then(|c| {
            c.with_fades(
                ticks("fade_in_ticks", old.fade_in()),
                ticks("fade_out_ticks", old.fade_out()),
                shape,
            )
        })
        .map_err(message)?;
    if let Some(offset) = a["source_offset_frames"].as_i64() {
        clip = clip.with_source_offset(Samples(offset)).map_err(message)?;
        arrangement::check_offset(&next, &clip)?;
    }
    if let Some(v) = a["name"].as_str() {
        if v.parse::<ClipId>().is_ok() {
            return Err("name: choose a clip name distinct from a UUID".into());
        }
        clip = clip.with_name(name(v)?);
    }
    if let Some(v) = a.get("color") {
        clip = clip.with_color(serde_json::from_value(v.clone()).map_err(message)?);
    }
    let mut clips = track.clips().to_vec();
    clips[index] = clip.into();
    let mut tracks = next.tracks().to_vec();
    tracks[i] = (**track).clone().with_clips(clips).into();
    Ok(Arc::unwrap_or_clone(next).with_tracks(tracks).into())
}

fn automate_device(doc: &Document, index: usize, action: &Value) -> Result<Track, String> {
    let updated = automate::device(&doc.tracks()[index], action)?;
    // Let a user remove data even from an over-budget project. For writes,
    // count the post-edit track in place of its old version. The compiler
    // gathers all readable banks, including dormant and master lanes, and
    // skips entire tracks on overflow. Never displace a later track.
    if !action["points"].as_array().is_some_and(Vec::is_empty) {
        effect_limit(doc, index, &updated)?;
    }
    Ok(updated)
}

fn effect_limit(doc: &Document, index: usize, updated: &Track) -> Result<(), String> {
    use rizz_engine::automation::{Lanes, MAX_LANES};
    let mut count = Lanes::read(updated)?.lanes.len();
    for (i, track) in doc.tracks().iter().enumerate() {
        if i != index
            && let Ok(bank) = Lanes::read(track)
        {
            count += bank.lanes.len();
        }
    }
    if count > MAX_LANES {
        return Err(format!(
            "automate: maximum {MAX_LANES} effect lanes per project"
        ));
    }
    Ok(())
}

fn change_track(doc: &Document, a: &Value, op: &str) -> Result<Document, String> {
    let i = track_index(doc, text(a, "track")?)?;
    if a.as_object().is_none_or(|m| m.len() <= 2) {
        return Err(format!("{op}: supply a change"));
    }
    let t = &doc.tracks()[i];
    let updated = match op {
        "trim" => return arrangement::trim(doc, t, a),
        "crossfade" => arrangement::crossfade(doc, t, a)?,
        "uncrossfade" => arrangement::uncrossfade(t, a)?,
        "mix" => mix(doc, (**t).clone(), a)?,
        "route" => route::patch(doc, t, a)?,
        "modulate" => modulate::append(doc, t, a)?,
        "forge_rack" => forge_rack::edit(t, a)?,
        "automate" if a.get("target").is_some() => {
            let target = text(a, "target")?;
            if let Some(suffix) = target.strip_prefix("rack:") {
                automate::rack(t, a, suffix)?
            } else if let Some(suffix) = target.strip_prefix("forge:") {
                automate::forge(t, a, suffix)?
            } else {
                automate_device(doc, i, a)?
            }
        }
        "automate" => {
            let mut patch = v2::Patch::read(t)?;
            automate(a, &mut patch)?;
            patch.apply(t)?
        }
        _ => return Err(format!("unsupported action {op}")),
    };
    let mut tracks = doc.tracks().to_vec();
    tracks[i] = updated.into();
    Ok(doc.clone().with_tracks(tracks))
}

pub(super) fn apply(
    doc: &Arc<Document>,
    a: &Value,
    audio: &mut AudioInputs,
    extensions: &mut Extensions,
) -> Result<Arc<Document>, String> {
    let op = text(a, "op")?;
    if matches!(op, "compose" | "notes" | "note_edit" | "tone") {
        return crate::studio::edit(doc, a).map(Arc::new);
    }
    catalog::check(op, a)?;
    if op == "clip" {
        return clip(doc, a);
    }
    let doc = doc.as_ref();
    match op {
        "rack" => {
            super::rack::replace(extensions, &a["rack"])?;
            Ok(doc.clone())
        }
        "audio" => audio.attach(doc, a),
        "device" | "insert" => device::edit(doc, a, op),
        "bus" => bus(doc, a),
        "add_return" => route::add_return(doc, a),
        "routing_recipe" => rizzdaw_cli::patch::routing_recipe::from_action(doc, a),
        "master" => {
            let master = (**doc.master())
                .clone()
                .with_volume_db(level(&a["volume_db"])?)
                .map_err(message)?;
            Ok(doc.clone().with_master(master.into()))
        }
        "tempo" => {
            for track in doc.tracks() {
                rizz_engine::freeze::ensure_editable(track)?;
            }
            Ok(doc.clone().with_tempo(
                TempoBpm::new(a["bpm"].as_f64().ok_or("expected bpm")?).map_err(message)?,
            ))
        }
        "loop" => {
            let enabled = a["enabled"].as_bool().ok_or("expected enabled")?;
            let range = match (a["start_ticks"].as_i64(), a["end_ticks"].as_i64()) {
                (Some(start), Some(end)) => Some((Ticks(start), Ticks(end))),
                (None, None) if !enabled || doc.loop_range().is_some() => doc.loop_range(),
                _ => return Err("supply start_ticks and end_ticks together".into()),
            };
            doc.clone().with_loop(range, enabled).map_err(message)
        }
        _ => change_track(doc, a, op),
    }
    .map(Arc::new)
}
