//! Control-side edits use core constructors and the engine's patch model.

use std::sync::Arc;

use rizz_core::{ClipId, Db, Document, Rgb, Samples, TempoBpm, Ticks, Track, TrackId};
use rizz_engine::mix::{Patch, Point, Role, v2};
use rizz_persist::Extensions;
use rizzdaw_cli::clip_gain::ClipGain;
use serde_json::Value;

use super::catalog;

mod arrangement;
mod audio;
mod device;
mod route;

pub(super) use arrangement::inspect_crossfade;
pub(super) use audio::AudioInputs;

fn message(error: impl ToString) -> String {
    error.to_string()
}

fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value[key]
        .as_str()
        .ok_or_else(|| format!("{key}: expected a string"))
}

fn unique<T>(
    mut matches: impl Iterator<Item = T>,
    kind: &str,
    selector: &str,
) -> Result<T, String> {
    let index = matches
        .next()
        .ok_or_else(|| format!("{kind} {selector:?} not found"))?;
    if matches.next().is_some() {
        return Err(format!(
            "ambiguous {kind} {selector:?}; use a UUID from inspect"
        ));
    }
    Ok(index)
}

// A UUID must resolve by identity, never just by a coincidentally equal name.
// Still include exact names in the ambiguity check, including on older projects.
fn named_index<'a, Id: std::str::FromStr + Eq>(
    items: impl Iterator<Item = (Id, &'a str)>,
    kind: &str,
    selector: &str,
) -> Result<usize, String> {
    if selector.trim().is_empty() {
        return Err(format!("{kind} must be a UUID or name"));
    }
    let id = selector.parse::<Id>().ok();
    let (index, (candidate, _)) = unique(
        items
            .enumerate()
            .filter(|(_, (candidate, name))| Some(candidate) == id.as_ref() || *name == selector),
        kind,
        selector,
    )?;
    if id.is_some_and(|id| candidate != id) {
        return Err(format!("{kind} UUID {selector:?} not found"));
    }
    Ok(index)
}

pub(crate) fn track_index(doc: &Document, selector: &str) -> Result<usize, String> {
    named_index(
        doc.tracks().iter().map(|t| (t.id(), t.name())),
        "track",
        selector,
    )
}

pub(crate) fn clip_index(track: &Track, selector: &str) -> Result<usize, String> {
    named_index(
        track.clips().iter().map(|c| (c.id(), c.name())),
        "clip",
        selector,
    )
}

fn name(value: &str) -> Result<&str, String> {
    if value.trim().is_empty() || value.chars().count() > 128 || value.chars().any(char::is_control)
    {
        return Err("name: expected 1–128 characters without control codes or blank names".into());
    }
    Ok(value)
}

fn track_name<'a>(
    doc: &Document,
    value: &'a str,
    current: Option<TrackId>,
) -> Result<&'a str, String> {
    let value = name(value)?;
    if doc
        .tracks()
        .iter()
        .any(|t| t.name() == value && Some(t.id()) != current)
        || value.parse::<TrackId>().is_ok()
    {
        return Err("name: choose a unique name distinct from a UUID".into());
    }
    Ok(value)
}

fn level(value: &Value) -> Result<Db, String> {
    serde_json::from_value(value.clone()).map_err(message)
}

fn bus(doc: &Document, a: &Value) -> Result<Document, String> {
    let role = match text(a, "role")? {
        "group" => Role::Group,
        "room" => Role::Room,
        "echo" => Role::Echo,
        _ => return Err("expected group, room or echo".into()),
    };
    let track = Track::new(
        TrackId::new(),
        track_name(doc, text(a, "name")?, None)?,
        Rgb::new(97, 183, 205),
    );
    let patch = Patch {
        role,
        ..Patch::default()
    };
    Ok(doc.clone().with_track(patch.apply(&track)?.into()))
}

fn legacy_route(doc: &Document, a: &Value, p: &mut Patch) -> Result<(), String> {
    for (key, field) in [
        ("output", &mut p.output),
        ("send", &mut p.send),
        ("duck_from", &mut p.duck_from),
    ] {
        if let Some(v) = a.get(key) {
            *field = if v.is_null() {
                None
            } else {
                Some(doc.tracks()[track_index(doc, text(a, key)?)?].id())
            };
        }
    }
    if let Some(n) = a["send_db"].as_f64() {
        p.send_db = n as f32;
    }
    if let Some(n) = a["duck_db"].as_f64() {
        p.duck_db = n as f32;
    }
    Ok(())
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

fn clip(doc: &Arc<Document>, a: &Value) -> Result<Arc<Document>, String> {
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
    if matches!(op, "compose" | "notes" | "tone") {
        return crate::studio::edit(doc, a).map(Arc::new);
    }
    catalog::check(op, a)?;
    if op == "clip" {
        return clip(doc, a);
    }
    let doc = doc.as_ref();
    match op {
        "style" => crate::style::section(doc, a),
        "rack" => {
            super::rack::replace(extensions, &a["rack"])?;
            Ok(doc.clone())
        }
        "audio" => audio.attach(doc, a),
        "device" | "insert" => device::edit(doc, a, op),
        "bus" => bus(doc, a),
        "add_return" => route::add_return(doc, a),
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
