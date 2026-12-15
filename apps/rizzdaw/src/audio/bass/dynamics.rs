//! Meter readers travel with the desktop plan. The processor publishes only
//! a sequence number after the underlying device has updated its own meters.
use super::*;
use rizz_core::{
    params::ParamDesc,
    processor::{AtomicF32, ParamBlock},
};
use std::sync::atomic::AtomicU64;

#[derive(Clone)]
enum Source {
    Single(Meter),
    Bands([Meter; 3]),
    Reduction(Arc<AtomicF32>),
}

pub(super) struct Gain {
    pub(super) kind: K,
    source: Source,
    published: Arc<AtomicU64>,
    seen: u64,
    latest: Option<(Instant, f32)>,
}

impl Gain {
    // A draft must not consume notifications or display the previous frame.
    pub(super) fn carried(&self) -> Self {
        Self {
            kind: self.kind,
            source: self.source.clone(),
            published: self.published.clone(),
            seen: self.published.load(Ordering::Acquire),
            latest: None,
        }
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
                source,
                published: published.clone(),
                seen: 0,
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
