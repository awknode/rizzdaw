//! Opposing linear glides. Voice zero starts low and ends high; never
//! relabel the voices by instantaneous frequency after they cross.
use super::*;
mod hold;

#[derive(Clone, Copy)]
struct Crossing {
    carrier: f64,
    bleed: f64,
}

impl Crossing {
    fn phase(self, voice: usize, i: usize, frames: usize) -> f64 {
        let u = i as f64 / frames as f64;
        let offset = if voice == 0 { 0. } else { 1.1 };
        let sweep = if voice == 0 { -32. } else { 32. };
        TAU * (self.carrier + sweep * (1. - u)) * i as f64 / RATE as f64 + offset
    }

    fn glide(self, voice: usize, frames: usize) -> Pair {
        std::array::from_fn(|ch| {
            let gain = if ch == voice { 0.32 } else { self.bleed };
            (0..frames)
                .map(|i| (gain * self.phase(voice, i, frames).sin()) as f32)
                .collect()
        })
    }
}

fn mix(mut a: Pair, b: &Pair) -> Pair {
    for (dst, src) in a.iter_mut().zip(b) {
        for (x, y) in dst.iter_mut().zip(src) {
            *x += y;
        }
    }
    a
}

// Measure pitch on the known inverse stereo matrix, but interchannel
// phase on the actual mix. Phase error is circular and referenced to the
// time-remapped ideal mix, which itself has nonzero phase near the crossing.
fn measure(
    crossing: Crossing,
    signal: &Pair,
    ideal: &Pair,
    voice: usize,
    region: std::ops::Range<usize>,
) -> (f64, f64, usize, usize) {
    let mut last = None::<C>;
    let mut pitch = vec![];
    let mut angle = vec![];
    let mut lost = 0;
    let mut phase_lost = 0;
    for start in (region.start..=region.end - WIDTH).step_by(DELTA) {
        let mut z = [C::default(); 4];
        for j in 0..WIDTH {
            let i = start + j;
            let w = 1. - (TAU * j as f64 / WIDTH as f64).cos();
            let bin = C::from_polar(w / WIDTH as f64, -crossing.phase(voice, i, ideal[0].len()));
            for (v, channel) in z.iter_mut().zip(signal.iter().chain(ideal)) {
                *v += bin * f64::from(channel[i]);
            }
        }
        let isolated = z[voice] * 0.32 - z[1 - voice] * crossing.bleed;
        if isolated.norm() < 0.01 * (0.32 * 0.32 - crossing.bleed * crossing.bleed) {
            lost += 1;
            last = None;
        } else {
            if let Some(prev) = last {
                pitch.push((isolated * prev.conj()).arg() * RATE as f64 / (TAU * DELTA as f64));
            }
            last = Some(isolated);
        }
        if z.iter().any(|x| x.norm() < 0.001) {
            phase_lost += 1;
        } else {
            let observed = z[0] * z[1].conj();
            let reference = z[2] * z[3].conj();
            angle.push((observed * reference.conj()).arg().to_degrees());
        }
    }
    let rms = |values: &[f64]| {
        assert!(!values.is_empty() && values.iter().all(|v| v.is_finite()));
        (values.iter().map(|v| v * v).sum::<f64>() / values.len() as f64).sqrt()
    };
    (rms(&pitch), rms(&angle), lost, phase_lost)
}

#[test]
#[ignore = "release crossing diagnostics with two isolated controls per hop and ratio"]
fn moving_pitch_glides_lose_and_reacquire_separate_owners() {
    let crossing = Crossing {
        carrier: BASE,
        bleed: 0.12,
    };
    let a = crossing.glide(0, RATE);
    let b = crossing.glide(1, RATE);
    let input = mix(a.clone(), &b);
    // Independent periodic-Hann FFT maxima on the input. First shared
    // synthesis frame and first distinct frame after the crossing.
    for (target, hop, total, loss, recovery) in [
        (35729, 256, 128, 12800, 23296),
        (35729, 512, 64, 12800, 23552),
        (65717, 256, 235, 23296, 42752),
        (65717, 512, 117, 23552, 43008),
    ] {
        let (linked, trace) = trace_at(&input, target, hop, |i| {
            32. * (1. - 2. * i as f64 / RATE as f64)
        });
        assert_eq!(trace.len(), total);
        for frame in trace {
            let expected = if frame.output < loss {
                std::cmp::Ordering::Less
            } else if frame.output < recovery {
                std::cmp::Ordering::Equal
            } else {
                std::cmp::Ordering::Greater
            };
            assert_eq!(
                frame.owners[0].cmp(&frame.owners[1]),
                expected,
                "target={target} hop={hop} at={}",
                frame.output
            );
        }
        let separate = mix(
            synthesize_at(&a, target, hop),
            &synthesize_at(&b, target, hop),
        );
        let ideal = mix(crossing.glide(0, target), &crossing.glide(1, target));
        for region in [N..loss, loss..recovery, recovery..target - 2 * N] {
            for voice in 0..2 {
                let metrics = |s: &Pair| measure(crossing, s, &ideal, voice, region.clone());
                let (hz, angle, lost, _) = metrics(&ideal);
                assert!(hz < 0.001 && angle < 1e-8 && lost == 0);
                eprintln!(
                    "glides target={target} hop={hop} region={region:?} voice={voice} rms_Hz_rms_phase_deg_lost_pitch_lost_phase linked={:?} isolated={:?}",
                    metrics(&linked),
                    metrics(&separate)
                );
            }
        }
    }
}

#[test]
#[ignore = "release: 64 crossing traces and paired isolated-voice projections"]
fn moving_pitch_glide_bins_detect_repeated_ownership_loss() {
    // Independent periodic-Hann rFFT on the f32 input. Each row covers
    // eight eighth-bin carrier offsets. Count runs *and* shared frames:
    // a single first/last range overstates the coupled time when the
    // moving partials temporarily resolve inside the crossing.
    for (target, hop, weak, strong, runs) in [
        (
            35729,
            256,
            [40, 41, 42, 44, 53, 45, 42, 41],
            [34, 36, 40, 42, 50, 49, 45, 43],
            [3, 5, 5, 5, 3, 3, 3, 3],
        ),
        (
            35729,
            512,
            [20, 21, 21, 22, 27, 23, 21, 21],
            [18, 19, 20, 21, 25, 25, 22, 22],
            [3, 4, 4, 5, 3, 3, 2, 2],
        ),
        (
            65717,
            256,
            [74, 76, 78, 81, 98, 82, 78, 76],
            [64, 67, 72, 79, 91, 90, 82, 79],
            [3, 5, 5, 5, 3, 3, 3, 3],
        ),
        (
            65717,
            512,
            [37, 38, 39, 41, 49, 41, 39, 38],
            [32, 33, 37, 40, 45, 45, 42, 39],
            [3, 4, 5, 5, 3, 3, 3, 2],
        ),
    ] {
        for (bleed, expected, count) in [(0.04, weak, [1; 8]), (0.24, strong, runs)] {
            for (step, shared) in expected.into_iter().enumerate() {
                let carrier = (37. + step as f64 / 8.) * RATE as f64 / N as f64;
                let crossing = Crossing { carrier, bleed };
                let a = crossing.glide(0, RATE);
                let b = crossing.glide(1, RATE);
                let (linked, trace) =
                    trace_carrier(&mix(a.clone(), &b), target, hop, carrier, |i| {
                        32. * (1. - 2. * i as f64 / RATE as f64)
                    });
                let mut intervals = Vec::new();
                let mut start = None;
                for frame in trace {
                    if frame.owners[0] == frame.owners[1] {
                        start.get_or_insert(frame.output);
                    } else if let Some(first) = start.take() {
                        intervals.push(first..frame.output);
                    }
                }
                assert!(start.is_none(), "no recovery at {carrier} Hz");
                let frames = intervals.iter().map(|r| r.len() / hop).sum::<usize>();
                assert_eq!(
                    (frames, intervals.len()),
                    (shared, count[step]),
                    "target={target} hop={hop} bleed={bleed} step={step}: {intervals:?}"
                );
                let region = intervals[0].start..intervals.last().unwrap().end;
                let ideal = mix(crossing.glide(0, target), &crossing.glide(1, target));
                let separate = mix(
                    synthesize_at(&a, target, hop),
                    &synthesize_at(&b, target, hop),
                );
                for voice in 0..2 {
                    let metrics = |s: &Pair| measure(crossing, s, &ideal, voice, region.clone());
                    let (hz, angle, lost, _) = metrics(&ideal);
                    assert!(hz < 0.001 && angle < 1e-8 && lost == 0);
                    eprintln!(
                        "glide_bins target={target} hop={hop} carrier={carrier} bleed={bleed} voice={voice} shared={frames} intervals={intervals:?} crossing_rms_Hz_phase_deg_lost_pitch_phase linked={:?} isolated={:?}",
                        metrics(&linked),
                        metrics(&separate)
                    );
                }
            }
        }
    }
}
