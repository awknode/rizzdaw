//! Resolution at a fixed carrier and bin alignment, not a universal pitch
//! threshold. Contrast distinct peak ownership with actual voice tracking.
use super::*;

const SPACING: [usize; 13] = [4, 8, 12, 14, 16, 18, 20, 22, 24, 26, 28, 32, 40];
const DIRECT: f64 = 0.32;

fn tone(hz: f64, voice: usize, bleed: f64, frames: usize) -> Pair {
    let offset = if voice == 0 { 0. } else { 1.1 };
    std::array::from_fn(|ch| {
        let gain = if ch == voice { DIRECT } else { bleed };
        (0..frames)
            .map(|i| (gain * (TAU * hz * i as f64 / RATE as f64 + offset).sin()) as f32)
            .collect()
    })
}

fn sum(mut a: Pair, b: &Pair) -> Pair {
    for (dst, src) in a.iter_mut().zip(b) {
        for (x, y) in dst.iter_mut().zip(src) {
            *x += y;
        }
    }
    a
}

// A 40 ms projection can nearly cancel when two trajectories interfere.
// Count the lost windows explicitly and never unwrap across an unknown gap.
fn error(signal: &Pair, voice: usize, hz: f64, bleed: f64) -> (f64, f64, usize) {
    let mut previous = None::<C>;
    let mut lost = 0;
    let mut errors = vec![];
    let gain = DIRECT * DIRECT - bleed * bleed;
    let omega = TAU * hz / RATE as f64;
    let kernel: Vec<_> = (0..WIDTH)
        .map(|j| {
            C::from_polar(
                1. - (TAU * j as f64 / WIDTH as f64).cos(),
                -omega * j as f64,
            )
        })
        .collect();
    for start in (N..=signal[0].len() - 2 * N - WIDTH).step_by(DELTA) {
        let mut z = C::default();
        for (j, &bin) in kernel.iter().enumerate() {
            let i = start + j;
            let x = DIRECT * f64::from(signal[voice][i]) - bleed * f64::from(signal[1 - voice][i]);
            z += bin * x;
        }
        if z.norm() < 0.01 * WIDTH as f64 * gain {
            lost += 1;
            previous = None;
            continue;
        }
        z *= C::from_polar(1., -omega * start as f64);
        if let Some(last) = previous {
            errors.push((z * last.conj()).arg().abs() * RATE as f64 / (TAU * DELTA as f64));
        }
        previous = Some(z);
    }
    assert!(!errors.is_empty(), "no contiguous voice measurements");
    errors.sort_by(f64::total_cmp);
    let rms = (errors.iter().map(|x| x * x).sum::<f64>() / errors.len() as f64).sqrt();
    (rms, errors[errors.len() * 95 / 100], lost)
}

#[test]
#[ignore = "release spectral separation matrix with isolated voice renders"]
fn moving_pitch_separation_scan() {
    // Independent periodic-Hann stereo power spectra over all full windows,
    // nearest peak with ties down. Counts at 16, 18, 20 and 22 Hz only;
    // 4..14 Hz share every frame, 24..40 Hz share none in this fixture.
    for (target, total, transition) in [
        (
            35_729,
            64,
            [[0, 0, 64, 64], [20, 28, 39, 53], [24, 30, 35, 44]],
        ),
        (
            65_717,
            117,
            [[0, 0, 117, 117], [42, 53, 69, 93], [43, 55, 65, 80]],
        ),
    ] {
        for (bleed, counts) in [0., 0.12, 0.24].into_iter().zip(transition) {
            for hz in SPACING {
                let distance = hz as f64 * 0.5;
                let freq = [BASE - distance, BASE + distance];
                let [low, high] = std::array::from_fn(|v| tone(freq[v], v, bleed, RATE));
                let isolated = sum(
                    synthesize_at(&low, target, HOP),
                    &synthesize_at(&high, target, HOP),
                );
                let (linked, frames) = trace_at(&sum(low, &high), target, HOP, |_| distance);
                let distinct = frames.iter().filter(|f| f.owners[0] != f.owners[1]).count();
                let expected = match hz {
                    0..=14 => 0,
                    16..=22 => counts[(hz - 16) / 2],
                    _ => total,
                };
                assert_eq!(
                    (frames.len(), distinct),
                    (total, expected),
                    "target={target} bleed={bleed} Hz={hz}"
                );
                let ideal = sum(
                    tone(freq[0], 0, bleed, target),
                    &tone(freq[1], 1, bleed, target),
                );
                let pitch = |s: &Pair| [0, 1].map(|v| error(s, v, freq[v], bleed));
                for (rms, p95, lost) in pitch(&ideal) {
                    assert!(rms < 0.001 && p95 < 0.001 && lost == 0);
                }
                let combined = pitch(&linked);
                let separate = pitch(&isolated);
                let width = width_db(&ideal);
                eprintln!(
                    "separation target={target} hz={hz} bleed={bleed} distinct={distinct}/{total} rms_p95_Hz_lost linked={combined:?} separate={separate:?} width_error_dB linked={} separate={}",
                    width_db(&linked) - width,
                    width_db(&isolated) - width
                );
            }
        }
    }
}
