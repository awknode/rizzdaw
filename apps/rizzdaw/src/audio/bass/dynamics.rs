//! Meter readers travel with the desktop plan. The processor publishes only
//! a sequence number after the underlying device has updated its own meters.
use super::*;
use rizz_core::{
    params::ParamDesc,
    processor::{AtomicF32, ParamBlock},
};
use std::sync::atomic::AtomicU64;

#[cfg(test)]
mod tests;

#[derive(Clone)]
enum Source {
    Single(Meter),
    Bands([Meter; 3]),
    Reduction(Arc<AtomicF32>),
}

pub(super) struct Gain {
    pub(super) kind: K,
    // Rebound from the new plan even on carry. The immutable metadata guards
    // against a bypass/removal while an older graph is still playing.
    pub(super) rack: Option<(TrackId, rizz_core::Passthrough, bool)>,
    source: Source,
    published: Arc<AtomicU64>,
    seen: u64,
    enabled: bool,
    latest: Option<(Instant, f32)>,
}

impl Gain {
    // A draft must not consume notifications or display the previous frame.
    pub(super) fn carried(&self) -> Self {
        Self {
            kind: self.kind,
            rack: None,
            source: self.source.clone(),
            published: self.published.clone(),
            seen: self.published.load(Ordering::Acquire),
            enabled: false,
            latest: None,
        }
    }

    pub(super) fn discard(&mut self) {
        self.seen = self.published.load(Ordering::Acquire);
        self.latest = None;
    }

    fn sample(&mut self, now: Instant) -> Option<f32> {
        let sequence = self.published.load(Ordering::Acquire);
        if sequence == 0 {
            self.latest = None;
        } else if sequence != self.seen {
            let value = match &self.source {
                Source::Single(m) => m.load(),
                Source::Reduction(m) => -m.load(Ordering::Relaxed),
                Source::Bands(m) => m
                    .iter()
                    .map(Meter::load)
                    .filter(|v| v.is_finite())
                    .reduce(f32::min)
                    .unwrap_or(f32::NAN),
            };
            self.latest = value.is_finite().then_some((now, value));
        }
        self.seen = sequence;
        self.latest = self
            .latest
            .filter(|(time, _)| now.duration_since(*time) <= Duration::from_millis(150));
        self.latest.map(|(_, v)| v)
    }
}

impl Readings {
    /// Independent of X9 selection and its notification flags. Visit every
    /// slot once, then invalidate any reader absent from the active document.
    pub(crate) fn poll_dynamics(&mut self, doc: &Document, playing: bool) -> Vec<(DeviceId, f32)> {
        self.dynamics_at(doc, playing, Instant::now())
    }

    /// Virtual stages from the same poll, keyed by their visible strip.
    pub(crate) fn rack_changes(&self) -> impl Iterator<Item = (TrackId, f32)> + '_ {
        self.gains
            .values()
            .filter_map(|g| Some((g.rack.as_ref()?.0, g.latest?.1)))
    }

    fn dynamics_at(&mut self, doc: &Document, playing: bool, now: Instant) -> Vec<(DeviceId, f32)> {
        if playing {
            for slot in doc
                .tracks()
                .iter()
                .flat_map(|t| t.devices())
                .chain(doc.master().devices())
            {
                if let Some(g) = self.gains.get_mut(&slot.id()) {
                    g.enabled = slot.enabled()
                        && matches!(slot.kind(), DeviceKind::Builtin(k) if *k == g.kind);
                }
            }
        }
        self.gains
            .iter_mut()
            .filter_map(|(&id, g)| {
                if let Some((owner, snapshot, active)) = &g.rack {
                    if playing
                        && *active
                        && doc.track(*owner).is_some_and(|track| {
                            !track.clips().is_empty() && track.passthrough() == snapshot
                        })
                    {
                        let _ = g.sample(now);
                    } else {
                        g.discard();
                    }
                    return None;
                }
                if std::mem::take(&mut g.enabled) {
                    g.sample(now).map(|value| (id, value))
                } else {
                    g.discard();
                    None
                }
            })
            .collect()
    }
}

impl Factory {
    pub(super) fn observe(&self, kind: K, id: DeviceId) -> Option<Box<dyn Processor>> {
        let (inner, source): (Box<dyn Processor>, Source) = match kind {
            K::Squash => {
                let flag = Arc::default();
                let (p, m) = rizz_dsp::squash::create_with_band_meters(Arc::clone(&flag));
                self.direct.borrow_mut().insert(id, Tap::Bands(flag, m.wet));
                (p, Source::Bands(m.effective))
            }
            K::Multiband => {
                let (p, m) = rizz_dsp::multiband::create_with_meter();
                (p, Source::Bands(m))
            }
            K::Compressor => {
                let p = rizz_dsp::Compressor::new();
                let meter = p.gain_reduction_meter();
                (Box::new(p), Source::Reduction(meter))
            }
            K::Gate | K::Limiter | K::DeEsser => {
                let (p, m) = match kind {
                    K::Gate => rizz_dsp::gate::create_with_meter(),
                    K::Limiter => rizz_dsp::limiter::create_with_meter(),
                    _ => rizz_dsp::de_esser::create_with_meter(),
                };
                (p, Source::Single(m))
            }
            _ => return None,
        };
        let published = Arc::new(AtomicU64::new(0));
        self.gains.borrow_mut().insert(
            id,
            Gain {
                kind,
                rack: None,
                source,
                published: published.clone(),
                seen: 0,
                enabled: false,
                latest: None,
            },
        );
        Some(Box::new(Observed {
            inner,
            published,
            sequence: 0,
        }))
    }
}

struct Observed {
    inner: Box<dyn Processor>,
    published: Arc<AtomicU64>,
    sequence: u64,
}

impl Observed {
    fn publish(&mut self) {
        // Zero invalidates a cached display. Keep counting through resets so
        // a reset followed by audio between two UI polls is distinguishable.
        self.sequence = self.sequence.wrapping_add(1).max(1);
        self.published.store(self.sequence, Ordering::Release);
    }
}

impl Processor for Observed {
    fn params(&self) -> &'static [ParamDesc] {
        self.inner.params()
    }
    fn latency_samples(&self) -> u32 {
        self.inner.latency_samples()
    }
    fn set_sample_rate(&mut self, sr: u32, max_block: usize) {
        self.inner.set_sample_rate(sr, max_block);
        self.published.store(0, Ordering::Release);
    }
    fn reset(&mut self) {
        self.inner.reset();
        self.published.store(0, Ordering::Release);
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], n: usize, b: &ParamBlock) {
        self.inner.process(l, r, n, b);
        if n != 0 && !l.is_empty() && !r.is_empty() {
            self.publish();
        }
    }
    fn process_with_key(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        n: usize,
        b: &ParamBlock,
        key: Option<(&[f32], &[f32])>,
    ) {
        self.inner.process_with_key(l, r, n, b, key);
        if n != 0 && !l.is_empty() && !r.is_empty() {
            self.publish();
        }
    }
}
