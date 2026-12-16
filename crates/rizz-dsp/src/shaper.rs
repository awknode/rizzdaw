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
//! The nonlinear stage subtracts its zero-input offset before decimation
//! (only nonzero for Asymmetric), so bias edits don't excite silence.
//! The wet signal passes
//! a one-pole DC blocker at 10 Hz (`a = exp(-2π·10/fs)`,
//! `y[n] = a·(y[n-1] + x[n] - x[n-1])`), then output gain and mix against the
//! delayed dry signal. All modes share 40 frames before shaping and 80
//! afterwards, keeping both audio and drive/bias/curve timing aligned.

use std::f64::consts::{FRAC_PI_2, TAU};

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

// X0's half-band transition straddles Nyquist. Here the nonlinear stage
// can put a strong third harmonic just *above* Nyquist. Spend more of the
// 120-frame budget on decimation, with cutoff at 0.475 fs and a four-term
// Blackman-Harris window (first null at +/- 4/160 fs). Design off-thread.
struct Filters {
    up: [[f64; 80]; 3],
    down: [f64; 321],
}

impl Filters {
    fn new() -> Self {
        fn tap(time: f64, radius: f64, bandwidth: f64) -> f64 {
            let a = TAU * 0.5 * time / radius;
            let w =
                0.35875 + 0.48829 * a.cos() + 0.14128 * (2. * a).cos() + 0.01168 * (3. * a).cos();
            let x = TAU * 0.5 * time * bandwidth;
            if time == 0. {
                bandwidth
            } else {
                w * bandwidth * x.sin() / x
            }
        }
        let up = std::array::from_fn(|phase| {
            let taps =
                std::array::from_fn(|i| tap(i as f64 - 40. + 0.25 * (phase + 1) as f64, 40., 1.));
            let dc = taps.iter().sum::<f64>();
            taps.map(|v| v / dc)
        });
        // Half of the symmetric 641-tap response, centre first.
        let down = std::array::from_fn(|i| 0.25 * tap(i as f64 * 0.25, 80., 0.95));
        Self { up, down }
    }
}

const PACKET: usize = 8;

struct Frame {
    drive: f64,
    bias: f64,
    offset: f64,
    output: f64,
    mix: f64,
    weights: [f64; 3],
}

// Store the four phases separately, newest frame first. Each lane computes
// one output frame in the original tap order, never part of a reduction.
struct Channel {
    input: [f64; 120 + PACKET],
    shaped: [[f64; 160 + PACKET]; 4],
    dc: f64,
}

impl Channel {
    fn new() -> Self {
        Self {
            input: [0.; 120 + PACKET],
            shaped: [[0.; 160 + PACKET]; 4],
            dc: 0.,
        }
    }

    fn reset(&mut self) {
        *self = Self::new();
    }

    fn process<const N: usize>(
        &mut self,
        audio: &mut [f32; N],
        params: &[Frame; N],
        filters: &Filters,
        curve: usize,
        hp_a: f64,
    ) {
        const { assert!(N > 0 && N <= PACKET) };
        self.input.copy_within(..120, N);
        for (dst, &sample) in self.input.iter_mut().zip(audio.iter().rev()) {
            *dst = if sample.is_finite() {
                f64::from(sample)
            } else {
                0.
            };
        }
        let mut sums = [[std::iter::empty::<f64>().sum::<f64>(); N]; 3];
        for (row, taps) in sums.iter_mut().zip(&filters.up) {
            for (i, &tap) in taps.iter().enumerate() {
                for (k, sum) in row.iter_mut().enumerate() {
                    *sum += tap * self.input[i + k];
                }
            }
        }
        for phase in &mut self.shaped {
            phase.copy_within(..160, N);
        }
        for (k, p) in params.iter().rev().enumerate() {
            let shape = |x| transfer(curve, p.drive * x, p.bias) - p.offset;
            self.shaped[3][k] = shape(self.input[40 + k]);
            for (dest, sum) in self.shaped[..3].iter_mut().rev().zip(&sums) {
                dest[k] = shape(sum[k]);
            }
        }

        // Scalar centre 323 is phase 3, frame 80. Expand offsets 4j-3,
        // 4j-2, 4j-1, 4j in pairs, retaining both ordered sums per lane.
        let [three_quarters, half, quarter, whole] = &self.shaped;
        let down = &filters.down;
        let mut even: [f64; N] = std::array::from_fn(|k| whole[80 + k] * down[0]);
        let mut odd = [0.; N];
        for j in 1..=80 {
            let a = 80 - j;
            let b = 80 + j;
            for k in 0..N {
                even[k] += down[4 * j - 2] * (half[a + 1 + k] + half[b + k]);
                odd[k] += down[4 * j - 3] * (quarter[a + 1 + k] + three_quarters[b + k]);
                even[k] += down[4 * j] * (whole[a + k] + whole[b + k]);
                odd[k] += down[4 * j - 1] * (three_quarters[a + 1 + k] + quarter[b + k]);
            }
        }
        // Only the DC blocker feeds back. Advance it in chronological order.
        for ((dst, p), k) in audio.iter_mut().zip(params).zip((0..N).rev()) {
            let [a, b, c] = p.weights;
            let wet = a * whole[80 + k] + b * (2. * even[k]) + c * (even[k] + odd[k]);
            let high = Self::output(&mut self.dc, wet, hp_a);
            let y = self.input[120 + k] * (1. - p.mix) + high * p.output * p.mix;
            *dst = y.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
        }
    }

    #[inline]
    fn output(dc: &mut f64, wet: f64, hp_a: f64) -> f64 {
        // Equivalent one-pole in DC-estimate form. Don't integrate corrupt
        // spikes above the f32 power range into a seconds-long DC tail.
        let high = hp_a * (wet - *dc);
        if wet * wet <= f64::from(f32::MAX) {
            *dc = wet - high;
        }
        if dc.abs() < 1e-30 {
            *dc = 0.;
        }
        high
    }
}

struct Shaper {
    drive: Smoother,
    bias: Smoother,
    output: Smoother,
    mix: Smoother,
    weights: [Smoother; 3],
    mode: Option<usize>,
    filters: Filters,
    hp_a: f64,
    channels: [Channel; 2],
}

/// Creates a stereo shaper processor off the audio thread.
#[must_use]
pub fn create() -> Box<dyn Processor> {
    Box::new(new_shaper())
}

fn new_shaper() -> Shaper {
    let ramp = Smoother::new(0.0, 0);
    let mut shaper = Shaper {
        drive: ramp,
        bias: ramp,
        output: ramp,
        mix: ramp,
        weights: [ramp; 3],
        mode: None,
        filters: Filters::new(),
        hp_a: 0.0,
        channels: [Channel::new(), Channel::new()],
    };
    shaper.set_sample_rate(DEFAULT_SAMPLE_RATE, 0);
    shaper
}

impl Shaper {
    fn packet<const N: usize>(&mut self, left: &mut [f32; N], right: &mut [f32; N], curve: usize) {
        let params: [Frame; N] = std::array::from_fn(|_| {
            let bias = f64::from(self.bias.next_value());
            Frame {
                drive: f64::from(self.drive.next_value()),
                bias,
                offset: if curve == 3 { bias.tanh() } else { 0. },
                output: f64::from(self.output.next_value()),
                mix: f64::from(self.mix.next_value()),
                weights: self
                    .weights
                    .each_mut()
                    .map(Smoother::next_value)
                    .map(f64::from),
            }
        });
        for (channel, audio) in self.channels.iter_mut().zip([left, right]) {
            channel.process(audio, &params, &self.filters, curve, self.hp_a);
        }
    }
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
        self.mode = None;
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
        if self.mode != Some(mode) {
            for (i, weight) in self.weights.iter_mut().enumerate() {
                // Restart even an outgoing path whose target remains zero.
                weight.snap(weight.current());
                weight.set_target(if i == mode { 1.0 } else { 0.0 });
            }
            self.mode = Some(mode);
        }
        let frames = frames.min(left.len()).min(right.len());
        let (left, tail_l) = left[..frames].as_chunks_mut::<PACKET>();
        let (right, tail_r) = right[..frames].as_chunks_mut::<PACKET>();
        for (l, r) in left.iter_mut().zip(right) {
            self.packet(l, r, curve);
        }
        for (l, r) in tail_l.iter_mut().zip(tail_r) {
            self.packet(std::array::from_mut(l), std::array::from_mut(r), curve);
        }
    }
}

#[cfg(test)]
mod scalar_oracle;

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
    fn biased_step_follows_ten_hz_pole_with_silent_neighbour() {
        for mode in [0., 1., 2.] {
            let (mut p, b) = setup(&[(CURVE, 3.), (BIAS, 0.6), (DRIVE, 0.), (OVERSAMPLE, mode)]);
            let mut l = [0.25; 4096];
            let mut r = [0.; 4096];
            assert_no_alloc(|| p.process(&mut l, &mut r, 4096, &b));
            assert!(r.iter().all(|&v| v == 0.));
            // At 1x the first response equals the offset-corrected step
            // times one pole factor. Once the FIR settles, each mode loses
            // exp(-pi/2) in amplitude over a quarter of a 10 Hz period.
            if mode == 0. {
                let step = 0.85_f64.tanh() - 0.6_f64.tanh();
                assert!((f64::from(l[120]) - step * (-TAU * 10. / 48000.).exp()).abs() < 1e-6);
            }
            assert!(l[300] > 0.1);
            assert!((f64::from(l[1500] / l[300]) - (-FRAC_PI_2).exp()).abs() < 1e-6);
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
    fn fade_matches_aligned_path_mix_on_both_channels() {
        // Use fixed-mode audio as basis signals. Integrate away their HP
        // response, mix using analytic ramp positions, then reapply the pole.
        let render = |mode: f32, switch: bool| {
            let (mut p, b) = setup(&[(CURVE, 2.), (DRIVE, 18.), (OVERSAMPLE, mode)]);
            let mut l = std::array::from_fn::<_, 872, _>(|i| (0.91 * i as f32).sin() * 0.7);
            let mut r = l.map(|v| -0.61 * v);
            let mut start = 0;
            for (end, target) in [(512, 0.), (632, 1.), (872, 2.)] {
                if switch {
                    b.set(OVERSAMPLE, target);
                }
                assert_no_alloc(|| {
                    p.process(&mut l[start..end], &mut r[start..end], end - start, &b)
                });
                start = end;
            }
            [l, r]
        };
        let paths = [0., 1., 2.].map(|mode| render(mode, false));
        let a = (-TAU * 10. / 48000.).exp();
        for (ch, actual) in render(0., true).iter().enumerate() {
            let mut sum = [0.; 3];
            let mut dc = 0.;
            for (i, &y) in actual.iter().enumerate() {
                let t = (i.saturating_add(1).saturating_sub(512)) as f64 / 240.;
                let weights = if t <= 0.5 {
                    [1. - t, t, 0.]
                } else {
                    [(1.5 - t) * 0.5, (1.5 - t) * 0.5, t - 0.5]
                };
                let mut wet = 0.;
                for k in 0..3 {
                    let v = f64::from(paths[k][ch][i]) / a;
                    wet += weights[k] * (v + sum[k]);
                    sum[k] += (1. - a) * v;
                }
                assert!(
                    (f64::from(y) - a * (wet - dc)).abs() < 1e-6,
                    "channel {ch}, frame {i}"
                );
                dc += (1. - a) * (wet - dc);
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
    fn timed_edits_survive_processor_handover_and_replay() {
        let (mut p, b) = setup(&[]);
        let mut spare = create();
        spare.set_sample_rate(48000, 4096);
        let mut render = |size: usize, handover: bool| {
            let mut l: Vec<_> = (0..8197).map(|i| (i as f32 * 0.11).sin() * 0.42).collect();
            let mut r: Vec<_> = (0..8197).map(|i| (i as f32 * 0.23).cos() * 0.27).collect();
            assert_no_alloc(|| {
                p.reset();
                let mut start = 0;
                for (end, mode, drive, bias, curve) in [
                    (1097, 0., 0., -0.7, 3.),
                    (1217, 1., 12., 0.5, 3.),
                    (1253, 2., 24., 1., 3.),
                    (1321, 0., 6., -1., 2.),
                    (8197, 2., 9., 0.35, 3.),
                ] {
                    b.set(OVERSAMPLE, mode);
                    b.set(DRIVE, drive);
                    b.set(BIAS, bias);
                    b.set(CURVE, curve);
                    b.set(OUTPUT, -0.5 * drive);
                    b.set(MIX, 75. + 10. * bias);
                    for (a, c) in l[start..end]
                        .chunks_mut(size)
                        .zip(r[start..end].chunks_mut(size))
                    {
                        let active = if handover && start >= 1253 {
                            &mut spare
                        } else {
                            &mut p
                        };
                        active.process(a, c, a.len(), &b);
                    }
                    if handover && end == 1253 {
                        // As in a plan swap, move the instance (including
                        // in-flight ramps and filter state), retire later.
                        std::mem::swap(&mut p, &mut spare);
                    }
                    start = end;
                }
                if handover {
                    std::mem::swap(&mut p, &mut spare);
                }
            });
            l.into_iter().chain(r).map(f32::to_bits).collect::<Vec<_>>()
        };
        let reference = render(1, false);
        for size in [64, 256, 480, 512, 4096] {
            assert_eq!(render(size, true), reference);
        }
    }

    #[test]
    fn delayed_dry_nulls() {
        for bypassed in [false, true] {
            let (p, b) = setup(&[
                (CURVE, 3.),
                (BIAS, 0.8),
                (MIX, if bypassed { 100. } else { 0. }),
            ]);
            let mut fx = Bypass::new(p);
            fx.set_enabled(!bypassed);
            let l = std::array::from_fn::<_, 512, _>(|n| n as f32 / 512.);
            let r = l.map(|v| 0.4 - v);
            let (mut a, mut c) = (l, r);
            assert_no_alloc(|| fx.process(&mut a, &mut c, 512, &b));
            for (input, output) in [(l, a), (r, c)] {
                assert_eq!(&output[..120], &[0.; 120]);
                assert_eq!(&output[120..], &input[..392]);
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
