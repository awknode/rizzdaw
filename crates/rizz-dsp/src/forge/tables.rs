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
}

/// One cached Nyquist-safe level pair per oscillator lane. Independent of
/// table identity and morph position; invalidate on any effective rate change.
#[derive(Clone, Copy, Default)]
pub(super) struct Mip {
    rate: f64,
    // 0..LEVELS (11 for a 2048-sample cycle). Keep each lane's key and
    // interpolation coordinates together in 16 bytes on 64-bit hosts.
    level: u8,
    mix: f32,
    valid: bool,
}

impl Mip {
    // The same division, logarithm and clamp as read_carrier. Within the
    // bounded nonnegative octave range the level already is trunc(octave).
    #[inline]
    pub(super) fn prepare_lane(&mut self, rate: f64) {
        if self.valid && self.rate == rate {
            return;
        }
        let octave = (0.5 / rate.abs()).log2().clamp(1., LEVELS as f64) - 1.;
        let level = octave as u8;
        *self = Self {
            rate,
            level,
            mix: (octave - f64::from(level)) as f32,
            valid: true,
        };
    }
}

#[cfg(test)]
impl Mip {
    // Trial only. A change of arithmetic order may cross either an octave
    // boundary or the rounding midpoint between two f32 blends. Leave the
    // original read_carrier lookup in charge anywhere near those boundaries.
    pub(super) fn prime_trial(&mut self, rate: f64, octave: f64) -> bool {
        const MARGIN: f64 = 1e-12;
        let x = octave.clamp(1., LEVELS as f64) - 1.;
        let level = x as u8;
        let frac = x - f64::from(level);
        if !(MARGIN..1. - MARGIN).contains(&frac)
            || (frac - MARGIN) as f32 != (frac + MARGIN) as f32
        {
            return false;
        }
        *self = Self {
            rate,
            level,
            mix: frac as f32,
            valid: true,
        };
        true
    }

    pub(super) fn coordinates(self) -> (bool, u64, u8, u32) {
        (
            self.valid,
            self.rate.to_bits(),
            self.level,
            self.mix.to_bits(),
        )
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Morph {
    base: usize,
    mix: f32,
}

#[cfg(test)]
impl Morph {
    pub(super) fn frame_pair(self) -> (usize, f32) {
        (self.base / LEVELS, self.mix)
    }
}

#[cfg(test)]
impl Tables {
    pub(super) fn trial_frames(&self) -> usize {
        self.last_frame as usize + 1
    }

    // Worker trial: read the actual integer cells. A normalized position
    // computed from a frame index need not multiply back to that index.
    // Do not flush subnormals until BOTH interpolation axes have run.
    pub(super) fn trial_cell(&self, frame: usize, level: usize, cell: usize) -> f32 {
        let base = frame * LEVELS + level;
        match &self.storage {
            Storage::Polynomials(rows) => rows[base * CYCLE + cell][0],
            Storage::Samples(cycles) => cycles[base][cell],
        }
    }
}

// One coordinate per oscillator, shared by all its lanes. The default key
// (position +0, last frame 0) really does map to base 0 and mix +0. No
// sample data or references survive a change of bank.
#[derive(Default)]
pub(super) struct MorphCache {
    key: [u32; 2],
    value: Morph,
}

impl MorphCache {
    #[inline]
    pub(super) fn resolve(&mut self, tables: &Tables, pos: f32) -> Morph {
        let key = [pos.to_bits(), tables.last_frame.to_bits()];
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
    fn prepare(frames: &[[f32; CYCLE]], budget: usize) -> Option<Arc<Self>> {
        if !(1..=MAX_FRAMES).contains(&frames.len())
            || frames.iter().flatten().any(|x| !x.is_finite())
        {
            return None;
        }
        let mut planner = FftPlanner::<f64>::new();
        let forward = planner.plan_fft_forward(CYCLE);
        let inverse = planner.plan_fft_inverse(CYCLE);
        let count = frames.len() * LEVELS;
        let mut storage = if count * CYCLE * size_of::<[f32; 4]>() <= budget {
            Storage::Polynomials(Vec::with_capacity(count * CYCLE))
        } else {
            Storage::Samples(Vec::with_capacity(count))
        };
        for frame in frames {
            let mut bins = frame.map(|x| Complex::from(f64::from(x)));
            forward.process(&mut bins);
            for level in 0..LEVELS {
                let limit = 1 << level;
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
        }))
    }

    #[inline]
    fn morph(&self, pos: f32) -> Morph {
        let frame = if pos.is_nan() { 0. } else { pos.clamp(0., 1.) } * self.last_frame;
        let index = frame as u32;
        Morph {
            base: index as usize * LEVELS,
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
        if !mip.valid || mip.rate != cycles_per_sample {
            let octave = (0.5 / cycles_per_sample.abs())
                .log2()
                .clamp(1., LEVELS as f64)
                - 1.;
            *mip = Mip {
                rate: cycles_per_sample,
                level: octave as u8,
                mix: octave.fract() as f32,
                valid: true,
            };
        }
        self.read_prepared(phase, morph, mip)
    }

    #[inline]
    pub(super) fn read_prepared(&self, phase: f64, morph: Morph, mip: &Mip) -> f32 {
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
            a + morph.mix * (read(base + LEVELS) - a)
        };
        if y.is_normal() { y } else { 0. }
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
