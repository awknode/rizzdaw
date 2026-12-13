//! Six swept all-pass sections per channel, with delayed regeneration.
use crate::chorus::{Lfo, sine};
use crate::delay::{Controls, blend, clean, knob, log, percent};
use crate::util::DEFAULT_SAMPLE_RATE;
use rizz_core::params::{ParamDesc, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};

const PARAMS: [ParamDesc; 6] = [
    log(knob("rate_hz", "Rate", ParamUnit::Hz, 0.02, 10.0, 0.35)),
    percent("depth", "Depth", 70.0),
    log(knob(
        "center_hz",
        "Center",
        ParamUnit::Hz,
        80.0,
        4000.0,
        750.0,
    )),
    knob(
        "feedback",
        "Feedback",
        ParamUnit::Percent,
        -90.0,
        90.0,
        35.0,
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
    Box::new(Phaser::new(DEFAULT_SAMPLE_RATE))
}

struct Phaser {
    sr: u32,
    controls: Controls<6>,
    lfo: Lfo,
    state: [[f32; 6]; 2],
    last: [f32; 2],
}

impl Phaser {
    fn new(sr: u32) -> Self {
        Self {
            sr,
            controls: Controls::new(&PARAMS, sr),
            lfo: Lfo::default(),
            state: [[0.0; 6]; 2],
            last: [0.0; 2],
        }
    }
}

impl Processor for Phaser {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }
    fn set_sample_rate(&mut self, sr: u32, _: usize) {
        *self = Self::new(sr.clamp(8000, 384000));
    }
    fn reset(&mut self) {
        *self = Self::new(self.sr);
    }
    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, p: &ParamBlock) {
        self.controls.update(p);
        for (l, r) in left.iter_mut().zip(right).take(frames) {
            let [rate, depth, center, feedback, stereo, mix] = self.controls.tick();
            let phase = self.lfo.advance(rate, self.sr);
            for (ch, x) in [l, r].into_iter().enumerate() {
                let sweep = sine(phase + ch as f32 * stereo * 0.005);
                let freq = center * (depth * 0.025 * sweep).exp2();
                let g = (std::f32::consts::PI * (freq / self.sr as f32).min(0.45)).tan();
                let a = (g - 1.0) / (g + 1.0);
                let b = (1.0 - a * a).sqrt();
                let mut wet = *x + feedback * 0.01 * self.last[ch];
                // Orthogonal scattering: each section preserves the sum of
                // signal and memory energy even during rapid modulation.
                for z in &mut self.state[ch] {
                    let y = a * wet + b * *z;
                    *z = clean(b * wet - a * *z);
                    wet = y;
                }
                self.last[ch] = clean(wet);
                *x = blend(*x, wet, mix * 0.01);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::delay::tests::settings;
    #[test]
    fn center_notch_at_half_mix_and_unity_at_full_wet() {
        for mix in [50.0, 100.0] {
            let mut p = create();
            p.set_sample_rate(48000, 4096);
            let block = settings(
                &*p,
                &[
                    ("depth", 0.0),
                    ("feedback", 0.0),
                    ("center_hz", 750.0),
                    ("mix", mix),
                ],
            );
            let mut l: [f32; 4096] = std::array::from_fn(|i| sine((i % 64) as f32 / 64.0));
            let mut r = [0.0; 4096];
            p.process(&mut l, &mut r, 4096, &block);
            let power = l[2048..].iter().map(|v| v * v).sum::<f32>() / 2048.0;
            if mix == 50.0 {
                assert!(power < 1e-8);
            } else {
                assert!((power - 0.5).abs() < 1e-4);
            }
        }
    }
}
