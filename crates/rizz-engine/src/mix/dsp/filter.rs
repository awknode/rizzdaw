//! Zero-latency Butterworth low-pass. Trapezoidal integrators keep meaningful
//! state as the cutoff moves; both sides use the same coefficients per sample.
use super::{ConstantTempoMap, Lane, Point, TimeMap};
use std::f64::consts::{PI, SQRT_2};

pub(super) struct LowPass {
    octaves: Lane,
    rate: f64,
    max_step: f64,
    state: State,
}

#[derive(Default, Copy, Clone)]
struct State {
    current: Option<f64>,
    left: Integrators,
    right: Integrators,
}

impl LowPass {
    pub(super) fn new(points: &[Point], map: &ConstantTempoMap) -> Self {
        let mut octaves = Lane::new(points, map);
        for (_, hz) in &mut octaves.0 {
            *hz = hz.log2();
        }
        let rate = f64::from(map.sample_rate());
        Self {
            octaves,
            rate,
            max_step: 1000_f64.log2() / (0.030 * rate),
            state: State::default(),
        }
    }

    pub(super) fn carry(&mut self, old: &Self) {
        self.state = old.state;
    }

    pub(super) fn reset(&mut self) {
        self.state = State::default();
    }

    pub(super) fn step(&mut self, input: (f32, f32), at: i64) -> (f32, f32) {
        // Use the first real timestamp after latency pre-roll. During a tail
        // without a timeline keep processing at the last known frequency.
        let current = &mut self.state.current;
        if at >= 0 {
            let target = f64::from(self.octaves.at(at));
            // Follow authored sweeps exactly; bound jumps on wraps and live
            // edits to a full-range log ramp in 30 ms.
            let prev = current.unwrap_or(target);
            *current = Some(target.clamp(prev - self.max_step, prev + self.max_step));
        }
        let Some(log_hz) = *current else { return input };
        let g = (PI * (log_hz.exp2() / self.rate).min(0.49)).tan();
        let norm = (1. + g * (g + SQRT_2)).recip();
        (
            self.state.left.step(input.0, g, norm),
            self.state.right.step(input.1, g, norm),
        )
    }
}

#[derive(Default, Copy, Clone)]
struct Integrators {
    band: f64,
    low: f64,
}

impl Integrators {
    fn step(&mut self, input: f32, g: f64, norm: f64) -> f32 {
        let band = (self.band + g * (f64::from(input) - self.low)) * norm;
        let low = self.low + g * band;
        self.band = clean(2. * band - self.band);
        self.low = clean(2. * low - self.low);
        low as f32
    }
}

fn clean(x: f64) -> f64 {
    if x.is_finite() && x.abs() > 1e-30 {
        x
    } else {
        0.
    }
}
