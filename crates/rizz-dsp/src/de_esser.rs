//! Frequency-selective de-esser. Attenuates only the detected band.

use rizz_core::params::{
    ParamDesc,
    ParamUnit::{Db, Hz, Ms},
};
use rizz_core::processor::Processor;

use crate::db_to_lin;
use crate::multiband::dynamics::{Effect, Envelope, Svf, Tuning, control, device, switch};

static PARAMS: [ParamDesc; 6] = [
    control("freq_hz", "Frequency", Hz, 2000., 14000., 6500.),
    control("threshold_db", "Threshold", Db, -60., 0., -24.),
    control("range_db", "Range", Db, 0., 24., 6.),
    control("attack_ms", "Attack", Ms, 0.1, 20., 1.),
    control("release_ms", "Release", Ms, 5., 500., 80.),
    switch("listen", "Listen"),
];

/// Stable controls, including a detector audition switch.
#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

/// Creates a stereo-linked de-esser (non-RT).
#[must_use]
pub fn create() -> Box<dyn Processor> {
    create_with_meter().0
}

/// Signed gain of the selected band; listen fades the cut out.
#[must_use]
pub fn create_with_meter() -> (Box<dyn Processor>, crate::template_effect::Meter) {
    let (processor, [meter]) = device::<DeEsser, 6, 1>(&PARAMS);
    (processor, meter)
}

#[derive(Default)]
struct DeEsser {
    applied: f32,
    tuning: Tuning,
    audio: [Svf; 2],
    detector: [Svf; 2],
    envelope: Envelope,
}

impl Effect<6, 1> for DeEsser {
    fn gains(&self) -> [f32; 1] {
        [self.applied]
    }
    fn frame(
        &mut self,
        input: [f64; 2],
        [hz, threshold, range, attack, release, listen]: [f32; 6],
        sr: u32,
    ) -> [f64; 2] {
        // A second Q=2 bandpass narrows only the detector: subtracting
        // that twice-filtered signal would boost the shoulders of the cut.
        let tuning = self.tuning.at(hz, 0.5, sr);
        let band: [f64; 2] = std::array::from_fn(|i| self.audio[i].tick(input[i], tuning).1);
        let key: [f64; 2] = std::array::from_fn(|i| self.detector[i].tick(band[i], tuning).1);
        let db = self.envelope.peak_db(key[0], key[1], sr);
        let target = (threshold - db).clamp(-range, 0.);
        let cut = self.envelope.smooth(target, attack, release, sr);
        let amount = 1. - f64::from(db_to_lin(cut));
        self.applied = 1. - amount as f32 * (1. - listen);
        std::array::from_fn(|i| {
            let out = input[i] - amount * band[i];
            out + f64::from(listen) * (key[i] - out)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::processor::ParamBlock;

    // The channels have different content so broadband ducking fails this test.
    fn measure(listen: bool, threshold: f32) -> (f32, f32) {
        let p = ParamBlock::from_descs(params());
        p.set(0, 6000.);
        p.set(1, threshold);
        p.set(5, f32::from(listen));
        let sine = |hz: f32| -> Vec<f32> {
            (0..4800)
                .map(|i| 0.5 * (std::f32::consts::TAU * hz * i as f32 / 48000.).sin())
                .collect()
        };
        let mut l = sine(6000.);
        let mut r = sine(300.);
        create().process(&mut l, &mut r, 4800, &p);
        let peak = |x: &[f32]| x[2400..].iter().map(|x| x.abs()).fold(0., f32::max);
        (peak(&l), peak(&r))
    }

    #[test]
    fn cut_is_selective_capped_and_level_dependent() {
        let (ess, voice) = measure(false, -24.);
        assert!((ess - 0.25059).abs() < 0.001); // 6 dB maximum reduction
        assert!((voice - 0.5).abs() < 0.001);
        assert!((measure(false, 0.).0 - 0.5).abs() < 0.001);
    }

    #[test]
    fn listen_is_the_unattenuated_detector() {
        let (ess, voice) = measure(true, -24.);
        assert!((ess - 0.5).abs() < 0.001);
        assert!(voice < 0.001);
    }
}
