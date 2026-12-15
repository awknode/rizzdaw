//! Stereo-linked downward gate with hysteresis and a retriggerable hold.

use rizz_core::params::{
    ParamDesc,
    ParamUnit::{Db, Ms},
};
use rizz_core::processor::{ParamBlock, Processor};

use crate::Smoother;
use crate::db_to_lin;
use crate::key::{KeyFilter, KeyedProcessor, StereoKey};
use crate::multiband::dynamics::{Pole, control};
use crate::template_effect::{Meter, MeterWriter};
use crate::util::{DEFAULT_SAMPLE_RATE, ramp_samples, read_param};

static PARAMS: [ParamDesc; 9] = [
    control("threshold_db", "Threshold", Db, -90., 0., -42.),
    control("attack_ms", "Attack", Ms, 0.1, 100., 2.),
    control("hold_ms", "Hold", Ms, 0., 1000., 50.),
    control("release_ms", "Release", Ms, 5., 2000., 120.),
    control("range_db", "Range", Db, 0., 100., 80.),
    control("hysteresis_db", "Hysteresis", Db, 0., 24., 6.),
    crate::key::KEY,
    crate::key::HP,
    crate::key::HZ,
];

/// Stable gate controls. Range and hysteresis are positive depths in dB.
#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

/// Creates a closed gate (non-RT).
#[must_use]
pub fn create() -> Box<dyn Processor> {
    create_with_meter().0
}

/// Signed applied gain in dB for either main or external keying.
#[must_use]
pub fn create_with_meter() -> (Box<dyn Processor>, Meter) {
    let device = GateDevice::new(DEFAULT_SAMPLE_RATE);
    let reader = device.meter.reader();
    (Box::new(device), reader)
}

// The shared dynamics adapter only accepts main audio. Keep its six
// linear ramps and feed the selected detector into the existing gain law.
struct GateDevice {
    meter: MeterWriter,
    gate: Gate,
    ramps: [Smoother; 6],
    filter: KeyFilter,
    sr: u32,
}

impl GateDevice {
    fn new(sr: u32) -> Self {
        Self {
            meter: MeterWriter::new(0.),
            gate: Gate::default(),
            filter: KeyFilter::default(),
            sr,
            ramps: std::array::from_fn(|i| {
                let d = PARAMS[i];
                Smoother::new(d.default, ramp_samples(d.smoothing_ms, sr))
            }),
        }
    }
}

impl Processor for GateDevice {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }
    fn set_sample_rate(&mut self, sr: u32, _: usize) {
        self.sr = sr.max(1);
        self.reset();
    }
    fn reset(&mut self) {
        self.gate = Gate::default();
        self.filter = KeyFilter::default();
        for (r, d) in self.ramps.iter_mut().zip(&PARAMS) {
            r.set_ramp_ms(d.smoothing_ms, self.sr);
            r.reset();
        }
        self.meter.publish(0.);
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], n: usize, p: &ParamBlock) {
        self.process_keyed(l, r, n, p, None);
    }
    fn process_with_key(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        n: usize,
        p: &ParamBlock,
        key: Option<(&[f32], &[f32])>,
    ) {
        self.process_keyed(l, r, n, p, key.map(Into::into));
    }
}

impl KeyedProcessor for GateDevice {
    fn process_keyed(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        frames: usize,
        p: &ParamBlock,
        key: Option<StereoKey<'_>>,
    ) {
        if frames == 0 || left.is_empty() || right.is_empty() {
            return;
        }
        for (i, ramp) in self.ramps.iter_mut().enumerate() {
            ramp.set_target(read_param(p, &PARAMS, i));
        }
        let key = self
            .filter
            .select(key, p, &PARAMS, self.ramps.len(), self.sr);
        for (i, (l, r)) in left.iter_mut().zip(right).take(frames).enumerate() {
            let input = [*l, *r].map(|x| if x.is_finite() { f64::from(x) } else { 0. });
            let peak = match key {
                Some(k) => f64::from(self.filter.peak(k, i, self.sr)),
                None => input[0].abs().max(input[1].abs()),
            };
            let values = self.ramps.each_mut().map(Smoother::next_value);
            let [a, b] = self.gate.frame(input, peak, values, self.sr);
            *l = a as f32;
            *r = b as f32;
        }
        self.meter.publish(crate::lin_to_db(self.gate.applied));
    }
}

#[derive(Default)]
struct Gate {
    applied: f32,
    open: bool,
    below: u32,
    mix: f64,
    attack: Pole,
    release: Pole,
}

impl Gate {
    fn frame(
        &mut self,
        [l, r]: [f64; 2],
        peak: f64,
        [threshold, attack, hold, release, range, hysteresis]: [f32; 6],
        sr: u32,
    ) -> [f64; 2] {
        let trigger = if self.open {
            threshold - hysteresis
        } else {
            threshold
        };
        if peak >= f64::from(db_to_lin(trigger)) {
            self.open = true;
            self.below = 0;
        } else if self.open {
            if self.below >= ramp_samples(hold, sr) {
                self.open = false;
            } else {
                self.below += 1;
            }
        }
        if self.open {
            self.mix += self.attack.step(attack, sr) * (1. - self.mix);
        } else {
            self.mix *= 1. - self.release.step(release, sr);
            if self.mix < 1e-30 {
                self.mix = 0.;
            }
        }
        let floor = f64::from(db_to_lin(-range));
        let gain = floor + (1. - floor) * self.mix;
        self.applied = gain as f32;
        [l * gain, r * gain]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::processor::ParamBlock;

    #[test]
    fn linked_threshold_hysteresis_and_retriggerable_hold() {
        let mut proc = create();
        proc.set_sample_rate(48000, 2048);
        let p = ParamBlock::from_descs(params());
        p.set(0, -20.);
        p.set(1, 1.);
        p.set(2, 10.);
        p.set(3, 5.);
        p.set(4, 20.);
        // The left channel stays below both thresholds. Right starts in
        // the hysteresis gap, opens, then resets the hold within that gap.
        let mut l = [0.01; 2048];
        let mut r = [0.; 2048];
        r[..64].fill(0.08);
        r[64..544].fill(-0.2);
        r[900] = 0.08;
        proc.process(&mut l, &mut r, 2048, &p);
        assert!((l[63] - 0.001).abs() < 1e-7);
        assert!((l[111] - 0.006689).abs() < 1e-6); // 1 ms attack
        assert!((r[111] + 20. * l[111]).abs() < 1e-6);
        assert!((l[1380] - 0.01).abs() < 1e-7); // 480 more held frames
        assert!(l[1381] < 0.00999);
        assert!((l[1620] - 0.004311).abs() < 1e-6); // 5 ms release
    }

    #[test]
    fn zero_hold_releases_immediately() {
        let p = ParamBlock::from_descs(params());
        p.set(2, 0.);
        let mut l = [0.1, 0.001];
        let mut r = [0.; 2];
        create().process(&mut l, &mut r, 2, &p);
        assert!(l[1] / 0.001 < l[0] / 0.1);
    }
}
