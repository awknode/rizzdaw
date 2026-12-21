//! Null-output journey device. The writer pumps one bounded input packet per
//! drain, so disk speed and scheduling cannot produce accidental ring loss.
use super::{Preferences, Recorder, input::Tap};

#[derive(Clone, Copy)]
pub struct JourneyInput {
    /// Negative marker samples before the positive ramp, independent of Plan.
    pub marker_frames: u32,
    /// Absolute input frame and number of missing frames.
    pub gap: Option<(u32, u32)>,
}

impl Recorder {
    pub(crate) fn configure_journey(
        &mut self,
        input: JourneyInput,
        punch: Option<(i64, i64)>,
        passes: u16,
        count_bars: u8,
    ) {
        assert!((1..=super::MAX_PASSES).contains(&passes) && count_bars <= 2);
        self.prefs = Preferences {
            journey: Some(input),
            punch,
            bars: 1,
            extra_passes: passes - 1,
            ..Default::default()
        };
        self.prefs.click.count_bars = count_bars;
        self.prefs.click.volume = 0;
    }

    pub(crate) fn start_journey(&mut self, folder: std::path::PathBuf, bpm: f64, at: i64) {
        assert!(self.prefs.journey.is_some());
        self.start(folder, bpm, at);
    }
}

pub(super) struct Source {
    pub input: JourneyInput,
    pub tap: Tap,
    pub cursor: u64,
}

impl Source {
    pub fn pump(&mut self) {
        let mut data = [0.0f32; 4096];
        let mut n = data.len();
        let mut lost = None;
        if let Some((at, frames)) = self.input.gap {
            let until = u64::from(at).saturating_sub(self.cursor);
            if until == 0 {
                self.input.gap = None;
                self.cursor += u64::from(frames);
                lost = Some(u64::from(frames));
            } else {
                n = n.min(until as usize);
            }
        }
        let lead = u64::from(self.input.marker_frames);
        for (i, sample) in data[..n].iter_mut().enumerate() {
            let frame = self.cursor + i as u64;
            *sample = if frame < lead {
                -0.5
            } else {
                (frame - lead + 1) as f32 / 2_097_152.0
            };
        }
        let ns = self.cursor * 1_000_000_000 / 48_000;
        self.tap.packet(&data[..n], 1, ns, lost);
        self.cursor += n as u64;
    }
}
