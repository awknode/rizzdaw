//! X0: example stereo trim and reusable single-writer block telemetry.
//! This example is intentionally absent from the device catalog.

use crate::Smoother;
use crate::util::{DEFAULT_SAMPLE_RATE, db_to_lin, read_param};
use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::processor::{AtomicF32, ParamBlock, Processor};
use std::sync::{Arc, atomic::Ordering};

/// Read-only snapshot. Independent channels need not be from the same block.
#[derive(Clone)]
pub struct Meter(Arc<AtomicF32>);

impl Meter {
    #[must_use]
    pub fn load(&self) -> f32 {
        self.0.load(Ordering::Relaxed)
    }
}

/// Owned by the DSP. Construct and obtain readers off the audio thread.
pub struct MeterWriter(Arc<AtomicF32>);

impl MeterWriter {
    #[must_use]
    pub fn new(initial: f32) -> Self {
        Self(Arc::new(AtomicF32::new(initial)))
    }

    #[must_use]
    pub fn reader(&self) -> Meter {
        Meter(Arc::clone(&self.0))
    }

    /// One independent scalar store per processed block, or on reset.
    pub fn publish(&mut self, value: f32) {
        self.0.store(value, Ordering::Relaxed);
    }
}

const TRIM: usize = 0;
static PARAMS: [ParamDesc; 1] = [ParamDesc {
    key: "trim_db",
    name: "Trim",
    unit: ParamUnit::Db,
    min: -24.0,
    max: 0.0,
    default: 0.0,
    scale: ParamScale::Db,
    smoothing_ms: 20.0,
    choices: &[],
}];

/// Reduce both channels equally; zero dB preserves the original signal.
#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

struct Trim {
    gain: Smoother,
    meter: MeterWriter,
}

/// Ordinary descriptor-driven factory.
#[must_use]
pub fn create() -> Box<dyn Processor> {
    create_with_meter().0
}

/// Plan-time hook. The reader reports the last applied linear gain (unity
/// on reset). If the host skips processing on bypass, display unity there.
#[must_use]
pub fn create_with_meter() -> (Box<dyn Processor>, Meter) {
    let mut effect = Trim {
        gain: Smoother::new(1.0, 0),
        meter: MeterWriter::new(1.0),
    };
    effect.set_sample_rate(DEFAULT_SAMPLE_RATE, 0);
    let reader = effect.meter.reader();
    (Box::new(effect), reader)
}

impl Processor for Trim {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }

    fn set_sample_rate(&mut self, sample_rate: u32, _max_block: usize) {
        self.gain
            .set_ramp_ms(PARAMS[TRIM].smoothing_ms, sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        self.gain.reset();
        self.meter.publish(1.0);
    }

    fn latency_samples(&self) -> u32 {
        0
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, block: &ParamBlock) {
        if frames == 0 || left.is_empty() || right.is_empty() {
            return;
        }
        self.gain
            .set_target(db_to_lin(read_param(block, params(), TRIM)));
        for (l, r) in left.iter_mut().zip(right).take(frames) {
            let gain = self.gain.next_value();
            for x in [l, r] {
                *x = if x.is_finite() { *x * gain } else { 0.0 };
            }
        }
        self.meter.publish(self.gain.current());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bypass, alloc_guard::assert_no_alloc};

    #[test]
    fn r_dsp_04_neutral_bypass_and_key_round_trip() {
        let mut p = Bypass::new(create());
        assert_eq!(p.params(), params());
        assert_eq!(p.latency_samples(), 0);
        assert!(params()[TRIM].check().is_ok());
        let block = ParamBlock::from_descs(params());
        let mut l = [0.125, -0.75];
        let mut r = [-1.0, 0.5];
        let dry = (l, r);
        p.process(&mut l, &mut r, 2, &block);
        assert_eq!((l, r), dry);
        block.set(TRIM, -18.0);
        let values = block.to_values(params());
        assert_eq!(values.get("trim_db"), Some(-18.0));
        let restored = ParamBlock::from_values(params(), &values);
        p.set_enabled(false);
        assert_no_alloc(|| p.process(&mut l, &mut r, 2, &restored));
        assert_eq!((l, r), dry);
        p.set_enabled(true);
        p.reset();
        p.process(&mut l, &mut r, 2, &restored);
        assert!((r[0] + 0.12589254).abs() < 1e-6);
    }

    #[test]
    fn r_dsp_05_meter_follows_applied_gain_not_target() {
        let (mut p, meter) = create_with_meter();
        let block = ParamBlock::from_descs(params());
        p.set_sample_rate(48_000, 480);
        p.process(&mut [1.0], &mut [1.0], 1, &block);
        block.set(TRIM, -20.0);
        for expected in [0.55, 0.1] {
            let mut l = [1.0; 481];
            let mut r = [-0.5; 481];
            assert_no_alloc(|| p.process(&mut l, &mut r, 480, &block));
            assert!((meter.load() - expected).abs() < 1e-6);
            assert_eq!(meter.load(), l[479]);
            assert_eq!(r[479], -0.5 * meter.load());
            assert_eq!((l[480], r[480]), (1.0, -0.5));
        }
        assert_no_alloc(|| p.reset());
        assert_eq!(meter.load(), 1.0);
    }

    #[test]
    fn r_rt_01_r_eng_06_partition_independent_ramps() {
        let (mut p, meter) = create_with_meter();
        p.set_sample_rate(44_100, 4096);
        let mut render = |size| {
            let block = ParamBlock::from_descs(params());
            let mut l = [1.0; 4096];
            let mut r = [-1.0; 4096];
            assert_no_alloc(|| {
                p.reset();
                p.process(&mut [1.0], &mut [-1.0], 1, &block);
                block.set(TRIM, -12.0);
                for (a, b) in l.chunks_mut(size).zip(r.chunks_mut(size)) {
                    p.process(a, b, a.len(), &block);
                }
            });
            assert_eq!(meter.load(), l[4095]);
            (l, r)
        };
        let expected = render(4096);
        for size in [64, 256, 480, 512, 4096] {
            assert_eq!(render(size), expected);
        }
    }
}
