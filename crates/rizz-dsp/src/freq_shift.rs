//! X6. A Blackman-windowed Hilbert FIR has a 128-frame centre delay through
//! 96 kHz. Above that, double the span to keep the DC transition narrow
//! enough for 1 kHz at 192 kHz. Odd antisymmetry leaves 64 or 128 products.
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
    history: [f32; 512],
    dry: [f32; 256],
    last: f32,
}
const EMPTY: Channel = Channel {
    history: [0.; 512],
    dry: [0.; 256],
    last: 0.,
};
struct Shift {
    controls: Controls<6>,
    rate: f64,
    phase: f64,
    ring: f64,
    taps: [f32; 128],
    delay: usize,
    channels: [Channel; 2],
    pos: usize,
}

#[must_use]
pub fn create() -> Box<dyn Processor> {
    let mut p = Shift {
        controls: Controls::new(&PARAMS, DEFAULT_SAMPLE_RATE),
        rate: DEFAULT_SAMPLE_RATE.into(),
        phase: 0.,
        ring: 0.,
        channels: [EMPTY; 2],
        pos: 0,
        taps: [0.; 128],
        delay: 128,
    };
    p.set_sample_rate(DEFAULT_SAMPLE_RATE, 0);
    Box::new(p)
}

impl Processor for Shift {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }
    fn latency_samples(&self) -> u32 {
        self.delay as u32
    }
    fn set_sample_rate(&mut self, sr: u32, _: usize) {
        self.rate = sr.max(1).into();
        self.delay = if sr > 96000 { 256 } else { 128 };
        for (i, tap) in self.taps.iter_mut().take(self.delay / 2).enumerate() {
            let k = (2 * i + 1) as f64;
            let a = PI * k / self.delay as f64;
            *tap = (2. / (PI * k) * (0.42 + 0.5 * a.cos() + 0.08 * (2. * a).cos())) as f32;
        }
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
        let mask = 2 * self.delay - 1;
        for (l, r) in left.iter_mut().zip(right).take(frames) {
            let [mode, hz, fine, carrier, feedback, mix] = self.controls.tick();
            let (s, c) = (TAU * self.phase).sin_cos();
            let ring = (TAU * self.ring).sin() as f32;
            self.phase = (self.phase + f64::from(hz + fine) / self.rate).fract();
            self.ring = (self.ring + f64::from(carrier) / self.rate).fract();
            let mid = self.pos + self.delay;
            for (ch, x) in self.channels.iter_mut().zip([l, r]) {
                let input = clean(*x);
                let dry = std::mem::replace(&mut ch.dry[self.pos & (self.delay - 1)], input);
                // Bound the return, not the main signal, even for coherent recirculation.
                ch.history[self.pos] = input + feedback * 0.01 * ch.last.tanh();
                let real = ch.history[mid & mask];
                let mut quad = 0.;
                for (i, tap) in self.taps.iter().take(self.delay / 2).enumerate() {
                    let d = 2 * i + 1;
                    quad += tap * (ch.history[(mid - d) & mask] - ch.history[(mid + d) & mask]);
                }
                ch.last = clean(blend(real * c as f32 - quad * s as f32, real * ring, mode));
                *x = blend(dry, ch.last, mix * 0.01);
            }
            self.pos = (self.pos + 1) & mask;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bypass, alloc_guard::assert_no_alloc};

    fn amplitude(signal: &[f32], hz: f64, rate: f64) -> f64 {
        let (mut x, mut y) = (0., 0.);
        for (i, &sample) in signal.iter().enumerate() {
            let (s, c) = (TAU * hz * i as f64 / rate).sin_cos();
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
            let a = amplitude(&x[480..], peak, 48000.);
            let z = amplitude(&x[480..], image, 48000.);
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
    fn rejection_and_aligned_impulses_across_rate_changes() {
        let mut p = Bypass::new(create());
        for (sr, delay) in [
            (44100, 128),
            (48000, 128),
            (176400, 256),
            (192000, 256),
            (96000, 128),
        ] {
            let rate = f64::from(sr);
            let n = sr as usize / 10 + 512;
            let mut x: Vec<_> = (0..n)
                .map(|i| (TAU * 1000. * i as f64 / rate).sin() as f32)
                .collect();
            let mut right = vec![0.; n];
            let b = ParamBlock::from_descs(params());
            b.set(1, 100.);
            p.set_sample_rate(sr, n);
            p.set_enabled(true);
            assert_no_alloc(|| p.process(&mut x, &mut right, n, &b));
            let peak = amplitude(&x[512..], 1100., rate);
            let image = amplitude(&x[512..], 900., rate);
            assert!(
                (peak - 1.).abs() < 0.003 && 20. * (image / peak).log10() <= -50.,
                "{sr}: {peak} {image}"
            );
            assert_eq!(p.latency_samples(), delay as u32);
            for (enabled, mode, mix) in [
                (true, 0., 100.),
                (true, 1., 100.),
                (true, 0., 0.),
                (false, 0., 100.),
            ] {
                b.set(0, mode);
                b.set(1, 0.);
                b.set(3, (rate / (4. * delay as f64)) as f32);
                b.set(5, mix);
                p.set_enabled(enabled);
                let mut impulse = [0.; 600];
                impulse[0] = 1.;
                assert_no_alloc(|| {
                    p.reset();
                    p.process(&mut impulse, &mut [0.; 600], 600, &b);
                });
                assert!((impulse[delay] - 1.).abs() < 1e-5);
                impulse[delay] = 0.;
                assert_eq!(impulse, [0.; 600]);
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
