//! Count-in and take use separate absolute grids. An explicit punch loops
//! the timeline beat phase too, including ranges shorter than one beat.
use rizz_core::{
    ConstantTempoMap, Samples, Ticks, TimeMap,
    time::{PPQ, TICKS_PER_BAR},
};
use serde::{Deserialize, Serialize};

use super::{MAX_BARS, MAX_PASSES, Preferences};

#[derive(Clone, Copy, Default)]
pub(super) struct Window {
    pub start: i64,
    pub length: i64,
    pub passes: u16,
}

impl Window {
    pub fn new(prefs: &Preferences) -> Result<Self, String> {
        let (start, length) = match prefs.punch {
            Some((a, b)) if a >= 0 && b > a => (a, b - a),
            Some(_) => return Err("Choose a valid loop range".into()),
            None => (0, i64::from(prefs.bars) * TICKS_PER_BAR),
        };
        if prefs.extra_passes >= MAX_PASSES || (length == 0 && prefs.extra_passes != 0) {
            return Err("Choose 1–8 passes and a fixed length for multiple passes".into());
        }
        let passes = prefs.extra_passes + 1;
        if length > i64::from(MAX_BARS) * TICKS_PER_BAR / i64::from(passes)
            || start.checked_add(length * i64::from(passes)).is_none()
        {
            return Err("Reduce passes or punch length to 128 bars total".into());
        }
        Ok(Self {
            start,
            length,
            passes,
        })
    }

    pub fn endpoint(self, map: ConstantTempoMap, pass: u16) -> u64 {
        self.elapsed(map, i64::from(pass) * self.length)
    }

    fn elapsed(self, map: ConstantTempoMap, ticks: i64) -> u64 {
        let first = map.ticks_to_samples(Ticks(self.start)).0;
        let end = map
            .ticks_to_samples(Ticks(self.start.saturating_add(ticks)))
            .0;
        end.saturating_sub(first).max(0) as u64
    }
}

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

impl Settings {
    pub fn audible(&self) -> bool {
        self.volume > 0 && (self.count_bars > 0 || self.through_take)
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

    pub fn advance(&mut self, frames: u64) -> Result<(), String> {
        self.frames = self
            .frames
            .checked_sub(frames)
            .ok_or("Positive punch offset needs a longer count-in")?;
        for end in &mut self.ends {
            *end = (*end).min(self.frames);
        }
        Ok(())
    }
}

/// A decaying sinusoid. Compute rotations once on the writer thread, then
/// re-strike from the same phase on each beat. No samples or heap ownership.
#[derive(Clone, Copy)]
struct Tone {
    cos: f32,
    sin: f32,
    gain: f32,
}

impl Tone {
    fn new(rate: f32, hz: f32, gain: f32) -> Self {
        let decay = (-500.0 / rate).exp();
        let (sin, cos) = (std::f32::consts::TAU * hz / rate).sin_cos();
        Self {
            cos: cos * decay,
            sin: sin * decay,
            gain,
        }
    }
}

pub(super) struct Click {
    map: ConstantTempoMap,
    count_beats: i64,
    count_frames: u64,
    end: u64,
    frame: u64,
    beat: i64,
    next_beat: u64,
    accent: Tone,
    regular: Tone,
    tone: Tone,
    phase: [f32; 2],
    tail: u32,
    window: Option<Window>,
}

impl Click {
    pub fn new(settings: &Settings, map: ConstantTempoMap, punch_bars: u16) -> Self {
        let rate = map.sample_rate() as f32;
        let gain = 0.25 * f32::from(settings.volume.min(100)) / 100.;
        let count_beats = i64::from(settings.count_bars.min(2)) * 4;
        let count_frames = endpoint(map, count_beats);
        let end = if !settings.through_take {
            count_frames
        } else if punch_bars == 0 {
            u64::MAX
        } else {
            count_frames.saturating_add(endpoint(map, i64::from(punch_bars) * 4))
        };
        let accent = Tone::new(rate, 1680., gain);
        Self {
            map,
            count_beats,
            count_frames,
            end,
            frame: 0,
            beat: 0,
            next_beat: 0,
            accent,
            regular: Tone::new(rate, 1120., gain * 0.6),
            tone: accent,
            phase: [0.; 2],
            tail: 0,
            window: None,
        }
    }

    pub fn punch(&mut self, window: Window) {
        self.window = Some(window);
        if self.end > self.count_frames {
            self.end = self
                .count_frames
                .saturating_add(window.endpoint(self.map, window.passes));
        }
        self.schedule_punch(0, window);
    }

    /// First timeline beat at or after `from`. Bounded by eight passes even
    /// after a dropout, or if the selection contains no beat at all.
    fn schedule_punch(&mut self, from: u64, window: Window) {
        self.next_beat = u64::MAX;
        if from >= self.end {
            return;
        }
        if from < self.count_frames {
            for beat in
                (window.start.div_euclid(PPQ) - self.count_beats)..=window.start.div_euclid(PPQ)
            {
                let before = window.start.saturating_sub(beat.saturating_mul(PPQ));
                let distance = self.map.ticks_to_samples(Ticks(before)).0 as u64;
                if let Some(frame) = self.count_frames.checked_sub(distance)
                    && frame >= from
                    && frame < self.count_frames
                {
                    self.beat = beat;
                    self.next_beat = frame;
                    return;
                }
            }
        }
        let elapsed = from.saturating_sub(self.count_frames);
        for pass in 0..window.passes {
            let base = window.endpoint(self.map, pass);
            if elapsed >= window.endpoint(self.map, pass + 1) {
                continue;
            }
            let local = elapsed.saturating_sub(base);
            let estimate = self.map.samples_to_ticks(Samples(local as i64)).0;
            let first = window.start.saturating_add(estimate) / PPQ;
            for beat in first..=first.saturating_add(1) {
                let tick = beat.saturating_mul(PPQ).saturating_sub(window.start);
                if (0..window.length).contains(&tick) {
                    let frame = window.elapsed(self.map, i64::from(pass) * window.length + tick);
                    if frame >= elapsed {
                        self.beat = beat;
                        self.next_beat = self.count_frames.saturating_add(frame);
                        return;
                    }
                }
            }
        }
    }

    pub fn frame(&self) -> u64 {
        self.frame
    }

    pub fn rate(&self) -> u32 {
        self.map.sample_rate()
    }

    /// A playback underrun can leave us behind input. Skip missed strikes
    /// in constant time, never replay one or advance the capture clock.
    pub fn catch_up(&mut self, received: u64, input_rate: u32) {
        let frame = received.saturating_mul(u64::from(self.map.sample_rate()))
            / u64::from(input_rate.max(1));
        if self.frame == 0 || frame <= self.frame {
            return;
        }
        self.frame = frame;
        self.tail = 0;
        if frame <= self.next_beat || frame >= self.end {
            return;
        }
        if let Some(window) = self.window {
            self.schedule_punch(frame, window);
            return;
        }
        let (origin, beats) = if frame < self.count_frames {
            (0, 0)
        } else {
            (self.count_frames, self.count_beats)
        };
        let elapsed = frame - origin;
        let mut beat = self.map.samples_to_ticks(Samples(elapsed as i64)).0 / PPQ;
        // Inverse conversion rounds to ticks; check the actual sample too.
        if endpoint(self.map, beat) < elapsed {
            beat = beat.saturating_add(1);
        }
        self.beat = beats.saturating_add(beat);
        self.next_beat = origin.saturating_add(endpoint(self.map, beat));
    }

    pub fn next(&mut self) -> f32 {
        if self.frame >= self.end {
            self.frame = self.frame.saturating_add(1);
            return 0.;
        }
        if self.frame == self.next_beat {
            self.tone = if self.beat % 4 == 0 {
                self.accent
            } else {
                self.regular
            };
            self.phase = [self.tone.gain, 0.];
            self.tail = self.map.sample_rate() / 50;
            if let Some(window) = self.window {
                self.schedule_punch(self.frame.saturating_add(1), window);
            } else {
                self.beat = self.beat.saturating_add(1);
                self.next_beat = if self.beat <= self.count_beats {
                    endpoint(self.map, self.beat)
                } else {
                    self.count_frames.saturating_add(endpoint(
                        self.map,
                        self.beat.saturating_sub(self.count_beats),
                    ))
                };
            }
        }
        self.frame = self.frame.saturating_add(1);
        if self.tail == 0 {
            return 0.;
        }
        self.tail = self.tail.saturating_sub(1);
        let [x, y] = self.phase;
        let Tone { cos, sin, .. } = self.tone;
        self.phase = [x * cos - y * sin, x * sin + y * cos];
        x
    }
}
