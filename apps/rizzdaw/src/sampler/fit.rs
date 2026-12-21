//! Region-only time stretching. A single worker reads shared immutable source
//! PCM. A changed recipe is coalesced until the next idle panel update.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering::Relaxed},
    mpsc::{self, Receiver, TryRecvError},
};

use rizz_core::{Ticks, TimeMap};

use super::{
    Audio, Patch,
    render::{STEP, clock},
};

type Frame = [f32; 2];

/// Only offer durations within both the processing budget and stretch range.
/// A new pitch or selection must never silently rewrite an existing duration.
pub(super) fn available_steps(p: &Patch, bpm: f64) -> Option<std::ops::RangeInclusive<u8>> {
    let rate = p.source.rate();
    let map = clock(bpm, rate).ok()?;
    let pitched = pitched_len(p.edges[p.selected + 1] - p.edges[p.selected], p.pitch);
    let valid = target_limits(rate, pitched)?;
    let mut allowed = (1u8..=64).filter(|&steps| {
        let ticks = Ticks(i64::from(STEP) * i64::from(steps));
        valid.contains(&(map.ticks_to_samples(ticks).get() as usize))
    });
    let first = allowed.next()?;
    Some(first..=allowed.next_back().unwrap_or(first))
}

fn pitched_len(span: usize, pitch: f32) -> usize {
    (span as f64 * 2f64.powf(-f64::from(pitch) / 12.)).round() as usize
}

fn target_limits(rate: u32, pitched: usize) -> Option<std::ops::RangeInclusive<usize>> {
    let min = rate as usize * 80 / 1000;
    let max = rate as usize * 24;
    (min..=max)
        .contains(&pitched)
        .then(|| min.max(pitched.div_ceil(4))..=max.min(pitched * 4))
}

/// Do not tune silence or noise just because the surrounding pack has a
/// key. Sample a bounded number of windows, allowing for rests in a loop.
/// The estimator only vetoes tuning; the tonic still comes from metadata.
pub(crate) fn tonal(frames: &[Frame], rate: u32) -> bool {
    let step = frames.len().div_ceil(8).max(rate as usize / 8);
    (0..frames.len())
        .step_by(step)
        .any(|start| Audio::pitch_frames(&frames[start..], rate).is_some())
}

/// Browser worker only. Set the clock from the original, never the retuned
/// length. Return the actual shift: a short attack or a fit at the edge of
/// the budget can still be previewed at its original pitch.
pub(crate) fn fit_loop(
    mut frames: Vec<Frame>,
    rate: u32,
    ratio: f64,
    shift: i8,
    cancel: &AtomicBool,
) -> Result<(Vec<Frame>, i8), String> {
    if cancel.load(Relaxed) {
        return Err("Preview cancelled".into());
    }
    let target = (frames.len() as f64 * ratio).round() as usize;
    if !(8000..=192000).contains(&rate)
        || shift.unsigned_abs() > 6
        || frames.len() > rate as usize * 24
        || (ratio != 1.
            && !target_limits(rate, frames.len()).is_some_and(|limits| limits.contains(&target)))
    {
        return Err("Sync requires 80 ms–24 s and ¼–4× duration. Disable Sync to preview.".into());
    }
    let mut applied = 0;
    if shift != 0 {
        // Same sinc speed conversion as media/stretch. Preflight its exact
        // ceiling length before allocating even the planar scratch buffers.
        let speed = (2f64.powf(f64::from(shift) / 12.) * 1_000_000.).round() as u32;
        let tuned = (frames.len() as u64 * 1_000_000).div_ceil(u64::from(speed)) as usize;
        if target_limits(rate, tuned).is_some_and(|limits| limits.contains(&target)) {
            let (left, right): (Vec<_>, Vec<_>) = frames.into_iter().map(|[l, r]| (l, r)).unzip();
            let planes = rizz_media::resample_planar_with_progress(
                &[left, right],
                speed,
                1_000_000,
                &mut |_| !cancel.load(Relaxed),
            )
            .map_err(|e| e.to_string())?;
            frames = planes[0]
                .iter()
                .zip(&planes[1])
                .map(|(&l, &r)| [l, r])
                .collect();
            applied = shift;
        }
    }
    if target != frames.len() {
        frames = stretch(&frames, target, rate as usize / 50, Some(cancel));
    }
    if cancel.load(Relaxed) {
        return Err("Preview cancelled".into());
    }
    Ok((frames, applied))
}

#[derive(Clone, Copy, PartialEq)]
struct Recipe {
    generation: u64,
    start: usize,
    end: usize,
    rate: u32,
    pitch: f32,
    target: usize,
}

impl Recipe {
    fn new(generation: u64, p: &Patch, bpm: f64) -> Result<Self, String> {
        let rate = p.source.rate();
        let map = clock(bpm, rate)?;
        let target = if let Some(percent) = p.stretch {
            let span = p.edges[p.selected + 1] - p.edges[p.selected];
            (span * usize::from(percent) + 50) / 100
        } else {
            let steps = p.fit_steps.ok_or("Choose a duration")?;
            let ticks = Ticks(i64::from(STEP) * i64::from(steps));
            map.ticks_to_samples(ticks).get() as usize
        };
        let recipe = Self {
            generation,
            rate,
            pitch: p.pitch,
            start: p.edges[p.selected],
            end: p.edges[p.selected + 1],
            target,
        };
        let pitched = pitched_len(recipe.end - recipe.start, p.pitch);
        let limits = target_limits(rate, pitched).ok_or("Use 80 ms–24 s")?;
        if !limits.contains(&recipe.target) {
            return Err("Adjust duration or pitch · ¼–4× tuned length, 80 ms–24 s".into());
        }
        Ok(recipe)
    }

    fn process(self, frames: &[Frame]) -> Vec<Frame> {
        let input = &frames[self.start..self.end];
        let len = pitched_len(input.len(), self.pitch);
        let ratio = input.len() as f64 / len as f64;
        let tuned: Vec<_> = (0..len)
            .map(|i| {
                let x = i as f64 * ratio;
                let j = x as usize;
                blend(
                    input[j],
                    input[(j + 1).min(input.len() - 1)],
                    x.fract() as f32,
                )
            })
            .collect();
        if len == self.target {
            return tuned;
        }
        stretch(&tuned, self.target, self.rate as usize / 50, None)
    }
}

#[derive(Default)]
pub(super) struct Cache {
    generation: u64,
    running: Option<(Recipe, Receiver<Vec<Frame>>)>,
    result: Option<(Recipe, Result<Vec<Frame>, String>)>,
}

impl Cache {
    pub fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.result = None;
    }

    pub fn poll(&mut self) {
        if let Some((key, rx)) = &self.running {
            let pcm = match rx.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err("Fit worker stopped".into()),
                Ok(data) => Ok(data),
            };
            if key.generation == self.generation {
                self.result = Some((*key, pcm));
            }
            self.running = None;
        }
    }

    pub fn ready(&self, p: &Patch, bpm: f64) -> Result<&[Frame], String> {
        let wanted = Recipe::new(self.generation, p, bpm)?;
        match &self.result {
            Some((key, result)) if *key == wanted => result.as_deref().map_err(Clone::clone),
            _ => Err("Preparing region · retry when ready".into()),
        }
    }

    pub fn prepare(&mut self, audio: &Audio, p: &Patch, bpm: f64) -> Result<bool, String> {
        let key = Recipe::new(self.generation, p, bpm)?;
        if self.result.as_ref().is_some_and(|(k, _)| *k == key) {
            return self.ready(p, bpm).map(|_| true);
        }
        if self.running.is_none() {
            let frames = Arc::clone(&audio.frames);
            let (tx, rx) = mpsc::channel();
            std::thread::Builder::new()
                .name("sampler-fit".into())
                .spawn(move || {
                    let _ = tx.send(key.process(&frames));
                })
                .map_err(|_| "Can't start fit")?;
            self.running = Some((key, rx));
        }
        Ok(false)
    }
}

fn blend(a: Frame, b: Frame, x: f32) -> Frame {
    [a[0] + x * (b[0] - a[0]), a[1] + x * (b[1] - a[1])]
}

/// 40 ms windows, 50% overlap. Map each synthesis hop independently to
/// avoid accumulating drift. Preserve the first attack without a fade-in.
fn stretch(input: &[Frame], target: usize, hop: usize, cancel: Option<&AtomicBool>) -> Vec<Frame> {
    let mut out = vec![[0.; 2]; target];
    let window = hop * 2;
    out[..window].copy_from_slice(&input[..window]);
    for pos in (hop..target - hop).step_by(hop) {
        if cancel.is_some_and(|flag| flag.load(Relaxed)) {
            return Vec::new();
        }
        let n = (target - pos).min(window);
        let max = input.len() - n;
        let nominal = ((pos as f64 * input.len() as f64 / target as f64).round() as usize).min(max);
        let start = align(&out[pos..pos + hop], input, nominal, max);
        for i in 0..hop {
            out[pos + i] = blend(out[pos + i], input[start + i], i as f32 / hop as f32);
        }
        out[pos + hop..pos + n].copy_from_slice(&input[start + hop..start + n]);
    }
    out
}

/// One normalized dot product over both channels (including anti-phase
/// signals). Coarse search ±10 ms then refine locally to one native frame.
fn align(previous: &[Frame], input: &[Frame], nominal: usize, max: usize) -> usize {
    let radius = previous.len() / 2;
    let coarse = (radius / 48).max(1);
    let score = |start: usize| {
        let mut dot = 0.;
        let mut energy = 0.;
        for i in (0..previous.len()).step_by((previous.len() / 80).max(1)) {
            let a = previous[i];
            let b = input[start + i];
            dot += a[0] * b[0] + a[1] * b[1];
            energy += b[0] * b[0] + b[1] * b[1];
        }
        dot / (energy + 1e-16_f32).sqrt()
    };
    let mut best = nominal;
    let mut peak = score(best);
    for (span, step) in [(radius, coarse), (coarse, 1)] {
        for start in (best.saturating_sub(span)..=(best + span).min(max)).step_by(step) {
            let candidate = score(start);
            if candidate > peak {
                peak = candidate;
                best = start;
            }
        }
    }
    best
}
