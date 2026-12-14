//! Bit-depth and sample-rate crusher (X3).
//!
//! Bits 1–24 are fractional: integer depths use a signed mid-tread quantizer
//! with `2^b` levels, and fractional depths blend the two adjacent depths.
//! Rate reduction is a fractional sample-and-hold accumulator over
//! 400 Hz–96 kHz. Jitter (0–100%) scales each hold interval by
//! `1 + jitter·u` with a seeded SplitMix64 stream, so a track seed repeats
//! exactly. The optional anti-alias pre-filter is a one-pole low-pass at
//! 0.45 times the reduced rate.

use crate::template_effect::{Meter, MeterWriter};
use crate::util::{BOOL_CHOICES, DEFAULT_SAMPLE_RATE, read_param};
use crate::{LogSmoother, Smoother};
use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};

const BITS: usize = 0;
const RATE: usize = 1;
const JITTER: usize = 2;
const ANTI_ALIAS: usize = 3;
const MIX: usize = 4;

static PARAMS: [ParamDesc; 5] = [
    ParamDesc {
        key: "bits",
        name: "Bits",
        unit: ParamUnit::None,
        min: 1.0,
        max: 24.0,
        default: 12.0,
        scale: ParamScale::Linear,
        smoothing_ms: 20.0,
        choices: &[],
    },
    ParamDesc {
        key: "rate_hz",
        name: "Rate",
        unit: ParamUnit::Hz,
        min: 400.0,
        max: 96_000.0,
        default: 48_000.0,
        scale: ParamScale::Log,
        smoothing_ms: 30.0,
        choices: &[],
    },
    ParamDesc {
        key: "jitter",
        name: "Jitter",
        unit: ParamUnit::Percent,
        min: 0.0,
        max: 100.0,
        default: 0.0,
        scale: ParamScale::Linear,
        smoothing_ms: 20.0,
        choices: &[],
    },
    ParamDesc {
        key: "anti_alias",
        name: "Anti-Alias",
        unit: ParamUnit::None,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        scale: ParamScale::Linear,
        smoothing_ms: 0.0,
        choices: BOOL_CHOICES,
    },
    ParamDesc {
        key: "mix",
        name: "Mix",
        unit: ParamUnit::Percent,
        min: 0.0,
        max: 100.0,
        default: 100.0,
        scale: ParamScale::Linear,
        smoothing_ms: 20.0,
        choices: &[],
    },
];

/// Stable parameters for Crush.
#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

fn quantize_int(x: f64, bits: u32) -> f64 {
    let half = f64::from(1u32 << (bits - 1));
    ((x * half).round().clamp(-half, half - 1.0)) / half
}

fn quantize(x: f64, bits: f64) -> f64 {
    let lo = bits.clamp(1.0, 24.0).floor() as u32;
    let frac = (bits - f64::from(lo)).clamp(0.0, 1.0);
    let a = quantize_int(x, lo);
    if frac == 0.0 || lo >= 24 {
        return a;
    }
    let b = quantize_int(x, lo + 1);
    a + (b - a) * frac
}

#[derive(Clone, Copy)]
struct Rng(u64);

impl Rng {
    fn next_signed(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        let unit = (z >> 11) as f64 / (1u64 << 53) as f64;
        unit * 2.0 - 1.0
    }
}

/// Stereo crusher. The seed selects a deterministic jitter stream per track.
pub struct Crush {
    sample_rate: u32,
    seed: u64,
    rng: Rng,
    to_next: f64,
    held: [f64; 2],
    filter: [f64; 2],
    bits: Smoother,
    rate: LogSmoother,
    rate_target: f32,
    jitter: Smoother,
    mix: Smoother,
    meter: MeterWriter,
}

impl Crush {
    /// Creates a crusher for `seed` at the default sample rate.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        let mut effect = Self {
            sample_rate: DEFAULT_SAMPLE_RATE,
            seed,
            rng: Rng(seed),
            to_next: 0.0,
            held: [0.0; 2],
            filter: [0.0; 2],
            bits: Smoother::new(PARAMS[BITS].default, 0),
            rate: LogSmoother::new(PARAMS[RATE].default, 0),
            rate_target: PARAMS[RATE].default,
            jitter: Smoother::new(PARAMS[JITTER].default, 0),
            mix: Smoother::new(1.0, 0),
            meter: MeterWriter::new(1.0),
        };
        effect.set_sample_rate(DEFAULT_SAMPLE_RATE, 0);
        effect
    }

    /// Selects the deterministic per-track jitter seed.
    pub fn set_seed(&mut self, seed: u64) {
        self.seed = seed;
        self.rng = Rng(seed);
    }
}

/// Descriptor-driven factory with the default seed (0).
#[must_use]
pub fn create() -> Box<dyn Processor> {
    create_with_seed(0)
}

/// Descriptor-driven factory seeded for a specific track.
#[must_use]
pub fn create_with_seed(seed: u64) -> Box<dyn Processor> {
    Box::new(Crush::new(seed))
}

/// Factory returning the read-only wet-mix meter (unity on reset).
#[must_use]
pub fn create_with_meter() -> (Box<dyn Processor>, Meter) {
    create_with_meter_and_seed(0)
}

/// Seeded factory returning the read-only wet-mix meter (unity on reset).
#[must_use]
pub fn create_with_meter_and_seed(seed: u64) -> (Box<dyn Processor>, Meter) {
    let effect = Crush::new(seed);
    let reader = effect.meter.reader();
    (Box::new(effect), reader)
}

impl Processor for Crush {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }

    fn set_sample_rate(&mut self, sample_rate: u32, _max_block: usize) {
        self.sample_rate = sample_rate.max(1);
        self.bits
            .set_ramp_ms(PARAMS[BITS].smoothing_ms, self.sample_rate);
        self.rate
            .set_ramp_ms(PARAMS[RATE].smoothing_ms, self.sample_rate);
        self.jitter
            .set_ramp_ms(PARAMS[JITTER].smoothing_ms, self.sample_rate);
        self.mix
            .set_ramp_ms(PARAMS[MIX].smoothing_ms, self.sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        self.rng = Rng(self.seed);
        self.to_next = 0.0;
        self.held = [0.0; 2];
        self.filter = [0.0; 2];
        self.bits.reset();
        self.rate.reset();
        self.rate_target = PARAMS[RATE].default;
        self.jitter.reset();
        self.mix.reset();
        self.meter.publish(1.0);
    }

    fn latency_samples(&self) -> u32 {
        0
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, block: &ParamBlock) {
        let frames = frames.min(left.len()).min(right.len());
        if frames == 0 {
            return;
        }
        self.bits.set_target(read_param(block, params(), BITS));
        self.rate_target = read_param(block, params(), RATE);
        self.rate.set_target(self.rate_target);
        self.jitter.set_target(read_param(block, params(), JITTER));
        self.mix.set_target(read_param(block, params(), MIX));
        let anti_alias = read_param(block, params(), ANTI_ALIAS) >= 0.5;
        let sr = f64::from(self.sample_rate);

        for (l, r) in left[..frames].iter_mut().zip(right[..frames].iter_mut()) {
            let bits = f64::from(self.bits.next_value());
            let smoothed_rate = self.rate.next_value();
            let rate = f64::from(if self.rate.is_active() {
                smoothed_rate
            } else {
                self.rate_target
            });
            let jitter = f64::from(self.jitter.next_value()) / 100.0;
            let mix = f64::from(self.mix.next_value()) / 100.0;

            let dry_l = if l.is_finite() { f64::from(*l) } else { 0.0 };
            let dry_r = if r.is_finite() { f64::from(*r) } else { 0.0 };
            let cutoff = (rate * 0.45).min(sr * 0.45);
            let alpha = (1.0 - (-std::f64::consts::TAU * cutoff / sr).exp()).clamp(0.0, 1.0);
            self.filter[0] += alpha * (dry_l - self.filter[0]);
            self.filter[1] += alpha * (dry_r - self.filter[1]);
            let source = if anti_alias {
                self.filter
            } else {
                [dry_l, dry_r]
            };

            if self.to_next <= 0.0 {
                self.held = source;
                let nominal = (sr / rate.max(1.0)).max(1.0);
                let random = self.rng.next_signed();
                let interval = (nominal * (1.0 + jitter * random)).max(1.0);
                self.to_next += interval;
            }
            self.to_next -= 1.0;

            let wet = [quantize(self.held[0], bits), quantize(self.held[1], bits)];
            let out = [
                dry_l + (wet[0] - dry_l) * mix,
                dry_r + (wet[1] - dry_r) * mix,
            ];
            *l = if out[0].is_finite() {
                out[0] as f32
            } else {
                0.0
            };
            *r = if out[1].is_finite() {
                out[1] as f32
            } else {
                0.0
            };
        }
        self.meter.publish(self.mix.current() / 100.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bypass, alloc_guard::assert_no_alloc};
    use std::collections::BTreeSet;

    fn settings(values: [f32; 5]) -> ParamBlock {
        let block = ParamBlock::from_descs(params());
        for (i, value) in values.into_iter().enumerate() {
            block.set(i, value);
        }
        block
    }

    fn render(seed: u64, chunk: usize, values: [f32; 5]) -> (Vec<f32>, Vec<f32>) {
        let mut p = create_with_seed(seed);
        p.set_sample_rate(48_000, 4096);
        let block = settings(values);
        let n = 4096;
        let mut l: Vec<f32> = (0..n)
            .map(|i| (i as f32 * 0.017).sin() + 0.3 * (i as f32 * 0.31).cos())
            .collect();
        let mut r: Vec<f32> = (0..n)
            .map(|i| (i as f32 * 0.011).cos() - 0.2 * (i as f32 * 0.23).sin())
            .collect();
        assert_no_alloc(|| p.reset());
        for (a, b) in l.chunks_mut(chunk).zip(r.chunks_mut(chunk)) {
            let frames = a.len();
            assert_no_alloc(|| p.process(a, b, frames, &block));
        }
        (l, r)
    }

    #[test]
    fn r_dsp_x3_descriptors_bypass_and_key_round_trip() {
        for d in params() {
            assert_eq!(d.check(), Ok(()));
        }
        let keys: Vec<_> = params().iter().map(|d| d.key).collect();
        assert_eq!(keys, ["bits", "rate_hz", "jitter", "anti_alias", "mix"]);
        let mut p = Bypass::new(create());
        assert_eq!(p.params(), params());
        assert_eq!(p.latency_samples(), 0);
        let block = settings([24.0, 96_000.0, 0.0, 0.0, 0.0]);
        let values = block.to_values(params());
        let restored = ParamBlock::from_values(params(), &values);
        let mut l = [0.125, -0.75];
        let mut r = [-1.0, 0.5];
        let dry = (l, r);
        p.process(&mut l, &mut r, 2, &restored);
        assert_eq!((l, r), dry);
        p.set_enabled(false);
        assert_no_alloc(|| p.process(&mut l, &mut r, 2, &block));
        assert_eq!((l, r), dry);
    }

    #[test]
    fn r_dsp_x3_eight_bit_has_256_positive_and_negative_levels() {
        let mut p = create();
        p.set_sample_rate(48_000, 0);
        let block = settings([8.0, 96_000.0, 0.0, 0.0, 100.0]);
        let n = 4096;
        let mut l: Vec<f32> = (0..n)
            .map(|i| i as f32 / (n - 1) as f32 * 2.0 - 1.0)
            .collect();
        let mut r = l.clone();
        p.process(&mut l, &mut r, n, &block);
        let levels: BTreeSet<u32> = l.iter().map(|x| x.to_bits()).collect();
        assert_eq!(levels.len(), 256);
        let min = l.iter().copied().fold(f32::INFINITY, f32::min);
        let max = l.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert_eq!(min, -1.0);
        assert_eq!(max, 127.0 / 128.0);
        let negative: BTreeSet<u32> = l
            .iter()
            .filter(|x| **x < 0.0)
            .map(|x| x.to_bits())
            .collect();
        let nonnegative: BTreeSet<u32> = l
            .iter()
            .filter(|x| **x >= 0.0)
            .map(|x| x.to_bits())
            .collect();
        assert_eq!(negative.len(), 128);
        assert_eq!(nonnegative.len(), 128);
    }

    #[test]
    fn r_dsp_x3_fractional_bits_blend_adjacent_quantizers() {
        let x: f32 = 0.3;
        let expected = 0.5 * (quantize_int(f64::from(x), 8) + quantize_int(f64::from(x), 9));
        assert!((quantize(f64::from(x), 8.5) - expected).abs() < 1e-12);
        let mut p = create();
        p.set_sample_rate(48_000, 0);
        let block = settings([8.5, 96_000.0, 0.0, 0.0, 100.0]);
        let mut l = [x];
        let mut r = [x];
        p.process(&mut l, &mut r, 1, &block);
        assert!((f64::from(l[0]) - expected).abs() < 1e-6);
    }

    #[test]
    fn r_dsp_x3_rate_reduction_holds_for_computed_count() {
        let mut p = create();
        p.set_sample_rate(48_000, 0);
        let block = settings([24.0, 6_000.0, 0.0, 0.0, 100.0]);
        let n = 64;
        let mut l: Vec<f32> = (0..n).map(|i| i as f32 * 0.001).collect();
        let mut r = l.clone();
        p.process(&mut l, &mut r, n, &block);
        let count = 48_000 / 6_000;
        for k in 0..4 {
            let start = k * count;
            for i in start..start + count {
                assert_eq!(l[i], l[start]);
            }
            if k > 0 {
                assert_ne!(l[start], l[start - count]);
            }
        }
    }

    #[test]
    fn r_dsp_x3_jitter_is_repeatable_and_partition_independent() {
        let values = [9.25, 7_000.0, 75.0, 1.0, 60.0];
        let reference = render(0xDEAD_BEEF, 4096, values);
        assert_eq!(render(0xDEAD_BEEF, 4096, values), reference);
        for size in [64, 256, 480, 512] {
            let (l, r) = render(0xDEAD_BEEF, size, values);
            assert_eq!(l, reference.0, "left block size {size}");
            assert_eq!(r, reference.1, "right block size {size}");
        }
        assert_ne!(render(1, 4096, values), reference);
        let flat = [9.25, 7_000.0, 0.0, 1.0, 60.0];
        assert_eq!(render(1, 4096, flat), render(2, 4096, flat));
    }

    #[test]
    fn r_dsp_x3_guard_extremes_and_meter() {
        let (mut p, meter) = create_with_meter_and_seed(7);
        assert_eq!(p.params(), params());
        assert_eq!(p.latency_samples(), 0);
        p.set_sample_rate(0, 0);
        let block = settings([1.0, 400.0, 100.0, 1.0, 100.0]);
        let mut l = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e30, -1e30, 0.5];
        let mut r = [f32::NAN, -1e30, 1e30, f32::INFINITY, 0.25, f32::NAN];
        assert_no_alloc(|| p.reset());
        assert_eq!(meter.load(), 1.0);
        assert_no_alloc(|| p.process(&mut l, &mut r, 6, &block));
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
        assert_eq!(meter.load(), 1.0);
        assert_no_alloc(|| p.process(&mut [0.0; 2], &mut [0.0; 2], 0, &block));
        assert_no_alloc(|| p.reset());
        block.set(MIX, 0.0);
        let mut l = [0.75, -0.25];
        let mut r = [-0.5, 0.125];
        p.process(&mut l, &mut r, 2, &block);
        assert_eq!(l, [0.75, -0.25]);
        assert_eq!(r, [-0.5, 0.125]);
        assert!(meter.load() < 0.01);
        assert_no_alloc(|| p.reset());
        assert_eq!(meter.load(), 1.0);
    }
}
