//! Dynamic pitch witnesses independent of the renderer's FFT bins and hop.
//! Time stretching should remap the modulation clock, not transpose it.
use super::*;

const BASE: f64 = 443.7;
const DELTA: usize = RATE / 200;
const WIDTH: usize = RATE / 25;
const SPECTRUM: usize = 16_384;
mod ownership;

#[derive(Clone, Copy, Debug)]
enum Motion {
    Vibrato,
    Drift,
}

impl Motion {
    // Integral of frequency vs. fractional progress; multiply by duration
    // in seconds, not by the length of the input, to obtain cycles.
    fn phase(self, voice: usize, frame: usize, frames: usize) -> f64 {
        let u = frame as f64 / frames as f64;
        let modulation = match self {
            Self::Vibrato => 7.5 * (1. - (TAU * 5. * u).cos()) / (TAU * 5.),
            Self::Drift => {
                // Two partials 4 to 10 Hz apart, inside one analysis bin.
                let direction = if voice == 0 { -1. } else { 1. };
                direction * (2. * u + 1.5 * u * u)
            }
        };
        TAU * (BASE * u + modulation) * frames as f64 / RATE as f64
    }

    fn reference(self, frames: usize) -> Pair {
        let mut out = [vec![0.; frames], vec![0.; frames]];
        for i in 0..frames {
            let a = self.phase(0, i, frames).sin();
            let b = (self.phase(1, i, frames) + 1.1).sin();
            out[0][i] = (0.32 * a + 0.12 * b) as f32;
            out[1][i] = (0.12 * a + 0.32 * b) as f32;
        }
        out
    }
}

// Demix the known stereo gains, then project each partial onto its own
// analytic trajectory. A constant phase offset cancels from the slope.
fn tracking(motion: Motion, signal: &Pair, voice: usize) -> (f64, f64) {
    let n = signal[0].len();
    let mut previous = None::<C>;
    let mut errors = Vec::new();
    for start in (N..=n - 2 * N - WIDTH).step_by(DELTA) {
        let mut z = C::default();
        for j in 0..WIDTH {
            let i = start + j;
            let sample =
                0.32 * f64::from(signal[voice][i]) - 0.12 * f64::from(signal[1 - voice][i]);
            let window = 1. - (TAU * j as f64 / WIDTH as f64).cos();
            z += C::from_polar(1., -motion.phase(voice, i, n)) * (sample * window);
        }
        // Do not count a vanishing carrier as a perfect zero-Hz error.
        assert!(
            z.norm() > 0.001 * WIDTH as f64,
            "lost voice {voice} at {start}"
        );
        if let Some(old) = previous {
            errors.push((z * old.conj()).arg().abs() * RATE as f64 / (TAU * DELTA as f64));
        }
        previous = Some(z);
    }
    errors.sort_by(f64::total_cmp);
    let rms = (errors.iter().map(|x| x * x).sum::<f64>() / errors.len() as f64).sqrt();
    (rms, errors[errors.len() * 95 / 100])
}

// Measure out-of-band power on the interior, away from both cut blends.
// The ±35 Hz guard includes the intended FM sidebands. Count both halves
// of the real spectrum and report the same measurement for the ideal pair.
fn leakage_db(signal: &Pair) -> f64 {
    let start = (signal[0].len() - SPECTRUM) / 2;
    let fft = FftPlanner::<f64>::new().plan_fft_forward(SPECTRUM);
    let mut total = 0.;
    let mut outside = 0.;
    for channel in signal {
        let mut bins: Vec<_> = channel[start..start + SPECTRUM]
            .iter()
            .enumerate()
            .map(|(i, &x)| {
                C::new(
                    f64::from(x) * (1. - (TAU * i as f64 / SPECTRUM as f64).cos()),
                    0.,
                )
            })
            .collect();
        fft.process(&mut bins);
        for (i, bin) in bins.iter().enumerate() {
            let hz = i.min(SPECTRUM - i) as f64 * RATE as f64 / SPECTRUM as f64;
            total += bin.norm_sqr();
            if (hz - BASE).abs() > 35. {
                outside += bin.norm_sqr();
            }
        }
    }
    assert!(total > 0.);
    10. * (outside / total).max(1e-20).log10()
}

fn width_db(signal: &Pair) -> f64 {
    let (mut mid, mut side) = (0., 0.);
    for i in N..signal[0].len() - 2 * N {
        let (l, r) = (f64::from(signal[0][i]), f64::from(signal[1][i]));
        mid += (l + r).powi(2);
        side += (l - r).powi(2);
    }
    assert!(mid > 0. && side > 0.);
    10. * (side / mid).log10()
}

fn render(input: &Pair, target: usize, hop: usize) -> Pair {
    let mut wet = synthesize_at(input, target, hop);
    closing::finish(input, &mut wet, true);
    wet
}

#[test]
fn moving_pitch_oracle_rejects_flat_tone_swapped_drift_and_spurs() {
    for target in [35_729, 65_717] {
        for motion in [Motion::Vibrato, Motion::Drift] {
            let ideal = motion.reference(target);
            for voice in 0..2 {
                assert!(tracking(motion, &ideal, voice).1 < 0.01);
            }
            let mut corrupted = ideal.clone();
            for (i, x) in corrupted[0].iter_mut().enumerate() {
                *x += (0.09 * (TAU * 1700. * i as f64 / RATE as f64).sin()) as f32;
            }
            assert!(leakage_db(&corrupted) > leakage_db(&ideal) + 20.);
            if matches!(motion, Motion::Drift) {
                let [a, b] = ideal;
                assert!(tracking(motion, &[b, a], 0).0 > 4.);
            }
        }
    }
    let flat = [tone(BASE, 0.), tone(BASE, 1.1)];
    assert!(tracking(Motion::Vibrato, &flat, 0).0 > 4.);
}

#[test]
fn moving_pitch_identity_at_both_hops() {
    for motion in [Motion::Vibrato, Motion::Drift] {
        let input = motion.reference(RATE);
        for hop in [256, 512] {
            let wet = render(&input, RATE, hop);
            assert!(
                wet.iter()
                    .flatten()
                    .zip(input.iter().flatten())
                    .all(|(x, y)| (x - y).abs() < 1e-6)
            );
        }
    }
}

#[test]
#[ignore = "paired dynamic tonal workers; release only, run alone"]
fn moving_pitch_hop_cost() {
    let hops = [512, 256];
    for motion in [Motion::Vibrato, Motion::Drift] {
        let input = motion.reference(RATE);
        for target in [35_729, 65_717] {
            let ideal = motion.reference(target);
            let floor = leakage_db(&ideal);
            let width = width_db(&ideal);
            let mut times = [[0.; 10]; 2];
            for hop in hops {
                let wet = render(&input, target, hop);
                for (a, b) in wet.iter().zip(&input) {
                    assert_eq!(a.len(), target);
                    assert!(a.iter().all(|x| x.is_finite()));
                    assert_eq!((a.first(), a.last()), (b.first(), b.last()));
                }
                let errors = [0, 1].map(|v| tracking(motion, &wet, v));
                let leak = leakage_db(&wet);
                let width_error = width_db(&wet) - width;
                eprintln!(
                    "{motion:?} target={target} hop={hop} (rms,p95)_Hz={errors:?} leakage_dB={leak} ideal_dB={floor} width_delta_dB={width_error}"
                );
            }
            // Paired measurement order is deliberate: each repetition times both
            // hop sizes in alternating sequence and indexes `times[j][i]`; the
            // loop is over repetitions, not over the data being indexed.
            #[allow(clippy::needless_range_loop)]
            for i in 0..10 {
                for j in [i % 2, 1 - i % 2] {
                    let start = Instant::now();
                    black_box(render(&input, target, hops[j]));
                    times[j][i] = start.elapsed().as_secs_f64() * 1000.;
                }
            }
            let mut ratios: [f64; 10] = std::array::from_fn(|i| times[1][i] / times[0][i]);
            ratios.sort_by(f64::total_cmp);
            eprintln!(
                "{motion:?} target={target} ms_512={:?} ms_256={:?} median_paired_ratio={}",
                times[0],
                times[1],
                (ratios[4] + ratios[5]) / 2.
            );
        }
    }
}
