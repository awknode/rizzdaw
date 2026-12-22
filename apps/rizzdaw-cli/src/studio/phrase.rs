//! Pattern-local edits, resolved against the exact snapshot in the batch.
//! Preserve the original tone representation, note order and unrelated data.
use rizz_engine::music::pattern::{MAX_NOTES, Note, Pattern, nearest};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) fn catalog(track: &Value, clip: &Value) -> Value {
    json!({
        "op":"note_edit",
        "description":"Edit matching note attacks in [from_tick,to_tick) within the original pattern, 960 ticks/beat. Optional inclusive key range. Snap onsets to the stored grid before shifting. Copy appends transformed notes. Reject empty selections, new unisons and out-of-range results atomically.",
        "required":["track","edit"],
        "fields":{"track":track,"clip":clip,"edit":{
            "type":"object","additionalProperties":false,"required":["from_tick","to_tick"],
            "properties":{
                "from_tick":{"type":"integer","minimum":0},"to_tick":{"type":"integer","minimum":1},
                "low_key":{"type":"integer","minimum":0,"maximum":127},"high_key":{"type":"integer","minimum":0,"maximum":127},
                "transpose":{"type":"integer","minimum":-127,"maximum":127},
                "shift_ticks":{"type":"integer"},"duration_ticks":{"type":"integer","minimum":1},
                "velocity_delta":{"type":"integer","minimum":-126,"maximum":126},
                "velocity_ramp":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":1,"maximum":127},"description":"Absolute first and last attack velocities by original onset. Exclusive with velocity_delta."},
                "quantize":{"type":"boolean"},"copy":{"type":"boolean"}
            }
        }},
        "example":{"op":"note_edit","track":"Lead","edit":{"from_tick":0,"to_tick":960,"transpose":7,"velocity_delta":-8,"copy":true}}
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    from_tick: u32,
    to_tick: u32,
    #[serde(default)]
    low_key: u8,
    high_key: Option<u8>,
    #[serde(default)]
    transpose: i8,
    #[serde(default)]
    shift_ticks: i32,
    duration_ticks: Option<u32>,
    #[serde(default)]
    quantize: bool,
    #[serde(default)]
    copy: bool,
    velocity_delta: Option<i8>,
    velocity_ramp: Option<[u8; 2]>,
}

impl Edit {
    fn change(&self, note: Note, step: u32, first: u32, last: u32) -> Option<Note> {
        let velocity = if let Some([a, b]) = self.velocity_ramp {
            if first == last {
                a
            } else {
                let span = u64::from(last - first);
                let offset = u64::from(note.start - first);
                ((u64::from(a) * (span - offset) + u64::from(b) * offset + span / 2) / span) as u8
            }
        } else {
            note.velocity
                .checked_add_signed(self.velocity_delta.unwrap_or(0))?
        };
        let start = if self.quantize {
            nearest(note.start, step)
        } else {
            note.start
        };
        Some(Note {
            key: note.key.checked_add_signed(self.transpose)?,
            velocity,
            start: start.checked_add_signed(self.shift_ticks)?,
            duration: self.duration_ticks.unwrap_or(note.duration),
        })
    }
}

pub(super) fn apply(midi: &mut Value, raw: &Value) -> Result<(), String> {
    let object = raw.as_object().ok_or("edit: expected an object")?;
    if object.values().any(Value::is_null)
        || object.get("velocity_ramp").is_some_and(|v| !v.is_array())
    {
        return Err("edit: omit unused fields and supply velocity_ramp as [first,last]".into());
    }
    let e = Edit::deserialize(raw).map_err(|err| format!("edit: {err}"))?;
    let mut pattern = Pattern::decode(midi)?;
    let end = pattern.bars * rizz_core::time::TICKS_PER_BAR as u32;
    let high = e.high_key.unwrap_or(127);
    if e.from_tick >= e.to_tick || e.to_tick > end || high > 127 || e.low_key > high {
        return Err(format!(
            "edit: select a nonempty range within 0..{end} ticks and keys 0..127"
        ));
    }
    if e.velocity_ramp.is_some() && e.velocity_delta.is_some() {
        return Err("edit: choose velocity_ramp or velocity_delta".into());
    }
    if e.velocity_ramp
        .is_some_and(|v| v.iter().any(|x| !(1..=127).contains(x)))
    {
        return Err("edit.velocity_ramp: expected two velocities in 1..127".into());
    }
    let selected: Vec<_> = pattern
        .notes
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            (e.from_tick..e.to_tick).contains(&n.start) && (e.low_key..=high).contains(&n.key)
        })
        .map(|(i, n)| (i, *n))
        .collect();
    let first = selected
        .iter()
        .map(|(_, n)| n.start)
        .min()
        .ok_or("edit: no matching note attacks")?;
    let last = selected.iter().map(|(_, n)| n.start).max().unwrap_or(first);
    if first == last && e.velocity_ramp.is_some_and(|[a, b]| a != b) {
        return Err(
            "edit.velocity_ramp: distinct endpoints require two different attack times".into(),
        );
    }
    if e.copy && selected.len() + pattern.notes.len() > MAX_NOTES {
        return Err(format!("edit.copy: exceeds {MAX_NOTES} notes"));
    }
    // A pre-existing double can move together. Never combine distinct attacks
    // into a new unison, including collisions with unselected notes.
    let original = pattern.notes.clone();
    for (index, note) in selected {
        let next = e
            .change(note, pattern.step, first, last)
            .filter(|n| {
                n.key <= 127
                    && (1..=127).contains(&n.velocity)
                    && n.duration > 0
                    && n.start < end
                    && n.duration <= end - n.start
            })
            .ok_or_else(|| {
                format!("edit: notes[{index}] would exceed pattern, pitch or velocity bounds")
            })?;
        if e.copy {
            pattern.notes.push(next);
        } else {
            pattern.notes[index] = next;
        }
    }
    let mut origins = BTreeMap::new();
    for (index, note) in pattern.notes.iter().enumerate() {
        let origin = original.get(index).map(|n| (n.start, n.key));
        if let Some(existing) = origins.insert((note.start, note.key), origin)
            && (origin.is_none() || existing != origin)
        {
            return Err(format!(
                "edit: collision at tick {} key {}",
                note.start, note.key
            ));
        }
    }
    if original == pattern.notes {
        return Err("edit: selected notes would not change".into());
    }
    midi["notes"] = json!(pattern.notes);
    Ok(())
}
