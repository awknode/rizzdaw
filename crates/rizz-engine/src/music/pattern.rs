//! Shared v1 synth pattern draft, in original musical ticks. Control thread only.
//! Decode the inner MIDI object after the owner has checked the enclosing
//! recipe. Keep original owner bytes for unsupported or unedited scores.
use super::{MAX_PATTERN_BARS, scale};
use crate::inspire::Tone;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const BAR: u32 = rizz_core::time::TICKS_PER_BAR as u32;
pub const MAX_NOTES: usize = 4096;
pub const STEPS: [(u32, &str); 6] = [
    (960, "1/4"),
    (480, "1/8"),
    (320, "1/8 T"),
    (240, "1/16"),
    (160, "1/16 T"),
    (120, "1/32"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub start: u32,
    pub duration: u32,
    pub key: u8,
    pub velocity: u8,
}

/// Preserve the five v1 spellings independently of project-key metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scale {
    Chromatic,
    Major,
    Minor,
    Dorian,
    Pentatonic,
}

impl From<Scale> for scale::Scale {
    fn from(value: Scale) -> Self {
        match value {
            Scale::Chromatic => Self::Chromatic,
            Scale::Major => Self::Major,
            Scale::Minor => Self::NaturalMinor,
            Scale::Dorian => Self::Dorian,
            Scale::Pentatonic => Self::MajorPentatonic,
        }
    }
}

/// Editable snapshot. Validate after direct field edits and before publishing.
/// Indices refer to the original order in one draft revision only.
/// Use [`Pattern::decode`] for project data. Derived deserialization alone
/// is for trusted snapshots and does not enforce the draft limits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pattern {
    pub version: u8,
    pub bars: u32,
    pub step: u32,
    pub root: u8,
    pub scale: Scale,
    pub tone: Tone,
    pub notes: Vec<Note>,
}

impl Default for Pattern {
    fn default() -> Self {
        Self {
            version: 1,
            bars: 2,
            step: 240,
            root: 0,
            scale: Scale::Chromatic,
            tone: Tone::SILK,
            notes: vec![],
        }
    }
}

impl Pattern {
    /// Bound the note list before deserializing and resolve the actual Inspire
    /// tone, including any edited patch, before exposing an editable draft.
    pub fn decode(data: &Value) -> Result<Self, String> {
        let rows = data["notes"]
            .as_array()
            .filter(|a| a.len() <= MAX_NOTES)
            .ok_or("Missing or oversized MIDI note list")?;
        // Serde also accepts positional structs and object-form unit variants.
        // Neither is a v1 synth score. Never turn one into an active recipe.
        if !data["scale"].is_string() || rows.iter().any(|row| !row.is_object()) {
            return Err("Invalid MIDI pattern or unsupported version".into());
        }
        let pattern = Self::deserialize(data).map_err(|e| e.to_string())?;
        if !pattern.valid() {
            return Err("Invalid MIDI pattern or unsupported version".into());
        }
        Ok(pattern)
    }

    pub fn valid(&self) -> bool {
        self.version == 1
            && (1..=MAX_PATTERN_BARS).contains(&self.bars)
            && self.root < 12
            && STEPS.iter().any(|(ticks, _)| *ticks == self.step)
            && self.notes.len() <= MAX_NOTES
            && self.notes.iter().all(|n| {
                n.key < 128
                    && (1..=127).contains(&n.velocity)
                    && n.duration > 0
                    && n.start < self.bars * BAR
                    && n.duration <= self.bars * BAR - n.start
            })
    }

    pub fn in_scale(&self, key: u8) -> bool {
        scale::contains(key, self.root, self.scale.into())
    }

    /// Nearest scale tone, preferring the lower key on ties.
    pub fn conform(&mut self) {
        if !self.valid() {
            return;
        }
        let scale = self.scale.into();
        for n in &mut self.notes {
            n.key = scale::snap(n.key, self.root, scale, scale::SnapDirection::Nearest);
        }
    }

    /// Check every pitch before changing any note.
    pub fn transpose(&mut self, delta: i8) -> Result<(), String> {
        if !self.valid() {
            return Err("Invalid MIDI pattern or unsupported version".into());
        }
        if self
            .notes
            .iter()
            .any(|n| !(0..128).contains(&(i16::from(n.key) + i16::from(delta))))
        {
            return Err("Transpose would exceed MIDI pitch range".into());
        }
        for n in &mut self.notes {
            n.key = n.key.saturating_add_signed(delta);
        }
        Ok(())
    }

    /// Snap onsets with ties forward; shorten gates only at the pattern end.
    /// Invalid drafts are left intact for the caller to correct.
    pub fn quantize(&mut self) {
        if !self.valid() {
            return;
        }
        let length = self.bars * BAR;
        for n in &mut self.notes {
            n.start = nearest(n.start, self.step).min(length - self.step);
            n.duration = n.duration.min(length - n.start);
        }
    }
}

/// Round an absolute tick to the grid. A zero step disables snapping.
pub fn nearest(tick: u32, step: u32) -> u32 {
    if step == 0 {
        return tick;
    }
    (tick.saturating_add(step / 2) / step) * step
}

#[cfg(test)]
mod tests;
