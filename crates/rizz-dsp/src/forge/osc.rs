use super::{
    Seed,
    tables::{Mip, Morph, MorphCache, Tables},
};

mod aa;

#[derive(Clone, Copy)]
pub enum Warp {
    None,
    Bend,
    Sync,
    Mirror,
    PulseWidth,
    SyncAa,
    MirrorAa,
}

#[derive(Clone, Copy)]
pub struct OscParams {
    pub pos: f32,
    pub warp: Warp,
    pub amount: f32,
    pub unison: u8,
    pub detune_cents: f32,
    pub curve: f32,
    pub spread: f32,
    pub blend: f32,
    pub random: f32,
}

pub trait Oscillator: Send {
    fn reset(&mut self, seed: Seed);
    fn next(&mut self, tables: &Tables, cycles_per_sample: f64, params: OscParams) -> [f32; 2];
}

#[derive(Default)]
pub struct Osc {
    morph: MorphCache,
    phases: [f64; 16],
    // A solo passage shares the phase of lane 0, but must not overwrite
    // its cached detuned rate or dirty any of the held stack's state.
    solo: Mip,
    mips: [Mip; 16],
    stack: Stack,
    starting: bool,
    separate_energy: f64,
    mixed_energy: f64,
}

// Coefficients and the key for shared reads. Phase, scatter and normalization
// history stay live. Keep stereo and power sums in the original lane order.
#[derive(Default)]
struct Stack {
    key: Option<[u32; 5]>,
    // Nonzero only for unwarped lanes on one common mip pair. Then the
    // previous mip rates are also the exact phase increments for this step.
    paired_step: f64,
    ratios: [f64; 16],
    gains: [f32; 16],
    left: [f32; 16],
    right: [f32; 16],
    norm: f32,
}

impl Stack {
    #[inline]
    fn update(&mut self, p: OscParams, n: usize) {
        let key = [
            n as u32,
            p.detune_cents.to_bits(),
            p.curve.to_bits(),
            p.blend.to_bits(),
            p.spread.to_bits(),
        ];
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        self.paired_step = 0.;
        let cents = 100. * unit(p.detune_cents / 100.);
        let curve = p.curve.max(0.25).clamp(0.25, 4.);
        let blend = unit(p.blend);
        let mut power = 0.;
        for i in 0..n {
            let offset = 2 * i as i32 + 1 - n as i32;
            let x = offset as f32 / (n - 1).max(1) as f32;
            let tune = x.signum() * x.abs().powf(curve) * cents;
            self.ratios[i] = (f64::from(tune) / 1200.).exp2();
            let centre = if n == 2 { i == 0 } else { offset.abs() <= 1 };
            let gain = if centre { 1. - blend } else { blend };
            let pan = x * unit(p.spread);
            self.gains[i] = gain;
            self.left[i] = gain * (1. - pan).sqrt();
            self.right[i] = gain * (1. + pan).sqrt();
            power += gain * gain;
        }
        self.norm = power.sqrt();
    }
}

fn unit(x: f32) -> f32 {
    if x.is_finite() { x.clamp(0., 1.) } else { 0. }
}

// The stored phase is in [0,1], the lane rate in [-0.5,0.5]. On this
// interval rem_euclid(1.) needs at most one adjustment. Leave -0 untouched.
#[inline]
pub(super) fn advance_phase(phase: f64, rate: f64) -> f64 {
    let next = phase + rate;
    if next >= 1. {
        next - 1.
    } else if next < 0. {
        next + 1.
    } else {
        next
    }
}

// Return read phase and worst local rate multiplier for mip selection.
// Mips don't band-limit hard resets or a warped fundamental above Nyquist;
// the saw alias guarantee applies to unwarped playback.
fn warp(x: f64, mode: Warp, a: f64) -> (f64, f64) {
    match mode {
        Warp::None => (x, 1.),
        Warp::Bend => (x + a * x * (1. - x), 1. + a),
        Warp::Sync | Warp::SyncAa => (x * (1. + 7. * a), 1. + 7. * a),
        Warp::Mirror | Warp::MirrorAa => (x + a * (2. * x.min(1. - x) - x), 1. + a),
        Warp::PulseWidth => {
            let width = 0.5 - 0.49 * a;
            let y = if x < width {
                0.5 * x / width
            } else {
                0.5 + 0.5 * (x - width) / (1. - width)
            };
            (y, 0.5 / width)
        }
    }
}

// Keep the same junction treatment for a single carrier and every detuned
// lane. Only the AA modes need the second read around a phase boundary.
#[inline]
fn read_warped(
    tables: &Tables,
    phase: f64,
    rate: f64,
    mode: Warp,
    amount: f64,
    morph: Morph,
    mip: &mut Mip,
) -> f32 {
    let (read, mult) = warp(phase, mode, amount);
    match mode {
        Warp::SyncAa | Warp::MirrorAa => {
            aa::sample(tables, phase, rate, mode, (read, mult), morph, mip)
        }
        _ => tables.read(read, morph, rate * mult, mip),
    }
}

impl Osc {
    #[inline]
    fn scatter(&mut self, random: f32) {
        if self.starting {
            for phase in &mut self.phases {
                *phase *= f64::from(unit(random));
            }
            self.starting = false;
        }
    }

    /// A single lane maintains only phase. Stacks must still sample the
    /// bank to update their coherence history, even at zero output level.
    #[inline]
    pub fn advance_silent(&mut self, tables: &Tables, step: f64, p: OscParams) {
        if p.unison > 1 {
            self.next(tables, step, p);
        } else if step.is_finite() {
            self.scatter(p.random);
            self.phases[0] = advance_phase(self.phases[0], step.clamp(-0.5, 0.5));
        }
    }
}

impl Oscillator for Osc {
    fn reset(&mut self, seed: Seed) {
        let mut state =
            (seed.note_tick as u64) ^ u64::from(seed.key).wrapping_mul(0xd1342543de82ef95);
        for phase in &mut self.phases {
            state = state.wrapping_add(0x9e3779b97f4a7c15);
            let z = (state ^ (state >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            let z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            *phase = ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64;
        }
        self.starting = true;
        self.separate_energy = 0.;
        self.mixed_energy = 0.;
    }
    #[inline]
    fn next(&mut self, tables: &Tables, step: f64, p: OscParams) -> [f32; 2] {
        if !step.is_finite() {
            return [0.; 2];
        }
        self.scatter(p.random);
        let n = p.unison.clamp(1, 16) as usize;
        if n == 1 {
            let rate = step.clamp(-0.5, 0.5);
            let phase = self.phases[0];
            self.phases[0] = advance_phase(phase, rate);
            let morph = self.morph.resolve(tables, p.pos);
            let sample = if matches!(p.warp, Warp::None) {
                tables.read_solo(phase, morph, rate, &mut self.solo)
            } else {
                read_warped(
                    tables,
                    phase,
                    rate,
                    p.warp,
                    f64::from(unit(p.amount)),
                    morph,
                    &mut self.solo,
                )
            };
            return [sample; 2];
        }
        if matches!(p.warp, Warp::None) {
            self.unison::<false>(tables, step, p, n)
        } else {
            self.unison::<true>(tables, step, p, n)
        }
    }
}

impl Osc {
    /// Four consecutive frames with constant controls. Cold mips, warped
    /// carriers and non-polynomial banks retain the scalar evaluator.
    pub fn next_four(&mut self, tables: &Tables, step: f64, p: OscParams) -> [[f32; 2]; 4] {
        if step.is_finite() && step != 0. && matches!(p.warp, Warp::None) {
            self.scatter(p.random);
            let morph = self.morph.resolve(tables, p.pos);
            let n = p.unison.clamp(1, 16) as usize;
            if n == 1 {
                if self.solo.held_rate(step.clamp(-0.5, 0.5))
                    && let Some(pair) = tables.carrier_pair(morph, &self.solo)
                {
                    return self
                        .solo
                        .read_four(pair, &mut self.phases[0])
                        .map(|x| [x; 2]);
                }
            } else {
                self.stack.update(p, n);
                if self.stack.paired_step == step
                    && let Some(pair) = tables.carrier_pair(morph, &self.mips[0])
                {
                    let mut sums = [([0.; 2], 0.); 4];
                    for (i, phase) in self.phases[..n].iter_mut().enumerate() {
                        let samples = self.mips[i].read_four(pair, phase);
                        for ((out, separate), x) in sums.iter_mut().zip(samples) {
                            out[0] += self.stack.left[i] * x;
                            out[1] += self.stack.right[i] * x;
                            *separate += (f64::from(self.stack.gains[i]) * f64::from(x)).powi(2);
                        }
                    }
                    // Array map visits frames in order, after each lane sum
                    // has accumulated in exactly the scalar order.
                    return sums.map(|(out, separate)| self.normalize(step, out, separate));
                }
            }
        }
        std::array::from_fn(|_| self.next(tables, step, p))
    }

    fn unison<const WARPED: bool>(
        &mut self,
        tables: &Tables,
        step: f64,
        p: OscParams,
        n: usize,
    ) -> [f32; 2] {
        let amount = f64::from(unit(p.amount));
        self.stack.update(p, n);
        let morph = self.morph.resolve(tables, p.pos);
        let mut out = [0.; 2];
        let mut separate = 0.;
        let mut add = |i: usize, sample: f32| {
            let gain = self.stack.gains[i];
            out[0] += self.stack.left[i] * sample;
            out[1] += self.stack.right[i] * sample;
            separate += (f64::from(gain) * f64::from(sample)).powi(2);
        };
        if !WARPED
            && step != 0.
            && self.stack.paired_step == step
            && let Some(pair) = tables.carrier_pair(morph, &self.mips[0])
        {
            for (i, phase) in self.phases[..n].iter_mut().enumerate() {
                let (sample, rate) = self.mips[i].read_pair(pair, *phase);
                *phase = advance_phase(*phase, rate);
                add(i, sample);
            }
        } else {
            for (i, phase) in self.phases[..n].iter_mut().enumerate() {
                let rate = (step * self.stack.ratios[i]).clamp(-0.5, 0.5);
                let sample = if WARPED {
                    read_warped(
                        tables,
                        *phase,
                        rate,
                        p.warp,
                        amount,
                        morph,
                        &mut self.mips[i],
                    )
                } else {
                    tables.read_carrier(*phase, morph, rate, &mut self.mips[i])
                };
                *phase = advance_phase(*phase, rate);
                add(i, sample);
            }
            self.stack.paired_step = if !WARPED && self.mips[0].common_pair(&self.mips[..n]) {
                step
            } else {
                0.
            };
        }
        self.normalize(step, out, separate)
    }

    #[inline]
    fn normalize(&mut self, step: f64, out: [f32; 2], separate: f64) -> [f32; 2] {
        // Compare the actual stereo sum with the same voices in isolation.
        // Three carrier cycles average the waveform but follow slow beating.
        // Phase scatter is already latched in phases: neither changing random
        // nor crossing zero detune implies any change in coherence.
        let mut norm = self.stack.norm;
        {
            let [l, r] = out.map(f64::from);
            let mixed = (l * l + r * r) * 0.5;
            let alpha = (step.abs() / 3.).clamp(1e-6, 0.125);
            self.separate_energy += alpha * (separate - self.separate_energy);
            self.mixed_energy += alpha * (mixed - self.mixed_energy);
            // Bound boost at cancellation nulls; retire silent histories
            // well before they can reach the subnormal range.
            if self.separate_energy > 1e-90 {
                norm *= (self.mixed_energy / self.separate_energy)
                    .sqrt()
                    .max(1. / 6.) as f32;
            } else {
                self.separate_energy = 0.;
                self.mixed_energy = 0.;
            }
        }
        out.map(|s| {
            let y = s / norm;
            if y.is_normal() { y } else { 0. }
        })
    }
}

#[test]
fn v1_interpolates_and_plays_cycle() {
    use super::tables::{CYCLE, TableBank};
    let sine = std::array::from_fn(|i| (std::f32::consts::TAU * i as f32 / CYCLE as f32).sin());
    let bank = Tables::build(&[sine, sine.map(|s| -s)]).expect("two valid frames");
    assert!((bank.sample(0.25, 0.25, 0.01) - 0.5).abs() < 0.001);
    let mut osc = <Osc as Default>::default();
    osc.reset(Seed {
        note_tick: 960,
        key: 69,
    });
    let p = OscParams {
        pos: 0.,
        warp: Warp::None,
        amount: 0.,
        unison: 1,
        detune_cents: 0.,
        curve: 1.,
        spread: 0.,
        blend: 0.5,
        random: 0.,
    };
    let energy: f32 = (0..100).map(|_| osc.next(&bank, 0.01, p)[0].powi(2)).sum();
    assert!(energy > 1. && energy <= 101.);
}

#[cfg(test)]
mod tests {
    use super::super::tables::{CYCLE, TableBank};
    use super::*;
    use rustfft::{FftPlanner, num_complex::Complex};

    const P: OscParams = OscParams {
        pos: 0.,
        warp: Warp::None,
        amount: 0.,
        unison: 1,
        detune_cents: 10.,
        curve: 1.,
        spread: 0.5,
        blend: 0.5,
        random: 0.,
    };
    fn sine() -> [f32; CYCLE] {
        std::array::from_fn(|i| (std::f32::consts::TAU * i as f32 / CYCLE as f32).sin())
    }

    #[test]
    fn bounded_carrier_matches_signed_remainder_and_warped_reads() {
        let table = Tables::build(&[sine(), sine().map(|x| -x)]).unwrap();
        let mut osc = Osc::default();
        crate::alloc_guard::assert_no_alloc(|| {
            let mut phase = -0_f64;
            osc.phases[0] = phase;
            for i in 0..4096 {
                let step = [-0., -f64::EPSILON / 8., 0., 0.5, 0.9, -0.75, 0.007, -0.013][i % 8];
                let rate = step.clamp(-0.5, 0.5);
                let p = OscParams {
                    warp: [
                        Warp::None,
                        Warp::Bend,
                        Warp::Sync,
                        Warp::Mirror,
                        Warp::PulseWidth,
                    ][(i / 11) % 5],
                    amount: (i % 33) as f32 / 32.,
                    pos: (i % 65) as f32 / 64.,
                    ..P
                };
                let (read, scale) = warp(phase, p.warp, f64::from(p.amount));
                let expected = table.sample(read, p.pos, rate * scale);
                if i % 19 < 12 {
                    assert_eq!(
                        osc.next(&table, step, p).map(f32::to_bits),
                        [expected.to_bits(); 2]
                    );
                } else {
                    osc.advance_silent(&table, step, p);
                }
                phase = (phase + rate).rem_euclid(1.);
                assert_eq!(osc.phases[0].to_bits(), phase.to_bits());
            }
        });
    }

    #[test]
    fn held_morph_follows_bank_geometry_and_reads_current_samples() {
        let wave = sine();
        let inverted = wave.map(|x| -x);
        let banks = [
            Tables::build(&[wave]).unwrap(),
            Tables::build(&[wave, inverted, wave]).unwrap(),
            Tables::build(&[inverted, wave, inverted]).unwrap(),
            Tables::build(&[wave, inverted]).unwrap(),
        ];
        let mut osc = Osc::default();
        let mut reference = Osc::default();
        crate::alloc_guard::assert_no_alloc(|| {
            for i in 0..4096 {
                let bank = &banks[(i / 43) % banks.len()];
                let p = OscParams {
                    pos: [0., 0.5, 1., -0., 0.3125, f32::NAN, 1.1, -0.1][(i / 131) % 8],
                    unison: if i % 211 < 117 { 1 } else { 5 },
                    warp: if i % 97 < 70 { Warp::None } else { Warp::Bend },
                    amount: 0.4,
                    random: 0.75,
                    ..P
                };
                if i % 953 == 0 {
                    let seed = Seed {
                        note_tick: i as i64,
                        key: 42,
                    };
                    osc.reset(seed);
                    reference.reset(seed);
                }
                let rate = if i % 53 < 11 { -0.008 } else { 0.002 };
                reference.morph = MorphCache::default();
                reference.solo = Mip::default();
                let expected = reference.next(bank, rate, p);
                if i % 79 < 15 {
                    osc.advance_silent(bank, rate, p);
                } else {
                    assert_eq!(
                        osc.next(bank, rate, p).map(f32::to_bits),
                        expected.map(f32::to_bits)
                    );
                }
            }
        });
    }

    #[test]
    fn four_phase_matches_scalar_history_across_fallback_and_reentry() {
        let saw = std::array::from_fn(|i| 2. * i as f32 / CYCLE as f32 - 1.);
        let banks = [
            Tables::build(&[saw, sine(), saw]).unwrap(),
            Tables::build(&[sine(), saw, sine()]).unwrap(),
            Tables::build(&vec![saw; 13]).unwrap(),
        ];
        let (mut fast, mut scalar) = (Osc::default(), Osc::default());
        crate::alloc_guard::assert_no_alloc(|| {
            for i in 0_usize..1024 {
                if i.is_multiple_of(127) {
                    let seed = Seed {
                        note_tick: i as i64,
                        key: 42,
                    };
                    fast.reset(seed);
                    scalar.reset(seed);
                }
                let bank = &banks[(i / 19) % 3];
                let step = [0.003, -0.017, 0.125, -0., 0.041][(i / 37) % 5];
                let p = OscParams {
                    unison: [7, 1, 16, 2][(i / 11) % 4],
                    random: 0.85,
                    pos: if i % 17 == 8 { 0.123 } else { 0.5 },
                    warp: if i % 13 == 5 {
                        Warp::MirrorAa
                    } else {
                        Warp::None
                    },
                    amount: 0.7,
                    ..P
                };
                if i == 1 {
                    assert_eq!(fast.stack.paired_step, step);
                }
                for frame in fast.next_four(bank, step, p) {
                    assert_eq!(
                        frame.map(f32::to_bits),
                        scalar.next(bank, step, p).map(f32::to_bits)
                    );
                }
                assert_eq!(
                    fast.phases.map(f64::to_bits),
                    scalar.phases.map(f64::to_bits)
                );
                assert_eq!(fast.mixed_energy.to_bits(), scalar.mixed_energy.to_bits());
                assert_eq!(
                    fast.separate_energy.to_bits(),
                    scalar.separate_energy.to_bits()
                );
                // Force scalar re-entry with a partial tile and a live cache.
                for _ in 0..i % 4 {
                    assert_eq!(
                        fast.next(bank, step, p).map(f32::to_bits),
                        scalar.next(bank, step, p).map(f32::to_bits)
                    );
                }
            }
        });
    }

    #[test]
    fn shared_mip_pair_tracks_current_bank_warp_step_and_lanes() {
        let a = sine();
        let b = a.map(|x| -x);
        let banks = [
            Tables::build(&[a, b, a]).unwrap(),
            Tables::build(&[b, a, b]).unwrap(),
            Tables::build(&[a, b]).unwrap(),
            Tables::build(&vec![a; 13]).unwrap(), // four-tap fallback
        ];
        let (mut osc, mut reference) = (Osc::default(), Osc::default());
        let mut stereo = false;
        crate::alloc_guard::assert_no_alloc(|| {
            for i in 0_usize..16384 {
                if i.is_multiple_of(1013) {
                    let seed = Seed {
                        note_tick: i as i64,
                        key: 31,
                    };
                    osc.reset(seed);
                    reference.reset(seed);
                }
                let bank = &banks[(i / 23) % banks.len()];
                let step = [0.003, -0.0049, 0.125, -0., 0.0017, -0.25, 0.46][(i / 203) % 7];
                let p = OscParams {
                    unison: if i % 37 < 5 {
                        1
                    } else {
                        [2, 7, 16][(i / 113) % 3]
                    },
                    random: 0.75,
                    warp: match i % 43 {
                        0 => Warp::SyncAa,
                        1 => Warp::Bend,
                        _ => Warp::None,
                    },
                    amount: 0.6,
                    pos: [0.5, 1., 0.123, 0.][(i / 67) % 4],
                    detune_cents: [7., 0., 100.][(i / 59) % 3],
                    ..P
                };
                // The first two-lane passage starts at frame 5. The same
                // held pair survives a bank change and a solo interval.
                if matches!(i, 8 | 23 | 42) {
                    assert_eq!(osc.stack.paired_step, step);
                    let morph = MorphCache::default().resolve(bank, p.pos);
                    assert!(bank.carrier_pair(morph, &osc.mips[0]).is_some());
                }
                reference.stack.paired_step = 0.;
                reference.solo = Mip::default();
                let expected = reference.next(bank, step, p);
                if i % 31 < 6 {
                    osc.advance_silent(bank, step, p);
                } else {
                    let actual = osc.next(bank, step, p);
                    stereo |= actual[0] != actual[1];
                    assert_eq!(actual.map(f32::to_bits), expected.map(f32::to_bits));
                }
                assert_eq!(
                    osc.phases.map(f64::to_bits),
                    reference.phases.map(f64::to_bits)
                );
                assert_eq!(osc.mixed_energy.to_bits(), reference.mixed_energy.to_bits());
                assert_eq!(
                    osc.separate_energy.to_bits(),
                    reference.separate_energy.to_bits()
                );
            }
        });
        assert!(stereo);
    }

    #[test]
    fn silent_motion_and_cached_stacks_match_continuously_rendered_uncached_lanes() {
        let bank = Tables::build(&[sine(), sine().map(|x| -x)]).unwrap();
        let mut fast = Osc::default();
        let mut reference = Osc::default();
        crate::alloc_guard::assert_no_alloc(|| {
            for i in 0..4096 {
                if i == 0 || i == 1827 {
                    let seed = Seed {
                        note_tick: i,
                        key: 55,
                    };
                    fast.reset(seed);
                    reference.reset(seed);
                }
                let step = if i < 2000 { 0.0025 } else { -0.003 };
                let p = OscParams {
                    unison: [1, 7, 16, 2][(i / 119 % 4) as usize],
                    random: 0.8,
                    warp: Warp::Sync,
                    amount: (i % 17) as f32 / 16.,
                    pos: (i % 131) as f32 / 130.,
                    detune_cents: (i / 31 % 80) as f32,
                    curve: if i < 938 { 0.5 } else { 1.5 },
                    blend: if i < 2751 { 0.7 } else { 0.3 },
                    spread: if i < 1664 { 0.2 } else { 0.9 },
                };
                reference.stack.key = None;
                reference.morph = MorphCache::default();
                reference.mips.fill(Mip::default());
                reference.solo = Mip::default();
                let expected = reference.next(&bank, step, p);
                if i % 137 < 71 {
                    fast.advance_silent(&bank, step, p);
                } else {
                    assert_eq!(fast.next(&bank, step, p), expected);
                }
                assert_eq!(fast.phases, reference.phases);
                assert_eq!(fast.mixed_energy, reference.mixed_energy);
            }
        });
    }

    #[test]
    fn saw_stepped_sweep_alias_floor() {
        let bank = Tables::build(&[std::array::from_fn(|i| i as f32 / 1024. - 1.)]).unwrap();
        // Coherent 10 Hz bins; include pitches not dividing the sample rate.
        let fft = FftPlanner::<f32>::new().plan_fft_forward(4800);
        let mut bins = vec![Complex::default(); 4800];
        for k in (10..=1000).step_by(9) {
            let mut osc = Osc::default();
            for x in &mut bins {
                *x = Complex::from(osc.next(&bank, k as f64 / 4800., P)[0]);
            }
            fft.process(&mut bins);
            assert!(bins[k].norm() > 1000.);
            for (i, x) in bins[1..=2400].iter().enumerate() {
                if (i + 1) % k != 0 {
                    let db = 20. * (x.norm() / bins[k].norm()).log10();
                    assert!(db <= -80., "{} Hz bin {}: {db} dBc", 10 * k, i + 1);
                }
            }
        }
    }

    // Integer master bins in a power-of-two FFT keep phase accumulation exact.
    // Non-multiples of the master below Nyquist are inharmonic foldback.
    #[test]
    fn warp_alias_energy() {
        const N: usize = 8192;
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(N);
        let saw = std::array::from_fn(|i| 2. * i as f32 / CYCLE as f32 - 1.);
        let bank = Tables::build(&[sine(), saw]).unwrap();
        for (label, raw, aa, amount) in [
            ("sync", Warp::Sync, Warp::SyncAa, 0.25),
            ("mirror", Warp::Mirror, Warp::MirrorAa, 0.75),
        ] {
            for bin in [19, 73, 137, 293] {
                for pos in [0., 0.5, 1.] {
                    let energy = |warp| {
                        let mut osc = Osc::default();
                        let p = OscParams {
                            warp,
                            amount,
                            pos,
                            ..P
                        };
                        let mut bins = (0..N)
                            .map(|_| Complex::from(osc.next(&bank, bin as f64 / N as f64, p)[0]))
                            .collect::<Vec<_>>();
                        fft.process(&mut bins);
                        let mut harmonic = 0.;
                        let mut folded = 0.;
                        for (i, x) in bins.iter().enumerate().take(N / 2 + 1).skip(1) {
                            if i % bin == 0 {
                                harmonic += f64::from(x.norm_sqr());
                            } else {
                                folded += f64::from(x.norm_sqr());
                            }
                        }
                        (10. * (folded / harmonic).log10(), harmonic)
                    };
                    let (before, base) = energy(raw);
                    let (after, kept) = energy(aa);
                    let change = 10. * (kept / base).log10();
                    eprintln!(
                        "{label} bin {bin} pos {pos}: {before:.2} -> {after:.2} dB, change {change:.2} dB"
                    );
                    assert!(
                        before - after >= 15.,
                        "{label} bin {bin} pos {pos}: {before} -> {after}"
                    );
                    assert!(
                        change.abs() <= 0.25,
                        "{label} bin {bin} pos {pos}: {change}"
                    );
                }
            }
        }
    }

    #[test]
    fn aa_preserves_dry_pitch_and_handles_reverse_and_stopped_phase() {
        let bank = Tables::build(&[sine()]).unwrap();
        for warp in [Warp::SyncAa, Warp::MirrorAa] {
            for step in [0., 1. / 64., -1. / 64., 0.25, -0.25, 0.5] {
                let mut dry = Osc::default();
                let mut bypass = Osc::default();
                let mut wet = Osc::default();
                for _ in 0..128 {
                    let clean = dry.next(&bank, step, P);
                    assert_eq!(bypass.next(&bank, step, OscParams { warp, ..P }), clean);
                    let got = wet.next(
                        &bank,
                        step,
                        OscParams {
                            warp,
                            amount: 1.,
                            ..P
                        },
                    );
                    assert!(got[0].is_finite());
                    if step.abs() >= 0.25 {
                        assert_eq!(got, clean);
                    }
                }
            }
            let mut forward = Osc::default();
            let mut reverse = Osc::default();
            let p = OscParams {
                warp,
                amount: 0.25,
                ..P
            };
            let cycle = std::array::from_fn::<_, 128, _>(|_| forward.next(&bank, 1. / 128., p));
            for i in 0..128 {
                assert_eq!(reverse.next(&bank, -1. / 128., p), cycle[(128 - i) % 128]);
            }
        }
    }

    #[test]
    fn unison_level() {
        let bank = Tables::build(&[sine()]).unwrap();
        // Two seconds from onset, including the correlated attack and partial
        // beat periods at low pitches. No warm-up or pitch-dependent window.
        for hz in [55., 110., 220., 440., 880.] {
            for unison in 1..=16 {
                let mut osc = Osc::default();
                let power: f64 = (0..96000)
                    .map(|_| {
                        let [l, r] = osc.next(&bank, hz / 48000., OscParams { unison, ..P });
                        f64::from(l * l + r * r)
                    })
                    .sum();
                let db = 10. * (power / 96000.).log10();
                assert!(db.abs() <= 1., "{hz} Hz, {unison}: {db} dB");
            }
        }
    }

    #[test]
    fn held_note_gain_crossings() {
        let bank = Tables::build(&[sine()]).unwrap();
        let seed = Seed {
            note_tick: 960,
            key: 57,
        };
        let mut osc = Osc::default();
        let mut reference = Osc::default();
        let step = 1. / 192.;
        crate::alloc_guard::assert_no_alloc(|| {
            for start in [0., 1.] {
                osc.reset(seed);
                reference.reset(seed);
                let mut last = 0.;
                for i in 0..4800 {
                    // First crossing exactly at a peak for aligned phases. Hold
                    // detune long enough to lose alignment before ramping down.
                    let ramp = ((i as f32 - 47.).min(3900. - i as f32) / 240.).clamp(0., 1.);
                    let p = OscParams {
                        unison: 16,
                        spread: 0.,
                        random: start,
                        detune_cents: 10. * ramp,
                        ..P
                    };
                    let actual = osc.next(
                        &bank,
                        step,
                        OscParams {
                            random: start + (1. - 2. * start) * ramp,
                            ..p
                        },
                    );
                    assert_eq!(actual, reference.next(&bank, step, p));
                    if i > 0 {
                        assert!((actual[0] - last).abs() < 0.08, "sample {i}");
                    }
                    if i == 48 && start == 0. {
                        assert!((actual[0] - 1.).abs() < 1e-5);
                    }
                    last = actual[0];
                }
            }
        });
    }

    #[test]
    fn fractional_sync_restarts_and_mirror_interpolates() {
        let bank = Tables::build(&[sine()]).unwrap();
        for (mode, amount, phase) in [(Warp::Sync, 0.5, 3.375_f64), (Warp::Mirror, 0.5, 0.625)] {
            let mut osc = Osc::default();
            let p = OscParams {
                warp: mode,
                amount,
                ..P
            };
            for _ in 0..96 {
                osc.next(&bank, 1. / 128., p);
            }
            let expected = (phase * std::f64::consts::TAU).sin() as f32;
            assert!((osc.next(&bank, 1. / 128., p)[0] - expected).abs() < 1e-5);
            for _ in 97..128 {
                osc.next(&bank, 1. / 128., p);
            }
            assert!(osc.next(&bank, 1. / 128., p)[0].abs() < 1e-5);
        }
    }

    #[test]
    fn guarded_reset_and_partitioning() {
        let bank = Tables::build(&[sine(), sine().map(|x| -x)]).unwrap();
        let mut osc = Osc::default();
        let mut reference = vec![[0.; 2]; 8192];
        let mut out = reference.clone();
        crate::alloc_guard::assert_no_alloc(|| {
            for block in [64, 256, 480, 512, 4096] {
                osc.reset(Seed {
                    note_tick: i64::MIN,
                    key: 127,
                });
                for (b, chunk) in out.chunks_mut(block).enumerate() {
                    for (j, x) in chunk.iter_mut().enumerate() {
                        let i = b * block + j;
                        let warp = [
                            Warp::None,
                            Warp::Bend,
                            Warp::Sync,
                            Warp::Mirror,
                            Warp::PulseWidth,
                            Warp::SyncAa,
                            Warp::MirrorAa,
                        ][i % 7];
                        *x = osc.next(
                            &bank,
                            -0.003,
                            OscParams {
                                pos: i as f32 / 8192.,
                                warp,
                                amount: if matches!(warp, Warp::SyncAa | Warp::MirrorAa) {
                                    0.25 + (i % 256) as f32 / 512.
                                } else {
                                    1.
                                },
                                random: 1.,
                                unison: 16,
                                spread: 1.,
                                detune_cents: 100.,
                                curve: 4.,
                                ..P
                            },
                        );
                        assert!(x.iter().all(|s| s.abs() <= 16.));
                    }
                }
                if block == 64 {
                    reference.copy_from_slice(&out);
                }
                assert_eq!(out, reference);
                assert!(
                    osc.next(&bank, f64::INFINITY, P)
                        .iter()
                        .all(|x| x.is_finite())
                );
                assert!(
                    osc.next(&bank, 0.01, OscParams { pos: f32::NAN, ..P })
                        .iter()
                        .all(|x| x.is_finite())
                );
            }
        });
        assert!(out.iter().any(|x| x[0] != x[1]));
    }
}
