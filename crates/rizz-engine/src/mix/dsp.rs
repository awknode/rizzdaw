//! Compiled mix processing. Only construction touches the document or heap.

use super::{Patch, Point, Role};
use rizz_core::{ConstantTempoMap, Ticks, TimeMap, TrackId};
use rizz_dsp::db_to_lin;

mod filter;
#[cfg(test)]
mod tests;
mod wet;

/// One plan's processing state for a single track or bus.
pub struct Channel {
    role: Role,
    rate: u32,
    effect: wet::Effect,
    filter: Option<filter::LowPass>,
    duck: Option<Duck>,
    volume: Lane,
    pan: Lane,
}

impl Channel {
    /// Control thread, after patch validation.
    pub fn new(patch: &Patch, map: &ConstantTempoMap) -> Self {
        let rate = map.sample_rate();
        Self {
            role: patch.role,
            rate,
            effect: wet::Effect::new(patch.role, map),
            filter: (!patch.cutoff.is_empty()).then(|| filter::LowPass::new(&patch.cutoff, map)),
            duck: patch
                .duck_from
                .map(|source| Duck::new(source, patch.duck_db, rate)),
            volume: Lane::new(&patch.volume, map),
            pan: Lane::new(&patch.pan, map),
        }
    }

    /// Positions are absolute engine samples and can jump, e.g. at loop wraps.
    /// Negative positions have no timeline automation.
    pub fn process<'a>(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        side: Option<(&[f32], &[f32])>,
        positions: impl IntoIterator<Item = &'a i64>,
    ) {
        for (i, ((l, r), &at)) in left.iter_mut().zip(right).zip(positions).enumerate() {
            let wet = self.effect.step(finite(*l), finite(*r));
            let (a, b) = self.filter.as_mut().map_or(wet, |lp| lp.step(wet, at));
            let reduction = self.duck.as_mut().map_or(0., |duck| {
                let key = side.and_then(|(a, b)| Some((*a.get(i)?, *b.get(i)?)));
                duck.step(key.unwrap_or_default())
            });
            let db = self.volume.at(at) - reduction;
            let gain = if db == 0. { 1. } else { db_to_lin(db) };
            // Relative stereo balance: leave the favoured side (and centre) alone.
            let pan = self.pan.at(at);
            *l = finite(a * gain * (1. - pan.max(0.)));
            *r = finite(b * gain * (1. + pan.min(0.)));
        }
    }

    pub fn reset(&mut self) {
        self.effect.reset();
        if let Some(lp) = &mut self.filter {
            lp.reset();
        }
        if let Some(duck) = &mut self.duck {
            duck.envelope = 0.;
        }
    }

    /// Called for matching track IDs at plan swap. Keep the new settings.
    pub fn carry(&mut self, previous: &mut Self) {
        if self.rate != previous.rate || self.role != previous.role {
            return;
        }
        self.effect.carry(&mut previous.effect);
        if let (Some(new), Some(old)) = (&mut self.filter, &previous.filter) {
            new.carry(old);
        }
        if let (Some(new), Some(old)) = (&mut self.duck, &previous.duck)
            && new.source == old.source
        {
            new.envelope = old.envelope;
        }
    }
}

fn finite(x: f32) -> f32 {
    if x.is_finite() { x } else { 0. }
}

struct Lane(Vec<(i64, f32)>);

impl Lane {
    fn new(points: &[Point], map: &ConstantTempoMap) -> Self {
        let mut samples = Vec::with_capacity(points.len());
        for point in points {
            let at = map.ticks_to_samples(Ticks(point.tick)).get();
            // Adjacent ticks can round to the same sample. Last edit wins.
            if let Some((last, value)) = samples.last_mut()
                && *last == at
            {
                *value = point.value;
            } else {
                samples.push((at, point.value));
            }
        }
        Self(samples)
    }

    fn at(&self, at: i64) -> f32 {
        if at < 0 || self.0.is_empty() {
            return 0.;
        }
        let end = self.0.partition_point(|&(sample, _)| sample <= at);
        match (self.0.get(end.wrapping_sub(1)), self.0.get(end)) {
            (Some(&(a, x)), Some(&(b, y))) => x + (y - x) * ((at - a) as f32 / (b - a) as f32),
            (Some(&(_, value)), _) | (_, Some(&(_, value))) => value,
            _ => 0.,
        }
    }
}

struct Duck {
    source: TrackId,
    amount_db: f32,
    envelope: f32,
    attack: f32,
    release: f32,
}

impl Duck {
    fn new(source: TrackId, amount_db: f32, rate: u32) -> Self {
        let coefficient = |seconds: f32| -(-1. / (seconds * rate as f32)).exp_m1();
        Self {
            source,
            amount_db,
            envelope: 0.,
            attack: coefficient(0.006),
            release: coefficient(0.140),
        }
    }

    fn step(&mut self, (l, r): (f32, f32)) -> f32 {
        // Linked peak detector: a -6 dBFS key reaches full depth. Opposite
        // polarities must not cancel. Missing keys release towards unity.
        let target = (2. * finite(l).abs().max(finite(r).abs())).min(1.);
        let coeff = if target > self.envelope {
            self.attack
        } else {
            self.release
        };
        self.envelope += (target - self.envelope) * coeff;
        if self.envelope < 1e-12 {
            self.envelope = 0.;
        }
        self.amount_db * self.envelope
    }
}
