use super::{MidiStudio, Tone};
use rizz_core::{ConstantTempoMap, TempoBpm, Ticks, TimeMap};

const MAX_FRAMES: usize = 12_000_000;
const MAX_WORK: usize = 48_000_000;

impl MidiStudio {
    /// Offline only. Absolute endpoints avoid beat-to-beat rounding drift.
    pub fn render(&self, bpm: f64, rate: u32) -> Result<Vec<[f32; 2]>, String> {
        let tempo = TempoBpm::new(bpm).map_err(|e| e.to_string())?;
        let map = ConstantTempoMap::new(tempo, rate).map_err(|e| e.to_string())?;
        let frame = |t: u32| map.ticks_to_samples(Ticks(i64::from(t))).get() as usize;
        let len = frame(self.length_ticks());
        if !(8_000..=384_000).contains(&rate) || len > MAX_FRAMES {
            return Err("Use 8–384 kHz and a pattern of at most 12 million frames".into());
        }
        let release = self.pattern.tone.release_frames(rate);
        let mut jobs = Vec::with_capacity(self.pattern.notes.len());
        let mut work = 0;
        for n in &self.pattern.notes {
            let start = frame(n.start);
            let off = frame(n.start + n.duration);
            let end = (off + release).min(len);
            work += end - start;
            if work > MAX_WORK {
                return Err("Pattern too dense; shorten overlapping notes".into());
            }
            jobs.push((start..end, off - start, n));
        }
        let mut audio = vec![[0.; 2]; len];
        for (span, gate, n) in jobs {
            mix(
                self.pattern.tone,
                &mut audio[span],
                gate,
                n.key,
                n.velocity,
                rate,
                bpm,
            );
        }
        let peak = audio.iter().fold(0.95f32, |m, s| m.max(s[0].abs()));
        if peak > 0.95 {
            for s in &mut audio {
                *s = [s[0] * (0.95 / peak); 2];
            }
        }
        Ok(audio)
    }

    /// Short, self-releasing monitor voice, also rendered off the audio thread.
    pub fn audition(&self, key: u8, velocity: u8, rate: u32) -> Vec<[f32; 2]> {
        audition(
            self.generator
                .as_ref()
                .map_or(self.pattern.tone, |g| g.tone),
            key,
            velocity,
            rate,
            self.input.tempo(),
        )
    }
}

pub(crate) fn audition(tone: Tone, key: u8, velocity: u8, rate: u32, bpm: f64) -> Vec<[f32; 2]> {
    if key > 127 || !(1..128).contains(&velocity) || !(8_000..=384_000).contains(&rate) {
        return vec![];
    }
    let gate = if tone.patch().is_some() {
        rate as usize * 3 / 4
    } else {
        rate as usize / 5
    };
    let mut audio = vec![[0.; 2]; gate + tone.release_frames(rate)];
    mix(tone, &mut audio, gate, key, velocity, rate, bpm);
    audio
}

fn mix(tone: Tone, out: &mut [[f32; 2]], gate: usize, key: u8, velocity: u8, rate: u32, bpm: f64) {
    // Additive partials: no harmonic above Nyquist. Keep the fundamental at A4 = 440 Hz.
    let hz = 440. * 2_f64.powf((key as f64 - 69.) / 12.);
    let step = std::f64::consts::TAU * hz / rate as f64;
    let gain = 0.16 * velocity as f32 / 127.;
    let attack = rate as f32 * 0.006;
    // Shorten the release at the loop seam, fading inside the gate if needed.
    let last = out.len().saturating_sub(1);
    let release_at = gate.min(last - (rate as usize / 200).min(last / 2));
    let release = (last - release_at).max(1) as f32;
    if step >= std::f64::consts::PI {
        return;
    }
    if let Some(voice) = rizz_engine::inspire::Voice::prepare(tone, key, velocity, rate, bpm) {
        for (i, sample) in out.iter_mut().enumerate() {
            let fall = ((last - i) as f32 / release).min(1.);
            *sample =
                [sample[0] + voice.at(i as u64, Some(release_at as u64), 0.) * fall * fall; 2];
        }
        return;
    }
    let Some((second, third)) = tone.partials() else {
        return;
    };
    let b = if step * 2. < std::f64::consts::PI {
        second
    } else {
        0.
    };
    let c = if step * 3. < std::f64::consts::PI {
        third
    } else {
        0.
    };
    // Rotate a double-precision oscillator once per sample. Even a burst of
    // monitor voices now needs just one trigonometric evaluation per voice.
    let (ds, dc) = step.sin_cos();
    let (mut sin, mut cos) = (0., 1.);
    for (i, sample) in out.iter_mut().enumerate() {
        let wave = sin * (1. + b * 2. * cos + c * (3. - 4. * sin * sin));
        (sin, cos) = (sin * dc + cos * ds, cos * dc - sin * ds);
        let rise = (i.min(release_at) as f32 / attack).min(1.);
        let fall = ((last - i) as f32 / release).min(1.);
        let voice = wave as f32 * gain * rise * fall * fall;
        *sample = [sample[0] + voice; 2];
    }
}
