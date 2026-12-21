//! Drum patterns. Prepare PCM on the control thread, never in process_block.

use std::{f32::consts::TAU, path::Path};

use rizz_core::TempoBpm;
use serde::{Deserialize, Serialize};

pub mod macro_lanes;
mod rhythm;
pub use rhythm::{Expression, Groove};
#[cfg(test)]
mod tests;
mod wav;

fn is_default<T: PartialEq + Default>(value: &T) -> bool {
    value == &T::default()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rack {
    pub version: u8,
    /// Delay odd zero-based steps by this percentage of one sixteenth.
    pub swing: u8,
    pub pads: Vec<Pad>,
    /// Zero only for legacy one-bar recipes.
    #[serde(default, skip_serializing_if = "is_default")]
    pub length: u8,
    #[serde(default, skip_serializing_if = "is_default")]
    pub seed: u32,
    #[serde(default, skip_serializing_if = "is_default")]
    pub humanize: u8,
    #[serde(default, skip_serializing_if = "is_default")]
    pub groove: Groove,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pad {
    pub sound: String,
    pub gain_db: f32,
    /// MIDI-style velocity; zero is a rest.
    pub steps: [u8; 16],
    #[serde(default, skip_serializing_if = "is_default")]
    pub extra: [[u8; 16]; 3],
    #[serde(default, skip_serializing_if = "is_default")]
    pub expression: [Expression; 4],
    /// Zero follows pattern length. Otherwise repeat the first N cells.
    #[serde(default, skip_serializing_if = "is_default")]
    pub cycle: u8,
    #[serde(default, skip_serializing_if = "is_default")]
    pub mute: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub solo: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub pitch: i8,
    #[serde(default, skip_serializing_if = "is_default")]
    pub pan: i8,
    #[serde(default, skip_serializing_if = "is_default")]
    pub attack_ms: u16,
    #[serde(default, skip_serializing_if = "is_default")]
    pub decay_ms: u16,
}

fn pad(sound: &str, steps: [u8; 16]) -> Pad {
    Pad {
        sound: sound.into(),
        gain_db: 0.0,
        steps,
        extra: Default::default(),
        expression: Default::default(),
        cycle: 0,
        mute: false,
        solo: false,
        pitch: 0,
        pan: 0,
        attack_ms: 0,
        decay_ms: 0,
    }
}

impl Default for Rack {
    fn default() -> Self {
        Self {
            version: 1,
            length: 0,
            seed: 0,
            groove: Groove::Straight,
            humanize: 0,
            swing: 18,
            pads: vec![
                pad(
                    "kick",
                    [121, 0, 0, 0, 0, 0, 98, 0, 114, 0, 0, 80, 0, 0, 0, 0],
                ),
                pad(
                    "snare",
                    [0, 0, 0, 0, 110, 0, 0, 33, 0, 0, 0, 0, 118, 0, 0, 42],
                ),
                pad(
                    "hat",
                    [78, 0, 102, 0, 65, 38, 97, 0, 81, 0, 105, 0, 64, 0, 92, 43],
                ),
                pad("perc", [0, 0, 0, 75, 0, 0, 0, 0, 0, 58, 0, 0, 0, 0, 84, 0]),
            ],
        }
    }
}

impl Rack {
    pub fn preset(name: &str) -> Result<Self, String> {
        let (swing, pads) = match name {
            "pulse" => return Ok(Self::default()),
            "empty" => (0, ["kick", "snare", "hat", "clap"].map(|s| pad(s, [0; 16]))),
            "house" => (
                8,
                [
                    pad(
                        "kick",
                        [125, 0, 0, 0, 118, 0, 0, 0, 123, 0, 0, 0, 117, 0, 0, 0],
                    ),
                    pad("clap", [0, 0, 0, 0, 112, 0, 0, 0, 0, 0, 0, 0, 117, 0, 0, 0]),
                    pad(
                        "hat",
                        [0, 0, 116, 0, 0, 0, 102, 0, 0, 0, 113, 0, 0, 42, 101, 48],
                    ),
                    pad("perc", [0, 0, 0, 65, 0, 0, 0, 0, 0, 0, 0, 76, 0, 0, 0, 55]),
                ],
            ),
            "breaks" => (
                25,
                [
                    pad(
                        "kick",
                        [123, 0, 0, 90, 0, 0, 0, 0, 0, 0, 119, 0, 0, 93, 0, 0],
                    ),
                    pad(
                        "snare",
                        [0, 0, 40, 0, 120, 0, 0, 50, 0, 38, 0, 0, 116, 0, 54, 0],
                    ),
                    pad(
                        "hat",
                        [102, 0, 63, 29, 93, 0, 65, 0, 108, 0, 69, 41, 92, 0, 77, 34],
                    ),
                    pad("clap", [0, 0, 0, 0, 0, 0, 74, 0, 0, 0, 0, 0, 91, 0, 0, 0]),
                ],
            ),
            _ => return Err("Expected pulse, breaks, house or empty".into()),
        };
        Ok(Self {
            version: 1,
            length: 0,
            seed: 0,
            groove: Groove::Straight,
            humanize: 0,
            swing,
            pads: pads.into(),
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        let valid_format = match self.version {
            1 => {
                self.length == 0
                    && self.pads.len() == 4
                    && self.seed == 0
                    && self.humanize == 0
                    && self.groove == Groove::Straight
            }
            2 => matches!(self.length, 16 | 32 | 64) && (4..=16).contains(&self.pads.len()),
            _ => false,
        };
        if !valid_format {
            return Err(
                "Expected rack v1 with four pads or v2 with 4–16 pads and length 16, 32 or 64"
                    .into(),
            );
        }
        if self.swing > 60 || self.humanize > 100 {
            return Err("Expected swing 0–60 and humanization 0–100".into());
        }
        for (i, pad) in self.pads.iter().enumerate() {
            let number = i + 1;
            pad.validate_controls(self)
                .map_err(|e| format!("Pad {number}: {e}"))?;
            if !(-60.0..=6.0).contains(&pad.gain_db) || pad.steps.iter().any(|&v| v > 127) {
                return Err(format!(
                    "Pad {number}: expected gain −60 to +6 dB and velocities 0–127"
                ));
            }
            if !matches!(
                pad.sound.as_str(),
                "kick" | "snare" | "hat" | "clap" | "perc"
            ) && slice_index(&pad.sound).is_none()
            {
                return Err(format!(
                    "Pad {number}: expected kick, snare, hat, clap, perc or slice:1 through slice:16"
                ));
            }
        }
        Ok(())
    }

    /// Render the complete pattern. The optional stereo sample must already be at `rate`.
    pub fn render(
        &self,
        bpm: f64,
        rate: u32,
        sample: Option<&[[f32; 2]]>,
    ) -> Result<Vec<[f32; 2]>, String> {
        self.validate()?;
        check_rate(rate)?;
        TempoBpm::new(bpm).map_err(|e| e.to_string())?;
        let step_frames = 15.0 * f64::from(rate) / bpm;
        if self.version == 2 {
            return self.render_pattern(step_frames, rate, sample);
        }
        let mut bar = vec![[0.0; 2]; (16.0 * step_frames).round() as usize];
        for pad in &self.pads {
            if pad.steps == [0; 16] {
                continue;
            }
            let voice = Voice::new(pad, rate, sample)?;
            for (step, &velocity) in pad.steps.iter().enumerate() {
                if velocity == 0 {
                    continue;
                }
                // Round each absolute onset independently, never accumulate step error.
                let delay = if step % 2 == 1 {
                    f64::from(self.swing) / 100.0
                } else {
                    0.0
                };
                let start = ((step as f64 + delay) * step_frames).round() as usize;
                voice.mix(&mut bar[start..], velocity);
            }
        }
        finish(&mut bar);
        Ok(bar)
    }

    /// Audition a zero-based pad at full velocity, independent of its sequence.
    pub fn hit(
        &self,
        index: usize,
        rate: u32,
        sample: Option<&[[f32; 2]]>,
    ) -> Result<Vec<[f32; 2]>, String> {
        self.validate()?;
        check_rate(rate)?;
        let pad = self.pads.get(index).ok_or("Pad index outside this rack")?;
        let voice = Voice::new(pad, rate, sample)?;
        let mut out = vec![[0.0; 2]; voice.len];
        voice.mix(&mut out, 127);
        finish(&mut out);
        Ok(out)
    }
}

fn slice_index(sound: &str) -> Option<usize> {
    let suffix = sound.strip_prefix("slice:")?;
    let n = suffix.parse::<usize>().ok()?;
    ((1..=16).contains(&n) && suffix == n.to_string()).then(|| n - 1)
}

struct Voice<'a> {
    pad: &'a Pad,
    rate: f32,
    len: usize,
    speed: f32,
    slice: Option<&'a [[f32; 2]]>,
}

impl<'a> Voice<'a> {
    fn new(pad: &'a Pad, rate: u32, sample: Option<&'a [[f32; 2]]>) -> Result<Self, String> {
        let rate = rate as f32;
        let mut slice = None;
        let len = if let Some(i) = slice_index(&pad.sound) {
            let source = sample.ok_or("Load a sample to play slices")?;
            check_length(source.len())?;
            let region = &source[source.len() * i / 16..source.len() * (i + 1) / 16];
            check_levels(region)?;
            slice = Some(region);
            region.len()
        } else {
            let seconds = match pad.sound.as_str() {
                "kick" => 0.5,
                "snare" => 0.33,
                "hat" => 0.14,
                "clap" => 0.30,
                _ => 0.24,
            };
            (rate * seconds).round() as usize
        };
        let speed = 2.0f32.powf(f32::from(pad.pitch) / 12.0);
        let mut len = (len as f32 / speed).ceil() as usize;
        if pad.decay_ms != 0 {
            len = len.min(((pad.attack_ms + pad.decay_ms) as f32 * rate / 1000.).round() as usize);
        }
        Ok(Self {
            pad,
            rate,
            len,
            speed,
            slice,
        })
    }

    fn mix(&self, out: &mut [[f32; 2]], velocity: u8) {
        let strength = f32::from(velocity) / 127.0;
        let gain = strength * 10.0f32.powf(self.pad.gain_db / 20.0);
        let pan = f32::from(self.pad.pan) / 100.;
        let left = gain * (1. - pan.max(0.));
        let right = gain * (1. + pan.min(0.));
        let attack = f32::from(self.pad.attack_ms) * self.rate / 1000.;
        let decay_frames = f32::from(self.pad.decay_ms) * self.rate / 1000.;
        let len = self.len.min(out.len());
        // Short ramps also de-click arbitrary slice boundaries and tails cut by the bar.
        let fade = (len / 3).min((self.rate * 0.002) as usize);
        // Separate fixed streams keep layered attacks from sharing the same noise.
        let mut seed: u32 = match self.pad.sound.as_str() {
            "snare" => 0x5441_2dae,
            "hat" => 0x6272_d936,
            "clap" => 0xfdeb_217b,
            _ => 0xa085_46ed,
        };
        let mut prev = 0.0;
        for (i, dst) in out[..len].iter_mut().enumerate() {
            let frame = if let Some(region) = self.slice {
                if self.speed == 1. {
                    region[i]
                } else {
                    let position = i as f32 * self.speed;
                    let index = (position as usize).min(region.len() - 1);
                    let a = region[index];
                    let b = region[(index + 1).min(region.len() - 1)];
                    std::array::from_fn(|c| a[c] + (b[c] - a[c]) * position.fract())
                }
            } else {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let noise = seed as i32 as f32 / 2147483648.0;
                let bright = noise - prev;
                prev = noise;
                let t = i as f32 * self.speed / self.rate;
                let wave = |hz: f32| (TAU * hz * t).sin();
                let decay = |seconds: f32| (-t / seconds).exp();
                let mono = match self.pad.sound.as_str() {
                    "kick" => {
                        // Integrated exponential pitch drop into a sustained low fundamental.
                        let phase = TAU * (49.0 * t + 1.65 * (1.0 - decay(0.012)));
                        0.82 * phase.sin() * decay(0.092) + 0.22 * strength * noise * decay(0.003)
                    }
                    "snare" => {
                        (0.45 * wave(184.0) + 0.20 * wave(317.0)) * decay(0.043)
                            + (0.21 * noise + 0.22 * strength * bright) * decay(0.061)
                    }
                    "hat" => {
                        (0.26 * bright + 0.09 * wave(2813.0) * wave(973.0))
                            * decay(0.012 + strength * 0.015)
                    }
                    "clap" => {
                        // Three staggered hand strikes, then a diffuse tail.
                        let age = t - (t / 0.011).floor().min(2.0) * 0.011;
                        (0.35 * noise + 0.055 * strength * bright)
                            * ((-age / 0.005).exp() + 0.62 * decay(0.053))
                    }
                    _ => {
                        0.5 * wave(425.0) * decay(0.038)
                            + 0.31 * strength * wave(1093.0) * decay(0.015)
                    }
                };
                [mono; 2]
            };
            let edge = if fade == 0 {
                1.0
            } else {
                i.min(len - 1 - i).min(fade) as f32 / fade as f32
            };
            let envelope = if (i as f32) < attack {
                i as f32 / attack
            } else if decay_frames > 0. {
                1. - (i as f32 - attack) / decay_frames
            } else {
                1.
            };
            dst[0] += frame[0] * left * edge * envelope;
            dst[1] += frame[1] * right * edge * envelope;
        }
    }
}

// Transparent up to 0.8; soften only loud overlaps without normalizing quiet notes.
fn finish(audio: &mut [[f32; 2]]) {
    for x in audio.iter_mut().flatten() {
        if x.abs() > 0.8 {
            *x = (0.8 + 0.19 * ((x.abs() - 0.8) / 0.19).tanh()).copysign(*x);
        }
    }
}

fn check_rate(rate: u32) -> Result<(), String> {
    if !(8000..=192000).contains(&rate) {
        return Err("Expected 8–192 kHz audio".into());
    }
    Ok(())
}

fn check_length(frames: usize) -> Result<(), String> {
    if !(16..=3_000_000).contains(&frames) {
        return Err("Choose a sample with 16 to 3 million frames".into());
    }
    Ok(())
}

fn check_levels(frames: &[[f32; 2]]) -> Result<(), String> {
    if !frames.iter().flatten().all(|x| x.abs() <= 32.0) {
        return Err("Invalid or excessive sample level".into());
    }
    Ok(())
}

/// Decode a user-selected sample shared by all pads. Paths are never part of a rack.
pub fn load_sample(path: &Path, rate: u32) -> Result<Vec<[f32; 2]>, String> {
    check_rate(rate)?;
    let meta = path.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > 16 * 1024 * 1024 {
        return Err("Choose an audio file up to 16 MiB".into());
    }
    let expected = wav::declared_frames(path, meta.len()).map_err(|e| e.to_string())?;
    // The decoder offers packet progress, not decoded frame counts.
    let mut packets = 0;
    let audio = rizz_media::decode_file_with_progress(path, &mut |_| {
        packets += 1;
        packets <= 3500
    })
    .map_err(|e| {
        if packets > 3500 {
            "Too many audio packets; choose a shorter sample".into()
        } else {
            e.to_string()
        }
    })?;
    if expected.is_some_and(|frames| frames != audio.buffer.frames() as u64) {
        return Err("WAV: decoded length differs from the declared frame count".into());
    }
    check_rate(audio.native_rate())?;
    check_length(audio.buffer.frames())?;
    let frames =
        (audio.buffer.frames() as u64 * u64::from(rate)).div_ceil(u64::from(audio.native_rate()));
    check_length(frames as usize)?;
    let buffer = rizz_media::resample_buffer(&audio.buffer, rate).map_err(|e| e.to_string())?;
    let right = buffer.channel(buffer.num_channels() - 1);
    let pcm: Vec<_> = buffer
        .channel(0)
        .iter()
        .zip(right)
        .map(|(&l, &r)| [l, r])
        .collect();
    check_levels(&pcm)?;
    Ok(pcm)
}
