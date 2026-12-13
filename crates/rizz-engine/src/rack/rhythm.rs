use super::{Pad, Rack, Voice, finish, pad};
use serde::{Deserialize, Serialize};

/// Timing offsets in percent of a sixteenth, applied before step expression.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Groove {
    #[default]
    Straight,
    Shuffle,
    Push,
    Pocket,
}

impl Groove {
    fn delay(self, step: usize) -> i32 {
        let offsets = match self {
            Self::Straight => [0; 4],
            Self::Shuffle => [0, 33, 0, 33],
            Self::Push => [0, -8, -4, -12],
            Self::Pocket => [0, 12, 6, 18],
        };
        offsets[step % 4]
    }
}

/// One page of expression, in the same order as the velocity cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Expression {
    /// Percent, rolled once per group (not per ratchet).
    pub probability: [u8; 16],
    pub ratchets: [u8; 16],
    /// Signed percentage of a sixteenth.
    pub shift: [i8; 16],
    pub pitch: [i8; 16],
    pub pan: [i8; 16],
}

impl Default for Expression {
    fn default() -> Self {
        Self {
            probability: [100; 16],
            ratchets: [1; 16],
            shift: [0; 16],
            pitch: [0; 16],
            pan: [0; 16],
        }
    }
}

impl Pad {
    /// Zero-based bar (0..4). The first page is always `steps`.
    pub fn page(&self, page: usize) -> &[u8; 16] {
        if page == 0 {
            &self.steps
        } else {
            &self.extra[page - 1]
        }
    }

    pub fn page_mut(&mut self, page: usize) -> &mut [u8; 16] {
        if page == 0 {
            &mut self.steps
        } else {
            &mut self.extra[page - 1]
        }
    }

    pub fn clear(&mut self) {
        self.steps.fill(0);
        self.extra = Default::default();
        self.expression = Default::default();
    }

    pub(super) fn validate_controls(&self, rack: &Rack) -> Result<(), &'static str> {
        if rack.version == 1 {
            if self.cycle != 0
                || self.pitch != 0
                || self.pan != 0
                || self.mute
                || self.solo
                || self.attack_ms != 0
                || self.decay_ms != 0
                || self.extra != [[0; 16]; 3]
                || self.expression != [Expression::default(); 4]
            {
                return Err("extended controls require rack version 2");
            }
            return Ok(());
        }
        if self.cycle > rack.length
            || self.pitch.unsigned_abs() > 12
            || self.pan.unsigned_abs() > 100
            || self.attack_ms > 200
            || self.decay_ms > 2000
        {
            return Err(
                "check cycle length, pitch (±12), pan (±100), attack (0–200 ms) and decay (0–2000 ms)",
            );
        }
        for (i, expr) in self.expression.iter().enumerate() {
            if i >= rack.bars() as usize
                && (*self.page(i) != [0; 16] || *expr != Expression::default())
            {
                return Err("data outside pattern length");
            }
            if self.page(i).iter().any(|&v| v > 127)
                || expr.probability.iter().any(|&v| v > 100)
                || expr.ratchets.iter().any(|v| !(1..=4).contains(v))
                || expr.shift.iter().any(|v| v.unsigned_abs() > 45)
                || expr.pitch.iter().any(|v| v.unsigned_abs() > 12)
                || expr.pan.iter().any(|v| v.unsigned_abs() > 100)
            {
                return Err(
                    "expected velocity 0–127, probability 0–100, ratchets 1–4, shift ±45, pitch ±12 and pan ±100",
                );
            }
        }
        Ok(())
    }
}

// Independent streams per lane and absolute step: soloing, stemming and editing
// other lanes must never move a note or change a probability decision.
fn roll(seed: u32, lane: usize, step: usize, stream: u32) -> u32 {
    let mut n = seed.wrapping_add(1 + (lane * 64 + step) as u32 * 4 + stream);
    n = (n ^ (n >> 16)).wrapping_mul(0x7feb_352d);
    n = (n ^ (n >> 15)).wrapping_mul(0x846c_a68b);
    n ^ (n >> 16)
}

impl Rack {
    pub fn bars(&self) -> u32 {
        match self.length {
            64 => 4,
            32 => 2,
            _ => 1,
        }
    }

    pub fn steps(&self) -> usize {
        self.bars() as usize * 16
    }

    /// Expand by repeating the existing phrase. Shrinking discards hidden pages.
    pub fn resize(&mut self, lanes: usize, steps: usize) -> Result<(), String> {
        self.validate()?;
        if !(4..=16).contains(&lanes) || !matches!(steps, 16 | 32 | 64) {
            return Err("Expected 4–16 pads and 16, 32 or 64 steps".into());
        }
        let old = self.bars() as usize;
        self.version = 2;
        self.length = steps as u8;
        self.pads.resize_with(lanes, || pad("perc", [0; 16]));
        for pad in &mut self.pads {
            for page in old..steps / 16 {
                *pad.page_mut(page) = *pad.page(page % old);
                pad.expression[page] = pad.expression[page % old];
            }
            for page in steps / 16..4 {
                pad.page_mut(page).fill(0);
                pad.expression[page] = Expression::default();
            }
            if pad.cycle > self.length {
                pad.cycle = 0;
            }
        }
        Ok(())
    }

    /// Keep pad indices stable for deterministic playback, including solo state.
    pub fn stem(&self, index: usize) -> Result<Rack, String> {
        self.validate()?;
        if index >= self.pads.len() {
            return Err("Pad index outside this rack".into());
        }
        let mut stem = self.clone();
        for (i, pad) in stem.pads.iter_mut().enumerate() {
            if i != index {
                pad.clear();
            }
        }
        Ok(stem)
    }

    pub fn audible(&self, index: usize) -> bool {
        self.pads
            .get(index)
            .is_some_and(|pad| !pad.mute && (pad.solo || !self.pads.iter().any(|p| p.solo)))
    }

    /// Build a turnaround on the final beat of this lane's cycle.
    pub fn fill(&mut self, index: usize) -> Result<(), String> {
        self.validate()?;
        let steps = self.steps();
        let pad = self
            .pads
            .get_mut(index)
            .ok_or("Pad index outside this rack")?;
        let end = if pad.cycle == 0 {
            steps
        } else {
            usize::from(pad.cycle)
        };
        for cell in end.saturating_sub(4)..end {
            let (page, col) = (cell / 16, cell % 16);
            let i = 4 + cell - end;
            pad.page_mut(page)[col] = [94, 56, 84, 119][i];
            pad.expression[page].probability[col] = 100;
            pad.expression[page].ratchets[col] = [1, 2, 1, 3][i];
            pad.expression[page].shift[col] = 0;
        }
        self.version = 2;
        self.length = steps as u8;
        Ok(())
    }

    /// Keep the quarter-note anchors; vary syncopation and ghost notes.
    pub fn variation(&mut self) -> Result<(), String> {
        self.validate()?;
        let steps = self.steps();
        self.version = 2;
        self.length = steps as u8;
        self.seed = self.seed.wrapping_add(1);
        for (index, pad) in self.pads.iter_mut().enumerate() {
            let end = if pad.cycle == 0 {
                steps
            } else {
                usize::from(pad.cycle)
            };
            for cell in 0..end {
                let (page, col) = (cell / 16, cell % 16);
                let draw = roll(self.seed, index, cell, 3);
                if cell % 4 == 0 || draw % 100 >= 24 {
                    continue;
                }
                let velocity = &mut pad.page_mut(page)[col];
                if *velocity == 0 {
                    *velocity = 42 + (draw / 100 % 40) as u8;
                    pad.expression[page].probability[col] = 80;
                } else {
                    *velocity = ((*velocity as u16 * 3) / 4).max(1) as u8;
                    pad.expression[page].ratchets[col] = 2;
                }
            }
        }
        Ok(())
    }

    /// Has at least one scheduled strike, after cycles, probability and mute/solo.
    pub fn active(&self, index: usize) -> bool {
        self.audible(index) && self.events(index).next().is_some()
    }

    // (absolute fractional step, velocity, repeat count). Keep enough space for
    // all repeats in the final step even with a late groove + swing + push.
    fn events(&self, index: usize) -> impl Iterator<Item = (f64, u8, u8, i8, i8)> + '_ {
        let pad = &self.pads[index];
        (0..self.steps()).filter_map(move |step| {
            let cell = if pad.cycle == 0 {
                step
            } else {
                step % usize::from(pad.cycle)
            };
            let (page, col) = (cell / 16, cell % 16);
            let vel = pad.page(page)[col];
            let expr = &pad.expression[page];
            let random = |stream| roll(self.seed, index, step, stream);
            if vel == 0 || random(0) % 100 >= u32::from(expr.probability[col]) {
                return None;
            }
            let jitter =
                |stream| ((random(stream) % 201) as i32 - 100) * i32::from(self.humanize) / 1000;
            let velocity = (i32::from(vel) + jitter(1)).clamp(1, 127) as u8;
            let swing = if step % 2 == 1 {
                i32::from(self.swing)
            } else {
                0
            };
            let delay = swing + self.groove.delay(step) + i32::from(expr.shift[col]) + jitter(2);
            let onset = step as f64 + f64::from(delay.clamp(-45, 85)) / 100.;
            Some((
                onset.max(0.),
                velocity,
                expr.ratchets[col],
                expr.pitch[col],
                expr.pan[col],
            ))
        })
    }

    pub(super) fn render_pattern(
        &self,
        step_frames: f64,
        rate: u32,
        sample: Option<&[[f32; 2]]>,
    ) -> Result<Vec<[f32; 2]>, String> {
        // At most 64 steps × 0.75 seconds × 192 kHz. No LCM expansion.
        let frames = (self.steps() as f64 * step_frames).round() as usize;
        let mut out = vec![[0.; 2]; frames];
        for (index, pad) in self.pads.iter().enumerate() {
            if !self.audible(index) {
                continue;
            }
            let mut strikes = Vec::new();
            for (onset, velocity, count, pitch, pan) in self.events(index) {
                let spacing = (self.steps() as f64 - onset).min(1.) / f64::from(count);
                for i in 0..count {
                    let start = ((onset + f64::from(i) * spacing) * step_frames).round() as usize;
                    strikes.push((start, velocity, pitch, pan));
                }
            }
            if strikes.is_empty() {
                continue;
            }
            strikes.sort_by_key(|&(frame, ..)| frame);
            let voice = Voice::new(pad, rate, sample)?;
            for (i, &(start, velocity, pitch, pan)) in strikes.iter().enumerate() {
                // Two voices per lane. De-click stolen tails just like loop boundaries.
                let end = strikes.get(i + 2).map_or(frames, |s| s.0);
                if pitch == 0 && pan == 0 {
                    voice.mix(&mut out[start..end], velocity);
                } else {
                    let mut hit = pad.clone();
                    hit.pitch += pitch;
                    hit.pan = hit.pan.saturating_add(pan).clamp(-100, 100);
                    Voice::new(&hit, rate, sample)?.mix(&mut out[start..end], velocity);
                }
            }
        }
        finish(&mut out);
        Ok(out)
    }
}
