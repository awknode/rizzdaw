//! T-164 control-side projections pending core contract acceptance. Borrow
//! identity/timing from the snapshot, never rewrite the source on a read.
use crate::inspire::Tone;
use rizz_core::{Clip, TrackId, time::TICKS_PER_BAR};
use serde::Deserialize;
use serde_json::Value;

// The existing typed graph is the routing projection. Use the same validator
// for native canvas edits, CLI batches and live/offline plan construction.
pub use crate::mix::{Patch as MixRouting, Point, Role, validate_graph};

#[derive(Debug, PartialEq)]
pub enum MainOutput {
    Master,
    Group(TrackId),
}

#[derive(Debug, PartialEq)]
pub struct PostFaderSend {
    pub bus: TrackId,
    pub gain_db: f32,
}

#[derive(Debug, PartialEq)]
pub struct Sidechain {
    pub source: TrackId,
    pub reduction_db: f32,
}

impl MixRouting {
    #[must_use]
    pub fn main_output(&self) -> MainOutput {
        self.output.map_or(MainOutput::Master, MainOutput::Group)
    }

    #[must_use]
    pub fn post_fader(&self) -> Option<PostFaderSend> {
        self.send.map(|bus| PostFaderSend {
            bus,
            gain_db: self.send_db,
        })
    }

    #[must_use]
    pub fn sidechain(&self) -> Option<Sidechain> {
        self.duck_from.map(|source| Sidechain {
            source,
            reduction_db: self.duck_db,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MidiNote {
    pub start: i64,
    pub duration: i64,
    pub key: u8,
    pub velocity: u8,
}

#[derive(Debug, Deserialize)]
pub enum Scale {
    Chromatic,
    Major,
    Minor,
    Dorian,
    Pentatonic,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MidiPattern {
    version: u8,
    pub bars: u8,
    pub root: u8,
    pub step: u16,
    pub scale: Scale,
    pub notes: Vec<MidiNote>,
    pub tone: Tone,
}

impl MidiPattern {
    /// Unsupported extensions stay opaque and keep their ordinary audio.
    #[must_use]
    pub fn read(clip: &Clip) -> Option<Self> {
        let text = clip.passthrough().as_json()?;
        if text.len() > 1024 * 1024 {
            return None;
        }
        let mut data: Value = serde_json::from_str(text).ok()?;
        let wrapper = data.get_mut("org.rizzdaw.pattern")?.as_object_mut()?;
        if wrapper.len() != 3
            || wrapper.get("version")?.as_u64()? != 1
            || wrapper.get("instrument")?.as_str()? != "synth"
        {
            return None;
        }
        let raw = wrapper.remove("midi")?;
        if raw.get("notes")?.as_array()?.len() > 4096 {
            return None;
        }
        let pattern: Self = serde_json::from_value(raw).ok()?;
        let ticks = i64::from(pattern.bars) * TICKS_PER_BAR;
        (pattern.version == 1
            && (1..=16).contains(&pattern.bars)
            && pattern.root < 12
            && matches!(pattern.step, 960 | 480 | 320 | 240 | 160 | 120)
            && pattern.notes.iter().all(|n| {
                (0..ticks).contains(&n.start)
                    && (1..=ticks - n.start).contains(&n.duration)
                    && n.key < 128
                    && (1..=127).contains(&n.velocity)
            }))
        .then_some(pattern)
    }
}
