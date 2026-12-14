//! X2: stereo waveshaper with seven curve choices, bias and 1x/2x/4x
//! oversampling.
//!
//! The dry input `x` is first scaled by `g = 10^(drive_db/20)` and the curves
//! are defined on `u = g·x` (with `b` the bias control):
//!
//! - Soft: `tanh(u)`
//! - Hard: `clamp(u, -1, 1)`
//! - Fold: `sin(π/2·u)`
//! - Asymmetric: `tanh(u + b)` (the bias enters here)
//! - Rectify full: `|u|`
//! - Rectify half: `max(u, 0)`
//! - Stair: `0.25·round(4·clamp(u, -1, 1))`
//!
//! Oversampling is applied only to the nonlinear stage. The wet signal passes
//! a one-pole DC blocker at 10 Hz (`a = exp(-2π·10/fs)`,
//! `y[n] = a·(y[n-1] + x[n] - x[n-1])`), then output gain and mix against the
//! delayed dry signal. Latency is fixed at 120 frames: the 1x path is delayed
//! 120, the 2x path 40 after its 80-frame oversampler, and the 4x path uses
//! its 120-frame oversampler directly. All three paths stay warm so switching
//! oversampling crossfades aligned signals.

use std::f64::consts::{FRAC_PI_2, TAU};

use crate::oversample::{Factor, Oversampler};
use crate::{
    Smoother,
    util::{DEFAULT_SAMPLE_RATE, db_to_lin, read_param},
};
use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};

const CURVE: usize = 0;
const DRIVE: usize = 1;
const BIAS: usize = 2;
const OUTPUT: usize = 3;
const MIX: usize = 4;
const OVERSAMPLE: usize = 5;
const LATENCY: u32 = 120;

static PARAMS: [ParamDesc; 6] = [
    ParamDesc {
        key: "curve",
        name: "Curve",
        unit: ParamUnit::None,
        min: 0.0,
        max: 6.0,
        default: 0.0,
        scale: ParamScale::Linear,
        smoothing_ms: 0.0,
        choices: &[
            "soft",
            "hard",
            "fold",
            "asymmetric",
            "rectify_full",
            "rectify_half",
            "stair",
        ],
    },
    ParamDesc {
        key: "drive_db",
        name: "Drive",
        unit: ParamUnit::Db,
        min: 0.0,
        max: 36.0,
        default: 6.0,
        scale: ParamScale::Db,
        smoothing_ms: 20.0,
        choices: &[],
    },
    ParamDesc {
        key: "bias",
        name: "Bias",
        unit: ParamUnit::None,
        min: -1.0,
        max: 1.0,
        default: 0.0,
        scale: ParamScale::Linear,
        smoothing_ms: 20.0,
        choices: &[],
    },
    ParamDesc {
        key: "output_db",
        name: "Output",
        unit: ParamUnit::Db,
        min: -24.0,
        max: 12.0,
        default: 0.0,
        scale: ParamScale::Db,
        smoothing_ms: 20.0,
        choices: &[],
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
    ParamDesc {
        key: "oversample",
        name: "Oversample",
        unit: ParamUnit::None,
        min: 0.0,
        max: 2.0,
        default: 2.0,
        scale: ParamScale::Linear,
        smoothing_ms: 0.0,
        choices: &["x1", "x2", "x4"],
    },
];

/// Stable parameter slots for Shaper.
#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

/// Transfer function for curve choice `choice` on already driven input `u`.
/// Bias `bias` is used by the asymmetric curve.
#[must_use]
pub fn transfer(choice: usize, u: f64, bias: f64) -> f64 {
    match choice {
        0 => u.tanh(),
        1 => u.clamp(-1.0, 1.0),
        2 => (FRAC_PI_2 * u).sin(),
        3 => (u + bias).tanh(),
        4 => u.abs(),
        5 => u.max(0.0),
        _ => (u.clamp(-1.0, 1.0) * 4.0).round() * 0.25,
    }
}

struct Delay {
    buf: [f32; 120],
    len: usize,
    pos: usize,
}

impl Delay {
    const fn new(len: usize) -> Self {
        Self {
            buf: [0.0; 120],
            len,
            pos: 0,
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        if self.len == 0 {
            return x;
        }
        let y = self.buf[self.pos];
        self.buf[self.pos] = x;
        self.pos += 1;
        if self.pos == self.len {
            self.pos = 0;
        }
        y
    }
}

struct Channel {
    os2: Oversampler,
    os4: Oversampler,
    dry: Delay,
    one: Delay,
    two: Delay,
    hp_x: f64,
    hp_y: f64,
}

impl Channel {
    fn new() -> Self {
        Self {
            os2: Oversampler::new(Factor::X2),
            os4: Oversampler::new(Factor::X4),
            dry: Delay::new(LATENCY as usize),
            one: Delay::new(LATENCY as usize),
            two: Delay::new(40),
            hp_x: 0.0,
            hp_y: 0.0,
        }
    }

    fn reset(&mut self) {
        self.os2.reset();
        self.os4.reset();
        self.dry.reset();
        self.one.reset();
        self.two.reset();
        self.hp_x = 0.0;
        self.hp_y = 0.0;
    }

    #[inline]
    fn sample(
        &mut self,
        x: f32,
        drive: f64,
        bias: f64,
        curve: usize,
        weights: [f32; 3],
        hp_a: f64,
    ) -> (f32, f32) {
        let one = self
            .one
            .process(transfer(curve, drive * f64::from(x), bias) as f32);
        let two = self
            .two
            .process(self.os2.process(x, |v| transfer(curve, drive * v, bias)));
        let four = self.os4.process(x, |v| transfer(curve, drive * v, bias));
        let wet = f64::from(weights[0]) * f64::from(one)
            + f64::from(weights[1]) * f64::from(two)
            + f64::from(weights[2]) * f64::from(four);
        self.hp_y = hp_a * (self.hp_y + wet - self.hp_x);
        self.hp_x = wet;
        let dry = self.dry.process(x);
        (self.hp_y as f32, dry)
    }
}

struct Shaper {
    drive: Smoother,
    bias: Smoother,
    output: Smoother,
    mix: Smoother,
    weights: [Smoother; 3],
    hp_a: f64,
    channels: [Channel; 2],
}

/// Creates a stereo shaper processor off the audio thread.
#[must_use]
pub fn create() -> Box<dyn Processor> {
    let ramp = Smoother::new(0.0, 0);
    let mut shaper = Shaper {
        drive: ramp,
        bias: ramp,
        output: ramp,
        mix: ramp,
        weights: [ramp; 3],
        hp_a: 0.0,
        channels: [Channel::new(), Channel::new()],
    };
    shaper.set_sample_rate(DEFAULT_SAMPLE_RATE, 0);
    Box::new(shaper)
}

impl Processor for Shaper {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }

    fn set_sample_rate(&mut self, sample_rate: u32, _max_block: usize) {
        let sr = f64::from(sample_rate.max(1));
        self.hp_a = (-TAU * 10.0 / sr).exp();
        self.drive
            .set_ramp_ms(PARAMS[DRIVE].smoothing_ms, sample_rate);
        self.bias
            .set_ramp_ms(PARAMS[BIAS].smoothing_ms, sample_rate);
        self.output
            .set_ramp_ms(PARAMS[OUTPUT].smoothing_ms, sample_rate);
        self.mix.set_ramp_ms(PARAMS[MIX].smoothing_ms, sample_rate);
        for weight in &mut self.weights {
            weight.set_ramp_ms(5.0, sample_rate);
        }
        self.reset();
    }

    fn reset(&mut self) {
        self.drive.reset();
        self.bias.reset();
        self.output.reset();
        self.mix.reset();
        for weight in &mut self.weights {
            weight.reset();
        }
        for channel in &mut self.channels {
            channel.reset();
        }
    }

    fn latency_samples(&self) -> u32 {
        LATENCY
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, block: &ParamBlock) {
        if frames == 0 || left.is_empty() || right.is_empty() {
            return;
        }
        let curve = read_param(block, params(), CURVE) as usize;
        let mode = read_param(block, params(), OVERSAMPLE) as usize;
        self.drive
            .set_target(db_to_lin(read_param(block, params(), DRIVE)));
        self.bias.set_target(read_param(block, params(), BIAS));
        self.output
            .set_target(db_to_lin(read_param(block, params(), OUTPUT)));
        self.mix.set_target(read_param(block, params(), MIX) * 0.01);
        for (i, weight) in self.weights.iter_mut().enumerate() {
            weight.set_target(if i == mode { 1.0 } else { 0.0 });
        }
        let frames = frames.min(left.len()).min(right.len());
        for (l, r) in left.iter_mut().zip(right).take(frames) {
            let drive = f64::from(self.drive.next_value());
            let bias = f64::from(self.bias.next_value());
            let output = self.output.next_value();
            let mix = self.mix.next_value();
            let weights = self.weights.each_mut().map(Smoother::next_value);
            for (sample, channel) in [l, r].into_iter().zip(&mut self.channels) {
                let x = if sample.is_finite() { *sample } else { 0.0 };
                let (wet, dry) = channel.sample(x, drive, bias, curve, weights, self.hp_a);
                let y = f64::from(dry) * (1.0 - f64::from(mix))
                    + f64::from(wet) * f64::from(output) * f64::from(mix);
                *sample = if y.is_finite() { y as f32 } else { 0.0 };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bypass, alloc_guard::assert_no_alloc};
    use std::f64::consts::{FRAC_1_SQRT_2, TAU};

    fn setup(values: &[(usize, f32)]) -> (Box<dyn Processor>, ParamBlock) {
        let mut processor = create();
        processor.set_sample_rate(48_000, 4096);
        let block = ParamBlock::from_descs(params());
        for &(slot, value) in values {
            block.set(slot, value);
        }
        (processor, block)
    }

    #[test]
    fn x2_curves_match_documented_transfer_at_nine_points() {
        assert_eq!(transfer(6, -0.2, 0.0), -0.25);
        assert_eq!(transfer(6, 0.2, 0.0), 0.25);
        let inputs = [-1.5, -1.0, -0.5, -0.25, 0.0, 0.25, 0.5, 1.0, 1.5];
        let expected: [[f64; 9]; 7] = [
            [
                -0.905148254,
                -0.761594156,
                -0.462117157,
                -0.244918662,
                0.0,
                0.244918662,
                0.462117157,
                0.761594156,
                0.905148254,
            ],
            [-1.0, -1.0, -0.5, -0.25, 0.0, 0.25, 0.5, 1.0, 1.0],
            [
                -FRAC_1_SQRT_2,
                -1.0,
                -FRAC_1_SQRT_2,
                -0.382683432,
                0.0,
                0.382683432,
                FRAC_1_SQRT_2,
                1.0,
                FRAC_1_SQRT_2,
            ],
            [
                -0.833654607,
                -0.604367777,
                -0.197375320,
                0.049958375,
                0.291312612,
                0.500520211,
                0.664036770,
                0.861723159,
                0.946806013,
            ],
            [1.5, 1.0, 0.5, 0.25, 0.0, 0.25, 0.5, 1.0, 1.5],
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.25, 0.5, 1.0, 1.5],
            [-1.0, -1.0, -0.5, -0.25, 0.0, 0.25, 0.5, 1.0, 1.0],
        ];
        for (curve, want) in expected.iter().enumerate() {
            for (&u, &value) in inputs.iter().zip(want) {
                let got = transfer(curve, u, 0.3);
                assert!(
                    (got - value).abs() <= 1e-6,
                    "curve {curve} at {u}: got {got}, want {value}"
                );
            }
        }
    }

    #[test]
    fn x2_dc_removed_with_nonzero_bias() {
        let (mut p, block) = setup(&[
            (CURVE, 3.0),
            (DRIVE, 0.0),
            (BIAS, 0.6),
            (OUTPUT, 0.0),
            (MIX, 100.0),
            (OVERSAMPLE, 0.0),
        ]);
        let mut l = vec![0.25; 48_000];
        let mut r = vec![-0.5; 48_000];
        assert_no_alloc(|| {
            for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
                p.process(a, b, a.len(), &block);
            }
        });
        let mean_l = l[43_200..].iter().map(|&x| f64::from(x)).sum::<f64>() / 4800.0;
        let mean_r = r[43_200..].iter().map(|&x| f64::from(x)).sum::<f64>() / 4800.0;
        assert!(mean_l.abs() < 1e-4, "left DC {mean_l}");
        assert!(mean_r.abs() < 1e-4, "right DC {mean_r}");
    }

    // One coherent 100 Hz grid period. Parseval minus the projections onto
    // legal harmonics counts *all* remaining energy, including Nyquist.
    fn power(x: &[f64], bin: usize) -> f64 {
        let (mut re, mut im) = (0., 0.);
        for (n, &v) in x.iter().enumerate() {
            let (s, c) = (TAU * (bin * n) as f64 / 480.).sin_cos();
            re += v * c;
            im += v * s;
        }
        let sides = if bin == 0 || bin == 240 { 1. } else { 2. };
        sides * (re * re + im * im) / 480_f64.powi(2)
    }

    #[test]
    fn j4_stepped_sweep_and_fold_harmonics() {
        for (mode, curve) in [(0., 2.), (2., 2.), (2., 0.)] {
            let (mut p, b) = setup(&[(CURVE, curve), (DRIVE, 6.), (OVERSAMPLE, mode)]);
            let mut worst = 0_f64;
            for bin in 1..=180 {
                let mut l = std::array::from_fn::<_, 1440, _>(|n| {
                    (0.5 * (TAU * (bin * n) as f64 / 480.).sin()) as f32
                });
                let mut r = l.map(|v| -v);
                assert_no_alloc(|| {
                    p.reset();
                    p.process(&mut l, &mut r, 1440, &b)
                });
                for samples in [l, r] {
                    // The FIRs settle within period one. Consecutive periods
                    // differ only by the decaying 10 Hz startup exponential;
                    // eliminate it without windowing out any spectral bins.
                    let a = (-TAU * 10. / 100.).exp();
                    let x = std::array::from_fn::<_, 480, _>(|i| {
                        (f64::from(samples[960 + i]) - a * f64::from(samples[480 + i])) / (1. - a)
                    });
                    assert!(power(&x, bin) > 0.02);
                    let total = x.iter().map(|v| v * v).sum::<f64>() / 480.;
                    let legal = (0..=240).step_by(bin).map(|k| power(&x, k)).sum::<f64>();
                    let residual = total - legal;
                    assert!(residual.is_finite() && residual >= -1e-12);
                    worst = worst.max(residual);
                    if mode == 2. && curve == 2. && bin == 10 {
                        // A pure 1 kHz sine has zero power in harmonics 3–7.
                        for (h, min) in [(3, 0.008), (5, 1e-6), (7, 1e-10)] {
                            assert!(power(&x, h * bin) > min);
                        }
                    }
                }
            }
            let db = 10. * worst.log10();
            println!("mode {mode}, curve {curve}: worst residual {db} dBFS");
            if mode == 0. {
                assert!(db > -30.);
            } else {
                assert!(db <= -70.);
            }
        }
    }

    #[test]
    fn biased_silence_and_curve_changes_are_silent() {
        for mode in [0., 1., 2.] {
            let (mut p, b) = setup(&[(CURVE, 3.), (BIAS, 1.), (OVERSAMPLE, mode)]);
            for curve in [3., 0., 3.] {
                b.set(CURVE, curve);
                let (mut l, mut r) = ([0.; 512], [0.; 512]);
                assert_no_alloc(|| p.process(&mut l, &mut r, 512, &b));
                assert!(l.iter().chain(&r).all(|&v| v == 0.));
            }
        }
    }

    #[test]
    fn interrupted_mode_fades_preserve_linear_signal() {
        let (mut p, b) = setup(&[(CURVE, 1.), (DRIVE, 0.), (OVERSAMPLE, 0.)]);
        let mut n = 0;
        for (mode, len) in [(0., 512), (1., 120), (2., 120), (1., 37), (0., 512)] {
            b.set(OVERSAMPLE, mode);
            let (mut l, mut r) = ([0.25; 512], [-0.5; 512]);
            assert_no_alloc(|| p.process(&mut l, &mut r, len, &b));
            for i in 0..len {
                if n >= 512 {
                    let decay = (-TAU * 10. * f64::from(n - 119) / 48000.).exp();
                    assert!((f64::from(l[i]) - 0.25 * decay).abs() < 1e-5);
                    assert!((f64::from(r[i]) + 0.5 * decay).abs() < 1e-5);
                }
                n += 1;
            }
        }
    }

    #[test]
    fn rectify_recovers_without_reset() {
        for curve in [4., 5.] {
            for mode in [0., 1., 2.] {
                for (gain, peak) in [(6., f32::MAX), (0., f32::MAX / 2.), (36., f32::MAX)] {
                    let (mut p, b) = setup(&[
                        (CURVE, curve),
                        (DRIVE, gain),
                        (OUTPUT, 12.),
                        (OVERSAMPLE, mode),
                    ]);
                    let mut l = [0.; 1024];
                    l[0] = peak;
                    l[512] = 0.25;
                    let mut r = l;
                    r[0] = -peak;
                    assert_no_alloc(|| p.process(&mut l, &mut r, 1024, &b));
                    for x in [l, r] {
                        assert!(x.iter().all(|v| v.is_finite()));
                        assert!(x[632] > 0.25 && x[632] < 100.);
                    }
                }
            }
        }
    }

    fn alias_dbfs(mode: f32, curve: f32) -> f64 {
        let (mut p, block) = setup(&[
            (CURVE, curve),
            (DRIVE, 6.0),
            (BIAS, 0.0),
            (OUTPUT, 0.0),
            (MIX, 100.0),
            (OVERSAMPLE, mode),
        ]);
        const N: usize = 48_000;
        const WARM: usize = 9_600;
        let mut l: Vec<f32> = (0..N + WARM)
            .map(|i| (TAU * 17_000.0 * i as f64 / 48_000.0).sin() as f32 * 0.5)
            .collect();
        let mut r = l.clone();
        assert_no_alloc(|| {
            for (a, b) in l.chunks_mut(4096).zip(r.chunks_mut(4096)) {
                p.process(a, b, a.len(), &block);
            }
        });
        let amp = |freq: usize| {
            let (mut re, mut im) = (0.0, 0.0);
            for (n, &x) in l[WARM..].iter().enumerate() {
                let (s, c) = (TAU * freq as f64 * n as f64 / 48_000.0).sin_cos();
                re += f64::from(x) * c;
                im -= f64::from(x) * s;
            }
            2.0 * re.hypot(im) / N as f64
        };
        assert!(amp(17_000) > 0.2);
        let mut worst = f64::NEG_INFINITY;
        for h in [3, 5, 7, 9, 11, 13, 15, 17] {
            let raw = h * 17_000;
            let m = raw % 48_000;
            let freq = if m > 24_000 { 48_000 - m } else { m };
            let db = 20.0 * (amp(freq) / 2.0_f64.sqrt()).log10();
            worst = worst.max(db);
        }
        worst
    }

    #[test]
    fn j4_alias_energy_below_minus_70_dbfs() {
        for curve in [0.0, 2.0] {
            let four = alias_dbfs(2.0, curve);
            assert!(four <= -70.0, "curve {curve} 4x alias {four} dBFS");
        }
        assert!(alias_dbfs(0.0, 2.0) > -30.0);
    }

    #[test]
    fn x2_latency_is_120_for_all_oversampling_modes() {
        for mode in [0.0, 1.0, 2.0] {
            let (mut p, block) = setup(&[
                (CURVE, 0.0),
                (DRIVE, 0.0),
                (BIAS, 0.0),
                (OUTPUT, 0.0),
                (MIX, 100.0),
                (OVERSAMPLE, mode),
            ]);
            let mut l = [0.0_f32; 512];
            let mut r = [0.0_f32; 512];
            l[0] = 0.1;
            r[0] = -0.1;
            assert_no_alloc(|| p.process(&mut l, &mut r, 512, &block));
            let peak = l
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .map(|(i, _)| i);
            assert_eq!(peak, Some(120));
            assert_eq!(p.latency_samples(), 120);
        }
    }

    #[test]
    fn x2_nonzero_settings_partition_invariant() {
        let (mut p, block) = setup(&[
            (CURVE, 2.0),
            (DRIVE, 18.0),
            (BIAS, 0.3),
            (OUTPUT, -6.0),
            (MIX, 65.0),
        ]);
        p.set_sample_rate(44_100, 4096);
        let input: Vec<f32> = (0..8197)
            .map(|i| (0.07 * i as f32).sin() * 0.6 + if i % 97 == 0 { 0.3 } else { 0.0 })
            .collect();
        let mut render = |size: usize, mode: f32| {
            block.set(OVERSAMPLE, mode);
            p.reset();
            let mut l = input.clone();
            let mut r: Vec<f32> = input.iter().map(|x| -0.7 * x).collect();
            assert_no_alloc(|| {
                for (a, b) in l.chunks_mut(size).zip(r.chunks_mut(size)) {
                    p.process(a, b, a.len(), &block);
                }
            });
            l.into_iter().chain(r).map(f32::to_bits).collect::<Vec<_>>()
        };
        for mode in [0.0, 1.0, 2.0] {
            let expected = render(4096, mode);
            for size in [64, 256, 480, 512] {
                assert_eq!(render(size, mode), expected, "mode {mode} size {size}");
            }
        }
    }

    #[test]
    fn x2_params_round_trip_bypass_and_extremes() {
        for desc in params() {
            assert_eq!(desc.check(), Ok(()), "{}", desc.key);
        }
        assert_eq!(params()[OVERSAMPLE].default, 2.0);
        let block = ParamBlock::from_descs(params());
        block.set(CURVE, 4.0);
        block.set(DRIVE, 24.0);
        block.set(BIAS, -0.5);
        block.set(OUTPUT, -3.0);
        block.set(MIX, 80.0);
        block.set(OVERSAMPLE, 1.0);
        let values = block.to_values(params());
        let restored = ParamBlock::from_values(params(), &values);
        assert_eq!(restored.to_values(params()), values);

        let mut bypass = Bypass::new(create());
        assert_eq!(bypass.latency_samples(), 120);
        let mut l = [0.0_f32; 512];
        let mut r = [0.0_f32; 512];
        l[0] = 0.25;
        r[0] = -0.25;
        bypass.set_enabled(false);
        assert_no_alloc(|| bypass.process(&mut l, &mut r, 512, &restored));
        let peak = l
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .map(|(i, _)| i);
        assert_eq!(peak, Some(120));

        let (mut p, block) = setup(&[
            (CURVE, 2.0),
            (DRIVE, 36.0),
            (BIAS, 1.0),
            (OUTPUT, 12.0),
            (MIX, 100.0),
            (OVERSAMPLE, 2.0),
        ]);
        let mut l = [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::MAX,
            -f32::MAX,
            0.5,
        ];
        let mut r = [-f32::MAX, 0.25, f32::NAN, 1.0, -1.0, f32::INFINITY];
        assert_no_alloc(|| {
            p.process(&mut l, &mut r, 6, &block);
            p.process(&mut l, &mut r, 0, &block);
            p.reset();
            p.process(&mut l, &mut r, 6, &block);
        });
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
    }
}
