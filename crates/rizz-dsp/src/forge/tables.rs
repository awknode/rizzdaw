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
pub struct Tables {
    cycles: Vec<[f32; CYCLE]>,
}

/// One cached Nyquist-safe level pair per oscillator lane. Independent of
/// table identity and morph position; invalidate on any effective rate change.
#[derive(Clone, Copy, Default)]
pub(super) struct Mip {
    rate: f64,
    level: usize,
    mix: f32,
    valid: bool,
}

// Periodic Catmull-Rom: four taps suppress resampling images at fractional
// phases, especially on the brightest low-note mips.
fn cubic(cycle: &[f32; CYCLE], x: f64) -> f32 {
    let i = x as usize;
    let t = x.fract() as f32;
    let at = |offset| cycle[(i + offset) % CYCLE];
    let (a, b, c, d) = (at(CYCLE - 1), at(0), at(1), at(2));
    b + 0.5 * t * (c - a + t * (2. * a - 5. * b + 4. * c - d + t * (3. * (b - c) + d - a)))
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
        if !(1..=MAX_FRAMES).contains(&frames.len())
            || frames.iter().flatten().any(|x| !x.is_finite())
        {
            return None;
        }
        let mut planner = FftPlanner::<f64>::new();
        let forward = planner.plan_fft_forward(CYCLE);
        let inverse = planner.plan_fft_inverse(CYCLE);
        let mut cycles = Vec::with_capacity(frames.len() * LEVELS);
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
                cycles.push(filtered.map(|z| (z.re / CYCLE as f64).clamp(-1e20, 1e20) as f32));
            }
        }
        Some(Arc::new(Self { cycles }))
    }
    fn sample(&self, phase: f64, pos: f32, cycles_per_sample: f64) -> f32 {
        self.read(phase, pos, cycles_per_sample, &mut Mip::default())
    }
}

impl Tables {
    #[inline]
    pub(super) fn read(&self, phase: f64, pos: f32, cycles_per_sample: f64, mip: &mut Mip) -> f32 {
        if !phase.is_finite() || !cycles_per_sample.is_finite() {
            return 0.;
        }
        // One-sample control quantum: both levels are always Nyquist-safe.
        // Fade the richer one out before its highest partial crosses Nyquist.
        if !mip.valid || mip.rate != cycles_per_sample {
            let octave = (0.5 / cycles_per_sample.abs())
                .log2()
                .clamp(1., LEVELS as f64)
                - 1.;
            *mip = Mip {
                rate: cycles_per_sample,
                level: octave as usize,
                mix: octave.fract() as f32,
                valid: true,
            };
        }
        let level = mip.level;
        let mix = mip.mix;
        let x = wrap(phase) * CYCLE as f64;
        let frame = if pos.is_nan() { 0. } else { pos.clamp(0., 1.) }
            * (self.cycles.len() / LEVELS - 1) as f32;
        let read = |i: usize| {
            let base = i * LEVELS + level;
            let a = cubic(&self.cycles[base], x);
            if mix == 0. {
                a
            } else {
                a + mix * (cubic(&self.cycles[base + 1], x) - a)
            }
        };
        let a = read(frame as usize);
        let y = if frame.fract() == 0. {
            a
        } else {
            a + frame.fract() * (read(frame as usize + 1) - a)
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
