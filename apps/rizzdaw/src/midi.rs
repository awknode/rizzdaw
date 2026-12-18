//! UI-owned pattern editor. All methods, including rendering, run off the audio thread.
use std::collections::VecDeque;

pub(crate) use rizz_engine::inspire::Tone;
use rizz_engine::music::{
    MAX_PATTERN_BARS as MAX_BARS,
    pattern::{MAX_NOTES, Note, Pattern, STEPS, Scale, nearest},
};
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
mod variations;

const BAR: u32 = rizz_core::time::TICKS_PER_BAR as u32;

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
