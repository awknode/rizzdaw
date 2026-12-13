//! Dual-voice stereo chorus, with independent, free-running pitch motion.
use crate::delay::{Controls, Line, blend, knob, log, percent};
use crate::util::DEFAULT_SAMPLE_RATE;
use rizz_core::params::{ParamDesc, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};

const PARAMS: [ParamDesc; 6] = [
    log(knob("rate_hz", "Rate", ParamUnit::Hz, 0.05, 8.0, 0.65)),
    percent("depth", "Depth", 45.0),
    knob("delay_ms", "Delay", ParamUnit::Ms, 8.0, 35.0, 18.0),
    knob("feedback", "Feedback", ParamUnit::Percent, -80.0, 80.0, 8.0),
    percent("stereo", "Stereo", 75.0),
    percent("mix", "Mix", 35.0),
];

#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

#[must_use]
pub fn create() -> Box<dyn Processor> {
    Box::new(Chorus::new(DEFAULT_SAMPLE_RATE))
}

/// Phase in turns. Keep the accumulator in f64 so even a very slow sweep
/// doesn't change speed as the precision of the mantissa changes.
#[derive(Default)]
pub(crate) struct Lfo(f64);

impl Lfo {
    pub(crate) fn advance(&mut self, rate: f32, sr: u32) -> f32 {
        let phase = self.0;
        self.0 += f64::from(rate) / f64::from(sr);
        if self.0 >= 1.0 {
            self.0 -= 1.0;
        }
        phase as f32
    }
}

pub(crate) fn sine(phase: f32) -> f32 {
    (phase * std::f32::consts::TAU).sin()
}

struct Chorus {
    sr: u32,
    controls: Controls<6>,
    lfo: [Lfo; 2],
    lines: [Line; 2],
}

impl Chorus {
    fn new(sr: u32) -> Self {
        Self {
            sr,
            controls: Controls::new(&PARAMS, sr),
            lfo: Default::default(),
            lines: std::array::from_fn(|_| Line::new(sr as usize / 20)),
        }
    }
}

// Four-point cubic interpolation for the audible taps, to preserve air at
// half-sample offsets. Use linear taps in the regenerative path instead.
fn cubic(line: &Line, delay: f32) -> f32 {
    let n = delay as usize;
    let t = delay - n as f32;
    let [a, b, c, d] = [n - 1, n, n + 1, n + 2].map(|i| line.tap(i));
    b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
}

impl Processor for Chorus {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }
    fn set_sample_rate(&mut self, sr: u32, _: usize) {
        *self = Self::new(sr.clamp(8000, 384000));
    }
    fn reset(&mut self) {
        self.controls.reset();
        self.lfo = Default::default();
        for line in &mut self.lines {
            line.reset();
        }
    }
    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, p: &ParamBlock) {
        self.controls.update(p);
        let samples_ms = self.sr as f32 * 0.001;
        for (l, r) in left.iter_mut().zip(right).take(frames) {
            let [rate, depth, delay, feedback, stereo, mix] = self.controls.tick();
            let first = self.lfo[0].advance(rate, self.sr);
            let second = self.lfo[1].advance(rate * 1.317, self.sr) + 0.37;
            for (ch, x) in [l, r].into_iter().enumerate() {
                let spread = ch as f32 * stereo * 0.005;
                let a = (delay + depth * 0.04 * sine(first + spread)) * samples_ms;
                let b = (delay + 4.7 + depth * 0.029 * sine(second - spread)) * samples_ms;
                let line = &mut self.lines[ch];
                let wet = 0.5 * (cubic(line, a) + cubic(line, b));
                line.push(*x + feedback * 0.005 * (line.linear(a) + line.linear(b)));
                *x = blend(*x, wet, mix * 0.01);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::delay::tests::{Factory, impulse, settings};
    #[test]
    fn two_voices_and_independent_stereo_paths() {
        let (l, r) = impulse(
            create,
            &[
                ("mix", 100.0),
                ("depth", 0.0),
                ("feedback", 0.0),
                ("delay_ms", 10.0),
            ],
            2048,
        );
        assert!(r.iter().all(|x| *x == 0.0));
        assert!((l[480] - 0.5).abs() < 0.001);
        assert!((l[700..711].iter().sum::<f32>() - 0.5).abs() < 0.001);
    }

    #[test]
    fn stereo_offset_animates_mono_material() {
        for factory in [
            create as Factory,
            crate::flanger::create,
            crate::phaser::create,
        ] {
            for stereo in [0.0, 50.0] {
                let mut p = factory();
                p.set_sample_rate(48000, 4096);
                let block = settings(&*p, &[("stereo", stereo)]);
                let mut l: [f32; 4096] = std::array::from_fn(|i| (0.1 * i as f32).sin());
                let mut r = l;
                p.process(&mut l, &mut r, 4096, &block);
                let delta = l.iter().zip(r).map(|(a, b)| (a - b).abs()).sum::<f32>();
                if stereo == 0.0 {
                    assert_eq!(delta, 0.0);
                } else {
                    assert!(delta > 10.0);
                }
            }
        }
    }
}
