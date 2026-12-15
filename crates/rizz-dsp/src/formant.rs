//! X8. V2's Peterson & Barney table, with continuous A/E/I/O/U at
//! morph 0/.25/.5/.75/1. Route synced modulation to `morph` in plain units.
//! The comb uses (1-D)/(1-feedback*D), D one fractional period: the
//! subtraction keeps notches at integer harmonics for either feedback sign.

use crate::{
    delay::{Controls, Line, blend, clean},
    util::DEFAULT_SAMPLE_RATE,
    zdf::{Filter, FilterParams, Mode, Zdf},
};
use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};

const MORPH: ParamDesc = ParamDesc {
    key: "morph",
    name: "A-E-I-O-U",
    min: 0.,
    max: 1.,
    default: 0.,
    scale: ParamScale::Linear,
    unit: ParamUnit::None,
    smoothing_ms: 5.,
    choices: &[],
};
static PARAMS: [ParamDesc; 8] = [
    ParamDesc {
        key: "mode",
        name: "Mode",
        choices: &["vowel", "comb"],
        ..MORPH
    },
    MORPH,
    ParamDesc {
        key: "shift_st",
        name: "Shift (semitones)",
        min: -12.,
        max: 12.,
        smoothing_ms: 30.,
        ..MORPH
    },
    ParamDesc {
        key: "resonance",
        name: "Resonance",
        default: 0.8,
        ..MORPH
    },
    ParamDesc {
        key: "tuning",
        name: "Tuning",
        choices: &["frequency", "note"],
        smoothing_ms: 30.,
        ..MORPH
    },
    ParamDesc {
        key: "frequency_hz",
        name: "Comb frequency",
        unit: ParamUnit::Hz,
        min: 20.,
        max: 5000.,
        default: 220.,
        scale: ParamScale::Log,
        smoothing_ms: 30.,
        ..MORPH
    },
    ParamDesc {
        key: "note",
        name: "Comb note",
        min: 16.,
        max: 111.,
        default: 69.,
        smoothing_ms: 30.,
        ..MORPH
    },
    ParamDesc {
        key: "feedback",
        name: "Feedback",
        min: -0.95,
        max: 0.95,
        smoothing_ms: 20.,
        ..MORPH
    },
];
#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}
struct Formant {
    controls: Controls<8>,
    channels: [(Zdf, Line); 2],
    rate: f32,
}
impl Formant {
    fn new(sr: u32) -> Self {
        let sr = sr.clamp(44100, 192000);
        Self {
            controls: Controls::new(&PARAMS, sr),
            channels: std::array::from_fn(|_| (Zdf::prepare(sr), Line::new(sr as usize / 20))),
            rate: sr as f32,
        }
    }
}
#[must_use]
pub fn create() -> Box<dyn Processor> {
    Box::new(Formant::new(DEFAULT_SAMPLE_RATE))
}
impl Processor for Formant {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }
    fn latency_samples(&self) -> u32 {
        0
    }
    fn set_sample_rate(&mut self, sr: u32, _: usize) {
        *self = Self::new(sr);
    }
    fn reset(&mut self) {
        self.controls.reset();
        for (filter, line) in &mut self.channels {
            filter.reset();
            line.reset();
        }
    }
    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, b: &ParamBlock) {
        self.controls.update(b);
        for (l, r) in left.iter_mut().zip(right).take(frames) {
            let [mode, vowel, shift, resonance, tuning, hz, note, feedback] = self.controls.tick();
            let period = self.rate / blend(hz, 440. * ((note - 69.) / 12.).exp2(), tuning);
            let p = FilterParams {
                mode: Mode::Formant,
                cascade: false,
                cutoff_hz: 1000. * (shift / 12.).exp2(),
                resonance,
                drive_db: 0.,
                vowel,
                negative_feedback: false,
            };
            for ((filter, line), x) in self.channels.iter_mut().zip([l, r]) {
                let input = clean(*x);
                let delayed = line.linear(period);
                let state = input + feedback * delayed;
                line.push(state);
                *x = clean(blend(filter.process(input, p), state - delayed, mode));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bypass, alloc_guard::assert_no_alloc};
    fn impulse(b: &ParamBlock) -> Vec<f32> {
        let mut x = vec![0.; 8192];
        x[0] = 1.;
        create().process(&mut x, &mut [0.; 8192], 8192, b);
        x
    }
    fn magnitude(x: &[f32], hz: f64) -> f64 {
        let (mut re, mut im) = (0., 0.);
        for (i, &a) in x.iter().enumerate() {
            let (s, c) = (std::f64::consts::TAU * hz * i as f64 / 48000.).sin_cos();
            re += c * f64::from(a);
            im += s * f64::from(a);
        }
        re.hypot(im)
    }
    #[test]
    fn vowel_peaks() {
        // Peterson & Barney (1952), Table II, men. Also halfway A-E and octave shifts.
        let b = ParamBlock::from_descs(params());
        b.set(3, 1.);
        for (m, st, centers) in [
            (0., 0., [730., 1090., 2440.]),
            (0.25, 0., [530., 1840., 2480.]),
            (0.5, 0., [270., 2290., 3010.]),
            (0.75, 0., [570., 840., 2410.]),
            (1., 0., [300., 870., 2240.]),
            (0.125, 0., [630., 1465., 2460.]),
            (0., 12., [1460., 2180., 4880.]),
            (1., -12., [150., 435., 1120.]),
        ] {
            b.set(1, m);
            b.set(2, st);
            let x = impulse(&b);
            for hz in centers {
                let (offset, peak) = (-12..=12)
                    .map(|i| (i, magnitude(&x, hz * (1. + f64::from(i) / 100.))))
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .unwrap();
                assert!(
                    (-5..=5).contains(&offset) && peak > 0.2,
                    "{hz} {offset} {peak}"
                );
            }
        }
    }
    #[test]
    fn comb_notches() {
        let b = ParamBlock::from_descs(params());
        b.set(0, 1.);
        b.set(5, 500.);
        for (tuning, f) in [(0., 500.), (1., 440.)] {
            b.set(4, tuning);
            for feedback in [-0.6, 0.6] {
                b.set(7, feedback);
                let x = impulse(&b);
                for k in 1..=4 {
                    let hz = f * f64::from(k);
                    let center = magnitude(&x, hz);
                    assert!(
                        center < 0.02
                            && center < magnitude(&x, hz * 0.99)
                            && center < magnitude(&x, hz * 1.01)
                    );
                }
                assert!(
                    (magnitude(&x, f / 2.) - if feedback > 0. { 1.25 } else { 5. }).abs() < 0.02
                );
            }
        }
    }
    #[test]
    fn r_rt_01_morph_partition_and_bypass() {
        assert!(params().iter().all(|d| d.check().is_ok()));
        let render = |size, on| {
            let mut p = Bypass::new(create());
            p.set_enabled(on);
            let b = ParamBlock::from_descs(params());
            let mut x = [0.25; 4096];
            let mut y = [0.; 4096];
            assert_no_alloc(|| {
                p.reset();
                p.process(&mut [0.], &mut [0.], 1, &b);
                b.set(1, 1.);
                for (a, c) in x.chunks_mut(size).zip(y.chunks_mut(size)) {
                    p.process(a, c, a.len(), &b);
                }
            });
            assert_eq!(y, [0.; 4096]);
            x
        };
        assert_eq!(render(64, false), [0.25; 4096]);
        let expected = render(4096, true);
        assert!(expected.windows(2).all(|w| (w[1] - w[0]).abs() < 0.05));
        for n in [64, 256, 480, 512] {
            assert_eq!(render(n, true), expected);
        }
    }
}
