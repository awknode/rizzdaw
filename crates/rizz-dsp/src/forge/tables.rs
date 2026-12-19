use rustfft::{FftPlanner, num_complex::Complex};
use std::sync::Arc;

pub const CYCLE: usize = 2048;
pub const MAX_FRAMES: usize = 256;

pub trait TableBank: Send + Sync + Sized {
    /// Worker only. Reject empty, oversized or non-finite input.
    fn build(frames: &[[f32; CYCLE]]) -> Option<Arc<Self>>;
    fn sample(&self, phase: f64, pos: f32, cycles_per_sample: f64) -> f32;
}

const LEVELS: usize = CYCLE.ilog2() as usize;
const PULSE_BANDS: u8 = 4;
const PULSE_LEVELS: usize = 1 + (LEVELS - 1) * PULSE_BANDS as usize;
// Distinct cache tag for the irregular grid; not a bands-per-octave count.
const DENSE_PULSE: u8 = u8::MAX;
// Exact first 16 partial limits, then round(16 * 2^(i * 6/25)), i=1..25.
const LIMITS: [usize; PULSE_LEVELS] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 19, 22, 26, 31, 37, 43, 51, 61, 72, 84,
    100, 118, 139, 164, 194, 229, 271, 320, 377, 446, 526, 622, 734, 867, 1024,
];

// Limits are integers, so floor(h) selects the same interval as a binary
// search. Share this 1,025-byte index across all banks and oscillator lanes.
const DENSE_COUNTS: [u8; CYCLE / 2 + 1] = {
    let mut counts = [0; CYCLE / 2 + 1];
    let mut count = 0;
    let mut harmonic = 0;
    while harmonic < counts.len() {
        if count < LIMITS.len() && LIMITS[count] == harmonic {
            count += 1;
        }
        counts[harmonic] = count as u8;
        harmonic += 1;
    }
    counts
};

// Fade a new band in only *after* its highest partial becomes legal. The
// last fade ends one geometric interval above the final limit, including DC
// playback (zero rate). At the Nyquist endpoint retain the fundamental.
#[inline]
fn dense_coordinates(rate: f64) -> (u8, f32) {
    let h = 0.5 / rate.abs();
    let count = usize::from(DENSE_COUNTS[(h as usize).min(CYCLE / 2)]);
    if count < 2 {
        return (0, 0.);
    }
    let lo = LIMITS[count - 1] as f64;
    let hi = LIMITS.get(count).map_or(1209., |&k| k as f64);
    ((count - 2) as u8, ((h - lo) / (hi - lo)).min(1.) as f32)
}
// Bound the footprint of the faster representation per immutable bank. For
// larger morph sets keep the original four-tap representation instead.
const POLYNOMIAL_BUDGET: usize = 4 << 20;

enum Storage {
    Polynomials(Vec<[f32; 4]>),
    Samples(Vec<[f32; CYCLE]>),
}

pub struct Tables {
    storage: Storage,
    last_frame: f32,
    bands: u8,
    stride: usize,
}

/// One cached Nyquist-safe level pair per oscillator lane. Independent of
/// table identity and morph position; invalidate on any effective rate change.
#[derive(Clone, Copy, Default)]
pub(super) struct Mip {
    rate: f64,
    // Keep each lane's key and interpolation coordinates in 16 bytes.
    level: u8,
    mix: f32,
    // Zero means invalid. Banks with different level spacing must not
    // reuse the same coordinates, even at identical carrier frequencies.
    bands: u8,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Morph {
    base: usize,
    mix: f32,
}

// One coordinate per oscillator, shared by all its lanes. The default key
// (position +0, last frame 0, standard spacing) maps to base 0 and mix +0. No
// sample data or references survive a change of bank.
#[derive(Default)]
pub(super) struct MorphCache {
    key: [u32; 2],
    value: Morph,
}

impl MorphCache {
    #[inline]
    pub(super) fn resolve(&mut self, tables: &Tables, pos: f32) -> Morph {
        // Frame numbers are nonnegative, so the sign bit distinguishes
        // the two bank strides without enlarging the cache.
        let grid = u32::from(tables.stride == PULSE_LEVELS) << 31;
        let key = [pos.to_bits(), tables.last_frame.to_bits() | grid];
        if self.key != key {
            self.value = tables.morph(pos);
            self.key = key;
        }
        self.value
    }
}

// Periodic Catmull-Rom: four taps suppress resampling images at fractional
// phases, especially on the brightest low-note mips.
#[inline]
fn cubic(cycle: &[f32; CYCLE], i: usize, t: f32) -> f32 {
    let at = |offset| cycle[(i + offset) % CYCLE];
    let (a, b, c, d) = (at(CYCLE - 1), at(0), at(1), at(2));
    b + 0.5 * t * (c - a + t * (2. * a - 5. * b + 4. * c - d + t * (3. * (b - c) + d - a)))
}

#[test]
fn shared_coordinates_match_fractional_reference_at_wraps_and_frame_edges() {
    let frames: [[f32; CYCLE]; 4] =
        std::array::from_fn(|j| std::array::from_fn(|i| (i as f32 / 37. + j as f32).sin()));
    let bank = Tables::build(&frames).unwrap();
    let reference = Tables::prepare(&frames, 0).unwrap();
    let Storage::Samples(cycles) = &reference.storage else {
        unreachable!()
    };
    // 0.1 cycles/sample selects log2(5)-1, between levels one and two.
    let blend = 5_f64.log2().fract() as f32;
    crate::alloc_guard::assert_no_alloc(|| {
        for phase in [-1.25, -0., 0., 0.173, 1_f64.next_down(), 1., 1.125] {
            let x = phase.rem_euclid(1.) * CYCLE as f64;
            let frame_at = |i: usize| {
                let tap =
                    |level: usize| cubic(&cycles[i * LEVELS + level], x as usize, x.fract() as f32);
                tap(1) + blend * (tap(2) - tap(1))
            };
            for pos in [-0_f32, 0.1, 0.5, 1_f32.next_down(), 1.] {
                let frame = pos * 3.;
                let a = frame_at(frame as usize);
                let expected = if frame.fract() == 0. {
                    a
                } else {
                    a + frame.fract() * (frame_at(frame as usize + 1) - a)
                };
                assert_eq!(bank.sample(phase, pos, 0.1).to_bits(), expected.to_bits());
            }
        }
    });
}

#[test]
fn prepared_polynomials_match_four_taps_across_mips_and_stereo_transitions() {
    use super::{
        Seed,
        osc::{Osc, OscParams, Oscillator, Warp},
    };
    let frames: [[f32; CYCLE]; 3] =
        std::array::from_fn(|j| std::array::from_fn(|i| ((i * (j + 3)) % 127) as f32 / 63. - 1.));
    let prepared = Tables::build(&frames).unwrap();
    let raw = Tables::prepare(&frames, 0).unwrap();
    assert!(matches!(prepared.storage, Storage::Polynomials(_)));
    assert!(matches!(raw.storage, Storage::Samples(_)));
    let mut a = Osc::default();
    let mut b = Osc::default();
    let seed = Seed {
        note_tick: -13,
        key: 39,
    };
    let mut stereo = false;
    crate::alloc_guard::assert_no_alloc(|| {
        a.reset(seed);
        b.reset(seed);
        for i in 0..4096 {
            let step = [-0.25, 0.5, 0., -0., 0.0061, -0.0049, 0.00001][(i / 17) % 7];
            let p = OscParams {
                pos: (i % 257) as f32 / 256.,
                warp: [
                    Warp::None,
                    Warp::Bend,
                    Warp::Sync,
                    Warp::Mirror,
                    Warp::PulseWidth,
                ][(i / 31) % 5],
                amount: (i % 17) as f32 / 16.,
                unison: [1, 2, 7, 16][(i / 53) % 4],
                detune_cents: 16.,
                curve: 1.2,
                spread: 0.85,
                blend: 0.7,
                random: 0.65,
            };
            let expected = b.next(&raw, step, p);
            if i % 73 < 21 {
                a.advance_silent(&prepared, step, p);
            } else {
                let actual = a.next(&prepared, step, p);
                stereo |= actual[0] != actual[1];
                assert_eq!(actual.map(f32::to_bits), expected.map(f32::to_bits));
            }
        }
    });
    assert!(stereo);
}

#[test]
fn frame_limits_and_continuity() {
    assert!(Tables::build(&[]).is_none());
    assert!(Tables::build(&vec![[0.; CYCLE]; 257]).is_none());
    assert!(Tables::build(&[[f32::NAN; CYCLE]]).is_none());
    let bank = Tables::build(&[[-1.; CYCLE], [1.; CYCLE], [0.; CYCLE]]).unwrap();
    for i in 0..=4096 {
        let p = i as f32 / 4096.;
        let expected = if p <= 0.5 { 4. * p - 1. } else { 2. - 2. * p };
        assert!((bank.sample(0.99999, p, 0.01) - expected).abs() < 1e-5);
    }
}
impl TableBank for Tables {
    fn build(frames: &[[f32; CYCLE]]) -> Option<Arc<Self>> {
        Self::prepare(frames, POLYNOMIAL_BUDGET)
    }
    fn sample(&self, phase: f64, pos: f32, cycles_per_sample: f64) -> f32 {
        self.read(
            phase,
            self.morph(pos),
            cycles_per_sample,
            &mut Mip::default(),
        )
    }
}

impl Tables {
    /// Experimental worker-only bake for a fixed PulseWidth amount, 1–9
    /// morph frames. Render through Warp::None: the warp is already present.
    /// Removing DC changes the waveform; leave legacy projects on build().
    pub fn build_static_pulse(frames: &[[f32; CYCLE]], amount: f32) -> Option<Arc<Self>> {
        Self::bake_pulse(frames, amount, PULSE_BANDS)
    }

    /// Worker-only comparison with the same sample budget and fixed width
    /// as `build_static_pulse`, spending repeated levels on distinct limits.
    pub fn build_static_pulse_dense(frames: &[[f32; CYCLE]], amount: f32) -> Option<Arc<Self>> {
        Self::bake_pulse(frames, amount, DENSE_PULSE)
    }

    fn bake_pulse(frames: &[[f32; CYCLE]], amount: f32, grid: u8) -> Option<Arc<Self>> {
        if !(1..=9).contains(&frames.len())
            || !(0.0..=1.0).contains(&amount)
            || frames
                .iter()
                .flatten()
                .any(|x| !x.is_finite() || x.abs() > 1e20)
        {
            return None;
        }
        // The compressed segment runs at up to 50x. Sample the periodic
        // source at 64x, then retain only base-rate Fourier coefficients.
        const OVER: usize = 64;
        const N: usize = OVER * CYCLE;
        let forward = FftPlanner::<f64>::new().plan_fft_forward(N);
        let mut scratch = vec![Complex::default(); forward.get_inplace_scratch_len()];
        let mut cycle = vec![Complex::default(); N];
        let inverse = FftPlanner::<f64>::new().plan_fft_inverse(CYCLE);
        let mut warped = Vec::with_capacity(frames.len());
        for frame in frames {
            for (i, sample) in cycle.iter_mut().enumerate() {
                let (phase, _) = super::osc::warp(
                    i as f64 / N as f64,
                    super::osc::Warp::PulseWidth,
                    f64::from(amount),
                );
                let x = phase * CYCLE as f64;
                *sample = Complex::from(f64::from(cubic(frame, x as usize, x.fract() as f32)));
            }
            forward.process_with_scratch(&mut cycle, &mut scratch);
            let mut bins = [Complex::default(); CYCLE];
            for k in 1..CYCLE / 2 {
                bins[k] = cycle[k];
                bins[CYCLE - k] = cycle[k].conj();
            }
            inverse.process(&mut bins);
            warped.push(bins.map(|z| (z.re / N as f64) as f32));
        }
        Self::prepare_levels(&warped, 0, grid, PULSE_LEVELS)
    }

    fn prepare(frames: &[[f32; CYCLE]], budget: usize) -> Option<Arc<Self>> {
        Self::prepare_levels(frames, budget, 1, LEVELS)
    }

    fn prepare_levels(
        frames: &[[f32; CYCLE]],
        budget: usize,
        bands: u8,
        stride: usize,
    ) -> Option<Arc<Self>> {
        if !(1..=MAX_FRAMES).contains(&frames.len())
            || frames.iter().flatten().any(|x| !x.is_finite())
        {
            return None;
        }
        let mut planner = FftPlanner::<f64>::new();
        let forward = planner.plan_fft_forward(CYCLE);
        let inverse = planner.plan_fft_inverse(CYCLE);
        let count = frames.len() * stride;
        let mut storage = if count * CYCLE * size_of::<[f32; 4]>() <= budget {
            Storage::Polynomials(Vec::with_capacity(count * CYCLE))
        } else {
            Storage::Samples(Vec::with_capacity(count))
        };
        for frame in frames {
            let mut bins = frame.map(|x| Complex::from(f64::from(x)));
            forward.process(&mut bins);
            for (level, &dense_limit) in LIMITS[..stride].iter().enumerate() {
                let limit = match bands {
                    1 => 1 << level,
                    DENSE_PULSE => dense_limit,
                    _ => (level as f64 / f64::from(bands)).exp2().floor() as usize,
                };
                let mut filtered = bins;
                if limit < CYCLE / 2 {
                    filtered[limit + 1..CYCLE - limit].fill(Complex::default());
                }
                inverse.process(&mut filtered);
                // Reserve arithmetic headroom even for malformed finite recipes.
                let cycle = filtered.map(|z| (z.re / CYCLE as f64).clamp(-1e20, 1e20) as f32);
                match &mut storage {
                    Storage::Samples(cycles) => cycles.push(cycle),
                    Storage::Polynomials(rows) => {
                        // Same rounded subexpressions as cubic(). Leave the
                        // factor 0.5 on t, never fold it into the coefficients.
                        for i in 0..CYCLE {
                            let a = cycle[(i + CYCLE - 1) % CYCLE];
                            let b = cycle[i];
                            let c = cycle[(i + 1) % CYCLE];
                            let d = cycle[(i + 2) % CYCLE];
                            rows.push([
                                b,
                                c - a,
                                2. * a - 5. * b + 4. * c - d,
                                3. * (b - c) + d - a,
                            ]);
                        }
                    }
                }
            }
        }
        Some(Arc::new(Self {
            storage,
            last_frame: (frames.len() - 1) as f32,
            bands,
            stride,
        }))
    }

    #[inline]
    fn morph(&self, pos: f32) -> Morph {
        let frame = if pos.is_nan() { 0. } else { pos.clamp(0., 1.) } * self.last_frame;
        let index = frame as u32;
        Morph {
            base: index as usize * self.stride,
            mix: frame.abs() - index as f32,
        }
    }

    #[inline]
    pub(super) fn read(
        &self,
        phase: f64,
        morph: Morph,
        cycles_per_sample: f64,
        mip: &mut Mip,
    ) -> f32 {
        if !phase.is_finite() || !cycles_per_sample.is_finite() {
            return 0.;
        }
        self.read_carrier(wrap(phase), morph, cycles_per_sample, mip)
    }

    // Oscillator carriers already maintain finite [0,1] phase and a bounded
    // rate. A rounded phase of 1 maps to cell zero with zero fraction below.
    #[inline]
    pub(super) fn read_carrier(
        &self,
        phase: f64,
        morph: Morph,
        cycles_per_sample: f64,
        mip: &mut Mip,
    ) -> f32 {
        // One-sample control quantum: both levels are always Nyquist-safe.
        // Fade the richer one out before its highest partial crosses Nyquist.
        if mip.bands != self.bands || mip.rate != cycles_per_sample {
            let (level, mix) = if self.bands == DENSE_PULSE {
                dense_coordinates(cycles_per_sample)
            } else {
                let octave = ((0.5 / cycles_per_sample.abs()).log2() * f64::from(self.bands))
                    .clamp(1., self.stride as f64)
                    - 1.;
                (octave as u8, octave.fract() as f32)
            };
            *mip = Mip {
                rate: cycles_per_sample,
                level,
                mix,
                bands: self.bands,
            };
        }
        let level = usize::from(mip.level);
        let mix = mip.mix;
        let x = phase * CYCLE as f64;
        // Both coordinates are nonnegative and bounded by CYCLE or MAX_FRAMES.
        // Their integer parts round-trip exactly. abs makes -0.fract() = +0.
        let index = x as u32;
        let t = (x.abs() - f64::from(index)) as f32;
        // rem_euclid can round a tiny negative phase up to exactly one.
        let cell = index as usize % CYCLE;
        let tap = |base: usize| match &self.storage {
            Storage::Polynomials(rows) => {
                let [b, p, q, r] = rows[base * CYCLE + cell];
                b + 0.5 * t * (p + t * (q + t * r))
            }
            Storage::Samples(cycles) => cubic(&cycles[base], cell, t),
        };
        let read = |base: usize| {
            let a = tap(base);
            if mix == 0. {
                a
            } else {
                a + mix * (tap(base + 1) - a)
            }
        };
        let base = morph.base + level;
        let a = read(base);
        let y = if morph.mix == 0. {
            a
        } else {
            a + morph.mix * (read(base + self.stride) - a)
        };
        if y.is_normal() { y } else { 0. }
    }
}

#[test]
fn prepared_pulse_is_dc_free_and_cached_reads_follow_bank_changes() {
    let sine =
        std::array::from_fn(|i| (std::f64::consts::TAU * i as f64 / CYCLE as f64).sin() as f32);
    let frames = [sine, sine.map(|x| -x)];
    assert!(Tables::build_static_pulse(&frames, f32::NAN).is_none());
    assert!(Tables::build_static_pulse(&[sine; 10], 1.).is_none());
    let pulse = Tables::build_static_pulse(&frames, 1.).unwrap();
    let dense = Tables::build_static_pulse_dense(&frames, 1.).unwrap();
    let regular = Tables::build(&frames).unwrap();
    let mut morph = MorphCache::default();
    let mut mip = Mip::default();
    let rate = 137. / 8192.;
    crate::alloc_guard::assert_no_alloc(|| {
        for bank in [&pulse, &dense, &regular, &dense, &pulse] {
            let mut sum = 0.;
            let mut energy = 0.;
            for i in 0..8192 {
                let phase = i as f64 * rate;
                let point = morph.resolve(bank, 1.);
                let sample = bank.read(phase, point, rate, &mut mip);
                assert_eq!(sample.to_bits(), bank.sample(phase, 1., rate).to_bits());
                sum += f64::from(sample);
                energy += f64::from(sample).powi(2);
            }
            assert!((sum / 8192.).abs() < 1e-6);
            assert!(energy / 8192. > 0.05);
        }
    });
}

#[test]
fn dense_index_matches_search_at_and_between_every_cutoff() {
    for harmonic in 0..=CYCLE / 2 + 1 {
        let h = harmonic as f64;
        for ratio in [h.next_down(), h, h.next_up(), h + 0.5] {
            let rate = 0.5 / ratio;
            let actual = dense_coordinates(rate);
            let x = 0.5 / rate.abs();
            let count = LIMITS.partition_point(|&k| k as f64 <= x);
            let expected = if count < 2 {
                (0, 0.)
            } else {
                let lo = LIMITS[count - 1] as f64;
                let hi = LIMITS.get(count).map_or(1209., |&k| k as f64);
                ((count - 2) as u8, ((x - lo) / (hi - lo)).min(1.) as f32)
            };
            assert_eq!(actual.0, expected.0);
            assert_eq!(actual.1.to_bits(), expected.1.to_bits());
        }
    }
}

#[test]
fn dense_pulse_glide_fades_in_only_legal_partials() {
    let (level, mix) = dense_coordinates(0.);
    assert_eq!(usize::from(level) + 1, LIMITS.len() - 1);
    assert_eq!(mix, 1.);
    for k in 2..=1024 {
        let rate = 0.5 / f64::from(k);
        let (level, mix) = dense_coordinates(rate);
        assert_eq!(dense_coordinates(-rate), (level, mix));
        let top = LIMITS[usize::from(level) + usize::from(mix > 1e-6)];
        assert!(top < k as usize, "partial at or above Nyquist: {k}");
        let coord = |r| {
            let (l, t) = dense_coordinates(r);
            f64::from(l) + f64::from(t)
        };
        assert!((coord(rate * (1. + 1e-9)) - coord(rate * (1. - 1e-9))).abs() < 1e-6);
    }
}

#[inline]
pub(super) fn wrap(phase: f64) -> f64 {
    if (0.0..1.0).contains(&phase) {
        phase
    } else {
        phase.rem_euclid(1.)
    }
}
