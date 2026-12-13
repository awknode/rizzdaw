//! Tape, tube and soft saturation. The drive stage, tone circuit and wet/dry
//! controls also power [`crate::distortion`].

use std::f64::consts::{PI, TAU};

use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};

use crate::Smoother;
use crate::util::{DEFAULT_SAMPLE_RATE, db_to_lin, read_param};

const MODE: usize = 0;
const DRIVE: usize = 1;
const TONE: usize = 2;
const MIX: usize = 3;
const OUTPUT: usize = 4;

pub(crate) const fn drive_params(
    modes: &'static [&'static str],
    max_drive: f32,
    drive: f32,
    trim: f32,
) -> [ParamDesc; 5] {
    let gain = ParamDesc {
        key: "drive_db",
        name: "Drive",
        unit: ParamUnit::Db,
        min: 0.0,
        max: max_drive,
        default: drive,
        scale: ParamScale::Db,
        smoothing_ms: 20.0,
        choices: &[],
    };
    let mix = ParamDesc {
        key: "mix",
        name: "Mix",
        unit: ParamUnit::Percent,
        min: 0.0,
        max: 100.0,
        default: 100.0,
        scale: ParamScale::Linear,
        smoothing_ms: 20.0,
        choices: &[],
    };
    [
        ParamDesc {
            key: "mode",
            name: "Mode",
            unit: ParamUnit::None,
            min: 0.0,
            max: modes.len() as f32 - 1.0,
            default: 0.0,
            scale: ParamScale::Linear,
            smoothing_ms: 0.0,
            choices: modes,
        },
        gain,
        ParamDesc {
            key: "tone",
            name: "Tone",
            min: -100.0,
            default: 0.0,
            ..mix
        },
        mix,
        ParamDesc {
            key: "output_db",
            name: "Output",
            min: -24.0,
            max: 12.0,
            default: trim,
            ..gain
        },
    ]
}

static PARAMS: [ParamDesc; 5] = drive_params(&["tape", "tube", "soft"], 24.0, 6.0, -3.0);

/// Stable parameter slots and mode tokens for Saturation.
#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

/// Creates a stereo saturator off the audio thread.
#[must_use]
pub fn create() -> Box<dyn Processor> {
    drive_stage(&PARAMS, [tape, tube, soft])
}

// Each curve returns (transfer function, continuous antiderivative).
// Tape has a broad, nearly linear centre and a cubic knee up to ±1.5.
fn tape(x: f64) -> (f64, f64) {
    if x.abs() >= 1.5 {
        (x.signum(), x.abs() - 0.5625)
    } else {
        let xx = x * x;
        (x * (1.0 - 4.0 * xx / 27.0), xx * (0.5 - xx / 27.0))
    }
}

// Asymmetric headroom generates even harmonics without biasing silence.
fn tube(x: f64) -> (f64, f64) {
    let limit = if x < 0.0 { 0.6 } else { 1.2 };
    let a = x.abs();
    if a >= 2.0 * limit {
        (x.signum() * limit, limit * (a - 2.0 * limit / 3.0))
    } else {
        let t = a / limit;
        (x * (1.0 - t / 4.0), x * x * (0.5 - t / 12.0))
    }
}

fn soft(x: f64) -> (f64, f64) {
    let r = (1.0 + x * x).sqrt();
    // x²/(r+1) = r-1 without cancellation near silence.
    (x / r, x * x / (r + 1.0))
}

type Curve = fn(f64) -> (f64, f64);

/// First-order antiderivative antialiasing: integrate the shaper over
/// the line between successive driven samples instead of point sampling
/// it. The midpoint limit avoids ill-conditioned differences on quiet or
/// nearly constant inputs. There is no lookahead or whole-sample delay.
fn average(curve: Curve, a: f64, b: f64) -> f64 {
    if (b - a).abs() < 1e-6 {
        curve((a + b) * 0.5).0
    } else {
        (curve(b).1 - curve(a).1) / (b - a)
    }
}

#[derive(Clone, Copy, Default)]
struct Channel {
    previous: f64,
    dc: f64,
    low: f64,
}

struct DriveStage<const N: usize> {
    descs: &'static [ParamDesc; 5],
    curves: [Curve; N],
    weights: [Smoother; N],
    drive: Smoother,
    tone: Smoother,
    mix: Smoother,
    output: Smoother,
    dc_coeff: f64,
    low_coeff: f64,
    channels: [Channel; 2],
}

pub(crate) fn drive_stage<const N: usize>(
    descs: &'static [ParamDesc; 5],
    curves: [Curve; N],
) -> Box<dyn Processor> {
    let ramp = Smoother::new(0.0, 0);
    let mut stage = DriveStage {
        descs,
        curves,
        weights: [ramp; N],
        drive: ramp,
        tone: ramp,
        mix: ramp,
        output: ramp,
        dc_coeff: 0.0,
        low_coeff: 0.0,
        channels: [Channel::default(); 2],
    };
    stage.set_sample_rate(DEFAULT_SAMPLE_RATE, 0);
    Box::new(stage)
}

impl<const N: usize> Processor for DriveStage<N> {
    fn params(&self) -> &'static [ParamDesc] {
        self.descs
    }

    fn set_sample_rate(&mut self, sample_rate: u32, _max_block: usize) {
        let sr = f64::from(sample_rate.max(1));
        self.dc_coeff = 1.0 - (-TAU * 8.0 / sr).exp();
        let g = (PI * (1600.0 / sr).min(0.45)).tan();
        self.low_coeff = g / (1.0 + g);
        for w in &mut self.weights {
            w.set_ramp_ms(5.0, sample_rate);
        }
        self.drive
            .set_ramp_ms(self.descs[DRIVE].smoothing_ms, sample_rate);
        self.tone
            .set_ramp_ms(self.descs[TONE].smoothing_ms, sample_rate);
        self.mix
            .set_ramp_ms(self.descs[MIX].smoothing_ms, sample_rate);
        self.output
            .set_ramp_ms(self.descs[OUTPUT].smoothing_ms, sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        self.channels = [Channel::default(); 2];
        for w in &mut self.weights {
            w.reset();
        }
        self.drive.reset();
        self.tone.reset();
        self.mix.reset();
        self.output.reset();
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, params: &ParamBlock) {
        let read = |i| read_param(params, self.descs, i);
        let mode = read(MODE) as usize;
        for (i, w) in self.weights.iter_mut().enumerate() {
            w.set_target(if i == mode { 1.0 } else { 0.0 });
        }
        self.drive.set_target(db_to_lin(read(DRIVE)));
        self.tone.set_target(read(TONE) * 0.009);
        self.mix.set_target(read(MIX) * 0.01);
        self.output.set_target(db_to_lin(read(OUTPUT)));

        for (l, r) in left.iter_mut().zip(right).take(frames) {
            let drive = f64::from(self.drive.next_value());
            let tone = f64::from(self.tone.next_value());
            let mix = self.mix.next_value();
            let output = self.output.next_value();
            let weights = self.weights.each_mut().map(Smoother::next_value);
            for (sample, ch) in [l, r].into_iter().zip(&mut self.channels) {
                if !sample.is_finite() {
                    *sample = 0.0;
                }
                let x = f64::from(*sample) * drive;
                let mut wet = 0.0;
                for (&curve, weight) in self.curves.iter().zip(weights) {
                    if weight > 0.0 {
                        wet += f64::from(weight) * average(curve, ch.previous, x);
                    }
                }
                ch.previous = x;

                // Reject DC (especially after tube), then a complementary
                // one-pole split at 1.6 kHz for the bipolar high shelf.
                ch.dc += self.dc_coeff * (wet - ch.dc);
                wet -= ch.dc;
                let v = self.low_coeff * (wet - ch.low);
                let low = v + ch.low;
                ch.low = low + v;
                wet += tone * (wet - low);
                *sample = (1.0 - mix) * *sample + mix * output * wet as f32;
            }
        }
    }
}

#[cfg(test)]
use crate::alloc_guard;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{distortion, imager};
    use proptest::prelude::*;

    fn sine(hz: f64, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (TAU * hz * i as f64 / 48_000.0).sin() as f32)
            .collect()
    }

    fn amplitude(data: &[f32], hz: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, &x) in data.iter().enumerate() {
            let (s, c) = (TAU * hz * i as f64 / 48_000.0).sin_cos();
            re += f64::from(x) * c;
            im += f64::from(x) * s;
        }
        2.0 * re.hypot(im) / data.len() as f64
    }

    #[test]
    fn harmonic_signature_and_dc_rejection() {
        let mut thirds = Vec::new();
        for mode in 0..3 {
            let mut p = create();
            let block = ParamBlock::from_descs(p.params());
            block.set(MODE, mode as f32);
            let mut left = sine(500.0, 24_000);
            let mut right = vec![0.0; left.len()];
            p.process(&mut left, &mut right, 24_000, &block);
            assert!(right.iter().all(|&x| x == 0.0));
            let steady = &left[19_200..];
            assert!(amplitude(steady, 0.0) < 1e-5);
            let even = amplitude(steady, 1000.0);
            if mode == 1 {
                assert!(even > 0.05, "missing tube second harmonic: {even}");
            } else {
                assert!(even < 1e-5, "unexpected even harmonics: {even}");
            }
            thirds.push(amplitude(steady, 1500.0));
        }
        assert!(
            thirds[0] > thirds[2] + 0.02 && thirds[2] > 0.04,
            "{thirds:?}"
        );
    }

    #[test]
    fn clip_reduces_folded_third_harmonic() {
        // At 11 kHz the third folds down from 33 kHz to 15 kHz. Compare
        // against point sampling at matched drive, normalized by fundamental.
        let mut p = distortion::create();
        let block = ParamBlock::from_descs(p.params());
        block.set(MODE, 1.0);
        let mut left = sine(11_000.0, 9600);
        let point: Vec<_> = left
            .iter()
            .map(|x| (x * db_to_lin(18.0)).clamp(-1.0, 1.0))
            .collect();
        p.process(&mut left, &mut [0.0; 9600], 9600, &block);
        let ratio = |x: &[f32]| amplitude(x, 15_000.0) / amplitude(x, 11_000.0);
        assert!(ratio(&left[4800..]) < 0.6 * ratio(&point[4800..]));
    }

    #[test]
    fn dry_is_exact_and_tone_shelves_the_top_end() {
        for mut p in [create(), distortion::create()] {
            let block = ParamBlock::from_descs(p.params());
            let mut render = |tone, mix| {
                p.reset();
                block.set(TONE, tone);
                block.set(MIX, mix);
                let mut left = sine(8000.0, 4800);
                p.process(&mut left, &mut [0.0; 4800], 4800, &block);
                left
            };
            assert_eq!(render(100.0, 0.0), sine(8000.0, 4800));
            let dark = amplitude(&render(-100.0, 100.0), 8000.0);
            let bright = amplitude(&render(100.0, 100.0), 8000.0);
            assert!(bright > 5.0 * dark);
        }
    }

    #[test]
    fn color_processors_are_realtime_safe_and_block_independent() {
        for mut p in [create(), distortion::create(), imager::create()] {
            assert_eq!(p.latency_samples(), 0);
            let descs = p.params();
            assert!(descs.iter().all(|d| d.check().is_ok()));
            p.set_sample_rate(44_100, 2048);
            let mut render = |chunk| {
                let block = ParamBlock::from_descs(descs);
                let mut left = sine(441.0, 8192);
                let mut right = sine(700.0, 8192);
                alloc_guard::assert_no_alloc(|| p.reset());
                for (i, (l, r)) in left
                    .chunks_mut(2048)
                    .zip(right.chunks_mut(2048))
                    .enumerate()
                {
                    for (j, d) in descs.iter().enumerate() {
                        block.set(
                            j,
                            match i {
                                0 => d.default,
                                1 => d.max,
                                2 => d.min,
                                _ => (d.min + d.max) * 0.5,
                            },
                        );
                    }
                    for (a, b) in l.chunks_mut(chunk).zip(r.chunks_mut(chunk)) {
                        alloc_guard::assert_no_alloc(|| p.process(a, b, a.len(), &block));
                    }
                }
                (left, right)
            };
            assert_eq!(render(2048), render(37));
        }
    }

    proptest! {
        #[test]
        fn finite_on_noise(values in prop::array::uniform5(0.0f32..=1.0),
                           noise in prop::array::uniform32(-4.0f32..=4.0)) {
            for mut p in [create(), distortion::create(), imager::create()] {
                let block = ParamBlock::from_descs(p.params());
                for (i, d) in p.params().iter().enumerate() {
                    block.set(i, d.denormalize(values[i]));
                }
                let mut l = noise;
                let mut r = noise.map(|x| -x);
                p.process(&mut l, &mut r, 32, &block);
                prop_assert!(l.into_iter().chain(r).all(|x| x.is_finite() && x.abs() < 32.0));
            }
        }
    }
}
