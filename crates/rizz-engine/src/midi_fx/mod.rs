//! K5: worker-only transforms of a complete, untrimmed Studio pattern.
//! Run before tick-to-frame conversion, placement, voice allocation and chase.
//! A chain belongs to a track; its clock and seeded counters restart per clip.

#[cfg(test)]
mod tests;
mod transform;

use crate::music::{MAX_PATTERN_BARS, scale::ProjectKey};
use rizz_core::{Passthrough, Track, time::TICKS_PER_BAR};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::borrow::Cow;

pub const KEY: &str = "org.rizzdaw.midi-fx";
pub const MAX_EFFECTS: usize = 8;
pub const MAX_NOTES: usize = 4096;
const MAX_INTERVALS: usize = 12;
const MAX_BYTES: usize = 16 * 1024;

/// Local 960 PPQ coordinates, with an exclusive end at start + duration.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub start: i64,
    pub duration: i64,
    pub key: u8,
    pub velocity: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Up,
    Down,
    UpDown,
    Random,
    Chord,
    AsPlayed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Curve {
    Linear,
    Soft,
    Hard,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Effect {
    /// Gate is percent of the swung cell; swing delays odd steps by 0–60%.
    Arp {
        mode: Mode,
        division: String,
        gate: u8,
        swing: u8,
        octaves: u8,
        #[serde(default)]
        seed: u64,
    },
    /// Signed offsets from the root, excluding unison. With a project key,
    /// snap the root and count scale steps (+2,+4 for a triad); else semitones.
    Chord { intervals: Vec<i8> },
    /// Nearest project scale tone (lower on ties). Requires a project key.
    Scale {},
    /// Count includes the first hit. Ramp is the signed velocity delta at
    /// the last requested hit. The source release always cuts off repeats.
    Ratchet {
        division: String,
        count: u8,
        ramp: i16,
    },
    /// Curve, seeded additive scatter, then clamp to the requested range.
    Velocity {
        curve: Curve,
        min: u8,
        max: u8,
        random: u8,
        #[serde(default)]
        seed: u64,
    },
    /// Symmetric bounds in ticks and MIDI velocity units. Keeps duration.
    Humanize {
        timing: u16,
        velocity: u8,
        #[serde(default)]
        seed: u64,
    },
}

fn ticks(division: &str) -> Result<i64, String> {
    crate::modulators::division(division)
        .map(|d| d.ticks())
        .ok_or_else(|| "Invalid MIDI FX division".into())
}

impl Effect {
    fn validate(&self) -> Result<(), String> {
        let valid = match *self {
            Self::Arp {
                ref division,
                gate,
                swing,
                octaves,
                ..
            } => {
                ticks(division)?;
                (1..=100).contains(&gate) && swing <= 60 && (1..=4).contains(&octaves)
            }
            Self::Chord { ref intervals } => {
                (1..=MAX_INTERVALS).contains(&intervals.len())
                    && intervals
                        .iter()
                        .enumerate()
                        .all(|(i, n)| !matches!(*n, 0 | i8::MIN) && !intervals[..i].contains(n))
            }
            Self::Scale {} => true,
            Self::Ratchet {
                ref division,
                count,
                ramp,
            } => {
                ticks(division)?;
                (1..=32).contains(&count) && (-126..=126).contains(&ramp)
            }
            Self::Velocity {
                min, max, random, ..
            } => min > 0 && min <= max && max <= 127 && random <= 126,
            Self::Humanize {
                timing, velocity, ..
            } => timing <= 960 && velocity <= 126,
        };
        if !valid {
            return Err("Invalid MIDI FX settings".into());
        }
        Ok(())
    }
}

/// Validated, ordered v1 effects. Construct through `new` or `read`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Chain(Vec<Effect>);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    version: u8,
    effects: Vec<Effect>,
}

// Keep unrelated track fields opaque, including number and string spellings.
fn record(text: &str) -> Result<Option<&str>, String> {
    rizz_score_wire::field(text, KEY).map_err(|_| "Invalid or ambiguous track extensions".into())
}

fn decode(raw: &str) -> Result<Chain, String> {
    if raw.len() > MAX_BYTES || !raw.starts_with('{') {
        return Err("Expected MIDI FX object up to 16 KiB".into());
    }
    // Serde also accepts positional struct input. Require named effects and
    // check collection sizes before decoding any variable-size typed vectors.
    let rows = rizz_score_wire::field(raw, "effects")
        .map_err(|_| "Invalid MIDI FX fields")?
        .ok_or("Missing MIDI effects")?;
    bounded(rows, MAX_EFFECTS, |row| {
        if !row.starts_with('{') {
            return Err(rizz_score_wire::Invalid);
        }
        if let Some(intervals) = rizz_score_wire::field(row, "intervals")? {
            bounded(intervals, MAX_INTERVALS, |_| Ok(()))?;
        }
        Ok(())
    })
    .map_err(|_| "Invalid MIDI effects or collection limit exceeded")?;
    let wire: Wire = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    if wire.version != 1 {
        return Err("Expected MIDI FX v1".into());
    }
    Chain::new(wire.effects)
}

fn bounded(
    text: &str,
    limit: usize,
    mut visit: impl FnMut(&str) -> Result<(), rizz_score_wire::Invalid>,
) -> Result<(), rizz_score_wire::Invalid> {
    let mut count = 0;
    rizz_score_wire::elements(text, |item| {
        count += 1;
        if count > limit {
            return Err(rizz_score_wire::Invalid);
        }
        visit(item)
    })
}

impl Chain {
    pub fn new(effects: Vec<Effect>) -> Result<Self, String> {
        if effects.len() > MAX_EFFECTS {
            return Err("At most eight MIDI effects per track".into());
        }
        for effect in &effects {
            effect.validate()?;
        }
        Ok(Self(effects))
    }

    pub fn effects(&self) -> &[Effect] {
        &self.0
    }

    pub fn from_value(mut value: Value) -> Result<Self, String> {
        if value["version"].as_u64() != Some(1) || value.as_object().is_none_or(|o| o.len() != 2) {
            return Err("Expected MIDI FX v1".into());
        }
        let rows = value
            .get_mut("effects")
            .and_then(Value::as_array_mut)
            .filter(|a| a.len() <= MAX_EFFECTS)
            .ok_or("Expected up to eight MIDI effects")?;
        let mut effects = Vec::with_capacity(rows.len());
        for row in rows {
            if !row.is_object()
                || row["intervals"]
                    .as_array()
                    .is_some_and(|a| a.len() > MAX_INTERVALS)
            {
                return Err("Invalid MIDI effect object or too many intervals".into());
            }
            effects.push(serde_json::from_value(row.take()).map_err(|e| e.to_string())?);
        }
        Self::new(effects)
    }

    pub fn to_value(&self) -> Value {
        serde_json::json!({"version":1,"effects":self.0})
    }

    pub fn read(track: &Track) -> Result<Option<Self>, String> {
        record(track.passthrough().as_json().unwrap_or("{}"))?
            .map(decode)
            .transpose()
    }

    /// Preserve unrelated fields. An explicit empty chain clears the rack
    /// and masks any older side-map copy. Never overwrite unknown versions.
    pub fn apply(&self, track: &Track) -> Result<Track, String> {
        let raw = track.passthrough().as_json().unwrap_or("{}");
        let value = self.to_value().to_string();
        let text = if let Some(old) = record(raw)? {
            decode(old)?;
            // field returns the exact subslice, not a search for equal text.
            let start = old.as_ptr() as usize - raw.as_ptr() as usize;
            let mut text = raw.to_owned();
            text.replace_range(start..start + old.len(), &value);
            text
        } else {
            let prefix = raw
                .trim_end()
                .strip_suffix('}')
                .ok_or("Invalid track extensions")?;
            let sep = if prefix.trim_end().ends_with('{') {
                ""
            } else {
                ","
            };
            format!("{prefix}{sep}\"{KEY}\":{value}}}")
        };
        Ok(track.clone().with_passthrough(Passthrough::from_json(text)))
    }

    /// The caller retains existing source validation and aggregate plan
    /// budgets. Empty chains borrow verbatim, including original note order.
    pub fn transform<'a>(
        &self,
        notes: &'a [Note],
        length: i64,
        key: Option<ProjectKey>,
    ) -> Result<Cow<'a, [Note]>, String> {
        if self.0.is_empty() {
            return Ok(Cow::Borrowed(notes));
        }
        if let Some(k) = key {
            k.validate()?;
        }
        if notes.len() > MAX_NOTES
            || !(1..=i64::from(MAX_PATTERN_BARS) * TICKS_PER_BAR).contains(&length)
            || notes.iter().any(|n| {
                !(0..length).contains(&n.start)
                    || !(1..=length - n.start).contains(&n.duration)
                    || n.key > 127
                    || !(1..=127).contains(&n.velocity)
            })
        {
            return Err("Invalid MIDI FX pattern or note limit exceeded".into());
        }
        let mut current = notes.to_vec();
        current.sort_by_key(|n| n.start);
        for effect in &self.0 {
            current = transform::stage(effect, &current, length, key)?;
        }
        Ok(Cow::Owned(current))
    }
}
