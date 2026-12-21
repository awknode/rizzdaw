//! V6 oscillator extras: band-limited sine FM, ring, sub and noise.
//! Positive index selects a sine carrier and a dedicated sine modulator
//! at oscillator 2's pitch, not its wavetable samples. The sidebands model
//! sin(carrier phase + index * sin(modulator phase)) at constant rates.

use super::{
    Seed,
    osc::{Osc, OscParams, Oscillator},
    tables::Tables,
};

const TAU: f64 = std::f64::consts::TAU;
const MAX_ORDER: usize = 40;
const OUTPUT_LIMIT: f32 = 300.;
const STREAM_FM_C: u64 = 0x10;
const STREAM_FM_M: u64 = 0x11;
const STREAM_SUB: u64 = 0x12;
const STREAM_NOISE: u64 = 0x20;
const STREAM_CRACKLE: u64 = 0x30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubShape {
    Sine,
    Triangle,
    Square,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoiseShape {
    White,
    Pink,
    Crackle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExtrasParams {
    pub fm_index: f32,
    pub through_zero: bool,
    pub ring: f32,
    pub sub_level: f32,
    pub sub_shape: SubShape,
    /// Octaves below the carrier: 1 or 2 (other values use 1).
    pub sub_octave: u8,
    pub noise_level: f32,
    pub noise_shape: NoiseShape,
    /// Send noise through the voice filters before the amp instead of after.
    pub noise_filtered: bool,
}

impl Default for ExtrasParams {
    fn default() -> Self {
        Self {
            fm_index: 0.,
            through_zero: false,
            ring: 0.,
            sub_level: 0.,
            sub_shape: SubShape::Sine,
            sub_octave: 1,
            noise_level: 0.,
            noise_shape: NoiseShape::White,
            noise_filtered: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ExtrasOut {
    /// Oscillator 1: table waveform, or band-limited sine FM carrier, ring-blended.
    pub osc1: [f32; 2],
    /// Oscillator 2 table output.
    pub osc2: [f32; 2],
    /// Stereo sub oscillator, level applied.
    pub sub: [f32; 2],
    /// Stereo noise, level applied; route before filters iff `noise_filtered`.
    pub noise: [f32; 2],
    pub noise_filtered: bool,
}

pub trait ExtrasOscillator: Send {
    fn reset(&mut self, seed: Seed);
    fn next(
        &mut self,
        tables: [&Tables; 2],
        steps: [f64; 2],
        osc: [OscParams; 2],
        extras: ExtrasParams,
    ) -> ExtrasOut;
}

fn unit(x: f32) -> f32 {
    if x.is_finite() { x.clamp(0., 1.) } else { 0. }
}

fn sanitize(x: f32) -> f32 {
    if x.is_finite() {
        x.clamp(-OUTPUT_LIMIT, OUTPUT_LIMIT)
    } else {
        0.
    }
}

fn splitmix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn seed_base(seed: Seed) -> u64 {
    (seed.note_tick as u64) ^ u64::from(seed.key).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

fn rand01(seed: Seed, stream: u64) -> f64 {
    let h = splitmix64(seed_base(seed) ^ stream.wrapping_mul(0xbf58_476d_1ce4_e5b9));
    (h >> 11) as f64 / (1u64 << 53) as f64
}

fn draw(seed: Seed, stream: u64, counter: u64) -> f64 {
    let mut z = seed_base(seed) ^ stream.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15u64.wrapping_mul(counter.wrapping_add(1)));
    let h = splitmix64(z);
    ((h >> 40) as f64 / 16_777_216.0) * 2. - 1.
}

/// Fill `out[0..=limit]` with J_n(x). Miller backward recurrence keeps orders
/// above x stable. Normalize with J0 + 2(J2 + J4 + ...) = 1, avoiding
/// division by a vanishing carrier at any of the three J0 roots in range.
fn bessel(x: f64, out: &mut [f64; MAX_ORDER + 1]) -> usize {
    out.fill(0.);
    if x < 1e-4 {
        let x2 = x * x;
        out[0] = 1. - x2 * 0.25 + x2 * x2 / 64.;
        out[1] = x * 0.5 - x * x2 / 16.;
        out[2] = x2 * 0.125;
        return 2;
    }
    let limit = (x.ceil() as usize + 16).min(MAX_ORDER - 8);
    let m = limit + 8;
    let mut next = 0.;
    let mut cur = 1.;
    let mut even = 0.;
    for k in (1..=m).rev() {
        if k.is_multiple_of(2) {
            even += cur;
        }
        let prev = (2. * k as f64 / x) * cur - next;
        next = cur;
        cur = prev;
        if k - 1 <= limit {
            out[k - 1] = cur;
        }
    }
    let scale = (cur + 2. * even).recip();
    for j in out[..=limit].iter_mut() {
        *j *= scale;
    }
    limit
}

fn triangle(p: f64) -> f64 {
    let x = p.rem_euclid(1.);
    if x < 0.25 {
        4. * x
    } else if x < 0.75 {
        2. - 4. * x
    } else {
        4. * x - 4.
    }
}

fn blep(t: f64, dt: f64) -> f64 {
    if dt <= 0. {
        return 0.;
    }
    if t < dt {
        let x = t / dt;
        2. * x - x * x - 1.
    } else if t > 1. - dt {
        let x = (t - 1.) / dt;
        x * x + 2. * x + 1.
    } else {
        0.
    }
}

fn square(p: f64, dt: f64) -> f64 {
    let x = p.rem_euclid(1.);
    let naive = if x < 0.5 { 1. } else { -1. };
    naive + blep(x, dt) - blep((x + 0.5).rem_euclid(1.), dt)
}

pub struct OscExtras {
    osc: [Osc; 2],
    fm_c: f64,
    fm_m: f64,
    sub: f64,
    seed: Seed,
    counter: u64,
    pink: [[f64; 3]; 2],
    crackle: [f64; 2],
}

impl Default for OscExtras {
    fn default() -> Self {
        Self {
            osc: [Osc::default(), Osc::default()],
            fm_c: 0.,
            fm_m: 0.,
            sub: 0.,
            seed: Seed {
                note_tick: 0,
                key: 0,
            },
            counter: 0,
            pink: [[0.; 3]; 2],
            crackle: [0.; 2],
        }
    }
}

impl OscExtras {
    fn fm_sine(&mut self, step_c: f64, step_m: f64, index: f64, through_zero: bool) -> f32 {
        let mut idx = index;
        if !through_zero && step_m != 0. {
            idx = idx.min((step_c / step_m).abs());
        }
        let mut out = 0.;
        if idx > 0. {
            let (mut sp, mut cp) = (TAU * self.fm_c).sin_cos();
            let (sin_m, cos_m) = (TAU * self.fm_m).sin_cos();
            let mut j = [0.; MAX_ORDER + 1];
            let limit = bessel(idx, &mut j);
            if step_c.abs() < 0.5 {
                out += j[0] * sp;
            }
            let (mut sb, mut cb) = (sp, cp);
            for (n, &jn) in j.iter().enumerate().take(limit + 1).skip(1) {
                (sp, cp) = (sp * cos_m + cp * sin_m, cp * cos_m - sp * sin_m);
                (sb, cb) = (sb * cos_m - cb * sin_m, cb * cos_m + sb * sin_m);
                let nf = n as f64;
                if (step_c + nf * step_m).abs() < 0.5 {
                    out += jn * sp;
                }
                let sign = if n % 2 == 1 { -1. } else { 1. };
                if (step_c - nf * step_m).abs() < 0.5 {
                    out += sign * jn * sb;
                }
            }
        }
        self.fm_c = (self.fm_c + step_c).rem_euclid(1.);
        self.fm_m = (self.fm_m + step_m).rem_euclid(1.);
        sanitize(out as f32)
    }
}

impl ExtrasOscillator for OscExtras {
    fn reset(&mut self, seed: Seed) {
        self.osc[0].reset(seed);
        self.osc[1].reset(seed);
        self.fm_c = rand01(seed, STREAM_FM_C);
        self.fm_m = rand01(seed, STREAM_FM_M);
        self.sub = rand01(seed, STREAM_SUB);
        self.seed = seed;
        self.counter = 0;
        self.pink = [[0.; 3]; 2];
        self.crackle = [0.; 2];
    }

    fn next(
        &mut self,
        tables: [&Tables; 2],
        steps: [f64; 2],
        osc: [OscParams; 2],
        extras: ExtrasParams,
    ) -> ExtrasOut {
        if !steps[0].is_finite() || !steps[1].is_finite() {
            return ExtrasOut::default();
        }
        let step = [steps[0].clamp(-0.5, 0.5), steps[1].clamp(-0.5, 0.5)];
        let index = if extras.fm_index.is_finite() {
            f64::from(extras.fm_index.clamp(0., 10.))
        } else {
            0.
        };
        let table1 = self.osc[0].next(tables[0], step[0], osc[0]);
        let table2 = self.osc[1].next(tables[1], step[1], osc[1]);
        let carrier = if index > 0. {
            let s = self.fm_sine(step[0], step[1], index, extras.through_zero);
            [s, s]
        } else {
            self.fm_c = (self.fm_c + step[0]).rem_euclid(1.);
            self.fm_m = (self.fm_m + step[1]).rem_euclid(1.);
            table1
        };
        let ring = unit(extras.ring);
        let dry = 1. - ring;
        let osc1 = [0, 1].map(|ch| sanitize(carrier[ch] * (dry + ring * table2[ch])));
        let osc2 = table2.map(sanitize);

        let octave = if extras.sub_octave == 2 { 2 } else { 1 };
        let sub_step = step[0] * if octave == 2 { 0.25 } else { 0.5 };
        let raw_sub = match extras.sub_shape {
            SubShape::Sine => (TAU * self.sub).sin(),
            SubShape::Triangle => triangle(self.sub),
            SubShape::Square => square(self.sub, sub_step.abs()),
        };
        self.sub = (self.sub + sub_step).rem_euclid(1.);
        let sub = sanitize((raw_sub * f64::from(unit(extras.sub_level))) as f32);

        let level = f64::from(unit(extras.noise_level));
        let mut noise = [0f32; 2];
        for (ch, out) in noise.iter_mut().enumerate() {
            let white = draw(self.seed, STREAM_NOISE + ch as u64, self.counter);
            let shaped = match extras.noise_shape {
                NoiseShape::White => white,
                NoiseShape::Pink => {
                    let b = &mut self.pink[ch];
                    b[0] = 0.99765 * b[0] + white * 0.0990460;
                    b[1] = 0.96300 * b[1] + white * 0.2965164;
                    b[2] = 0.57000 * b[2] + white * 1.0526913;
                    ((b[0] + b[1] + b[2] + white * 0.1848) * 0.5).clamp(-1., 1.)
                }
                NoiseShape::Crackle => {
                    let impulse = draw(self.seed, STREAM_CRACKLE + ch as u64, self.counter);
                    if (white + 1.) * 0.5 < 1. / 1024. {
                        self.crackle[ch] += impulse * 0.8;
                    }
                    let y = self.crackle[ch];
                    self.crackle[ch] = y * 0.96;
                    y.clamp(-1., 1.)
                }
            };
            *out = sanitize((shaped * level) as f32);
        }
        self.counter = self.counter.wrapping_add(1);
        ExtrasOut {
            osc1,
            osc2,
            sub: [sub, sub],
            noise,
            noise_filtered: extras.noise_filtered,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        osc::Warp,
        tables::{CYCLE, TableBank},
    };
    use super::*;
    use rustfft::{FftPlanner, num_complex::Complex};

    const P: OscParams = OscParams {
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
    const SEED: Seed = Seed {
        note_tick: 960,
        key: 69,
    };

    fn sine() -> [f32; CYCLE] {
        std::array::from_fn(|i| (std::f32::consts::TAU * i as f32 / CYCLE as f32).sin())
    }

    #[test]
    fn fm_index_three_alias_floor() {
        let bank = Tables::build(&[sine()]).unwrap();
        let fft = FftPlanner::<f64>::new().plan_fft_forward(4800);
        for (ratio, through_zero) in [(1_i32, true), (4, false)] {
            for k in (10..=1000 / ratio).step_by(9) {
                let carrier = (ratio * k) as f64 / 4800.;
                let modulator = k as f64 / 4800.;
                let mut bins = vec![Complex::default(); 4800];
                crate::alloc_guard::assert_no_alloc(|| {
                    let mut osc = OscExtras::default();
                    for x in &mut bins {
                        let out = osc.next(
                            [&bank, &bank],
                            [carrier, modulator],
                            [P, P],
                            ExtrasParams {
                                fm_index: 3.,
                                through_zero,
                                ..Default::default()
                            },
                        );
                        *x = Complex::from(f64::from(out.osc1[0]));
                    }
                });
                fft.process(&mut bins);
                let peak = bins[1..=2400].iter().map(|x| x.norm()).fold(0., f64::max);
                assert!(peak > 500., "ratio {ratio} k {k}: peak {peak}");
                for (i, x) in bins[1..=2400].iter().enumerate() {
                    let bin = i + 1;
                    if bin % k as usize != 0 {
                        let db = 20. * (x.norm() / peak).log10();
                        assert!(
                            db <= -80.,
                            "ratio {ratio} {} Hz bin {bin}: {db} dBc",
                            10 * bin
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn fm_matches_direct_sine_across_index_range_and_carrier_nulls() {
        let roots = [2.404825557695773, 5.520078110286311, 8.653727912911013];
        let near = roots.into_iter().flat_map(|x| [x - 1e-12, x, x + 1e-12]);
        for index in (1..=1000)
            .map(|i| f64::from(i) / 100.)
            .chain(near)
            .chain([1e-8, 1e-4])
        {
            let mut osc = OscExtras::default();
            // Every retained sideband fits below Nyquist; no Bessel oracle.
            for i in 0..128 {
                let phase = TAU * f64::from(i) / 128.;
                let expected = (3. * phase + index * phase.sin()).sin();
                let got = f64::from(osc.fm_sine(3. / 128., 1. / 128., index, true));
                assert!(
                    (got - expected).abs() < 1e-6,
                    "index {index}, sample {i}: {got}"
                );
            }
        }
    }

    #[test]
    fn fm_sine_matches_phase_modulation_and_through_zero() {
        let zero = Tables::build(&[[0f32; CYCLE]]).unwrap();
        let mut o = OscExtras::default();
        let e = ExtrasParams {
            fm_index: 3.,
            through_zero: true,
            ..Default::default()
        };
        let (fc, fm) = (0.0007, 0.0011);
        for i in 0..2048 {
            let got = f64::from(o.next([&zero, &zero], [fc, fm], [P, P], e).osc1[0]);
            let want = (TAU * fc * i as f64 + 3. * (TAU * fm * i as f64).sin()).sin();
            assert!((got - want).abs() < 1e-4, "sample {i}: {got} vs {want}");
        }
        let run = |tz: bool| {
            let mut o = OscExtras::default();
            (0..1024)
                .map(|_| {
                    o.next(
                        [&zero, &zero],
                        [0.01, 0.04],
                        [P, P],
                        ExtrasParams {
                            fm_index: 3.,
                            through_zero: tz,
                            ..Default::default()
                        },
                    )
                    .osc1[0]
                })
                .collect::<Vec<_>>()
        };
        let tz = run(true);
        let no_tz = run(false);
        assert_ne!(tz, no_tz);
        assert!(
            tz.iter()
                .chain(&no_tz)
                .all(|x| x.is_finite() && x.abs() <= 2.)
        );
    }

    #[test]
    fn phase_reset_and_deterministic_seed() {
        let bank = Tables::build(&[sine()]).unwrap();
        let e = ExtrasParams {
            fm_index: 2.5,
            through_zero: true,
            ring: 0.4,
            sub_level: 0.7,
            sub_shape: SubShape::Square,
            sub_octave: 2,
            noise_level: 0.5,
            noise_shape: NoiseShape::White,
            noise_filtered: true,
        };
        let mut a = OscExtras::default();
        let mut b = OscExtras::default();
        let mut first = vec![ExtrasOut::default(); 2048];
        let mut again = vec![ExtrasOut::default(); 2048];
        let mut other = vec![ExtrasOut::default(); 2048];
        crate::alloc_guard::assert_no_alloc(|| {
            a.reset(SEED);
            for x in &mut first {
                *x = a.next([&bank, &bank], [0.007, 0.011], [P, P], e);
            }
            for _ in 0..333 {
                a.next([&bank, &bank], [0.013, 0.017], [P, P], e);
            }
            a.reset(SEED);
            for x in &mut again {
                *x = a.next([&bank, &bank], [0.007, 0.011], [P, P], e);
            }
            b.reset(Seed {
                note_tick: 961,
                key: 69,
            });
            for x in &mut other {
                *x = b.next([&bank, &bank], [0.007, 0.011], [P, P], e);
            }
        });
        assert_eq!(first, again);
        assert_ne!(first, other);
        assert!(first.iter().all(|o| {
            o.osc1
                .iter()
                .chain(&o.osc2)
                .chain(&o.sub)
                .chain(&o.noise)
                .all(|x| x.is_finite() && x.abs() <= OUTPUT_LIMIT)
        }));
        assert!(first.iter().any(|o| o.noise[0] != 0.));
    }

    #[test]
    fn ring_sub_shapes_octaves_and_noise() {
        let bank = Tables::build(&[sine()]).unwrap();
        let zero = Tables::build(&[[0f32; CYCLE]]).unwrap();
        let mut osc = OscExtras::default();
        let mut v1 = Osc::default();
        let mut v2 = Osc::default();
        crate::alloc_guard::assert_no_alloc(|| {
            for _ in 0..64 {
                let a = osc.next(
                    [&bank, &bank],
                    [0.05, 0.031],
                    [P, P],
                    ExtrasParams::default(),
                );
                assert_eq!(a.osc1, v1.next(&bank, 0.05, P));
                assert_eq!(a.osc2, v2.next(&bank, 0.031, P));
            }
        });
        let mut a = OscExtras::default();
        let mut dry = vec![ExtrasOut::default(); 300];
        let mut full = vec![ExtrasOut::default(); 300];
        crate::alloc_guard::assert_no_alloc(|| {
            a.reset(SEED);
            for x in &mut dry {
                *x = a.next(
                    [&bank, &bank],
                    [0.05, 0.031],
                    [P, P],
                    ExtrasParams::default(),
                );
            }
            a.reset(SEED);
            for x in &mut full {
                *x = a.next(
                    [&bank, &bank],
                    [0.05, 0.031],
                    [P, P],
                    ExtrasParams {
                        ring: 1.,
                        ..Default::default()
                    },
                );
            }
        });
        for (d, f) in dry.iter().zip(&full) {
            for ch in [0usize, 1] {
                let expected = d.osc1[ch] * d.osc2[ch];
                assert!((f.osc1[ch] - expected).abs() < 1e-5);
            }
            assert_eq!(d.osc2, f.osc2);
        }

        let count_shape = |shape: SubShape, octave: u8| {
            let mut o = OscExtras::default();
            o.reset(SEED);
            let mut crossings = 0;
            let mut last = 0f32;
            let mut rms = 0f64;
            let mut buf = Vec::with_capacity(4800);
            for _ in 0..4800 {
                let out = o.next(
                    [&zero, &zero],
                    [0.05, 0.],
                    [P, P],
                    ExtrasParams {
                        sub_level: 1.,
                        sub_shape: shape,
                        sub_octave: octave,
                        ..Default::default()
                    },
                );
                let x = out.sub[0];
                assert_eq!(out.sub[0], out.sub[1]);
                assert!(x.is_finite() && x.abs() <= 1.1);
                if last <= 0. && x > 0. {
                    crossings += 1;
                }
                last = x;
                rms += f64::from(x * x);
                buf.push(x);
            }
            (crossings, (rms / 4800.).sqrt(), buf)
        };
        let (s1, rms_sine, b_sine) = count_shape(SubShape::Sine, 1);
        let (t1, rms_tri, b_tri) = count_shape(SubShape::Triangle, 1);
        let (q1, rms_sq, b_sq) = count_shape(SubShape::Square, 1);
        let (s2, _, _) = count_shape(SubShape::Sine, 2);
        assert!(
            (119..=121).contains(&s1) && (59..=61).contains(&s2),
            "{s1} {s2}"
        );
        assert!((119..=121).contains(&t1) && (119..=121).contains(&q1));
        assert!((rms_sq - 1.).abs() < 0.05);
        assert!(rms_sq > rms_sine && rms_sine > rms_tri && rms_tri > 0.5);
        assert!(b_sine != b_tri && b_tri != b_sq);

        let noise_render = |shape: NoiseShape, filtered: bool| {
            let mut o = OscExtras::default();
            o.reset(SEED);
            let mut out = Vec::with_capacity(8192);
            for _ in 0..8192 {
                let e = ExtrasParams {
                    noise_level: 1.,
                    noise_shape: shape,
                    noise_filtered: filtered,
                    ..Default::default()
                };
                out.push(o.next([&zero, &zero], [0.01, 0.01], [P, P], e));
            }
            out
        };
        let white = noise_render(NoiseShape::White, false);
        let pink = noise_render(NoiseShape::Pink, false);
        let crackle = noise_render(NoiseShape::Crackle, true);
        assert!(
            white
                .iter()
                .any(|o| !o.noise_filtered && o.noise[0] != o.noise[1])
        );
        assert!(pink.iter().all(|o| !o.noise_filtered));
        assert!(crackle.iter().all(|o| o.noise_filtered));
        let stats = |v: &[ExtrasOut]| {
            let x: Vec<f32> = v.iter().map(|o| o.noise[0]).collect();
            assert!(x.iter().all(|s| s.is_finite() && s.abs() <= 1.));
            let n = x.len() as f64;
            let mean = x.iter().map(|&s| f64::from(s)).sum::<f64>() / n;
            let rms = (x.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>() / n).sqrt();
            let diff = x
                .windows(2)
                .map(|w| f64::from(w[1] - w[0]).powi(2))
                .sum::<f64>();
            let energy = x.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>();
            (mean, rms, diff / energy.max(1e-30))
        };
        let (wm, wr, wh) = stats(&white);
        let (_, pr, ph) = stats(&pink);
        let (_, cr, _) = stats(&crackle);
        assert!(wm.abs() < 0.05 && wr > 0.4 && pr > 0.05 && cr > 1e-4);
        assert!(ph < wh * 0.5, "pink high-frequency energy {ph} vs {wh}");
        let sparse = crackle.iter().filter(|o| o.noise[0].abs() > 0.1).count();
        assert!((1..8192 / 8).contains(&sparse));

        let mut o = OscExtras::default();
        o.reset(SEED);
        let quiet = o.next(
            [&zero, &zero],
            [0.01, 0.01],
            [P, P],
            ExtrasParams {
                noise_level: 0.,
                ..Default::default()
            },
        );
        assert_eq!(quiet.noise, [0., 0.]);
    }

    #[test]
    fn guarded_partition_and_extremes() {
        let bank = Tables::build(&[sine()]).unwrap();
        let render_blocks = |block: usize| {
            let mut out = vec![ExtrasOut::default(); 8192];
            crate::alloc_guard::assert_no_alloc(|| {
                let mut osc = OscExtras::default();
                osc.reset(Seed {
                    note_tick: i64::MIN,
                    key: 127,
                });
                for (b, chunk) in out.chunks_mut(block).enumerate() {
                    for (j, x) in chunk.iter_mut().enumerate() {
                        let i = b * block + j;
                        let step = (40. + (i % 37) as f64) / 48000.;
                        let e = ExtrasParams {
                            fm_index: if i.is_multiple_of(5) {
                                0.
                            } else {
                                (i % 11) as f32
                            },
                            through_zero: i.is_multiple_of(2),
                            ring: (i % 7) as f32 / 6.,
                            sub_level: (i % 3) as f32 / 2.,
                            sub_shape: [SubShape::Sine, SubShape::Triangle, SubShape::Square]
                                [i % 3],
                            sub_octave: 1 + (i % 2) as u8,
                            noise_level: (i % 4) as f32 / 3.,
                            noise_shape: [NoiseShape::White, NoiseShape::Pink, NoiseShape::Crackle]
                                [i % 3],
                            noise_filtered: i.is_multiple_of(2),
                        };
                        let p = OscParams {
                            unison: 1 + (i % 3) as u8,
                            detune_cents: 20.,
                            spread: 0.5,
                            random: 0.25,
                            ..P
                        };
                        *x = osc.next(
                            [&bank, &bank],
                            [step, step * (0.5 + (i % 4) as f64 * 0.25)],
                            [p, p],
                            e,
                        );
                        assert!(
                            x.osc1
                                .iter()
                                .chain(&x.osc2)
                                .chain(&x.sub)
                                .chain(&x.noise)
                                .all(|s| s.is_finite() && s.abs() <= OUTPUT_LIMIT)
                        );
                    }
                }
            });
            out
        };
        let expected = render_blocks(64);
        assert!(
            expected
                .iter()
                .any(|o| o.osc1[0] != o.osc1[1] || o.noise[0] != 0.)
        );
        for block in [256, 480, 512, 4096] {
            assert_eq!(expected, render_blocks(block));
        }

        let mut o = OscExtras::default();
        o.reset(SEED);
        let nan = ExtrasParams {
            fm_index: f32::NAN,
            through_zero: true,
            ring: f32::INFINITY,
            sub_level: f32::NAN,
            sub_shape: SubShape::Triangle,
            sub_octave: 255,
            noise_level: f32::MAX,
            noise_shape: NoiseShape::Pink,
            noise_filtered: true,
        };
        crate::alloc_guard::assert_no_alloc(|| {
            let a = o.next([&bank, &bank], [0.01, 0.02], [P, P], nan);
            assert!(
                a.osc1
                    .iter()
                    .chain(&a.osc2)
                    .chain(&a.sub)
                    .chain(&a.noise)
                    .all(|x| x.is_finite() && x.abs() <= OUTPUT_LIMIT)
            );
            for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
                let z = o.next([&bank, &bank], [bad, 0.1], [P, P], ExtrasParams::default());
                assert_eq!(z, ExtrasOut::default());
            }
            let extreme = ExtrasParams {
                fm_index: 10.,
                through_zero: false,
                ring: 1.,
                sub_level: 1.,
                sub_shape: SubShape::Square,
                sub_octave: 2,
                noise_level: 1.,
                noise_shape: NoiseShape::White,
                noise_filtered: false,
            };
            let z = o.next([&bank, &bank], [-0.5, 0.5], [P, P], extreme);
            assert!(
                z.osc1
                    .iter()
                    .chain(&z.osc2)
                    .chain(&z.sub)
                    .chain(&z.noise)
                    .all(|x| x.is_finite() && x.abs() <= OUTPUT_LIMIT)
            );
        });
    }
}
