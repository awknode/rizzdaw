//! Built-in instrument clips (R-P2-02). Only `render` and `mix` run on RT.
//! The compiler translates tick endpoints to frames and partitions notes
//! (including releases) into sorted, non-overlapping monophonic lanes.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::inspire::{Tone, Voice as Native};
use crate::midi_fx;
use rizz_core::time::TICKS_PER_BAR;
use rizz_core::{Clip, ConstantTempoMap, Samples, Ticks, TimeMap};
use serde_json::Value;

const MAX_NOTES: usize = 4096;
const MAX_LANES: usize = 32;
const PLAN_LANES: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Note {
    pub start: i64,
    pub off: i64,
    /// Absolute musical onset, including the part before a source trim.
    pub note_tick: i64,
    pub key: u8,
    pub velocity: u8,
}

struct Source {
    ticks: i64,
    notes: Vec<midi_fx::Note>,
    tone: Tone,
}

pub(crate) struct Pattern {
    frames: i64,
    pub notes: Vec<Note>,
    tone: Tone,
    /// Charge all encoded and emitted notes, before trim or lane filtering.
    pub cost: usize,
}

impl Pattern {
    /// Native voices use relative sample edges, not the absolute musical
    /// onset used by other instruments. Preserve order for lane allocation.
    pub(crate) fn same_native_schedule(&self, other: &Self) -> bool {
        let edge = |n: &Note| (n.start, n.off, n.key, n.velocity);
        self.frames == other.frames
            && self.tone == other.tone
            && self.notes.iter().map(edge).eq(other.notes.iter().map(edge))
    }
}

#[derive(Default)]
pub(crate) struct SynthBudget {
    notes: usize,
    // Piecewise constant lane reservations, shared across tracks.
    lanes: BTreeMap<i64, usize>,
}

impl SynthBudget {
    fn available(&mut self, start: i64, end: i64) -> usize {
        for frame in [start, end] {
            let previous = self
                .lanes
                .range(..=frame)
                .next_back()
                .map_or(0, |(_, n)| *n);
            self.lanes.insert(frame, previous);
        }
        let peak = self
            .lanes
            .range(start..end)
            .map(|(_, n)| *n)
            .max()
            .unwrap_or(0);
        MAX_LANES.min(PLAN_LANES - peak)
    }

    /// Validate the entire pattern before applying any voice limits.
    fn source(clip: &Clip) -> Option<Source> {
        let text = clip.passthrough().as_json()?;
        if text.len() > 1024 * 1024 {
            return None;
        }
        let data: Value = serde_json::from_str(text).ok()?;
        // Only the dedicated Forge compiler may replace a compatibility WAV.
        // This guard also covers hosted instruments and rack pattern layers.
        if data.get(crate::forge_score::KEY).is_some() {
            return None;
        }
        let wrapper = data.get("org.rizzdaw.pattern")?.as_object()?;
        if wrapper.len() != 3
            || wrapper.get("version")?.as_u64()? != 1
            || wrapper.get("instrument")?.as_str()? != "synth"
        {
            return None;
        }
        let midi = wrapper.get("midi")?.as_object()?;
        let bars = midi.get("bars")?.as_u64()?;
        let notes = midi.get("notes")?.as_array()?;
        if midi.len() != 7
            || midi.get("version")?.as_u64()? != 1
            || !(1..=u64::from(crate::music::MAX_PATTERN_BARS)).contains(&bars)
            || midi.get("root")?.as_u64()? >= 12
            || !matches!(
                midi.get("step")?.as_u64()?,
                960 | 480 | 320 | 240 | 160 | 120
            )
            || !matches!(
                midi.get("scale")?.as_str()?,
                "Chromatic" | "Major" | "Minor" | "Dorian" | "Pentatonic"
            )
            || notes.len() > MAX_NOTES
        {
            return None;
        }
        let tone = serde_json::from_value(midi.get("tone")?.clone()).ok()?;
        let ticks = bars as i64 * TICKS_PER_BAR;
        let mut voices = Vec::with_capacity(notes.len());
        for note in notes {
            let on = note.get("start")?.as_i64()?;
            let duration = note.get("duration")?.as_i64()?;
            let key = note.get("key")?.as_u64()?;
            let velocity = note.get("velocity")?.as_u64()?;
            if note.as_object()?.len() != 4
                || !(0..ticks).contains(&on)
                || !(1..=ticks - on).contains(&duration)
                || key >= 128
                || !(1..=127).contains(&velocity)
            {
                return None;
            }
            voices.push(midi_fx::Note {
                start: on,
                duration,
                key: key as u8,
                velocity: velocity as u8,
            });
        }
        Some(Source {
            ticks,
            notes: voices,
            tone,
        })
    }

    /// Expand a complete pattern once, before rounding either endpoint or
    /// cutting away a prefix. All instruments consume this same schedule.
    pub(crate) fn parse(
        clip: &Clip,
        map: &ConstantTempoMap,
        src: i64,
        fx: &midi_fx::Resolved,
    ) -> Result<Option<Pattern>, &'static str> {
        let Some(source) = Self::source(clip) else {
            return Ok(None);
        };
        let pattern = fx.transform(&source.notes, source.ticks)?;
        let cost = source.notes.len().max(pattern.len());
        // A trim is a sample offset. Recover the original tick anchor for
        // rounding, but retain the exact offset (including sub-tick trims).
        let timed = || {
            let origin = clip
                .start()
                .get()
                .checked_sub(map.samples_to_ticks(Samples(src)).get())?;
            let base = map.ticks_to_samples(Ticks(origin)).get();
            let frame = |tick| {
                let absolute = origin.checked_add(tick)?;
                map.ticks_to_samples(Ticks(absolute))
                    .get()
                    .checked_sub(base)
            };
            let frames = frame(source.ticks)?;
            let mut notes = Vec::with_capacity(pattern.len());
            for n in pattern.iter() {
                notes.push(Note {
                    start: frame(n.start)?,
                    off: frame(n.start + n.duration)?,
                    note_tick: origin.checked_add(n.start)?,
                    key: n.key,
                    velocity: n.velocity,
                });
            }
            Some(Pattern {
                frames,
                notes,
                tone: source.tone,
                cost,
            })
        };
        Ok(timed())
    }

    /// Unknown extensions keep ordinary media. A supported pattern that
    /// would lose held notes instead reports why it needs the media fallback.
    pub(crate) fn compile(
        &mut self,
        clip: &Clip,
        map: &ConstantTempoMap,
        src: i64,
        fx: &midi_fx::Resolved,
    ) -> Result<Option<Synth>, &'static str> {
        let Some(Pattern {
            frames,
            notes: pattern,
            tone,
            cost,
        }) = Self::parse(clip, map, src, fx)?
        else {
            return Ok(None);
        };
        if self.notes + cost > 65536 {
            return Err("plan exceeds 65536 synth notes");
        }
        let start = map.ticks_to_samples(clip.start()).get();
        let end = map.ticks_to_samples(clip.end()).get();
        let limit = self.available(start, end);
        if limit == 0 {
            return Err("plan exceeds 256 concurrent synth lanes");
        }
        let rate = map.sample_rate();
        let mut voices = Vec::with_capacity(pattern.len());
        for Note {
            start,
            off,
            key,
            velocity,
            ..
        } in pattern
        {
            let end = frames.min(off.saturating_add(tone.release_frames(rate) as i64));
            let pitch = 440. * 2_f64.powf((key as f64 - 69.) / 12.) / f64::from(rate);
            if pitch >= 0.5 || end <= start {
                continue;
            }
            voices.push(Voice {
                start,
                end,
                release_at: off - start,
                release: 0.,
                step: (pitch * (u64::MAX as f64)).round() as u64,
                gain: 0.16 * velocity as f32 / 127.,
                wave: wavetable(tone.classic_index().unwrap_or(0), pitch),
                native: Native::prepare(tone, key, velocity, rate, map.tempo().get()),
            });
        }
        voices.sort_by_key(|v| v.start);
        let mut lanes: Vec<Vec<Voice>> = Vec::new();
        for voice in voices {
            if let Some(lane) = lanes
                .iter_mut()
                .find(|lane| lane.last().is_none_or(|v| v.end <= voice.start))
            {
                lane.push(voice);
            } else if lanes.len() < limit {
                lanes.push(vec![voice]);
            } else if let Some(lane) = lanes
                .iter_mut()
                .filter(|lane| {
                    lane.last().is_some_and(|v| {
                        v.start < voice.start && v.start + v.release_at <= voice.start
                    })
                })
                .min_by_key(|lane| lane.last().map(|v| v.end))
            {
                // Take the earliest-ending release, never a held note.
                if let Some(tail) = lane.last_mut() {
                    tail.end = voice.start;
                }
                lane.push(voice);
            } else if limit < MAX_LANES {
                return Err("plan exceeds 256 concurrent synth lanes");
            } else {
                return Err("pattern exceeds 32 simultaneous held synth notes");
            }
        }
        // Fit the same squared envelope to each final interval, including
        // a short fade to zero for back-to-back notes on a stolen lane.
        for v in lanes.iter_mut().flatten() {
            let last = v.end - v.start - 1;
            v.release_at = v.release_at.min(last - i64::from(rate / 200).min(last / 2));
            v.release = (last - v.release_at).max(1) as f32;
        }
        for (_, n) in self.lanes.range_mut(start..end) {
            *n += lanes.len().max(1);
        }
        self.notes += cost;
        Ok(Some(Synth {
            frames,
            lanes,
            attack: rate as f32 * 0.006,
        }))
    }
}

const BITS: u32 = 12;
const SIZE: usize = 1 << BITS;
type Wave = [f32; SIZE + 1];

/// Generate one cycle per tone and Nyquist band on the compiler thread.
/// Voices retain the resulting plain reference; RT never touches OnceLock.
fn wavetable(tone: usize, pitch: f64) -> &'static Wave {
    static TABLES: [[OnceLock<Wave>; 3]; 3] = [const { [const { OnceLock::new() }; 3] }; 3];
    let band = usize::from(2. * pitch < 0.5) + usize::from(3. * pitch < 0.5);
    TABLES[tone][band].get_or_init(|| {
        let (second, third) = [(0.12, 0.04), (0.5, 0.24), (0., 0.42)][tone];
        let b = if band >= 1 { second } else { 0. };
        let c = if band >= 2 { third } else { 0. };
        std::array::from_fn(|i| {
            let phase = std::f64::consts::TAU * (i % SIZE) as f64 / SIZE as f64;
            (phase.sin() + b * (2. * phase).sin() + c * (3. * phase).sin()) as f32
        })
    })
}

struct Voice {
    start: i64,
    end: i64,
    release_at: i64,
    release: f32,
    gain: f32,
    step: u64,
    wave: &'static Wave,
    native: Option<Native>,
}

impl Voice {
    fn mix(&self, first: i64, out: &mut [f32], attack: f32) {
        let age = first - self.start;
        let last = self.end - self.start - 1;
        if let Some(native) = &self.native {
            for (sample, i) in out.iter_mut().zip(age..) {
                let fall = ((last - i) as f32 / self.release).min(1.);
                *sample += native.at(i as u64, Some(self.release_at as u64), 0.) * fall * fall;
            }
            return;
        }
        // Fixed-point turns: reconstruct the phase at any age exactly as if
        // we'd played continuously. The upper BITS index a cycle + guard point.
        let mut phase = self.step.wrapping_mul(age as u64);
        for (sample, i) in out.iter_mut().zip(age..) {
            let index = (phase >> (64 - BITS)) as usize;
            let frac = ((phase << BITS) >> 40) as f32 * (1. / 16_777_216.);
            let a = self.wave[index];
            let wave = a + (self.wave[index + 1] - a) * frac;
            let rise = (i.min(self.release_at) as f32 / attack).min(1.);
            let fall = ((last - i) as f32 / self.release).min(1.);
            *sample += wave * self.gain * rise * fall * fall;
            phase = phase.wrapping_add(self.step);
        }
    }
}

pub(crate) struct Synth {
    pub(crate) frames: i64,
    lanes: Vec<Vec<Voice>>,
    attack: f32,
}

impl Synth {
    /// `src..src+out.len()` is inside the source by construction (ClipSched).
    pub(crate) fn render(&self, src: i64, out: &mut [f32]) {
        out.fill(0.);
        let end = src + out.len() as i64;
        for lane in &self.lanes {
            let first = lane.partition_point(|v| v.end <= src);
            for voice in &lane[first..] {
                if voice.start >= end {
                    break;
                }
                let a = src.max(voice.start);
                let b = end.min(voice.end);
                voice.mix(
                    a,
                    &mut out[(a - src) as usize..(b - src) as usize],
                    self.attack,
                );
            }
        }
    }
}
