use super::{Patch, STEPS, Sampler};
use rizz_core::{ConstantTempoMap, TempoBpm, Ticks, TimeMap};

const MAX_OUTPUT: usize = 12_000_000;
const BAR: u32 = Ticks::BAR.get() as u32;
pub(super) const STEP: u32 = BAR / STEPS as u32;

pub(super) fn clock(bpm: f64, rate: u32) -> Result<ConstantTempoMap, String> {
    if !(8_000..=192_000).contains(&rate) {
        return Err("Expected 8–192 kHz output".into());
    }
    let tempo = TempoBpm::new(bpm).map_err(|e| e.to_string())?;
    ConstantTempoMap::new(tempo, rate).map_err(|e| e.to_string())
}

fn buffer(len: usize) -> Result<Vec<[f32; 2]>, String> {
    if !(1..=MAX_OUTPUT).contains(&len) {
        return Err("Render must be 1–12 million frames (minimum one frame)".into());
    }
    Ok(vec![[0.; 2]; len])
}

struct Voice<'a> {
    frames: &'a [[f32; 2]],
    patch: &'a Patch,
    speed: f64,
    rate: u32,
}

impl Voice<'_> {
    fn length(&self) -> usize {
        (self.frames.len() as f64 / self.speed).round().max(1.) as usize
    }

    fn mix(&self, out: &mut [[f32; 2]], velocity: u8, repeat: bool) {
        let p = self.patch;
        let gain = 10f32.powf(p.gain_db / 20.) * velocity as f32 / 127.;
        let len = if repeat {
            out.len()
        } else {
            out.len().min(self.length())
        };
        let ramp = |ms: f32| {
            (ms * self.rate as f32 / 1000.)
                .round()
                .min((len / 2) as f32)
        };
        let attack = ramp(p.attack_ms);
        let release = ramp(p.release_ms);
        let n = self.frames.len();
        let at = |i: usize| self.frames[if p.reverse { n - 1 - i } else { i }];
        for (j, dst) in out[..len].iter_mut().enumerate() {
            let x = (j as f64 * self.speed) % n as f64;
            let i = x as usize;
            let a = at(i);
            let b = at(if i + 1 < n {
                i + 1
            } else if repeat {
                0
            } else {
                i
            });
            let frac = x.fract() as f32;
            let tail = (len - 1 - j) as f32;
            let envelope = if (j as f32) < attack {
                j as f32 / attack
            } else if tail < release {
                tail / release
            } else {
                1.
            };
            for ch in 0..2 {
                dst[ch] += (a[ch] + (b[ch] - a[ch]) * frac) * gain * envelope;
            }
        }
    }
}

impl Sampler {
    /// One bar for grid renders. Zero means natural-length PCM: derive the
    /// arrangement duration from the returned frame count at the project tempo.
    pub fn length_ticks(&self) -> u32 {
        if self.patch.beat {
            BAR
        } else {
            u32::from(self.patch.fit_steps.unwrap_or(0)) * STEP
        }
    }

    fn ready(&self) -> Result<&[[f32; 2]], String> {
        self.audio
            .as_ref()
            .map(|a| a.frames.as_slice())
            .ok_or_else(|| {
                if self.worker.is_some() {
                    "Verifying sampler source".into()
                } else {
                    format!("Sampler offline: {}", self.message)
                }
            })
    }

    fn voice(&self, key: u8, rate: u32) -> Option<Voice<'_>> {
        let p = &self.patch;
        let offset = i16::from(key) - i16::from(p.root);
        let slice = if p.pitched {
            p.selected
        } else {
            usize::try_from(offset).ok()?
        };
        if slice >= p.count() || key > 127 {
            return None;
        }
        let pitch = f64::from(p.pitch) + if p.pitched { f64::from(offset) } else { 0. };
        Some(Voice {
            frames: &self.audio.as_ref()?.frames[p.edges[slice]..p.edges[slice + 1]],
            patch: p,
            speed: 2f64.powf(pitch / 12.) * f64::from(p.source.rate()) / f64::from(rate),
            rate,
        })
    }

    /// One-shot preview; invalid, offline and unmapped requests return no audio.
    pub fn audition(&self, key: u8, velocity: u8, rate: u32) -> Vec<[f32; 2]> {
        if !(1..=127).contains(&velocity) || clock(120., rate).is_err() {
            return Vec::new();
        }
        let Some(voice) = self.voice(key, rate) else {
            return Vec::new();
        };
        let mut out = vec![[0.; 2]; voice.length().min(rate as usize * 10)];
        voice.mix(&mut out, velocity, false);
        out
    }

    /// The grid is monophonic. Each occupied step gates its slice until the
    /// next hit (or bar end); rests leave room for the previous hit to ring.
    pub fn render(&self, bpm: f64, rate: u32) -> Result<Vec<[f32; 2]>, String> {
        self.ready()?;
        let map = clock(bpm, rate)?;
        let p = &self.patch;
        if !p.beat {
            if p.fit_steps.is_some() {
                let frames = self.fit.ready(p, bpm)?;
                let length = map
                    .ticks_to_samples(Ticks(self.length_ticks().into()))
                    .get() as usize;
                let mut out = buffer(length)?;
                // WSOLA already includes pitch. Adapt the cached native PCM to
                // the exact project frame count, then apply normal region controls.
                Voice {
                    frames,
                    patch: p,
                    speed: frames.len() as f64 / length as f64,
                    rate,
                }
                .mix(&mut out, 127, false);
                return Ok(out);
            }
            let key = p.root + if p.pitched { 0 } else { p.selected as u8 };
            let voice = self.voice(key, rate).ok_or("No slice selected")?;
            let mut out = buffer(voice.length())?;
            voice.mix(&mut out, 127, false);
            return Ok(out);
        }
        if p.steps.iter().all(Option::is_none) {
            return Err("Choose a pad and place a hit on the grid".into());
        }
        let mut end = map.ticks_to_samples(Ticks::BAR).get() as usize;
        let mut out = buffer(end)?;
        for (i, step) in p.steps.iter().enumerate().rev() {
            if let Some(pad) = step {
                let start = map.ticks_to_samples(Ticks(i as i64 * STEP as i64)).get() as usize;
                if let Some(voice) = self.voice(p.root + pad, rate) {
                    voice.mix(&mut out[start..end], 127, p.sustain);
                }
                end = start;
            }
        }
        Ok(out)
    }

    /// Polyphonic, gated MIDI notes (absolute start, duration, key, velocity).
    /// Unmapped keys and note-offs are silent. Mix in floating point without clipping.
    pub fn render_notes(
        &self,
        notes: &[(u32, u32, u8, u8)],
        length_ticks: u32,
        bpm: f64,
        rate: u32,
    ) -> Result<Vec<[f32; 2]>, String> {
        self.ready()?;
        let map = clock(bpm, rate)?;
        let frame = |t: u32| map.ticks_to_samples(Ticks(t.into())).get() as usize;
        if notes.len() > 65536 {
            return Err("Too many sampler notes".into());
        }
        let mut out = buffer(frame(length_ticks))?;
        let mut budget = MAX_OUTPUT * 3;
        for &(start, duration, key, vel) in notes {
            if duration == 0 || key > 127 || vel > 127 {
                return Err("Invalid MIDI note".into());
            }
            if start >= length_ticks || vel == 0 {
                continue;
            }
            let Some(voice) = self.voice(key, rate) else {
                continue;
            };
            let gate =
                &mut out[frame(start)..frame(start.saturating_add(duration).min(length_ticks))];
            let cost = if self.patch.sustain {
                gate.len()
            } else {
                voice.length().min(gate.len())
            };
            budget = budget
                .checked_sub(cost)
                .ok_or("Sampler polyphony budget exceeded")?;
            voice.mix(gate, vel, self.patch.sustain);
        }
        Ok(out)
    }
}
