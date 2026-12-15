//! Stereo-linked fixed-lookahead limiter with a 4× true-peak detector.
//! The detector alone is oversampled; the delayed audio is never resampled.

use std::f64::consts::PI;

use rizz_core::params::{
    ParamDesc,
    ParamUnit::{Db, Ms},
};
use rizz_core::processor::Processor;

use crate::db_to_lin;
use crate::multiband::dynamics::{Effect, Pole, control, device};

const DELAY: usize = 128;
const TAPS: usize = 32;
const ATTACK: usize = DELAY - TAPS;

static PARAMS: [ParamDesc; 3] = [
    control("drive_db", "Drive", Db, -12., 24., 0.),
    control("ceiling_db", "Ceiling", Db, -24., 0., -1.),
    control("release_ms", "Release", Ms, 10., 1000., 100.),
];

/// Stable limiter controls. Latency is independent of all parameters.
#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

/// Creates a true-peak limiter and prepares its interpolation filters (non-RT).
#[must_use]
pub fn create() -> Box<dyn Processor> {
    create_with_meter().0
}

/// Signed limiting gain on the delayed, driven signal (excludes input trim).
#[must_use]
pub fn create_with_meter() -> (Box<dyn Processor>, crate::template_effect::Meter) {
    let (processor, [meter]) = device::<Limiter, 3, 1>(&PARAMS);
    (processor, meter)
}

// A fractional shift of 1/4, 1/2 or 3/4 sample. Window about the desired
// instant, not the nearest integer; normalize each phase to unity at DC.
fn kernel(fraction: f64) -> [f64; TAPS] {
    let mut taps = std::array::from_fn(|i| {
        let t = PI * (i as f64 - (TAPS / 2 - 1) as f64 - fraction);
        let w = t / (TAPS / 2) as f64;
        let blackman = 0.42 + 0.5 * w.cos() + 0.08 * (2. * w).cos();
        blackman * t.sin() / t
    });
    let sum: f64 = taps.iter().sum();
    for k in &mut taps {
        *k /= sum;
    }
    taps
}

struct Limiter {
    applied: f32,
    phases: [[f64; TAPS]; 3],
    state: State,
}

impl Default for Limiter {
    fn default() -> Self {
        Self {
            applied: 1.,
            phases: [kernel(0.25), kernel(0.5), kernel(0.75)],
            state: State::default(),
        }
    }
}

struct State {
    delay: [[f64; 2]; DELAY],
    cursor: usize,
    peaks: [f64; 2 * DELAY],
    gain: f64,
    release: Pole,
    attack: [f64; ATTACK],
    index: usize,
    sum: f64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            delay: [[0.; 2]; DELAY],
            cursor: 0,
            peaks: [0.; 2 * DELAY],
            gain: 1.,
            release: Pole::default(),
            attack: [1.; ATTACK],
            index: 0,
            sum: ATTACK as f64,
        }
    }
}

impl State {
    fn detect(&self, phases: &[[f64; TAPS]; 3]) -> f64 {
        // Cursor points to the newest sample. The FIR spans n-31..n,
        // so these phases reconstruct the interval starting at n-16.
        let start = self.cursor + DELAY + 1 - TAPS;
        let [l, r] = self.delay[(start + TAPS / 2 - 1) % DELAY];
        let mut peak = l.abs().max(r.abs());
        for taps in phases {
            let mut l = 0.;
            let mut r = 0.;
            for (i, k) in taps.iter().enumerate() {
                let [x, y] = self.delay[(start + i) % DELAY];
                l += k * x;
                r += k * y;
            }
            peak = peak.max(l.abs()).max(r.abs());
        }
        peak
    }

    fn window_max(&mut self, peak: f64) -> f64 {
        // Fixed-depth max tree: exactly seven ancestor updates per sample,
        // even for a long falling envelope followed by a large transient.
        let mut node = DELAY + self.cursor;
        self.peaks[node] = peak;
        while node > 1 {
            node /= 2;
            self.peaks[node] = self.peaks[2 * node].max(self.peaks[2 * node + 1]);
        }
        self.peaks[1]
    }

    fn smooth(&mut self, target: f64, release: f32, sr: u32) -> f64 {
        self.gain = target.min(self.gain + self.release.step(release, sr) * (1. - self.gain));
        // A 96-sample moving average turns instant gain drops into ramps.
        // Each detected peak remains in the max tree for 128 frames: even
        // with 16 frames of FIR delay this ramp finishes before the peak.
        self.sum += self.gain - self.attack[self.index];
        self.attack[self.index] = self.gain;
        self.index = (self.index + 1) % ATTACK;
        (self.sum / ATTACK as f64).clamp(0., 1.)
    }
}

impl Effect<3, 1> for Limiter {
    fn gains(&self) -> [f32; 1] {
        [self.applied]
    }
    const LATENCY: u32 = DELAY as u32;

    fn clear(&mut self) {
        self.state = State::default();
    }

    fn frame(&mut self, input: [f64; 2], [drive, ceiling, release]: [f32; 3], sr: u32) -> [f64; 2] {
        let s = &mut self.state;
        let delayed = s.delay[s.cursor];
        let drive = f64::from(db_to_lin(drive));
        s.delay[s.cursor] = input.map(|x| x * drive);
        let peak = s.window_max(s.detect(&self.phases));
        s.cursor = (s.cursor + 1) % DELAY;
        let limit = f64::from(db_to_lin(ceiling));
        let gain = s.smooth(limit / peak.max(limit), release, sr);
        // Also respect a falling automated ceiling during the attack ramp.
        let sample_peak = delayed[0].abs().max(delayed[1].abs());
        let gain = gain.min(limit / sample_peak.max(limit));
        self.applied = gain as f32;
        delayed.map(|x| x * gain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::processor::ParamBlock;

    #[test]
    fn transparent_below_ceiling_at_exact_reported_latency() {
        let p = ParamBlock::from_descs(params());
        let mut proc = create();
        for sr in [44100, 48000, 96000] {
            proc.set_sample_rate(sr, 512);
            assert_eq!(proc.latency_samples(), 128);
            let mut l = [0.; 512];
            let mut r = [0.; 512];
            l[1] = 0.25;
            r[300] = -0.125;
            proc.process(&mut l, &mut r, 512, &p);
            assert_eq!(l[129], 0.25);
            assert_eq!(r[428], -0.125);
            assert_eq!(l.iter().chain(&r).filter(|&&x| x != 0.).count(), 2);
        }
    }

    #[test]
    fn detects_inter_sample_over_that_sample_peaks_miss() {
        // fs/4 sine offset by 45 degrees. All samples are below 0 dBFS,
        // but its actual reconstructed amplitude is 0.8 * sqrt(2).
        let p = ParamBlock::from_descs(params());
        p.set(1, 0.);
        let mut l = [0.8; 8192];
        for x in l.as_chunks_mut::<4>().0 {
            x[2] = -0.8;
            x[3] = -0.8;
        }
        let mut r = [0.4; 8192];
        create().process(&mut l, &mut r, 8192, &p);
        for i in 1024..8192 {
            let true_peak = l[i].abs() * std::f32::consts::SQRT_2;
            assert!((0.997..=1.001).contains(&true_peak), "{true_peak}");
            assert!((r[i] * 2. - l[i].abs()).abs() < 1e-6);
        }
    }

    #[test]
    fn anticipates_transients_and_releases_without_clipping_channels() {
        let p = ParamBlock::from_descs(params());
        p.set(1, -6.);
        p.set(2, 10.);
        let mut l = [0.125; 4096];
        let mut r = [0.; 4096];
        r[256] = -4.;
        create().process(&mut l, &mut r, 4096, &p);
        assert_eq!(l[256], 0.125);
        assert!((0.04..0.1).contains(&l[320]));
        assert!((r[384] + 0.501187).abs() < 1e-5);
        assert!((r[384] + l[384] * 32.).abs() < 1e-6);
        assert!((0.124..0.125).contains(&l[4095]));
    }
}
