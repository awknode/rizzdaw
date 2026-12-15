//! Timeline-wide insert, delete and section duplication across anchored data.
//! Clips are re-sliced through core commands; extension envelopes stay opaque.
use super::duplicate::copy_clip;
use rizz_core::edit::EditCommand as Edit;
use rizz_core::time::TimeMap;
use rizz_core::{
    Clip, ClipId, ConstantTempoMap, Document, Passthrough, Samples, Ticks, Track, TrackId,
};
use rizz_engine::{modulators, rack::macro_lanes};
use rizz_ui::model::DocumentController;
use rizz_ui::model::sections::Cue;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::Arc;

const SECTIONS: &str = "org.rizzdaw.sections";
const EFFECT_LANES: &str = "org.rizzdaw.effect-lanes";
const MIX: &str = "org.rizzdaw.mix";
const LIVE_PARAMS: &str = "org.rizzdaw.live-params";
const PROTECTED: &str = "Unrecognized section data. Editing is disabled to preserve it.";
const LAST_TICK: i64 = 1_000_000 * 3840;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TimeOp {
    Insert { at: i64, len: i64 },
    Delete { at: i64, len: i64 },
    Duplicate { start: i64, end: i64 },
}

impl TimeOp {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Insert { .. } => "Insert bars",
            Self::Delete { .. } => "Delete bars",
            Self::Duplicate { .. } => "Duplicate section",
        }
    }

    fn validate(self) -> Result<(), String> {
        match self {
            Self::Insert { at, len } | Self::Delete { at, len } => {
                if at < 0 || len <= 0 {
                    return Err("Choose a position and a positive bar count.".into());
                }
                if at.checked_add(len).is_none() {
                    return Err("Timeline position is too far.".into());
                }
            }
            Self::Duplicate { start, end } => {
                if start < 0 || end <= start {
                    return Err("Choose a section with an end after its start.".into());
                }
            }
        }
        Ok(())
    }
}

fn plus(a: i64, b: i64) -> Result<i64, String> {
    a.checked_add(b)
        .filter(|&v| v >= 0)
        .ok_or_else(|| "Timeline edit exceeds the supported range.".into())
}

fn shifted_points<T: Clone>(
    op: TimeOp,
    points: &[T],
    tick: impl Fn(&T) -> i64,
    set: impl Fn(&mut T, i64),
) -> Result<Option<Vec<T>>, String> {
    let mut out = Vec::with_capacity(points.len());
    match op {
        TimeOp::Insert { at, len } => {
            let mut changed = false;
            for point in points {
                let mut next = point.clone();
                let at_tick = tick(point);
                if at_tick >= at {
                    set(&mut next, plus(at_tick, len)?);
                    changed = true;
                }
                out.push(next);
            }
            Ok(changed.then_some(out))
        }
        TimeOp::Delete { at, len } => {
            let end = plus(at, len)?;
            let mut changed = false;
            for point in points {
                let at_tick = tick(point);
                if (at..end).contains(&at_tick) {
                    changed = true;
                    continue;
                }
                let mut next = point.clone();
                if at_tick >= end {
                    set(&mut next, at_tick - len);
                    changed = true;
                }
                out.push(next);
            }
            Ok(changed.then_some(out))
        }
        TimeOp::Duplicate { start, end } => {
            let len = end - start;
            let mut changed = false;
            for point in points {
                let at_tick = tick(point);
                if at_tick < end {
                    out.push(point.clone());
                }
            }
            for point in points {
                let at_tick = tick(point);
                if (start..end).contains(&at_tick) {
                    let mut next = point.clone();
                    set(&mut next, plus(at_tick, len)?);
                    out.push(next);
                    changed = true;
                }
            }
            for point in points {
                let at_tick = tick(point);
                if at_tick >= end {
                    let mut next = point.clone();
                    set(&mut next, plus(at_tick, len)?);
                    out.push(next);
                    changed = true;
                }
            }
            Ok(changed.then_some(out))
        }
    }
}

fn track_map(track: &Track) -> Result<Option<Map<String, Value>>, String> {
    let Some(text) = track.passthrough().as_json() else {
        return Ok(None);
    };
    serde_json::from_str(text)
        .map(Some)
        .map_err(|_| "Invalid track data · original preserved".to_string())
}

fn transform_track(track: &Track, op: TimeOp) -> Result<Option<Passthrough>, String> {
    let Some(mut map) = track_map(track)? else {
        return Ok(None);
    };
    // A lane can outlast its backing clip. Even when the clip pass finds
    // nothing to move, changing a keyed curve needs a new verified print.
    if map.contains_key("org.rizzdaw.forge-lanes") {
        return Err("Cannot retime Forge automation without regenerating its print.".into());
    }
    // M2 rates and phases follow transport; followers follow their input.
    if map.contains_key(modulators::KEY) {
        modulators::read(track).map_err(|e| format!("Unsupported modulation: {e}"))?;
    }
    let mut patched = track.clone();
    let mut changed = false;
    if map.contains_key(macro_lanes::KEY) {
        let mut bank = macro_lanes::Lanes::read(track)?;
        for lane in &mut bank.lanes {
            if let Some(points) = shifted_points(op, &lane.points, |p| p.tick, |p, t| p.tick = t)? {
                lane.points = points;
                changed = true;
            }
        }
        if changed {
            bank.lanes.retain(|lane| !lane.points.is_empty());
            // Dormant lanes survive rack removal. The authoring API requires
            // a rack, so validate and replace only the existing envelope.
            bank.validate()?;
            if bank.lanes.is_empty() {
                map.remove(macro_lanes::KEY);
            } else {
                map.insert(
                    macro_lanes::KEY.into(),
                    serde_json::to_value(bank).map_err(|e| e.to_string())?,
                );
            }
            patched = patched.with_passthrough(Passthrough::from_json(
                Value::Object(map.clone()).to_string(),
            ));
            macro_lanes::Lanes::read(&patched)?;
        }
    }
    if map.contains_key(EFFECT_LANES) {
        let mut lanes = rizz_engine::automation::Lanes::read(track)?;
        let mut lane_changed = false;
        let mut kept = Vec::new();
        for mut lane in lanes.lanes.drain(..) {
            let Some(points) =
                shifted_points(op, &lane.points, |p| p.tick, |p, tick| p.tick = tick)?
            else {
                kept.push(lane);
                continue;
            };
            lane_changed = true;
            if !points.is_empty() {
                lane.points = points;
                kept.push(lane);
            }
        }
        if lane_changed {
            lanes.lanes = kept;
            let data = lanes.apply(&patched)?;
            patched = patched.with_passthrough(data);
            changed = true;
        }
    }
    if map.contains_key(MIX) {
        // The v2 reader also accepts legacy envelopes. Keep routes and keys
        // on the same patch while moving only the three time-based lanes.
        let mut patch = rizz_engine::mix::v2::Patch::read(&patched)?;
        let mut lane_changed = false;
        if let Some(points) = shifted_points(
            op,
            patch.volume.as_slice(),
            |p| p.tick,
            |p, tick| p.tick = tick,
        )? {
            patch.volume = points;
            lane_changed = true;
        }
        if let Some(points) = shifted_points(
            op,
            patch.pan.as_slice(),
            |p| p.tick,
            |p, tick| p.tick = tick,
        )? {
            patch.pan = points;
            lane_changed = true;
        }
        if let Some(points) = shifted_points(
            op,
            patch.cutoff.as_slice(),
            |p| p.tick,
            |p, tick| p.tick = tick,
        )? {
            patch.cutoff = points;
            lane_changed = true;
        }
        if lane_changed {
            patched = patch.apply(&patched)?;
            changed = true;
        }
    }
    if map.contains_key(LIVE_PARAMS)
        && let Some(data) = crate::session::live_params::edit_timeline(&patched, |points| {
            let Some(next) = shifted_points(op, points.as_slice(), |p| p.0, |p, tick| p.0 = tick)?
            else {
                return Ok(false);
            };
            *points = next;
            Ok(true)
        })?
    {
        patched = patched.with_passthrough(data);
        changed = true;
    }
    Ok(changed.then(|| patched.passthrough().clone()))
}

fn slice(
    doc: &Document,
    clip: &Clip,
    id: ClipId,
    from: i64,
    to: i64,
    new_start: i64,
) -> Result<Clip, String> {
    let media = doc
        .media()
        .get(&clip.media())
        .ok_or_else(|| format!("{} has missing media.", clip.name()))?;
    let map = ConstantTempoMap::new(doc.tempo(), media.native_rate()).map_err(|e| e.to_string())?;
    let shift = map.ticks_to_samples(Ticks(from - clip.start().get())).get();
    let offset = clip
        .source_offset()
        .get()
        .checked_add(shift)
        .filter(|&o| o >= 0)
        .ok_or_else(|| format!("{} cannot be sliced before its source start.", clip.name()))?;
    let len = to - from;
    if len <= 0 {
        return Err("Timeline edit produced an empty clip.".into());
    }
    if new_start < 0 || new_start.checked_add(len).is_none() {
        return Err("Timeline edit would exceed the supported range.".into());
    }
    let fade_in = if from == clip.start().get() {
        clip.fade_in().get().min(len)
    } else {
        0
    };
    let fade_out = if to == clip.end().get() {
        clip.fade_out().get().min(len - fade_in)
    } else {
        0
    };
    Clip::new(id, clip.media(), Ticks(new_start), Ticks(len))
        .and_then(|c| c.with_source_offset(Samples(offset)))
        .and_then(|c| c.with_gain_db(clip.gain_db()))
        .and_then(|c| c.with_fades(Ticks(fade_in), Ticks(fade_out), clip.fade_shape()))
        .map(|c| {
            c.with_color(clip.color())
                .with_name(clip.name())
                .with_passthrough(clip.passthrough().clone())
        })
        .map_err(|e| format!("{}: {e}", clip.name()))
}

// Clip relationships are represented by IDs, not by ranges. A split or
// partial duplicate cannot keep both halves attached to the original ID.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Whole {
    Stay,
    Move,
    Remove,
    Copy,
}

fn whole(clip: &Clip, op: TimeOp) -> Option<Whole> {
    let (a, b) = (clip.start().get(), clip.end().get());
    match op {
        TimeOp::Insert { at, .. } if b <= at => Some(Whole::Stay),
        TimeOp::Insert { at, .. } if a >= at => Some(Whole::Move),
        TimeOp::Delete { at, .. } if b <= at => Some(Whole::Stay),
        TimeOp::Delete { at, len } if a >= at.checked_add(len)? => Some(Whole::Move),
        TimeOp::Delete { at, len } if a >= at && b <= at.checked_add(len)? => Some(Whole::Remove),
        TimeOp::Duplicate { start, .. } if b <= start => Some(Whole::Stay),
        TimeOp::Duplicate { end, .. } if a >= end => Some(Whole::Move),
        TimeOp::Duplicate { start, end } if a >= start && b <= end => Some(Whole::Copy),
        _ => None,
    }
}

fn check_partners(track: &Track, op: TimeOp) -> Result<(), String> {
    const COMP: &str = "org.rizzdaw.comp.v1";
    const ERROR: &str =
        "Keep each crossfade or comp pair together, or remove it before editing time.";
    let actions: HashMap<_, _> = track
        .clips()
        .iter()
        .map(|c| (c.id(), whole(c, op)))
        .collect();
    let id = |v: &Value| {
        v.as_str()
            .and_then(|s| s.parse::<ClipId>().ok())
            .ok_or(ERROR)
    };
    // Include metadata on clips before the boundary: they may refer to a
    // later partner that would be deleted, moved or split by this operation.
    for clip in track.clips() {
        let Some(raw) = clip.passthrough().as_json() else {
            continue;
        };
        let fields: Value = serde_json::from_str(raw).map_err(|_| ERROR)?;
        let check = |partner: ClipId| -> Result<(), String> {
            let action = whole(clip, op).ok_or(ERROR)?;
            if partner == clip.id() || actions.get(&partner) != Some(&Some(action)) {
                return Err(ERROR.into());
            }
            Ok(())
        };
        if let Some(from) = fields.get(super::CROSSFADE) {
            check(id(from)?)?;
        }
        if let Some(data) = fields.get(COMP) {
            let pair = data.as_array().filter(|a| a.len() == 2).ok_or(ERROR)?;
            if id(&pair[0])? != clip.id() {
                return Err(ERROR.into());
            }
            check(id(&pair[1])?)?;
        }
    }
    Ok(())
}

fn transform_clips(
    doc: &Document,
    track: &Track,
    op: TimeOp,
    copies: &HashMap<ClipId, ClipId>,
) -> Result<Option<Vec<Arc<Clip>>>, String> {
    let mut out = Vec::new();
    let mut changed = false;
    let boundary = match op {
        TimeOp::Insert { at, .. } | TimeOp::Delete { at, .. } => at,
        TimeOp::Duplicate { start, .. } => start,
    };
    if track.clips().iter().all(|c| c.end().get() <= boundary) {
        return Ok(None);
    }
    rizz_engine::freeze::ensure_editable(track)?;
    if track.native_instrument().is_some()
        || track_map(track)?.is_some_and(|m| m.contains_key("org.rizzdaw.forge"))
    {
        return Err("Cannot retime a Forge instrument print with its embedded score.".into());
    }
    check_partners(track, op)?;
    for clip in track.clips() {
        let start = clip.start().get();
        let end = clip.end().get();
        if end <= boundary {
            out.push(clip.clone());
            continue;
        }
        if let Some(text) = clip.passthrough().as_json() {
            let fields: Map<String, Value> = serde_json::from_str(text)
                .map_err(|_| "Invalid clip metadata · original preserved")?;
            if fields.contains_key(rizz_engine::forge_score::KEY)
                || fields.contains_key("org.rizzdaw.forge")
            {
                return Err("Cannot retime an embedded Forge score as audio.".into());
            }
            if let Some(link) = fields.get(rizz_ui::model::linked::KEY)
                && (link["version"] != 1
                    || link.as_object().is_none_or(|m| m.len() != 2)
                    || link["group"]
                        .as_str()
                        .and_then(|v| v.parse::<ClipId>().ok())
                        .is_none())
            {
                return Err("Unsupported clip link metadata · original preserved".into());
            }
        }
        match op {
            TimeOp::Insert { at, len } => {
                if start >= at {
                    let moved = slice(doc, clip, clip.id(), start, end, plus(start, len)?)?;
                    out.push(Arc::new(moved));
                    changed = true;
                } else {
                    let left = slice(doc, clip, clip.id(), start, at, start)?;
                    let right = slice(doc, clip, ClipId::new(), at, end, plus(at, len)?)?;
                    out.push(Arc::new(left));
                    out.push(Arc::new(right));
                    changed = true;
                }
            }
            TimeOp::Delete { at, len } => {
                let end_delete = plus(at, len)?;
                let left_end = end.min(at);
                let has_left = start < at && left_end > start;
                let right_start = start.max(end_delete);
                let has_right = end > end_delete && right_start < end;
                if !has_left && !has_right {
                    changed = true;
                    continue;
                }
                if has_left {
                    let left = slice(doc, clip, clip.id(), start, left_end, start)?;
                    out.push(Arc::new(left));
                    if has_right {
                        let right_id = ClipId::new();
                        let moved_start = right_start - len;
                        let right = slice(doc, clip, right_id, right_start, end, moved_start)?;
                        out.push(Arc::new(right));
                    }
                } else {
                    let moved_start = right_start - len;
                    let right = slice(doc, clip, clip.id(), right_start, end, moved_start)?;
                    out.push(Arc::new(right));
                }
                changed = true;
            }
            TimeOp::Duplicate {
                start: from,
                end: to,
            } => {
                let len = to - from;
                let left_end = end.min(to);
                let has_left = start < left_end;
                let right_start = start.max(to);
                let has_right = end > to && right_start < end;
                let copy_from = start.max(from);
                let copy_to = end.min(to);
                let has_copy = copy_from < copy_to;
                if has_left {
                    if left_end == end {
                        out.push(clip.clone());
                    } else {
                        let left = slice(doc, clip, clip.id(), start, left_end, start)?;
                        out.push(Arc::new(left));
                        changed = true;
                    }
                }
                if has_right {
                    let right_id = if has_left { ClipId::new() } else { clip.id() };
                    let right = slice(
                        doc,
                        clip,
                        right_id,
                        right_start,
                        end,
                        plus(right_start, len)?,
                    )?;
                    out.push(Arc::new(right));
                    changed = true;
                }
                if has_copy {
                    let copy_id = *copies
                        .get(&clip.id())
                        .ok_or("Missing copy identity for duplicated clip.")?;
                    let remapped = copy_clip(clip, copies, None)?;
                    let copied = slice(
                        doc,
                        clip,
                        copy_id,
                        copy_from,
                        copy_to,
                        plus(copy_from, len)?,
                    )?
                    .with_passthrough(remapped.passthrough().clone());
                    out.push(Arc::new(copied));
                    changed = true;
                }
            }
        }
    }
    if changed {
        out.sort_by_key(|c| c.start().get());
        Ok(Some(out))
    } else {
        Ok(None)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Sheet {
    version: u32,
    cues: Vec<Cue>,
}

fn check_cues(cues: &mut [Cue]) -> Result<(), String> {
    if cues.len() > 2048 {
        return Err("Limit of 2048 sections and markers reached.".into());
    }
    cues.sort_unstable_by_key(|c| (c.start_ticks, c.end_ticks));
    let mut last_end = 0;
    let mut marker = None;
    for cue in cues {
        if cue.label.trim().is_empty()
            || cue.label.chars().any(char::is_control)
            || cue.label.chars().count() > 64
        {
            return Err(PROTECTED.into());
        }
        if usize::from(cue.color) >= rizz_ui::theme::TRACK_COLORS.len() {
            return Err(PROTECTED.into());
        }
        if !(0..=LAST_TICK).contains(&cue.start_ticks)
            || cue.end_ticks.is_some_and(|e| e > LAST_TICK)
        {
            return Err("Position outside the first million bars.".into());
        }
        if let Some(end) = cue.end_ticks {
            if end <= cue.start_ticks {
                return Err("End must be after start.".into());
            }
            if cue.start_ticks < last_end {
                return Err("Sections cannot overlap.".into());
            }
            last_end = end;
        } else if marker.replace(cue.start_ticks) == Some(cue.start_ticks) {
            return Err("There is already a marker here.".into());
        }
    }
    Ok(())
}

fn read_cues(doc: &Document) -> Result<Vec<Cue>, String> {
    let Some(text) = doc.passthrough().as_json() else {
        return Ok(Vec::new());
    };
    let map: Map<String, Value> = serde_json::from_str(text)
        .map_err(|_| "Invalid project extensions · original preserved")?;
    let extensions = match map.get("extensions") {
        None => return Ok(Vec::new()),
        Some(value) => value
            .as_object()
            .ok_or("Invalid project extensions · original preserved")?,
    };
    let Some(data) = extensions.get(SECTIONS) else {
        return Ok(Vec::new());
    };
    let sheet: Sheet = serde_json::from_value(data.clone()).map_err(|_| PROTECTED.to_string())?;
    if sheet.version != 1 {
        return Err(PROTECTED.into());
    }
    let mut cues = sheet.cues;
    check_cues(&mut cues)?;
    Ok(cues)
}

fn transform_cues(cues: &[Cue], op: TimeOp) -> Result<Vec<Cue>, String> {
    let mut out = Vec::new();
    match op {
        TimeOp::Insert { at, len } => {
            for cue in cues {
                let mut next = cue.clone();
                match cue.end_ticks {
                    None => {
                        if cue.start_ticks >= at {
                            next.start_ticks = plus(cue.start_ticks, len)?;
                        }
                    }
                    Some(end) if end <= at => {}
                    Some(end) if cue.start_ticks >= at => {
                        next.start_ticks = plus(cue.start_ticks, len)?;
                        next.end_ticks = Some(plus(end, len)?);
                    }
                    Some(end) => {
                        next.end_ticks = Some(plus(end, len)?);
                    }
                }
                out.push(next);
            }
        }
        TimeOp::Delete { at, len } => {
            let end_delete = plus(at, len)?;
            for cue in cues {
                match cue.end_ticks {
                    None => {
                        if (at..end_delete).contains(&cue.start_ticks) {
                            continue;
                        }
                        let mut next = cue.clone();
                        if cue.start_ticks >= end_delete {
                            next.start_ticks = cue.start_ticks - len;
                        }
                        out.push(next);
                    }
                    Some(end) => {
                        let mut next = cue.clone();
                        if end <= at {
                            out.push(next);
                        } else if cue.start_ticks >= end_delete {
                            next.start_ticks = cue.start_ticks - len;
                            next.end_ticks = Some(end - len);
                            out.push(next);
                        } else if cue.start_ticks >= at && end <= end_delete {
                            continue;
                        } else if cue.start_ticks < at && end <= end_delete {
                            next.end_ticks = Some(at);
                            out.push(next);
                        } else if cue.start_ticks >= at && end > end_delete {
                            next.start_ticks = at;
                            next.end_ticks = Some(end - len);
                            out.push(next);
                        } else {
                            next.end_ticks = Some(end - len);
                            out.push(next);
                        }
                    }
                }
            }
        }
        TimeOp::Duplicate { start, end } => {
            let len = end - start;
            for cue in cues {
                match cue.end_ticks {
                    None => {
                        let mut original = cue.clone();
                        if cue.start_ticks >= end {
                            original.start_ticks = plus(cue.start_ticks, len)?;
                        }
                        out.push(original);
                        if (start..end).contains(&cue.start_ticks) {
                            let mut copy = cue.clone();
                            copy.start_ticks = plus(cue.start_ticks, len)?;
                            out.push(copy);
                        }
                    }
                    Some(section_end) => {
                        if section_end <= start {
                            out.push(cue.clone());
                        } else if cue.start_ticks >= end {
                            let mut next = cue.clone();
                            next.start_ticks = plus(cue.start_ticks, len)?;
                            next.end_ticks = Some(plus(section_end, len)?);
                            out.push(next);
                        } else if section_end > end {
                            let mut next = cue.clone();
                            next.end_ticks = Some(plus(section_end, len)?);
                            out.push(next);
                        } else {
                            out.push(cue.clone());
                            if cue.start_ticks >= start && section_end <= end {
                                let mut copy = cue.clone();
                                copy.start_ticks = plus(cue.start_ticks, len)?;
                                copy.end_ticks = Some(plus(section_end, len)?);
                                out.push(copy);
                            }
                        }
                    }
                }
            }
        }
    }
    check_cues(&mut out)?;
    Ok(out)
}

fn transform_loop(range: Option<(i64, i64)>, op: TimeOp) -> Result<Option<(i64, i64)>, String> {
    let Some((a, b)) = range else {
        return Ok(None);
    };
    match op {
        TimeOp::Insert { at, len } => {
            if b <= at {
                Ok(Some((a, b)))
            } else if a >= at {
                Ok(Some((plus(a, len)?, plus(b, len)?)))
            } else {
                Ok(Some((a, plus(b, len)?)))
            }
        }
        TimeOp::Delete { at, len } => {
            let end = plus(at, len)?;
            if b <= at {
                Ok(Some((a, b)))
            } else if a >= end {
                Ok(Some((a - len, b - len)))
            } else if a >= at && b <= end {
                Ok(None)
            } else if a < at && b <= end {
                Ok(Some((a, at)))
            } else if a >= at {
                Ok(Some((at, b - len)))
            } else {
                Ok(Some((a, b - len)))
            }
        }
        TimeOp::Duplicate { start, end } => {
            let len = end - start;
            if b <= end {
                Ok(Some((a, b)))
            } else if a >= end {
                Ok(Some((plus(a, len)?, plus(b, len)?)))
            } else {
                Ok(Some((a, plus(b, len)?)))
            }
        }
    }
}

struct TrackEdit {
    id: TrackId,
    clips: Option<Vec<Arc<Clip>>>,
    passthrough: Option<Passthrough>,
}

struct Plan {
    tracks: Vec<TrackEdit>,
    cues: Option<Vec<Cue>>,
    loop_changed: bool,
    loop_range: Option<(Ticks, Ticks)>,
    loop_enabled: bool,
}

impl Plan {
    fn changed(&self) -> bool {
        !self.tracks.is_empty() || self.cues.is_some() || self.loop_changed
    }
}

fn plan(doc: &Document, op: TimeOp) -> Result<Plan, String> {
    op.validate()?;
    let mut copies = HashMap::new();
    if let TimeOp::Duplicate { start, end } = op {
        for track in doc.tracks() {
            for clip in track.clips() {
                if clip.start().get() < end && clip.end().get() > start {
                    copies.insert(clip.id(), ClipId::new());
                }
            }
        }
    }
    let old_cues = read_cues(doc)?;
    let new_cues = transform_cues(&old_cues, op)?;
    let cues = (old_cues != new_cues).then_some(new_cues);
    let old_loop = doc.loop_range().map(|(a, b)| (a.get(), b.get()));
    let new_loop = transform_loop(old_loop, op)?;
    let loop_changed = new_loop != old_loop || (new_loop.is_none() && doc.loop_enabled());
    let loop_enabled = new_loop.is_some() && doc.loop_enabled();
    let mut tracks = Vec::new();
    for track in doc.tracks() {
        let clips = transform_clips(doc, track, op, &copies)?;
        let passthrough = transform_track(track, op)?;
        if clips.is_some() || passthrough.is_some() {
            rizz_engine::freeze::ensure_editable(track)?;
            tracks.push(TrackEdit {
                id: track.id(),
                clips,
                passthrough,
            });
        }
    }
    Ok(Plan {
        tracks,
        cues,
        loop_changed,
        loop_range: new_loop.map(|(a, b)| (Ticks(a), Ticks(b))),
        loop_enabled,
    })
}

pub(super) fn apply(editor: &mut DocumentController, op: TimeOp) -> Result<(), String> {
    let plan = plan(editor.document(), op)?;
    if !plan.changed() {
        return Err("Nothing on the timeline changes at this position.".into());
    }
    let old = editor.document();
    let mut commands = Vec::new();
    let mut delete_ids = Vec::new();
    for edit in &plan.tracks {
        if let Some(clips) = &edit.clips {
            if let Some(track) = old.track(edit.id) {
                delete_ids.extend(track.clips().iter().map(|c| c.id()));
            }
            for clip in clips {
                commands.push(Edit::AddClip {
                    track: edit.id,
                    clip: (**clip).clone(),
                });
            }
        }
    }
    if !delete_ids.is_empty() {
        commands.insert(0, Edit::DeleteClips { clips: delete_ids });
    }
    if plan.loop_changed {
        commands.push(Edit::SetLoop {
            range: plan.loop_range,
            enabled: plan.loop_enabled,
        });
    }
    let recipes = plan
        .tracks
        .into_iter()
        .filter_map(|e| e.passthrough.map(|p| (e.id, p)))
        .collect();
    editor.commit_timeline(op.label(), &commands, recipes, plan.cues)
}
