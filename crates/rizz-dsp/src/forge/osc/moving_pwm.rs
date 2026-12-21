//! Isolate slope discontinuities in a moving pulse-width warp. Destructive
//! foldback can coincide with musical sidebands, so compare complex samples
//! to a low-passed, analytic oversampled waveform, not an empty-bin count.
use super::{Mip, Morph, Tables, Warp, read_warped};
use crate::forge::tables::{CYCLE, TableBank};
use rustfft::{FftPlanner, num_complex::Complex};
use std::{
    f64::consts::{PI, TAU},
    hint::black_box,
    time::Instant,
};

const N: usize = 8192;
const RADIUS: f64 = 4.;
mod stack;

// Ideal low-pass of a unit ramp minus that ramp, tapered over four samples.
// Integrate sinc numerically once during setup; no special functions in the
// lane. Opposing corners can both contribute in a narrow pulse.
struct Residual([f64; 257]);

impl Residual {
    fn prepare() -> Self {
        Self(std::array::from_fn(|i| {
            let t = i as f64 / 64.;
            let dx = t / 1024.;
            let integral = (0..1024)
                .map(|k| {
                    let x = PI * (f64::from(k) + 0.5) * dx;
                    if x == 0. { 1. } else { x.sin() / x }
                })
                .sum::<f64>()
                * dx;
            ((PI * t).cos() / PI.powi(2) + t * (integral - 0.5))
                * (0.5 + 0.5 * (PI * t / RADIUS).cos())
        }))
    }

    fn value(&self, t: f64) -> f64 {
        let f = t * 64.;
        let i = (f as usize).min(255);
        self.0[i] + (self.0[i + 1] - self.0[i]) * (f - i as f64)
    }
}

#[derive(Clone, Copy)]
struct Point {
    phase: f64,
    amount: f64,
}

struct Lane<'a> {
    bank: &'a Tables,
    kernel: &'a Residual,
    rate: f64,
    previous_width: f64,
    mip: Mip,
}

impl Lane<'_> {
    fn sample<const CORRECT: bool>(&mut self, p: Point) -> f32 {
        self.at_morph::<CORRECT>(p, Morph::default())
    }

    fn at_morph<const CORRECT: bool>(&mut self, p: Point, morph: Morph) -> f32 {
        let raw = read_warped(
            self.bank,
            p.phase,
            self.rate,
            Warp::PulseWidth,
            p.amount,
            morph,
            &mut self.mip,
        );
        if !CORRECT {
            return raw;
        }
        let w = 0.5 - 0.49 * p.amount;
        let motion = w - self.previous_width;
        self.previous_width = w;
        let fast = 0.5 / w;
        let jump = fast - 0.5 / (1. - w);
        let mut y = f64::from(raw);
        // The moving boundary is stationary in phase-width coordinates.
        // Reversing direction flips both the order and the signed derivative.
        for (distance, speed, seam, change) in [
            (p.phase.min(1. - p.phase), self.rate.abs(), 0., jump),
            ((p.phase - w).abs(), (self.rate - motion).abs(), 0.5, -jump),
        ] {
            if distance < RADIUS * speed {
                let h = 1. / CYCLE as f64;
                let mut at =
                    |x| f64::from(self.bank.read(x, morph, self.rate * fast, &mut self.mip));
                let derivative = (at(seam + h) - at(seam - h)) / (2. * h);
                y += derivative * change * speed * self.kernel.value(distance / speed);
            }
        }
        y as f32
    }
}

#[derive(Clone, Copy, Debug)]
struct Case {
    bin: i32,
    modulation: i32,
    third: f64,
    origin: f64,
}

impl Case {
    fn coordinate(self, t: f64) -> (f64, f64) {
        let phase = (self.origin + f64::from(self.bin) * t / N as f64).rem_euclid(1.);
        let lfo = (TAU * f64::from(self.modulation) * t / N as f64).sin();
        let width = if self.third == 0. {
            0.26 + 0.18 * lfo
        } else {
            0.32 + 0.15 * lfo
        };
        (phase, width)
    }

    fn wave(self, angle: f64) -> f64 {
        angle.sin() + self.third * (3. * angle).sin()
    }

    fn reference(self, scale: usize) -> Vec<f64> {
        let size = N * scale;
        let mut bins: Vec<_> = (0..size)
            .map(|i| {
                let (x, w) = self.coordinate(i as f64 / scale as f64);
                let angle = if x < w {
                    PI * x / w
                } else {
                    TAU - PI * (1. - x) / (1. - w)
                };
                Complex::from(self.wave(angle))
            })
            .collect();
        let mut planner = FftPlanner::<f64>::new();
        planner.plan_fft_forward(size).process(&mut bins);
        // Keep both signed frequency halves, excluding exactly Nyquist.
        bins.copy_within(size - N / 2 + 1.., N / 2 + 1);
        bins[N / 2] = Complex::default();
        bins.truncate(N);
        planner.plan_fft_inverse(N).process(&mut bins);
        bins.into_iter().map(|v| v.re / size as f64).collect()
    }
}

fn power(y: &[f64]) -> f64 {
    y.iter().map(|x| x * x).sum()
}

fn error(y: &[f64], reference: &[f64]) -> f64 {
    let residual: f64 = y.iter().zip(reference).map(|(a, b)| (a - b).powi(2)).sum();
    10. * (residual / power(reference)).log10()
}

fn compare(case: Case, kernel: &Residual) {
    let reference = case.reference(64);
    let floor = error(&case.reference(32), &reference);
    let bank = Tables::build(&[std::array::from_fn(|i| {
        case.wave(TAU * i as f64 / CYCLE as f64) as f32
    })])
    .unwrap();
    let rate = f64::from(case.bin) / N as f64;
    let points: Vec<_> = (0..N)
        .map(|i| {
            let (phase, width) = case.coordinate(i as f64);
            // The third harmonic must survive even the leaner mip. Otherwise
            // this would also score the intentional loss of table harmonics.
            assert!(rate.abs() * 0.5 / width < if case.third == 0. { 0.5 } else { 0.0625 });
            Point {
                phase,
                amount: f64::from(((0.5 - width) / 0.49) as f32),
            }
        })
        .collect();
    let mut outputs = [vec![0.; N], vec![0.; N]];
    let mut times = [[0_u128; 16]; 2];
    for run in 0..18 {
        for side in [run % 2, 1 - run % 2] {
            let mut lane = Lane {
                bank: &bank,
                kernel,
                rate,
                previous_width: case.coordinate(-1.).1,
                mip: Mip::default(),
            };
            let out = &mut outputs[side];
            let start = Instant::now();
            for (y, &point) in out.iter_mut().zip(&points) {
                *y = f64::from(if side == 0 {
                    lane.sample::<false>(point)
                } else {
                    lane.sample::<true>(point)
                });
            }
            black_box(&out);
            let ns = start.elapsed().as_nanos();
            if run >= 2 {
                times[side][run - 2] = ns;
            }
        }
    }
    let ns = times.map(|mut t| {
        t.sort_unstable();
        (t[7] + t[8]) as f64 / (2. * N as f64)
    });
    let [raw, corrected] = outputs.each_ref().map(|v| error(v, &reference));
    let gain = 10. * (power(&outputs[1]) / power(&reference)).log10();
    let carrier = |v: &[f64]| {
        v.iter()
            .enumerate()
            .map(|(i, &y)| Complex::from_polar(y, -TAU * i as f64 * rate))
            .sum::<Complex<f64>>()
    };
    let ratio = carrier(&outputs[1]) / carrier(&reference);
    let db = 20. * ratio.norm().log10();
    let phase = ratio.arg().to_degrees();
    eprintln!(
        "{case:?} residual={raw:.3}->{corrected:.3} dB floor={floor:.3} gain={gain:.5} carrier={db:.5} dB {phase:.5} deg ns/sample={ns:?}"
    );
    assert!(floor < corrected - 30. && corrected < raw - 5., "{case:?}");
    assert!(
        gain.abs() < 0.01 && db.abs() < 0.01 && phase.abs() < 0.1,
        "{case:?}"
    );
}

#[test]
#[ignore = "serialized release: 32x/64x analytic reference and paired lane cost"]
fn moving_pwm_junctions() {
    let kernel = Residual::prepare();
    for bin in [19, 137, -137, 293] {
        for modulation in [0, 3, 31] {
            for third in [0., 0.2] {
                if bin == 293 && third != 0. {
                    continue;
                }
                compare(
                    Case {
                        bin,
                        modulation,
                        third,
                        origin: 0.137,
                    },
                    &kernel,
                );
            }
        }
    }
}
