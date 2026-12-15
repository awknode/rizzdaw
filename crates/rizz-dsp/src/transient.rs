//! X7. Stereo-linked instantaneous peak with 72 ms release, compared to
//! its 20 ms moving baseline. Relative contrast makes the shaper insensitive
//! to input level; a quiet zone around equality rejects steady-tone ripple.

use crate::{
    Smoother, db_to_lin,
    delay::{Controls, clean},
    util::{DEFAULT_SAMPLE_RATE, read_param},
};
use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};

const ATTACK: ParamDesc = ParamDesc {
    key: "attack_db",
    name: "Attack",
    min: -24.,
    max: 24.,
    default: 0.,
    scale: ParamScale::Db,
    unit: ParamUnit::Db,
    smoothing_ms: 20.,
    choices: &[],
};
static PARAMS: [ParamDesc; 4] = [
    ATTACK,
    ParamDesc {
        key: "sustain_db",
        name: "Sustain",
        ..ATTACK
    },
    ParamDesc {
        key: "mix",
        name: "Mix",
        unit: ParamUnit::Percent,
        min: 0.,
        max: 100.,
        default: 100.,
        scale: ParamScale::Linear,
        ..ATTACK
    },
    ParamDesc {
        key: "output_db",
        name: "Output",
        ..ATTACK
    },
];
#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}
struct Transient {
    controls: Controls<3>,
    output: Smoother,
    fast: f32,
    slow: f32,
    release: f32,
    follow: f32,
}
static SHAPE: [ParamDesc; 3] = [PARAMS[0], PARAMS[1], PARAMS[2]];
#[must_use]
pub fn create() -> Box<dyn Processor> {
    let mut p = Transient {
        controls: Controls::new(&SHAPE, DEFAULT_SAMPLE_RATE),
        output: Smoother::new(1., 0),
        fast: 0.,
        slow: 0.,
        release: 0.,
        follow: 0.,
    };
    p.set_sample_rate(DEFAULT_SAMPLE_RATE, 0);
    Box::new(p)
}
impl Processor for Transient {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }
    fn latency_samples(&self) -> u32 {
        0
    }
    fn set_sample_rate(&mut self, sr: u32, _: usize) {
        self.controls = Controls::new(&SHAPE, sr);
        self.output.set_ramp_ms(PARAMS[3].smoothing_ms, sr);
        let rate = sr.max(1) as f32;
        // Bridge the gap between bass crests without adding lookahead. The
        // fast path still rises immediately, and the baseline lags a decay.
        self.release = (-1. / (0.072 * rate)).exp();
        self.follow = -(-50. / rate).exp_m1();
        self.reset();
    }
    fn reset(&mut self) {
        self.controls.reset();
        self.output.reset();
        self.fast = 0.;
        self.slow = 0.;
    }
    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, b: &ParamBlock) {
        self.controls.update(b);
        self.output
            .set_target(db_to_lin(read_param(b, params(), 3)));
        for (l, r) in left.iter_mut().zip(right).take(frames) {
            let [attack, sustain, mix] = self.controls.tick();
            let a = clean(*l);
            let c = clean(*r);
            self.fast = a.abs().max(c.abs()).max(clean(self.fast * self.release));
            self.slow = clean(self.slow + self.follow * (self.fast - self.slow));
            let contrast = (self.fast - self.slow) / self.fast.max(self.slow).max(1e-8);
            let onset = ((contrast - 0.12) * 2.).clamp(0., 1.);
            let tail = ((-contrast - 0.09) * 12.).clamp(0., 1.);
            let wet = db_to_lin(attack * onset + sustain * tail);
            let gain = self.output.next_value() * (1. + mix * 0.01 * (wet - 1.));
            *l = clean(a * gain);
            *r = clean(c * gain);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bypass, alloc_guard::assert_no_alloc};
    fn tone(decay: bool) -> Vec<f32> {
        (0..24000)
            .map(|i| {
                let t = i as f32 / 48000.;
                (std::f32::consts::TAU * 200. * t).sin()
                    * if decay { (-t / 0.08).exp() } else { 1. }
            })
            .collect()
    }
    fn change(x: &[f32], y: &[f32]) -> f32 {
        let energy = |s: &[f32]| s.iter().map(|v| v * v).sum::<f32>();
        10. * (energy(y) / energy(x)).log10()
    }
    #[test]
    fn steady_fundamentals_through_bass_and_midrange() {
        let b = ParamBlock::from_descs(params());
        b.set(0, 12.);
        b.set(1, -12.);
        let mut p = create();
        for hz in [40., 50., 60., 80., 200., 1000.] {
            let x: Vec<_> = (0..24000)
                .map(|i| (std::f64::consts::TAU * hz * i as f64 / 48000.).sin() as f32)
                .collect();
            let mut y = x.clone();
            let mut r = vec![0.; x.len()];
            assert_no_alloc(|| {
                p.reset();
                p.process(&mut y, &mut r, x.len(), &b);
            });
            let db = change(&x[12000..], &y[12000..]);
            assert!(db.abs() <= 0.2, "{hz} Hz: {db} dB");
        }
    }
    #[test]
    fn drum_and_steady_tone() {
        let b = ParamBlock::from_descs(params());
        b.set(0, 12.);
        b.set(1, -12.);
        for decay in [true, false] {
            let x = tone(decay);
            let mut y = x.clone();
            let mut r = vec![0.; x.len()];
            create().process(&mut y, &mut r, x.len(), &b);
            assert!(change(&x[..240], &y[..240]) >= 9.);
            if decay {
                assert!(change(&x[4800..5040], &y[4800..5040]) <= -9.);
            } else {
                assert!(change(&x[12000..], &y[12000..]).abs() <= 0.2);
            }
        }
    }
    #[test]
    fn r_dsp_04_dry_output_and_bypass() {
        assert!(params().iter().all(|d| d.check().is_ok()));
        let mut p = Bypass::new(create());
        assert_eq!(p.latency_samples(), 0);
        let b = ParamBlock::from_descs(params());
        b.set(2, 0.);
        b.set(0, 24.);
        b.set(3, -6.);
        let values = b.to_values(params());
        assert_eq!(values.get("attack_db"), Some(24.));
        let b = ParamBlock::from_values(params(), &values);
        for (on, want) in [(false, 1.), (true, 0.5011872)] {
            p.set_enabled(on);
            let mut x = [1.];
            p.process(&mut x, &mut [0.], 1, &b);
            assert!((x[0] - want).abs() < 1e-6);
        }
    }
    #[test]
    fn r_rt_01_partition() {
        let render = |n| {
            let mut p = create();
            let b = ParamBlock::from_descs(params());
            let mut x = tone(true);
            let mut y = x.clone();
            assert_no_alloc(|| {
                p.reset();
                p.process(&mut [0.], &mut [0.], 1, &b);
                b.set(0, 12.);
                b.set(1, -18.);
                b.set(3, 3.);
                for (a, c) in x.chunks_mut(n).zip(y.chunks_mut(n)) {
                    p.process(a, c, a.len(), &b);
                }
            });
            (x, y)
        };
        let expected = render(4096);
        for size in [64, 256, 480, 512] {
            assert_eq!(expected, render(size));
        }
    }
}
