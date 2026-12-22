//! Pattern-local edits, resolved against the exact snapshot in the batch.
//! Preserve the original tone representation, note order and unrelated data.
use rizz_engine::music::pattern::{MAX_NOTES, Note, Pattern, STEPS, nearest};
use rizz_engine::music::scale::{Scale, degree_to_key};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const MAX_RATIO_TERM: u8 = 16;
const MAX_TIMING: u8 = 120;
const MAX_VELOCITY: u8 = 32;

pub(super) fn catalog(track: &Value, clip: &Value) -> Value {
    let quantize = json!({
        "description":"After rhythm scaling and before shift, move equal onsets together toward the nearest grid point from pattern tick zero. Grid and interpolation ties go forward. Preserve durations and stored grid. True uses the stored straight grid at full strength; false disables snapping.",
        "oneOf":[{"type":"boolean"},{
            "type":"object","additionalProperties":false,"minProperties":1,
            "properties":{
                "grid_ticks":{"type":"integer","enum":STEPS.map(|(ticks, _)| ticks),"description":"Grid spacing in ticks. Defaults to the clip's stored step."},
                "swing":{"type":"integer","minimum":0,"maximum":60,"default":0,"description":"Delay odd grid points by this percent of one step, rounded to the nearest tick, before choosing the nearest point."},
                "strength":{"type":"integer","minimum":1,"maximum":100,"default":100,"description":"Percent of the distance to the target."}
            }
        }]
    });
    let diatonic = json!({
        "type":"object","additionalProperties":false,"required":["steps"],
        "description":"Move by signed scale steps after inversion, before semitone transpose. Use the clip's stored MIDI root and scale (Minor = natural minor, Pentatonic = major pentatonic, Chromatic = semitones), or supply both root and scale for this edit only. No project key lookup or metadata changes. An out-of-scale pitch entering this step rejects the whole edit. For thirds in a seven-note scale use edit.diatonic.steps:2 and edit.copy:true.",
        "dependentRequired":{"root":["scale"],"scale":["root"]},
        "properties":{
            "steps":{"type":"integer","minimum":-127,"maximum":127,"not":{"const":0},"description":"+1 moves to the next scale tone; -1 to the previous. The result must fit MIDI 0..127 before transpose."},
            "root":{"type":"integer","minimum":0,"maximum":11,"description":"Tonic pitch class: 0=C, 1=C#, ..., 11=B."},
            "scale":{"type":"string","enum":Scale::ALL}
        }
    });
    let ratio = |description: &str| {
        json!({
            "type":"array","minItems":2,"maxItems":2,"description":description,
            "items":{"type":"integer","minimum":1,"maximum":MAX_RATIO_TERM}
        })
    };
    let humanize = json!({
        "type":"object","additionalProperties":false,"required":["seed"],
        "description":"Last, offset each note by up to +/- timing_ticks and +/- velocity. Supply at least one positive limit. Independent offsets repeat by seed and original note index; no clamping.",
        "properties":{
            "seed":{"type":"integer","minimum":0,"maximum":u32::MAX},
            "timing_ticks":{"type":"integer","minimum":0,"maximum":MAX_TIMING,"default":0},
            "velocity":{"type":"integer","minimum":0,"maximum":MAX_VELOCITY,"default":0}
        },
        "anyOf":[
            {"required":["timing_ticks"],"properties":{"timing_ticks":{"minimum":1}}},
            {"required":["velocity"],"properties":{"velocity":{"minimum":1}}}
        ]
    });
    json!({
        "op":"note_edit",
        "description":"Select original attacks in [from_tick,to_tick) and the inclusive key range, 960 ticks/beat. Velocity ramps follow original attacks. Voice chords, reflect pitches, move by scale steps, then transpose by semitones. Mirror full notes, scale rhythm, quantize onsets, shift, resize, then humanize. Copy appends in source order. Empty selections, collapsed notes, new unisons and out-of-range results reject the whole edit.",
        "required":["track","edit"],
        "fields":{"track":track,"clip":clip,"edit":{
            "type":"object","additionalProperties":false,"required":["from_tick","to_tick"],
            "not":{"required":["length_ratio","duration_ticks"]},
            "properties":{
                "from_tick":{"type":"integer","minimum":0},"to_tick":{"type":"integer","minimum":1},
                "low_key":{"type":"integer","minimum":0,"maximum":127},"high_key":{"type":"integer","minimum":0,"maximum":127},
                "chord_inversion":{"type":"integer","minimum":-11,"maximum":11,"not":{"const":0},"description":"At each selected original attack, +N raises the lowest N pitches by 12 semitones; -N lowers the highest N by 12. Select the entire attack: distinct pitches spanning less than an octave, more voices than moves. Every moved pitch must fit MIDI 0..127 before invert_key. For a copied inversion, shift to a free tick."},
                "invert_key":{"type":"integer","minimum":0,"maximum":127,"description":"Reflect each MIDI pitch about this key: 2 * invert_key - key. The reflection must itself be in 0..127."},
                "diatonic":diatonic,
                "retrograde":{"type":"boolean","description":"Mirror each selected note within [from_tick,to_tick). A note ending at to_tick starts at from_tick; a note ending later rejects the edit."},
                "rhythm_ratio":ratio("[numerator,denominator] scales both attack and release about from_tick, nearest tick (ties forward). [2,1] doubles time, [1,2] halves it. Results may extend past to_tick within the pattern."),
                "length_ratio":ratio("[numerator,denominator] scales duration after rhythm scaling, nearest tick (ties up), without moving attacks. Exclusive with duration_ticks."),
                "humanize":humanize,
                "transpose":{"type":"integer","minimum":-127,"maximum":127},
                "shift_ticks":{"type":"integer"},"duration_ticks":{"type":"integer","minimum":1},
                "velocity_delta":{"type":"integer","minimum":-126,"maximum":126},
                "velocity_ramp":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":1,"maximum":127},"description":"Absolute first and last attack velocities by original onset. Exclusive with velocity_delta."},
                "quantize":quantize,"copy":{"type":"boolean"}
            }
        }},
        "example":{"op":"note_edit","track":"Lead","edit":{"from_tick":0,"to_tick":960,"rhythm_ratio":[3,2],"length_ratio":[3,4],"diatonic":{"steps":2},"velocity_delta":-8,"copy":true}}
    })
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Quantize {
    Enabled(bool),
    Grid {
        grid_ticks: Option<u32>,
        #[serde(default)]
        swing: u8,
        strength: Option<u8>,
    },
}

impl Quantize {
    fn onset(&self, start: u32, stored_step: u32) -> u32 {
        let (step, swing, weight) = match *self {
            Self::Enabled(false) => return start,
            Self::Enabled(true) => return nearest(start, stored_step),
            Self::Grid {
                grid_ticks,
                swing,
                strength,
            } => (
                grid_ticks.unwrap_or(stored_step),
                swing,
                u32::from(strength.unwrap_or(100)),
            ),
        };
        let target = if swing == 0 {
            nearest(start, step)
        } else {
            // Compare the two midpoints in the absolute pair. Snapping straight
            // first would move already-swung notes again at high swing values.
            let pair = 2 * step;
            let base = start / pair * pair;
            let odd = step + scaled(step, [swing, 100]);
            let twice = 2 * (start - base);
            if twice < odd {
                base
            } else if twice < odd + pair {
                base + odd
            } else {
                base + pair
            }
        };
        // Even after maximum rhythm expansion the weighted sum fits u32.
        (start * (100 - weight) + target * weight + 50) / 100
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Diatonic {
    steps: i8,
    root: Option<u8>,
    scale: Option<Scale>,
}

impl Diatonic {
    fn move_key(&self, key: u8, pattern: &Pattern) -> Result<u8, String> {
        let root = self.root.unwrap_or(pattern.root);
        let scale = self.scale.unwrap_or_else(|| pattern.scale.into());
        // Octaves for degree_to_key start at the tonic, including below MIDI C-1.
        let relative = i32::from(key) - i32::from(root);
        let octave = relative.div_euclid(12) - 1;
        let interval = relative.rem_euclid(12) as u8;
        let index = scale
            .intervals()
            .iter()
            .position(|&i| i == interval)
            .ok_or_else(|| {
                format!(
                    "diatonic: key {key} is outside the scale (root {root}, {})",
                    json!(scale)
                )
            })?;
        let degree = index as i32 + 1 + i32::from(self.steps);
        degree_to_key(root, scale, degree, octave)
            .ok_or_else(|| "diatonic: result outside MIDI 0..127".into())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Humanize {
    seed: u32,
    #[serde(default)]
    timing_ticks: u8,
    #[serde(default)]
    velocity: u8,
}

impl Humanize {
    fn offsets(&self, index: usize) -> (i32, i8) {
        // SplitMix64 keyed by the source row, not the selection or traversal
        // order. Separate halves keep the axes stable when one is disabled.
        let mut x = (u64::from(self.seed) << 32) | index as u64;
        x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^= x >> 31;
        let jitter =
            |bits: u32, limit: u8| (bits % (2 * u32::from(limit) + 1)) as i32 - i32::from(limit);
        (
            jitter(x as u32, self.timing_ticks),
            jitter((x >> 32) as u32, self.velocity) as i8,
        )
    }
}

// At most 64 bars * 3840 ticks * 16 (rhythm) * 16 (length) fits u32.
fn scaled(ticks: u32, [num, den]: [u8; 2]) -> u32 {
    let den = u32::from(den);
    (ticks * u32::from(num) + den / 2) / den
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    from_tick: u32,
    to_tick: u32,
    #[serde(default)]
    low_key: u8,
    high_key: Option<u8>,
    chord_inversion: Option<i8>,
    invert_key: Option<u8>,
    diatonic: Option<Diatonic>,
    #[serde(default)]
    retrograde: bool,
    rhythm_ratio: Option<[u8; 2]>,
    length_ratio: Option<[u8; 2]>,
    humanize: Option<Humanize>,
    #[serde(default)]
    transpose: i8,
    #[serde(default)]
    shift_ticks: i32,
    duration_ticks: Option<u32>,
    quantize: Option<Quantize>,
    #[serde(default)]
    copy: bool,
    velocity_delta: Option<i8>,
    velocity_ramp: Option<[u8; 2]>,
}

impl Edit {
    fn pitch(&self, mut key: u8, pattern: &Pattern) -> Result<u8, String> {
        if let Some(pivot) = self.invert_key {
            key = (2 * pivot)
                .checked_sub(key)
                .filter(|&k| k <= 127)
                .ok_or("invert_key: result outside MIDI 0..127")?;
        }
        if let Some(diatonic) = &self.diatonic {
            key = diatonic.move_key(key, pattern)?;
        }
        key.checked_add_signed(self.transpose)
            .filter(|&k| k <= 127)
            .ok_or_else(|| "transpose: result outside MIDI 0..127".into())
    }

    fn change(&self, index: usize, note: Note, step: u32, first: u32, last: u32) -> Option<Note> {
        let mut velocity = if let Some([a, b]) = self.velocity_ramp {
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
        let mut start = note.start;
        if self.retrograde {
            // The gap after the original release becomes the leading gap.
            start = self.from_tick + (self.to_tick - note.start - note.duration);
        }
        let mut duration = note.duration;
        if let Some(ratio) = self.rhythm_ratio {
            // Round shared boundaries identically, even for adjoining notes
            // whose individual durations would round in opposite directions.
            let offset = start - self.from_tick;
            let attack = scaled(offset, ratio);
            duration = scaled(offset + duration, ratio) - attack;
            if duration == 0 {
                return None;
            }
            start = self.from_tick + attack;
        }
        if let Some(quantize) = &self.quantize {
            start = quantize.onset(start, step);
        }
        start = start.checked_add_signed(self.shift_ticks)?;
        if let Some(ratio) = self.length_ratio {
            duration = scaled(duration, ratio);
        }
        if let Some(humanize) = &self.humanize {
            if !(1..=127).contains(&velocity) {
                return None;
            }
            let (timing, dynamics) = humanize.offsets(index);
            start = start.checked_add_signed(timing)?;
            velocity = velocity.checked_add_signed(dynamics)?;
        }
        Some(Note {
            key: note.key,
            velocity,
            start,
            duration: self.duration_ticks.unwrap_or(duration),
        })
    }

    fn parse(raw: &Value) -> Result<Self, String> {
        let object = raw.as_object().ok_or("edit: expected an object")?;
        if object.values().any(Value::is_null) {
            return Err("edit: omit unused fields".into());
        }
        for field in ["velocity_ramp", "rhythm_ratio", "length_ratio"] {
            if object.get(field).is_some_and(|v| !v.is_array()) {
                return Err(format!("edit.{field}: expected a pair of integers"));
            }
        }
        if object.get("humanize").is_some_and(|v| !v.is_object()) {
            return Err("edit.humanize: expected an object".into());
        }
        if let Some(q) = object.get("quantize")
            && !q.is_boolean()
            && q.as_object()
                .is_none_or(|fields| fields.is_empty() || fields.values().any(Value::is_null))
        {
            return Err(
                "edit.quantize: use a boolean or nonempty grid settings without nulls".into(),
            );
        }
        if let Some(value) = object.get("diatonic") {
            let fields = value
                .as_object()
                .ok_or("edit.diatonic: expected an object")?;
            // Serde accepts object-form unit variants; the catalog requires a string.
            if fields.values().any(Value::is_null)
                || fields.get("scale").is_some_and(|s| !s.is_string())
            {
                return Err("edit.diatonic: omit unused fields and use a scale name string".into());
            }
        }
        let e = Self::deserialize(raw).map_err(|err| format!("edit: {err}"))?;
        if let Some(Quantize::Grid {
            grid_ticks,
            swing,
            strength,
        }) = &e.quantize
        {
            if grid_ticks.is_some_and(|step| !STEPS.iter().any(|&(ticks, _)| ticks == step)) {
                return Err("edit.quantize.grid_ticks: expected a supported MIDI step".into());
            }
            if *swing > 60 || strength.is_some_and(|s| !(1..=100).contains(&s)) {
                return Err("edit.quantize: expected swing in 0..60 and strength in 1..100".into());
            }
        }
        if e.chord_inversion
            .is_some_and(|n| !(1..=11).contains(&n.unsigned_abs()))
        {
            return Err("edit.chord_inversion: expected a nonzero integer in -11..11".into());
        }
        if let Some(d) = &e.diatonic {
            if d.steps == 0 || d.steps == i8::MIN {
                return Err("edit.diatonic.steps: expected a nonzero integer in -127..127".into());
            }
            if d.root.is_some() != d.scale.is_some() || d.root.is_some_and(|root| root > 11) {
                return Err("edit.diatonic: supply both root (0..11) and scale, or neither".into());
            }
        }
        for (field, ratio) in [
            ("rhythm_ratio", e.rhythm_ratio),
            ("length_ratio", e.length_ratio),
        ] {
            if ratio.is_some_and(|pair| pair.iter().any(|v| !(1..=MAX_RATIO_TERM).contains(v))) {
                return Err(format!(
                    "edit.{field}: expected two integers in 1..{MAX_RATIO_TERM}"
                ));
            }
        }
        if e.length_ratio.is_some() && e.duration_ticks.is_some() {
            return Err("edit: choose length_ratio or duration_ticks".into());
        }
        if let Some(h) = &e.humanize
            && (h.timing_ticks > MAX_TIMING
                || h.velocity > MAX_VELOCITY
                || (h.timing_ticks == 0 && h.velocity == 0))
        {
            return Err(format!(
                "edit.humanize: supply timing_ticks in 0..{MAX_TIMING} and/or velocity in 0..{MAX_VELOCITY}, at least one positive"
            ));
        }
        if e.invert_key.is_some_and(|key| key > 127) {
            return Err("edit.invert_key: expected a MIDI key in 0..127".into());
        }
        if e.velocity_ramp.is_some() && e.velocity_delta.is_some() {
            return Err("edit: choose velocity_ramp or velocity_delta".into());
        }
        if e.velocity_ramp
            .is_some_and(|v| v.iter().any(|x| !(1..=127).contains(x)))
        {
            return Err("edit.velocity_ramp: expected two velocities in 1..127".into());
        }
        Ok(e)
    }
}

// Rank references, never the rows themselves: copies and seeded offsets still
// follow source order. A closed voicing makes the opposite rotation exact.
fn invert_chords(
    selected: &mut [(usize, Note)],
    original: &[Note],
    turns: i8,
) -> Result<(), String> {
    let total = selected.len();
    let mut chords = BTreeMap::<u32, Vec<&mut Note>>::new();
    for (_, note) in selected {
        chords.entry(note.start).or_default().push(note);
    }
    if original
        .iter()
        .filter(|n| chords.contains_key(&n.start))
        .count()
        != total
    {
        return Err("edit.chord_inversion: key range splits a selected attack".into());
    }
    let count = usize::from(turns.unsigned_abs());
    for (tick, mut voices) in chords {
        voices.sort_unstable_by_key(|n| n.key);
        if voices.len() <= count
            || voices.windows(2).any(|pair| pair[0].key == pair[1].key)
            || voices[voices.len() - 1].key - voices[0].key >= 12
        {
            return Err(format!(
                "edit.chord_inversion: tick {tick} needs more than {count} voices with distinct pitches spanning less than an octave"
            ));
        }
        if turns < 0 {
            voices.reverse();
        }
        for note in voices.into_iter().take(count) {
            note.key = note
                .key
                .checked_add_signed(12 * turns.signum())
                .filter(|&k| k <= 127)
                .ok_or_else(|| {
                    format!("edit.chord_inversion: tick {tick} would exceed MIDI 0..127")
                })?;
        }
    }
    Ok(())
}

pub(super) fn apply(midi: &mut Value, raw: &Value) -> Result<(), String> {
    let e = Edit::parse(raw)?;
    let mut pattern = Pattern::decode(midi)?;
    let end = pattern.bars * rizz_core::time::TICKS_PER_BAR as u32;
    let high = e.high_key.unwrap_or(127);
    if e.from_tick >= e.to_tick || e.to_tick > end || high > 127 || e.low_key > high {
        return Err(format!(
            "edit: select a nonempty range within 0..{end} ticks and keys 0..127"
        ));
    }
    let mut selected: Vec<_> = pattern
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
    if let Some(turns) = e.chord_inversion {
        invert_chords(&mut selected, &pattern.notes, turns)?;
    }
    // A pre-existing double can move together. Never combine distinct attacks
    // into a new unison, including collisions with unselected notes.
    let original = pattern.notes.clone();
    for (index, mut note) in selected {
        if e.retrograde && note.duration > e.to_tick - note.start {
            return Err(format!(
                "edit.retrograde: notes[{index}] ends after to_tick"
            ));
        }
        note.key = e
            .pitch(note.key, &pattern)
            .map_err(|err| format!("edit: notes[{index}] {err}"))?;
        let next = e
            .change(index, note, pattern.step, first, last)
            .filter(|n| {
                (1..=127).contains(&n.velocity)
                    && n.duration > 0
                    && n.start < end
                    && n.duration <= end - n.start
            })
            .ok_or_else(|| {
                format!("edit: notes[{index}] would collapse or exceed pattern or velocity bounds")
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
