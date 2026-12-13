use super::{Audio, Patch, STEPS, Sampler};
use rizz_core::{ConstantTempoMap, TempoBpm, Ticks, TimeMap};
use rizz_engine::rack::Rack;

const MAX_OUTPUT: usize = 12_000_000;
/// Key + mask of matching layers. Different velocity splits advance separately.
pub(super) type Rotation = std::collections::HashMap<(u8, u8), usize>;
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

impl<'a> Voice<'a> {
    fn slice(p: &'a Patch, audio: &'a Audio, slice: usize, transpose: f64, rate: u32) -> Self {
        Self {
            frames: &audio.frames[p.edges[slice]..p.edges[slice + 1]],
            patch: p,
            speed: 2f64.powf((f64::from(p.pitch) + transpose) / 12.) * f64::from(p.source.rate())
                / f64::from(rate),
            rate,
        }
    }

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
        let start = n * usize::from(p.zone.window[0]) / 100;
        let end = (n * usize::from(p.zone.window[1])).div_ceil(100);
        let width = end - start;
        let at = |i: usize| {
            let i = if !repeat {
                i.min(n - 1)
            } else if i < end {
                i
            } else if p.zone.bounce && width > 1 {
                let phase = (i - start) % (2 * (width - 1));
                end - 1 - phase.abs_diff(width - 1)
            } else {
                start + (i - start) % width
            };
            self.frames[if p.reverse { n - 1 - i } else { i }]
        };
        for (j, dst) in out[..len].iter_mut().enumerate() {
            let x = j as f64 * self.speed;
            let i = x as usize;
            let a = at(i);
            let b = at(i + 1);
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

    fn voices(&self, key: u8, vel: u8, rate: u32, rotation: &mut Rotation) -> Vec<Voice<'_>> {
        let mut masks = [0u8; 5];
        for i in 0..=self.others.len() {
            let p = self.layer(i).0;
            if p.zone.accepts(key, vel)
                && (p.pitched || (p.root..p.root + p.count() as u8).contains(&key))
            {
                masks[p.zone.group as usize] |= 1 << i;
            }
        }
        let mut selected = masks[0];
        for mut mask in masks[1..].iter().copied().filter(|&m| m != 0) {
            let cursor = rotation.entry((key, mask)).or_default();
            let n = mask.count_ones() as usize;
            for _ in 0..*cursor % n {
                mask &= mask - 1;
            }
            selected |= 1 << mask.trailing_zeros();
            *cursor = (*cursor + 1) % n;
        }
        (0..=self.others.len())
            .filter(|i| selected & (1 << i) != 0)
            .filter_map(|i| {
                let (p, audio) = self.layer(i);
                let offset = i16::from(key) - i16::from(p.root);
                let (slice, transpose) = if p.pitched {
                    (p.selected, f64::from(offset))
                } else {
                    (offset as usize, 0.)
                };
                Some(Voice::slice(p, audio?, slice, transpose, rate))
            })
            .collect()
    }

    /// One-shot preview; invalid, offline and unmapped requests return no audio.
    pub fn audition(&self, key: u8, velocity: u8, rate: u32) -> Vec<[f32; 2]> {
        if self.audio.is_none() || !(1..=127).contains(&velocity) || clock(120., rate).is_err() {
            return Vec::new();
        }
        let voices = self.voices(key, velocity, rate, &mut self.rotation.borrow_mut());
        let len = voices.iter().map(Voice::length).max().unwrap_or(0);
        let mut out = vec![[0.; 2]; len.min(rate as usize * 10)];
        for voice in voices {
            voice.mix(&mut out, velocity, false);
        }
        out
    }

    /// The grid is monophonic. Each occupied step gates its slice until the
    /// next hit (or bar end); rests leave room for the previous hit to ring.
    pub fn render(&self, bpm: f64, rate: u32) -> Result<Vec<[f32; 2]>, String> {
        self.ready()?;
        let map = clock(bpm, rate)?;
        let p = &self.patch;
        if !p.beat {
            if p.fit_steps.is_some() || p.stretch.is_some() {
                let frames = self.fit.ready(p, bpm)?;
                let length = if p.stretch.is_some() {
                    (frames.len() as f64 * f64::from(rate) / f64::from(p.source.rate())).round()
                        as usize
                } else {
                    map.ticks_to_samples(Ticks(self.length_ticks().into()))
                        .get() as usize
                };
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
            let voice = Voice::slice(
                p,
                self.audio.as_ref().ok_or("No slice selected")?,
                p.selected,
                0.,
                rate,
            );
            let mut out = buffer(voice.length())?;
            voice.mix(&mut out, 127, false);
            return Ok(out);
        }
        if p.steps.iter().all(Option::is_none) {
            return Err("Choose a pad and place a hit on the grid".into());
        }
        let mut notes = Vec::new();
        let mut end = BAR;
        for (i, step) in p.steps.iter().enumerate().rev() {
            if let Some(pad) = step {
                let start = i as u32 * STEP;
                notes.push((start, end - start, p.root + pad, 127));
                end = start;
            }
        }
        self.render_notes(&notes, BAR, bpm, rate)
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
        let mut rotation = Rotation::new();
        let mut sorted = notes.to_vec();
        sorted.sort_by_key(|note| note.0);
        for (start, duration, key, vel) in sorted {
            if duration == 0 || key > 127 || vel > 127 {
                return Err("Invalid MIDI note".into());
            }
            if start >= length_ticks || vel == 0 {
                continue;
            }
            for voice in self.voices(key, vel, rate, &mut rotation) {
                let gate =
                    &mut out[frame(start)..frame(start.saturating_add(duration).min(length_ticks))];
                let cost = if voice.patch.sustain {
                    gate.len()
                } else {
                    voice.length().min(gate.len())
                };
                budget = budget
                    .checked_sub(cost)
                    .ok_or("Sampler polyphony budget exceeded")?;
                voice.mix(gate, vel, voice.patch.sustain);
            }
        }
        Ok(out)
    }

    pub(crate) fn take_drum_request(&mut self) -> bool {
        std::mem::take(&mut self.drum_request)
    }

    /// Pad the unequal native slices into sixteen equal rack slots at engine rate.
    pub(crate) fn drum_bank(&self, rate: u32) -> Result<(Rack, Vec<[f32; 2]>), String> {
        clock(120., rate)?;
        let p = &self.patch;
        let audio = self.audio.as_ref().ok_or("Sampler offline")?;
        let voices: Vec<_> = (0..p.count())
            .map(|i| Voice::slice(p, audio, i, 0., rate))
            .collect();
        let width = voices.iter().map(Voice::length).max().unwrap_or(1);
        if width > 131_071 {
            return Err("Trim the longest slice to 131,071 output frames or less".into());
        }
        let mut bank = vec![[0.; 2]; width * 16];
        let mut rack = Rack::preset("empty")?;
        rack.version = 2;
        rack.length = 16;
        rack.pads.resize(p.count().max(4), rack.pads[0].clone());
        for (i, voice) in voices.iter().enumerate() {
            let pad = &mut rack.pads[i];
            pad.sound = format!("slice:{}", i + 1);
            if !p.pitched && p.steps.iter().any(Option::is_some) {
                for (slot, hit) in pad.steps.iter_mut().zip(p.steps) {
                    if hit == Some(i as u8) {
                        *slot = 127;
                    }
                }
            } else {
                pad.steps[i * 16 / p.count()] = 127;
            }
            voice.mix(&mut bank[i * width..(i + 1) * width], 127, false);
        }
        if !bank.iter().flatten().all(|x| x.abs() <= 32.) {
            return Err("Reduce slice gain before sending to Drums".into());
        }
        rack.validate()?;
        Ok((rack, bank))
    }
}
