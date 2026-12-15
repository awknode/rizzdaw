//! X6. A 257-point Blackman-windowed Hilbert FIR gives an exact 128-frame
//! centre delay (2.67 ms at 48 kHz), trading rejection near DC and Nyquist
//! for a short, fixed delay. Odd antisymmetry leaves just 64 products.
//! Dry, ring and in-phase paths all use the same centre time.

use crate::delay::{Controls, blend, clean};
use crate::util::DEFAULT_SAMPLE_RATE;
use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};
use std::f64::consts::{PI, TAU};

const BASE: ParamDesc = ParamDesc {
    key: "shift_hz",
    name: "Shift",
    unit: ParamUnit::Hz,
    min: -2000.,
    max: 2000.,
    default: 0.,
    scale: ParamScale::Linear,
    smoothing_ms: 30.,
    choices: &[],
};
static PARAMS: [ParamDesc; 6] = [
    ParamDesc {
        key: "mode",
        name: "Mode",
        unit: ParamUnit::None,
        min: 0.,
        max: 1.,
        choices: &["shift", "ring"],
        smoothing_ms: 10.,
        ..BASE
    },
    BASE,
    ParamDesc {
        key: "fine_hz",
        name: "Fine",
        min: -10.,
        max: 10.,
        ..BASE
    },
    ParamDesc {
        key: "carrier_hz",
        name: "Ring carrier",
        min: 1.,
        max: 5000.,
        default: 440.,
        scale: ParamScale::Log,
        ..BASE
    },
    ParamDesc {
        key: "feedback",
        name: "Feedback",
        unit: ParamUnit::Percent,
        min: 0.,
        max: 90.,
        smoothing_ms: 20.,
        ..BASE
    },
    ParamDesc {
        key: "mix",
        name: "Mix",
        unit: ParamUnit::Percent,
        min: 0.,
        max: 100.,
        default: 100.,
        smoothing_ms: 20.,
        ..BASE
    },
];
#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

#[derive(Clone, Copy)]
struct Channel {
    history: [f32; 256],
    dry: [f32; 128],
    last: f32,
}
const EMPTY: Channel = Channel {
    history: [0.; 256],
    dry: [0.; 128],
    last: 0.,
};
struct Shift {
    controls: Controls<6>,
    rate: f64,
    phase: f64,
    ring: f64,
    taps: [f32; 64],
    channels: [Channel; 2],
    pos: usize,
}

#[must_use]
pub fn create() -> Box<dyn Processor> {
    Box::new(Shift {
        controls: Controls::new(&PARAMS, DEFAULT_SAMPLE_RATE),
        rate: DEFAULT_SAMPLE_RATE.into(),
        phase: 0.,
        ring: 0.,
        channels: [EMPTY; 2],
        pos: 0,
        taps: std::array::from_fn(|i| {
            let k = (2 * i + 1) as f64;
            let a = PI * k / 128.;
            (2. / (PI * k) * (0.42 + 0.5 * a.cos() + 0.08 * (2. * a).cos())) as f32
        }),
    })
}

impl Processor for Shift {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }
    fn latency_samples(&self) -> u32 {
        128
    }
    fn set_sample_rate(&mut self, sr: u32, _: usize) {
        self.rate = sr.max(1).into();
        self.controls = Controls::new(&PARAMS, sr);
        self.reset();
    }
    fn reset(&mut self) {
        self.controls.reset();
        self.channels = [EMPTY; 2];
        self.phase = 0.;
        self.ring = 0.;
        self.pos = 0;
    }
    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, block: &ParamBlock) {
        self.controls.update(block);
        for (l, r) in left.iter_mut().zip(right).take(frames) {
            let [mode, hz, fine, carrier, feedback, mix] = self.controls.tick();
            let (s, c) = (TAU * self.phase).sin_cos();
            let ring = (TAU * self.ring).sin() as f32;
            self.phase = (self.phase + f64::from(hz + fine) / self.rate).fract();
            self.ring = (self.ring + f64::from(carrier) / self.rate).fract();
            let mid = self.pos + 128;
            for (ch, x) in self.channels.iter_mut().zip([l, r]) {
                let input = clean(*x);
                let dry = std::mem::replace(&mut ch.dry[self.pos & 127], input);
                // Bound the return, not the main signal, even for coherent recirculation.
                ch.history[self.pos] = input + feedback * 0.01 * ch.last.tanh();
                let real = ch.history[mid & 255];
                let mut quad = 0.;
                for (i, tap) in self.taps.iter().enumerate() {
                    let d = 2 * i + 1;
                    quad += tap * (ch.history[(mid - d) & 255] - ch.history[(mid + d) & 255]);
                }
                ch.last = clean(blend(real * c as f32 - quad * s as f32, real * ring, mode));
                *x = blend(dry, ch.last, mix * 0.01);
            }
            self.pos = (self.pos + 1) & 255;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bypass, alloc_guard::assert_no_alloc};

    fn amplitude(signal: &[f32], hz: f64) -> f64 {
        let (mut x, mut y) = (0., 0.);
        for (i, &sample) in signal.iter().enumerate() {
            let (s, c) = (TAU * hz * i as f64 / 48000.).sin_cos();
            x += c * f64::from(sample);
            y += s * f64::from(sample);
        }
        2. * x.hypot(y) / signal.len() as f64
    }
    #[test]
    fn sidebands() {
        for (mode, shift, fine, peak, image) in [
            (0., 100., 0., 1100., 900.),
            (0., -95., -5., 900., 1100.),
            (1., 0., 0., 1100., 900.),
        ] {
            let b = ParamBlock::from_descs(params());
            b.set(0, mode);
            b.set(1, shift);
            b.set(2, fine);
            b.set(3, 100.);
            let mut x: Vec<_> = (0..5280)
                .map(|i| (TAU * i as f64 / 48.).sin() as f32)
                .collect();
            create().process(&mut x, &mut [0.; 5280], 5280, &b);
            let a = amplitude(&x[480..], peak);
            let z = amplitude(&x[480..], image);
            if mode == 0. {
                assert!(
                    (a - 1.).abs() < 0.003 && 20. * (z / a).log10() <= -50.,
                    "{a} {z}"
                );
            } else {
                assert!((a - 0.5).abs() < 0.001 && (z - 0.5).abs() < 0.001);
            }
        }
    }
    #[test]
    fn r_dsp_04_delay() {
        assert!(params().iter().all(|d| d.check().is_ok()));
        for (enabled, mix) in [(true, 100.), (true, 0.), (false, 100.)] {
            let mut p = Bypass::new(create());
            p.set_sample_rate(48000, 512);
            p.set_enabled(enabled);
            let b = ParamBlock::from_descs(params());
            b.set(5, mix);
            let mut l = [0.; 512];
            l[0] = 1.;
            p.process(&mut l, &mut [0.; 512], 512, &b);
            assert_eq!(p.latency_samples(), 128);
            assert_eq!(l.iter().position(|&x| x == 1.), Some(128));
            assert_eq!(l.iter().sum::<f32>(), 1.);
        }
    }
    #[test]
    fn r_rt_01_feedback_and_partition() {
        for mode in [0., 1.] {
            let render = |size| {
                let b = ParamBlock::from_descs(params());
                b.set(0, mode);
                b.set(4, 90.);
                b.set(3, 5000.);
                let mut p = create();
                let mut x = [1.; 16384];
                let mut y = [-1.; 16384];
                assert_no_alloc(|| {
                    p.reset();
                    p.process(&mut [1.], &mut [-1.], 1, &b);
                    b.set(1, 2000.);
                    for (a, c) in x.chunks_mut(size).zip(y.chunks_mut(size)) {
                        p.process(a, c, a.len(), &b);
                    }
                });
                assert!(x.iter().zip(y).all(|(&a, c)| a.abs() < 10. && a == -c));
                x
            };
            let expected = render(4096);
            for n in [64, 256, 480, 512] {
                assert_eq!(render(n), expected);
            }
        }
    }
}
