//! UI-owned pattern editor. All methods, including rendering, run off the audio thread.
use std::collections::VecDeque;

use rizz_engine::music::MAX_PATTERN_BARS as MAX_BARS;
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod chords;
mod consolidate;
mod generate;
mod input;
mod roll;
mod smf;
mod steps;
pub(crate) mod synth;
#[cfg(test)]
mod tests;

const BAR: u32 = rizz_core::time::TICKS_PER_BAR as u32;
const MAX_NOTES: usize = 4096;
const STEPS: [(u32, &str); 6] = [
    (960, "1/4"),
    (480, "1/8"),
    (320, "1/8 T"),
    (240, "1/16"),
    (160, "1/16 T"),
    (120, "1/32"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    start: u32,
    duration: u32,
    key: u8,
    velocity: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Scale {
    Chromatic,
    Major,
    Minor,
    Dorian,
    Pentatonic,
}

pub(crate) use rizz_engine::inspire::Tone;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pattern {
    version: u8,
    bars: u32,
    step: u32,
    root: u8,
    scale: Scale,
    tone: Tone,
    notes: Vec<Note>,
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
    fn decode(data: &Value) -> Result<Self, String> {
        if data["notes"].as_array().is_none_or(|a| a.len() > MAX_NOTES) {
            return Err("Missing or oversized MIDI note list".into());
        }
        let pattern = Self::deserialize(data).map_err(|e| e.to_string())?;
        if !pattern.valid() {
            return Err("Invalid MIDI pattern or unsupported version".into());
        }
        Ok(pattern)
    }

    fn valid(&self) -> bool {
        self.version == 1
            && (1..=MAX_BARS).contains(&self.bars)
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

    fn in_scale(&self, key: u8) -> bool {
        let degrees: &[u8] = match self.scale {
            Scale::Chromatic => return true,
            Scale::Major => &[0, 2, 4, 5, 7, 9, 11],
            Scale::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Scale::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Scale::Pentatonic => &[0, 2, 4, 7, 9],
        };
        degrees.contains(&((key + 12 - self.root) % 12))
    }

    fn conform(&mut self) {
        let pitches: [u8; 128] = std::array::from_fn(|i| {
            (0u8..128)
                .filter(|&k| self.in_scale(k))
                .min_by_key(|k| k.abs_diff(i as u8))
                .unwrap_or(i as u8)
        });
        for n in &mut self.notes {
            n.key = pitches[n.key as usize];
        }
    }

    fn transpose(&mut self, delta: i8) -> Result<(), String> {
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

    fn quantize(&mut self) {
        let length = self.bars * BAR;
        for n in &mut self.notes {
            n.start = nearest(n.start, self.step).min(length - self.step);
            n.duration = n.duration.min(length - n.start);
        }
    }
}

fn nearest(tick: u32, step: u32) -> u32 {
    (tick + step / 2) / step * step
}

/// Own one studio per editable pattern. Poll even while the editor is hidden.
#[derive(Default)]
pub struct MidiStudio {
    pattern: Pattern,
    undo: VecDeque<Pattern>,
    redo: Vec<Pattern>,
    revision: u64,
    triggers: Vec<(u8, u8)>,
    input: input::Input,
    generator: Option<generate::Generator>,
    step_draft: Option<steps::Sequence>,
    groove: Option<roll::groove::Edit>,
    view: roll::View,
    editor_inactive: bool,
    message: String,
}

impl MidiStudio {
    pub(crate) fn set_tone(&mut self, tone: Tone) {
        let before = self.pattern.clone();
        self.pattern.tone = tone;
        self.checkpoint(before);
    }

    pub(crate) fn tone(&self) -> Tone {
        self.pattern.tone
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn length_ticks(&self) -> u32 {
        self.pattern.bars * BAR
    }

    /// Absolute start, gate (both at 960 PPQ), MIDI pitch, attack velocity.
    pub fn notes(&self) -> Vec<(u32, u32, u8, u8)> {
        let mut notes: Vec<_> = self
            .pattern
            .notes
            .iter()
            .map(|n| (n.start, n.duration, n.key, n.velocity))
            .collect();
        notes.sort_by_key(|n| n.0);
        notes
    }

    pub fn take_triggers(&mut self) -> Vec<(u8, u8)> {
        std::mem::take(&mut self.triggers)
    }

    fn trigger(&mut self, key: u8, velocity: u8) {
        // Match the host's simultaneous monitor voice budget. Capture is independent.
        if self.triggers.len() < 8 {
            self.triggers.push((key, velocity));
        } else if self.message.is_empty() {
            self.message = "Audition limited to 8 voices per update".into();
        }
    }

    pub fn save(&self) -> Value {
        serde_json::to_value(&self.pattern).unwrap_or(Value::Null)
    }

    /// Validate before touching the live pattern. Connections and takes aren't project data.
    pub fn restore(&mut self, data: &Value) -> Result<(), String> {
        *self = Self {
            pattern: Pattern::decode(data)?,
            editor_inactive: self.editor_inactive,
            revision: self.revision.wrapping_add(1),
            ..Self::default()
        };
        self.focus_notes();
        Ok(())
    }

    // Snapshot once per edit, whole pointer gesture or complete overdub pass.
    fn checkpoint(&mut self, before: Pattern) {
        if before == self.pattern {
            return;
        }
        if self.undo.len() == 256 {
            self.undo.pop_front();
        }
        self.undo.push_back(before);
        self.redo.clear();
        self.changed();
    }

    fn changed(&mut self) {
        self.groove = None;
        self.revision = self.revision.wrapping_add(1);
    }

    fn history(&mut self, redo: bool) {
        if redo {
            let Some(next) = self.redo.pop() else {
                return;
            };
            self.undo
                .push_back(std::mem::replace(&mut self.pattern, next));
        } else {
            let Some(prev) = self.undo.pop_back() else {
                return;
            };
            self.redo.push(std::mem::replace(&mut self.pattern, prev));
        }
        self.focus_notes();
        self.changed();
    }
}
