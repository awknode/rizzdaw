//! Bit-depth and sample-rate crusher (X3).
//!
//! Bits 1–24 are fractional: integer depths use a signed mid-tread quantizer
//! with `2^b` levels, and fractional depths blend the two adjacent depths.
//! Levels span `-1` through `1 - 2^(1-b)`; the clamp is intentionally
//! asymmetric (signed PCM style), so one bit maps only to -1 and 0 (a DC
//! bias toward zero). Rate reduction is a fractional sample-and-hold
//! accumulator over 400 Hz–96 kHz. Jitter (0–100%) scales each hold interval
//! by `1 + jitter·u` with a seeded SplitMix64 stream, so a track seed repeats
//! exactly. The optional anti-alias pre-filter is a one-pole low-pass at
//! 0.45 times the reduced rate.

use crate::template_effect::{Meter, MeterWriter};
use crate::util::{BOOL_CHOICES, DEFAULT_SAMPLE_RATE, read_param};
use crate::{LogSmoother, Smoother};
use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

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

fn normalize_zero(x: f64) -> f64 {
    if x == 0.0 { 0.0 } else { x }
}

fn quantize_int(x: f64, bits: u32) -> f64 {
    let half = f64::from(1u32 << (bits - 1));
    normalize_zero(((x * half).round().clamp(-half, half - 1.0)) / half)
}

fn quantize(x: f64, bits: f64) -> f64 {
    let lo = bits.clamp(1.0, 24.0).floor() as u32;
    let frac = (bits - f64::from(lo)).clamp(0.0, 1.0);
    let a = quantize_int(x, lo);
    if frac == 0.0 || lo >= 24 {
        return a;
    }
    let b = quantize_int(x, lo + 1);
    normalize_zero(a + (b - a) * frac)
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
    fresh: Option<Arc<AtomicBool>>,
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
            fresh: None,
        };
        effect.set_sample_rate(DEFAULT_SAMPLE_RATE, 0);
        effect
    }

    /// Selects the deterministic per-track jitter seed. Reseeds the stream
    /// without clearing the hold phase or filter memory; call [`Self::reset`]
    /// explicitly for a restart.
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

/// Same track seed law as the native engine factory, with a wet-mix reader.
pub fn create_observed(
    owner: Option<rizz_core::TrackId>,
    fresh: Arc<AtomicBool>,
) -> (Box<dyn Processor>, Meter) {
    let seed = owner.map_or(0, |id| {
        id.as_uuid()
            .as_bytes()
            .iter()
            .fold(0xcbf29ce484222325_u64, |h, &byte| {
                (h ^ u64::from(byte)).wrapping_mul(0x100000001b3)
            })
            .max(1)
    });
    let mut effect = Crush::new(seed);
    effect.fresh = Some(fresh);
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
        if let Some(fresh) = &self.fresh {
            fresh.store(false, Ordering::Release);
        }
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
            let blend = |dry: f64, wet: f64| {
                if mix >= 1.0 {
                    wet
                } else if mix <= 0.0 {
                    dry
                } else {
                    dry * (1.0 - mix) + wet * mix
                }
            };
            let out = [blend(dry_l, wet[0]), blend(dry_r, wet[1])];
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
        if let Some(fresh) = &self.fresh {
            fresh.store(true, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bypass, alloc_guard::assert_no_alloc};
    use std::collections::BTreeSet;
    use std::f64::consts::TAU;

    fn settings(values: [f32; 5]) -> ParamBlock {
        let block = ParamBlock::from_descs(params());
        for (i, value) in values.into_iter().enumerate() {
            block.set(i, value);
        }
        block
    }

    fn bits(data: &[f32]) -> Vec<u32> {
        data.iter().map(|x| x.to_bits()).collect()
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

    fn tone_amplitude(values: [f32; 5], input_hz: f64, measure_hz: f64) -> f64 {
        let mut p = create();
        p.set_sample_rate(48_000, 48_000);
        let block = settings(values);
        let n = 48_000;
        let mut l: Vec<f32> = (0..n)
            .map(|i| (TAU * input_hz * i as f64 / 48_000.0).sin() as f32)
            .collect();
        let mut r = l.clone();
        assert_no_alloc(|| p.reset());
        for (a, b) in l.chunks_mut(4096).zip(r.chunks_mut(4096)) {
            let frames = a.len();
            assert_no_alloc(|| p.process(a, b, frames, &block));
        }
        let data = &l[4800..28_800];
        let (mut re, mut im) = (0.0, 0.0);
        for (i, &x) in data.iter().enumerate() {
            let (s, c) = (TAU * measure_hz * i as f64 / 48_000.0).sin_cos();
            re += f64::from(x) * c;
            im += f64::from(x) * s;
        }
        2.0 * re.hypot(im) / data.len() as f64
    }

    #[test]
    fn r_dsp_x3_descriptors_bypass_and_key_round_trip() {
        for d in params() {
            assert_eq!(d.check(), Ok(()));
        }
        let keys: Vec<_> = params().iter().map(|d| d.key).collect();
        assert_eq!(keys, ["bits", "rate_hz", "jitter", "anti_alias", "mix"]);
        let active = settings([4.0, 6_000.0, 0.0, 0.0, 100.0]);
        let input_l: Vec<f32> = (0..32).map(|i| (i as f32 * 0.13).sin() + 0.25).collect();
        let input_r: Vec<f32> = input_l.iter().map(|x| -*x).collect();
        let mut p = Bypass::new(create_with_seed(3));
        assert_eq!(p.params(), params());
        assert_eq!(p.latency_samples(), 0);
        p.set_sample_rate(48_000, 64);
        let mut reference_l = input_l.clone();
        let mut reference_r = input_r.clone();
        assert_no_alloc(|| p.reset());
        p.process(&mut reference_l, &mut reference_r, 32, &active);
        assert!(!bits(&reference_l).eq(&bits(&input_l)));
        let mut l = input_l.clone();
        let mut r = input_r.clone();
        p.reset();
        p.process(&mut l, &mut r, 32, &active);
        assert_eq!(bits(&l), bits(&reference_l));
        assert_eq!(bits(&r), bits(&reference_r));
        p.set_enabled(false);
        let mut l = input_l.clone();
        let mut r = input_r.clone();
        assert_no_alloc(|| p.process(&mut l, &mut r, 32, &active));
        assert_eq!(bits(&l), bits(&input_l));
        assert_eq!(bits(&r), bits(&input_r));
        p.set_enabled(true);
        p.reset();
        l = input_l.clone();
        r = input_r.clone();
        p.process(&mut l, &mut r, 32, &active);
        assert_eq!(bits(&l), bits(&reference_l));
        let neutral = settings([24.0, 96_000.0, 0.0, 0.0, 0.0]);
        let values = neutral.to_values(params());
        let restored = ParamBlock::from_values(params(), &values);
        assert_eq!(restored.to_values(params()), values);
        let mut l = [0.125, -0.75];
        let mut r = [-1.0, 0.5];
        p.reset();
        p.process(&mut l, &mut r, 2, &restored);
        assert_eq!((l, r), ([0.125, -0.75], [-1.0, 0.5]));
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
    fn r_dsp_x3_transfer_endpoints_and_one_bit_bias() {
        // Independent arithmetic: 0.3 rounds to 38/128 at 8 bits and
        // 77/256 at 9 bits, so half-way is (76 + 77) / 512 = 153/512.
        assert_eq!(quantize(0.3, 8.5), 153.0 / 512.0);
        assert_eq!(quantize(0.3, 8.0), 38.0 / 128.0);
        assert_eq!(quantize(-0.3, 8.0), -38.0 / 128.0);
        assert_eq!(quantize(1.0, 8.0), 127.0 / 128.0);
        assert_eq!(quantize(-1.0, 8.0), -1.0);
        // One bit is signed mid-tread: {-1, 0}, biased toward zero.
        for i in 0..=256 {
            let x = i as f64 / 128.0 - 1.0;
            let y = quantize(x, 1.0);
            assert!(y == -1.0 || y == 0.0);
        }
        assert_eq!(quantize(-0.5, 1.0), -1.0);
        assert_eq!(quantize(0.5, 1.0), 0.0);
        assert_eq!(quantize(1.0, 1.0), 0.0);
    }

    #[test]
    fn r_dsp_x3_fractional_bits_blend_adjacent_quantizers() {
        let x: f32 = 0.3;
        let q8 = 38.0 / 128.0;
        let q9 = 77.0 / 256.0;
        let expected = 153.0 / 512.0;
        assert_eq!(0.5 * (q8 + q9), expected);
        let mut p = create();
        p.set_sample_rate(48_000, 0);
        let block = settings([8.5, 96_000.0, 0.0, 0.0, 100.0]);
        let mut l = [x];
        let mut r = [x];
        p.process(&mut l, &mut r, 1, &block);
        assert!((f64::from(l[0]) - expected).abs() < 1e-6);
        // Live depth change: 8 -> 8.5 ramps over 20 ms = 960 samples.
        let mut p = create();
        p.set_sample_rate(48_000, 0);
        let block = settings([8.0, 96_000.0, 0.0, 0.0, 100.0]);
        let mut l = [x; 2];
        let mut r = [x; 2];
        p.process(&mut l, &mut r, 2, &block);
        block.set(BITS, 8.5);
        let mut l = vec![x; 960];
        let mut r = vec![x; 960];
        p.process(&mut l, &mut r, 960, &block);
        let first = q8 + (q9 - q8) * (0.5 / 960.0);
        assert!((f64::from(l[0]) - first).abs() < 1e-6);
        assert!((f64::from(r[0]) - first).abs() < 1e-6);
        assert!((f64::from(l[959]) - expected).abs() < 1e-6);
        assert!(l[0] < l[959]);
    }

    #[test]
    fn r_dsp_x3_rate_reduction_holds_for_computed_count() {
        let mut p = create();
        p.set_sample_rate(48_000, 0);
        let block = settings([24.0, 6_000.0, 0.0, 0.0, 100.0]);
        let n = 64;
        let mut l: Vec<f32> = (0..n).map(|i| i as f32 * 0.001).collect();
        let mut r: Vec<f32> = (0..n).map(|i| -(i as f32) * 0.002).collect();
        p.process(&mut l, &mut r, n, &block);
        let count = 48_000 / 6_000;
        for k in 0..n / count {
            let start = k * count;
            for i in start..start + count {
                assert_eq!(l[i], l[start]);
                assert_eq!(r[i], r[start]);
            }
            if k > 0 {
                assert_ne!(l[start], l[start - count]);
                assert_ne!(r[start], r[start - count]);
            }
        }
    }

    #[test]
    fn r_dsp_x3_jitter_is_repeatable_and_partition_independent() {
        let values = [9.25, 7_000.0, 75.0, 1.0, 60.0];
        let reference = render(0xDEAD_BEEF, 4096, values);
        let again = render(0xDEAD_BEEF, 4096, values);
        assert_eq!(bits(&reference.0), bits(&again.0));
        assert_eq!(bits(&reference.1), bits(&again.1));
        for size in [64, 256, 480, 512] {
            let (l, r) = render(0xDEAD_BEEF, size, values);
            assert_eq!(bits(&l), bits(&reference.0), "left block size {size}");
            assert_eq!(bits(&r), bits(&reference.1), "right block size {size}");
        }
        let other = render(1, 4096, values);
        assert!(bits(&other.0) != bits(&reference.0) || bits(&other.1) != bits(&reference.1));
        let flat = [9.25, 7_000.0, 0.0, 1.0, 60.0];
        let flat_a = render(1, 4096, flat);
        let flat_b = render(2, 4096, flat);
        assert_eq!(bits(&flat_a.0), bits(&flat_b.0));
        assert_eq!(bits(&flat_a.1), bits(&flat_b.1));
    }

    fn render_timed(chunk: usize) -> (Vec<f32>, Vec<f32>) {
        let mut p = create_with_seed(0xA5A5_1234);
        p.set_sample_rate(48_000, 4096);
        let n = 4096;
        let mut l: Vec<f32> = (0..n)
            .map(|i| (i as f32 * 0.019).sin() + 0.25 * (i as f32 * 0.37).cos())
            .collect();
        let mut r: Vec<f32> = (0..n)
            .map(|i| (i as f32 * 0.013).cos() - 0.2 * (i as f32 * 0.29).sin())
            .collect();
        let block = ParamBlock::from_descs(params());
        let timeline: [(usize, [f32; 5]); 5] = [
            (0, [12.0, 48_000.0, 0.0, 0.0, 100.0]),
            (512, [8.5, 7_000.0, 30.0, 1.0, 70.0]),
            (1536, [5.25, 1_000.0, 100.0, 1.0, 100.0]),
            (2304, [24.0, 96_000.0, 0.0, 0.0, 50.0]),
            (3000, [7.0, 3_000.0, 50.0, 0.0, 80.0]),
        ];
        assert_no_alloc(|| p.reset());
        for (idx, &(start, values)) in timeline.iter().enumerate() {
            let end = timeline.get(idx + 1).map_or(n, |x| x.0);
            for (j, value) in values.into_iter().enumerate() {
                block.set(j, value);
            }
            for (a, b) in l[start..end]
                .chunks_mut(chunk)
                .zip(r[start..end].chunks_mut(chunk))
            {
                let frames = a.len();
                assert_no_alloc(|| p.process(a, b, frames, &block));
            }
        }
        (l, r)
    }

    #[test]
    fn r_dsp_x3_bitwise_timed_replay_and_channel_isolation() {
        let reference = render_timed(4096);
        let replay = render_timed(4096);
        assert_eq!(bits(&reference.0), bits(&replay.0));
        assert_eq!(bits(&reference.1), bits(&replay.1));
        for size in [64, 256, 480, 512] {
            let (l, r) = render_timed(size);
            assert_eq!(bits(&l), bits(&reference.0), "left block size {size}");
            assert_eq!(bits(&r), bits(&reference.1), "right block size {size}");
        }
        let block = settings([24.0, 6_000.0, 50.0, 1.0, 100.0]);
        for right_impulse in [false, true] {
            let mut p = create_with_seed(9);
            p.set_sample_rate(48_000, 256);
            assert_no_alloc(|| p.reset());
            let mut l = vec![0.0f32; 256];
            let mut r = vec![0.0f32; 256];
            if right_impulse {
                r[11] = -0.75;
            } else {
                l[7] = 1.0;
            }
            assert_no_alloc(|| p.process(&mut l, &mut r, 256, &block));
            let (driven, silent) = if right_impulse { (&r, &l) } else { (&l, &r) };
            assert!(driven.iter().any(|x| *x != 0.0));
            assert!(silent.iter().all(|x| x.to_bits() == 0));
        }
    }

    #[test]
    fn r_dsp_x3_anti_alias_fold_and_passband_measurement() {
        let off = [24.0, 6_000.0, 0.0, 0.0, 100.0];
        let on = [24.0, 6_000.0, 0.0, 1.0, 100.0];
        let pole = (-TAU * 2700.0 / 48_000.0).exp();
        let gain_db = |hz: f64| {
            let w = TAU * hz / 48_000.0;
            let mag = (1.0 - pole) / (1.0 + pole * pole - 2.0 * pole * w.cos()).sqrt();
            20.0 * mag.log10()
        };
        let fold_off = tone_amplitude(off, 11_000.0, 1_000.0);
        let fold_on = tone_amplitude(on, 11_000.0, 1_000.0);
        assert!(fold_off > 0.5 && fold_on > 0.0);
        let fold_db = 20.0 * (fold_on / fold_off).log10();
        assert!(
            (fold_db - gain_db(11_000.0)).abs() < 0.25,
            "fold {fold_db} dB vs analytical {} dB",
            gain_db(11_000.0)
        );
        let pass_off = tone_amplitude(off, 500.0, 500.0);
        let pass_on = tone_amplitude(on, 500.0, 500.0);
        assert!(pass_off > 0.8);
        let pass_db = 20.0 * (pass_on / pass_off).log10();
        assert!(
            (pass_db - gain_db(500.0)).abs() < 0.15,
            "passband {pass_db} dB vs analytical {} dB",
            gain_db(500.0)
        );
    }

    #[test]
    fn r_dsp_x3_reset_replays_wet_and_live_meter() {
        let values = [5.5, 7_000.0, 80.0, 1.0, 65.0];
        let (mut p, meter) = create_with_meter_and_seed(0x1234);
        p.set_sample_rate(48_000, 1024);
        let block = settings(values);
        let n = 1024;
        let input_l: Vec<f32> = (0..n).map(|i| (i as f32 * 0.021).sin() + 0.1).collect();
        let input_r: Vec<f32> = (0..n).map(|i| (i as f32 * 0.015).cos() - 0.2).collect();
        let mut l1 = input_l.clone();
        let mut r1 = input_r.clone();
        assert_no_alloc(|| p.reset());
        assert_no_alloc(|| p.process(&mut l1, &mut r1, n, &block));
        assert!((meter.load() - 0.65).abs() < 1e-6);
        // Prime phase, filter, RNG progress and ramps with different state.
        let other = settings([10.0, 1_000.0, 100.0, 0.0, 100.0]);
        let mut l = vec![-0.9; 257];
        let mut r = vec![0.8; 257];
        assert_no_alloc(|| p.process(&mut l, &mut r, 257, &other));
        let mut l2 = input_l;
        let mut r2 = input_r;
        assert_no_alloc(|| p.reset());
        assert_eq!(meter.load(), 1.0);
        assert_no_alloc(|| p.process(&mut l2, &mut r2, n, &block));
        assert_eq!(bits(&l1), bits(&l2));
        assert_eq!(bits(&r1), bits(&r2));
        assert!((meter.load() - 0.65).abs() < 1e-6);
        block.set(MIX, 50.0);
        let mut l = [0.25; 2];
        let mut r = [0.25; 2];
        p.reset();
        p.process(&mut l, &mut r, 2, &block);
        assert!((meter.load() - 0.5).abs() < 1e-6);
        block.set(MIX, 0.0);
        let mut l = vec![0.25; 960];
        let mut r = vec![0.25; 960];
        p.process(&mut l, &mut r, 960, &block);
        assert!(meter.load() < 1e-6);
        assert_no_alloc(|| p.reset());
        assert_eq!(meter.load(), 1.0);
    }

    #[test]
    fn r_dsp_x3_full_wet_holds_extreme_inputs_and_guards() {
        let mut p = create_with_seed(7);
        p.set_sample_rate(48_000, 0);
        let block = settings([8.0, 6_000.0, 0.0, 0.0, 100.0]);
        let mut l = [0.5, 1e30, -1e30, f32::INFINITY, 0.5, 0.5, 0.5, 0.5];
        let mut r = [-0.5, -1e30, 1e30, f32::NAN, -0.5, -0.5, -0.5, -0.5];
        assert_no_alloc(|| p.reset());
        assert_no_alloc(|| p.process(&mut l, &mut r, 8, &block));
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
        for x in &l[..8] {
            assert!(x.abs() <= 1.0 && *x == 0.5);
        }
        for x in &r[..8] {
            assert!(x.abs() <= 1.0 && *x == -0.5);
        }
        assert_no_alloc(|| p.reset());
        let fast = settings([8.0, 96_000.0, 0.0, 0.0, 100.0]);
        let mut l = [1e30, -1e30, 1e30, -1e30];
        let mut r = [-1e30, 1e30, -1e30, 1e30];
        assert_no_alloc(|| p.process(&mut l, &mut r, 4, &fast));
        for (i, x) in l.iter().enumerate() {
            let expected = if i % 2 == 0 { 127.0 / 128.0 } else { -1.0 };
            assert_eq!(*x, expected);
        }
        for (i, x) in r.iter().enumerate() {
            let expected = if i % 2 == 0 { -1.0 } else { 127.0 / 128.0 };
            assert_eq!(*x, expected);
        }
        let (mut p, meter) = create_with_meter_and_seed(7);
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
        assert_no_alloc(|| p.process(&mut [0.0; 2], &mut [0.0; 2], 8, &block));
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
