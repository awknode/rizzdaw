//! Count-in and take each have an absolute beat grid starting at zero. This
//! keeps the take length independent of the selected pre-roll and offset.
use rizz_core::{ConstantTempoMap, Ticks, TimeMap, time::PPQ};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Settings {
    pub count_bars: u8,
    pub through_take: bool,
    pub volume: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            count_bars: 0,
            through_take: false,
            volume: 50,
        }
    }
}

fn endpoint(map: ConstantTempoMap, beat: i64) -> u64 {
    map.ticks_to_samples(Ticks(beat.saturating_mul(PPQ))).0 as u64
}

#[derive(Default)]
pub(super) struct CountIn {
    ends: [u64; 8],
    pub frames: u64,
}

impl CountIn {
    pub fn new(map: ConstantTempoMap, bars: u8) -> Self {
        let beats = usize::from(bars.min(2)) * 4;
        let mut count = Self::default();
        for (index, end) in count.ends.iter_mut().take(beats).enumerate() {
            *end = endpoint(map, index as i64 + 1);
            count.frames = *end;
        }
        count
    }

    pub fn beats_left(&self, frame: u64) -> u8 {
        self.ends.iter().filter(|&&end| frame < end).count() as u8
    }
}
