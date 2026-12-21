//! Structural counts describe stored patterns (including material outside
//! trims), not an estimate of audible notes or a render of the master.

use rizz_core::time::TICKS_PER_BAR;
use rizz_engine::rack::Rack;
use serde_json::{Value, json};

pub(super) fn midi(m: &Value) -> Value {
    let notes = m["notes"].as_array().map(Vec::as_slice).unwrap_or_default();
    let keys = notes.iter().filter_map(|n| n["key"].as_u64());
    json!({"bars":m["bars"], "tone":m["tone"], "root":m["root"], "scale":m["scale"],
        "note_count":notes.len(), "lowest_key":keys.clone().min(), "highest_key":keys.max()})
}

pub(super) fn drums(rack: &Rack) -> Value {
    let mut hits = 0;
    let pads: Vec<_> = rack
        .pads
        .iter()
        .map(|pad| {
            let count = (0..rack.bars())
                .flat_map(|i| pad.page(i as usize))
                .filter(|&&v| v != 0)
                .count();
            hits += count;
            json!({"sound":pad.sound, "hit_count":count})
        })
        .collect();
    json!({"swing":rack.swing, "hit_count":hits, "pads":pads,"steps":rack.steps(),"bars":rack.bars()})
}

pub(super) fn summarize(view: &mut Value) {
    let mut last = 0;
    let mut notes = 0;
    let mut hits = 0;
    for track in view["tracks"].as_array_mut().into_iter().flatten() {
        // Legacy inspection also projects raw v1 print settings. Don't
        // advertise a rejected direct slot as a usable instrument.
        if track.get("forge_error").is_some()
            && let Some(fields) = track.as_object_mut()
        {
            fields.remove("forge");
        }
        let mut first = None;
        let mut end = None;
        let mut gaps = 0;
        let mut overlaps = 0;
        let mut midi = 0;
        let mut racks = 0;
        for clip in track["clips"].as_array().into_iter().flatten() {
            let start = clip["start_ticks"].as_i64().unwrap_or_default();
            let stop = clip["end_ticks"].as_i64().unwrap_or_default();
            first.get_or_insert(start);
            // Use the furthest covered tick: a nested clip need not end last.
            if let Some(previous) = end {
                gaps += usize::from(start > previous);
                overlaps += usize::from(start < previous);
            }
            end = Some(stop.max(end.unwrap_or_default()));
            if let Some(n) = clip["midi_summary"]["note_count"].as_u64() {
                midi += 1;
                notes += n;
            }
            if let Some(n) = clip["rack_summary"]["hit_count"].as_u64() {
                racks += 1;
                hits += n;
            }
        }
        last = last.max(end.unwrap_or_default());
        track["overview"] = json!({"role":track["mix"]["role"], "start_ticks":first, "end_ticks":end,
            "gap_count":gaps, "overlap_count":overlaps, "midi_clips":midi, "rack_clips":racks,
            "clip_count":track["clips"].as_array().map_or(0, Vec::len)});
    }
    view["overview"] = json!({"end_ticks":last, "bars":(last as u64).div_ceil(TICKS_PER_BAR as u64),
        "ticks_per_bar":TICKS_PER_BAR, "note_count":notes, "rack_hit_count":hits});
}

/// Project the same snapshot used by inspect, plan and apply, retaining
/// selectors and edge settings for the next recipe.
pub(super) fn compact(mut view: Value) -> Value {
    fn omit(object: &mut Value, keys: &[&str]) {
        if let Some(fields) = object.as_object_mut() {
            for key in keys {
                fields.remove(*key);
            }
        }
    }
    omit(&mut view, &["media", "master", "rack"]);
    for track in view["tracks"].as_array_mut().into_iter().flatten() {
        omit(track, &["devices", "mix"]);
        for clip in track["clips"].as_array_mut().into_iter().flatten() {
            omit(clip, &["midi", "instrument", "rack"]);
        }
    }
    view
}
