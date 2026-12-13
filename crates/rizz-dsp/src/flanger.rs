//! Stereo swept comb with bipolar regeneration.
use crate::chorus::{Lfo, sine};
use crate::delay::{Controls, Line, blend, knob, log, percent};
use crate::util::DEFAULT_SAMPLE_RATE;
use rizz_core::params::{ParamDesc, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};

const PARAMS: [ParamDesc; 6] = [
    log(knob("rate_hz", "Rate", ParamUnit::Hz, 0.02, 10.0, 0.22)),
    percent("depth", "Depth", 75.0),
    knob("delay_ms", "Delay", ParamUnit::Ms, 0.2, 10.0, 2.5),
    knob(
        "feedback",
        "Feedback",
        ParamUnit::Percent,
        -95.0,
        95.0,
        55.0,
    ),
    percent("stereo", "Stereo", 50.0),
    percent("mix", "Mix", 50.0),
];

#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

#[must_use]
pub fn create() -> Box<dyn Processor> {
    Box::new(Flanger::new(DEFAULT_SAMPLE_RATE))
}

struct Flanger {
    sr: u32,
    controls: Controls<6>,
    lfo: Lfo,
    lines: [Line; 2],
}

impl Flanger {
    fn new(sr: u32) -> Self {
        Self {
            sr,
            controls: Controls::new(&PARAMS, sr),
            lfo: Lfo::default(),
            lines: std::array::from_fn(|_| Line::new(sr as usize / 50)),
        }
    }
}

impl Processor for Flanger {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }
    fn set_sample_rate(&mut self, sr: u32, _: usize) {
        *self = Self::new(sr.clamp(8000, 384000));
    }
    fn reset(&mut self) {
        self.controls.reset();
        self.lfo = Lfo::default();
        for line in &mut self.lines {
            line.reset();
        }
    }
    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, p: &ParamBlock) {
        self.controls.update(p);
        for (l, r) in left.iter_mut().zip(right).take(frames) {
            let [rate, depth, delay, feedback, stereo, mix] = self.controls.tick();
            let phase = self.lfo.advance(rate, self.sr);
            let base = delay * self.sr as f32 * 0.001;
            for (ch, x) in [l, r].into_iter().enumerate() {
                let sweep = sine(phase + ch as f32 * stereo * 0.005);
                let distance = base + (base - 1.0) * depth * 0.01 * sweep;
                let line = &mut self.lines[ch];
                let wet = line.linear(distance.max(1.0));
                line.push(*x + feedback * 0.01 * wet);
                *x = blend(*x, wet, mix * 0.01);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inverted_regeneration_creates_alternating_comb_echoes() {
        let (l, _) = crate::delay::tests::impulse(
            create,
            &[("depth", 0.0), ("delay_ms", 1.0), ("feedback", -50.0)],
            192,
        );
        for (i, expected) in [(0, 0.5), (48, 0.5), (96, -0.25), (144, 0.125)] {
            assert!((l[i] - expected).abs() < 1e-4);
        }
    }
}
