//! Mid/side stereo imager with a variable side-channel high-pass.

use std::f64::consts::{PI, SQRT_2};

use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};

use crate::util::{DEFAULT_SAMPLE_RATE, read_param};
use crate::{LogSmoother, Smoother};

const WIDTH: usize = 0;
const BALANCE: usize = 1;
const BASS: usize = 2;

static PARAMS: [ParamDesc; 3] = [
    ParamDesc {
        key: "width",
        name: "Width",
        unit: ParamUnit::Percent,
        min: 0.0,
        max: 200.0,
        default: 100.0,
        scale: ParamScale::Linear,
        smoothing_ms: 20.0,
        choices: &[],
    },
    ParamDesc {
        key: "balance",
        name: "Balance",
        unit: ParamUnit::Pan,
        min: -1.0,
        max: 1.0,
        default: 0.0,
        scale: ParamScale::Linear,
        smoothing_ms: 20.0,
        choices: &[],
    },
    ParamDesc {
        key: "mono_bass_hz",
        name: "Mono bass",
        unit: ParamUnit::Hz,
        min: 0.0,
        max: 500.0,
        default: 0.0,
        scale: ParamScale::Linear,
        smoothing_ms: 30.0,
        choices: &[],
    },
];

/// Stable parameter slots for the stereo imager.
#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

/// Creates a stereo imager off the audio thread.
#[must_use]
pub fn create() -> Box<dyn Processor> {
    let mut imager = Imager {
        rate: 0.0,
        width: Smoother::new(1.0, 0),
        balance: Smoother::new(0.0, 0),
        cutoff: LogSmoother::new(100.0, 0),
        amount: Smoother::new(0.0, 0),
        filter: SideFilter::default(),
    };
    imager.set_sample_rate(DEFAULT_SAMPLE_RATE, 0);
    Box::new(imager)
}

struct Imager {
    rate: f64,
    width: Smoother,
    balance: Smoother,
    cutoff: LogSmoother,
    amount: Smoother,
    filter: SideFilter,
}

/// Trapezoidal state-variable filter, Butterworth damping. Both integrator
/// states stay in signal units as the cutoff moves.
#[derive(Default)]
struct SideFilter {
    hz: f32,
    g: f64,
    norm: f64,
    band: f64,
    low: f64,
}

impl SideFilter {
    fn high_pass(&mut self, input: f64, hz: f32, rate: f64) -> f64 {
        if hz != self.hz {
            self.hz = hz;
            self.g = (PI * (f64::from(hz) / rate).min(0.45)).tan();
            self.norm = 1.0 / (1.0 + self.g * (SQRT_2 + self.g));
        }
        let high = (input - (SQRT_2 + self.g) * self.band - self.low) * self.norm;
        let band = self.band + self.g * high;
        self.band = band + self.g * high;
        self.low += 2.0 * self.g * band;
        high
    }
}

impl Processor for Imager {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }

    fn set_sample_rate(&mut self, sample_rate: u32, _max_block: usize) {
        self.rate = f64::from(sample_rate.max(1));
        self.width
            .set_ramp_ms(PARAMS[WIDTH].smoothing_ms, sample_rate);
        self.balance
            .set_ramp_ms(PARAMS[BALANCE].smoothing_ms, sample_rate);
        self.cutoff
            .set_ramp_ms(PARAMS[BASS].smoothing_ms, sample_rate);
        self.amount
            .set_ramp_ms(PARAMS[BASS].smoothing_ms, sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        self.width.reset();
        self.balance.reset();
        self.cutoff.reset();
        self.amount.reset();
        self.filter = SideFilter::default();
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, params: &ParamBlock) {
        self.width
            .set_target(read_param(params, &PARAMS, WIDTH) * 0.01);
        self.balance
            .set_target(read_param(params, &PARAMS, BALANCE));
        let hz = read_param(params, &PARAMS, BASS);
        // Zero means bypass. Fade to/from unfiltered side independently
        // of the log-frequency ramp, which can never reach zero.
        if hz > 0.0 {
            self.cutoff.set_target(hz);
            self.amount.set_target(1.0);
        } else {
            self.amount.set_target(0.0);
        }

        for (l, r) in left.iter_mut().zip(right).take(frames) {
            if !l.is_finite() {
                *l = 0.0;
            }
            if !r.is_finite() {
                *r = 0.0;
            }
            let width = f64::from(self.width.next_value());
            let balance = self.balance.next_value();
            let amount = f64::from(self.amount.next_value());
            if amount > 0.0 || width != 1.0 {
                let mid = (f64::from(*l) + f64::from(*r)) * 0.5;
                let mut side = (f64::from(*l) - f64::from(*r)) * 0.5;
                if amount > 0.0 {
                    let high = self
                        .filter
                        .high_pass(side, self.cutoff.next_value(), self.rate);
                    side += amount * (high - side);
                }
                *l = (mid + width * side) as f32;
                *r = (mid - width * side) as f32;
            }
            if amount == 0.0 && self.filter.hz != 0.0 {
                // No stale bass transient when switching back on.
                self.filter = SideFilter::default();
                self.cutoff.reset();
            }
            *l *= 1.0 - balance.max(0.0);
            *r *= 1.0 + balance.min(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    #[test]
    fn width_and_balance_laws() {
        let mut p = create();
        let block = ParamBlock::from_descs(params());
        for (width, balance, expected) in [
            (100.0, 0.0, (0.75, -0.25)),
            (0.0, 0.0, (0.25, 0.25)),
            (200.0, 0.0, (1.25, -0.75)),
            (100.0, -1.0, (0.75, 0.0)),
            (100.0, 1.0, (0.0, -0.25)),
        ] {
            p.reset();
            block.set(WIDTH, width);
            block.set(BALANCE, balance);
            let mut l = [0.75];
            let mut r = [-0.25];
            p.process(&mut l, &mut r, 1, &block);
            assert_eq!((l[0], r[0]), expected);
        }
    }

    #[test]
    fn mono_bass_rolls_off_side_only_at_the_specified_hz() {
        for rate in [44_100, 96_000] {
            for (hz, expected_db) in [(20.0, -40.0), (200.0, -3.01), (2000.0, 0.0)] {
                let mut p = create();
                let n = rate as usize / 5;
                p.set_sample_rate(rate, n);
                let block = ParamBlock::from_descs(params());
                block.set(BASS, 200.0);
                let side = |i| (TAU * hz * i as f64 / f64::from(rate)).sin() as f32;
                let mut l: Vec<_> = (0..n).map(|i| 0.25 + side(i)).collect();
                let mut r: Vec<_> = (0..n).map(|i| 0.25 - side(i)).collect();
                p.process(&mut l, &mut r, n, &block);
                let mut power = 0.0;
                for (&a, &b) in l.iter().zip(&r).skip(n / 2) {
                    assert!((a + b - 0.5).abs() < 1e-6);
                    power += f64::from((a - b) * 0.5).powi(2);
                }
                let db = 10.0 * (4.0 * power / n as f64).log10();
                assert!(
                    (db - expected_db).abs() < 0.05,
                    "{rate}: {hz} Hz measured {db} dB"
                );
            }
        }
    }

    #[test]
    fn width_reaches_mono_over_twenty_ms() {
        let mut p = create();
        let block = ParamBlock::from_descs(params());
        p.process(&mut [1.0], &mut [-1.0], 1, &block);
        block.set(WIDTH, 0.0);
        let mut l = [1.0; 960];
        p.process(&mut l, &mut [-1.0; 960], 960, &block);
        assert!(l[0] > 0.998);
        assert_eq!(l[479], 0.5);
        assert_eq!(l[959], 0.0);
    }
}
