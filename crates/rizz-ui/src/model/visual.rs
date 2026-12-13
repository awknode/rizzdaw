//! Arrangement previews use source-relative ticks; projection never touches audio.
use rizz_core::ClipId;
use std::{collections::HashMap, sync::Arc};
/// One event in an editable piano roll, in ticks from the source origin.
#[derive(Clone, Debug, PartialEq)]
pub struct NoteMark {
    pub tick: u32,
    pub length: u32,
    pub key: u8,
    pub velocity: u8,
}
/// Validated source data, shared when a clip moves or is trimmed.
#[derive(Clone, Debug, PartialEq)]
pub enum Music {
    Roll {
        notes: Vec<NoteMark>,
        tone: String,
    },
    Beat {
        steps: [[u8; 16]; 4],
        swing: u8,
    },
    /// Bounded multi-bar preview. Each row spans the full pattern after cycling.
    Rhythm {
        rows: Vec<Vec<u8>>,
        swing: u8,
    },
}
/// Geometry needed to project one clip at the current project tempo.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipPreview {
    pub music: Arc<Music>,
    /// Source offset expressed in arrangement ticks.
    pub offset: f64,
    /// Original duration at current tempo, expressed in arrangement ticks.
    /// Divide into 16 steps for Beat; Roll notes already use ticks.
    pub span: f64,
}
/// Indexed by clip, not by shared WAV. Absent entries use the ordinary waveform.
pub type ClipPreviews = HashMap<ClipId, ClipPreview>;
