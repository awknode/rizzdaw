use super::{aligned, candidate};
use crate::stretch::{self, resample_planar};
use std::{f64::consts::TAU, hint::black_box, time::Instant};

const RATE: usize = 48_000;
const MS: usize = RATE / 1000;
type Stereo = [Vec<f32>; 2];

struct Case {
    audio: Stereo,
    target: usize,
    hop: usize,
}

impl Case {
    fn scalar(&self) -> Stereo {
        let input = self.audio.each_ref().map(Vec::as_slice);
        let mut out = std::array::from_fn(|_| Vec::with_capacity(self.target));
        candidate::<false>(&input, &mut out, self.target, self.hop, RATE);
        out
    }

    fn render(&self, trial: bool) -> Stereo {
        let input = self.audio.each_ref().map(Vec::as_slice);
        let mut out = std::array::from_fn(|_| Vec::with_capacity(self.target));
        if trial {
            candidate::<true>(&input, &mut out, self.target, self.hop, RATE);
        } else {
            stretch::segment(&input, &mut out, self.target, self.hop);
        }
        out
    }

    fn checked(&self, trial: bool) -> Stereo {
        let out = self.render(trial);
        for (pcm, src) in out.iter().zip(&self.audio) {
            assert_eq!(pcm.len(), self.target);
            assert!(pcm.iter().all(|x| x.is_finite()));
            assert_eq!((pcm.first(), pcm.last()), (src.first(), src.last()));
        }
        out
    }
}

#[test]
fn alignment_prefers_shape_over_level_even_in_the_side_channel() {
    let mut src = [0.; 16];
    src[2] = 0.3;
    src[3] = 0.15;
    src[10] = 4.;
    let opposite = src.map(|x| -x);
    let input = [&src[..], &opposite[..]];
    let mut output = [vec![0.; 8], vec![0.; 8]];
    assert_eq!(aligned::<true>(&input, &output, 0, 4, 8, 8), 4);
    output[0][2] = 1.;
    output[1][2] = -1.;
    assert_eq!(stretch::align(&input, &output, 0, 4, 8, 8), 0);
    assert_eq!(aligned::<true>(&input, &output, 0, 4, 8, 8), 8);
}

#[test]
fn reuse_norm_refines_silent_coarse_pass_and_matches_stereo_offsets() {
    // At 384 frames the coarse pass reads every second frame. The only
    // reference impulse is odd and requires a fine pass two samples right.
    let mut input = vec![0.; 768];
    input[192 + 7 + 2] = 0.5;
    let mut output = vec![0.; 384];
    output[7] = 1.;
    assert_eq!(aligned::<true>(&[&input], &[output], 0, 192, 384, 384), 194);
    for hop in [127, 384, 960, 1728] {
        for scale in [0., 1e-30_f32, 1., 1e25] {
            let src: Vec<_> = (0..hop * 2)
                .map(|i| (((i * 73 + i * i * 19) % 101) as f32 - 50.) * scale)
                .collect();
            let side: Vec<_> = src.iter().map(|x| -x).collect();
            let output = [src.clone(), side.clone()];
            for center in [0, hop / 2, hop - 1, hop] {
                for channels in 1..=2 {
                    let planes = [src.as_slice(), side.as_slice()];
                    let raw = &planes[..channels];
                    let dst = &output[..channels];
                    let expected = aligned::<false>(raw, dst, 7, center, hop, hop);
                    assert_eq!(aligned::<true>(raw, dst, 7, center, hop, hop), expected);
                    if scale == 0. {
                        assert_eq!(expected, center);
                    }
                }
            }
        }
    }
}

#[test]
fn reuse_norm_keeps_rendered_stereo_bits() {
    for case in [drums(38_400), drums(67_200), chord(57_600)] {
        let scalar = case.scalar();
        let optimized = case.checked(true);
        for (a, b) in scalar.iter().zip(&optimized) {
            assert_eq!(a.len(), b.len());
            assert_eq!(
                a.iter()
                    .zip(b)
                    .position(|(x, y)| x.to_bits() != y.to_bits()),
                None
            );
        }
    }
}

#[test]
fn expansion_does_not_echo_a_side_only_attack() {
    // The local attack metric can't see a second copy outside its window.
    // Compare the entire output against one isolated bipolar burst instead.
    let mut left = vec![0.; RATE / 4];
    let at = 73 * MS;
    let burst = [0.7, -0.5, 0.3, -0.1];
    left[at..at + burst.len()].copy_from_slice(&burst);
    let right = left.iter().map(|x| -x).collect();
    let case = Case {
        audio: [left, right],
        target: RATE / 2,
        hop: 8 * MS,
    };
    let out = case.checked(true);
    let mut expected = vec![0.; case.target];
    expected[2 * at..2 * at + burst.len()].copy_from_slice(&burst);
    assert!(out[0] == expected);
    assert!(out[1].iter().zip(expected).all(|(&r, l)| r == -l));
}

// A swung eighth-note pattern with a pickup. Offset attacks from both the
// synthesis grid and millisecond boundaries. Alternate kick, hat and snare.
const HITS: [usize; 8] = [3011, 9693, 15025, 21701, 27014, 33687, 39023, 45699];

#[test]
fn paired_attacks_and_marker_crossing_are_each_present_once() {
    // The first two hits are just 16 ms apart. The third straddles a
    // marker. Compare the whole signed waveform, including all silent gaps.
    let burst = [0.75, -0.5, 0.125, -0.25];
    let split = 100 * MS;
    let mut src = vec![0.; 2 * split];
    for at in [32 * MS, 48 * MS, split - 2] {
        src[at..at + 4].copy_from_slice(&burst);
    }
    let side: Vec<_> = src.iter().map(|x| -x).collect();
    for (marker, hits) in [(80 * MS, [1229, 1843]), (140 * MS, [2150, 3226])] {
        let mut expected = vec![0.; 2 * split];
        for at in [hits[0], hits[1], marker - 2] {
            expected[at..at + 4].copy_from_slice(&burst);
        }
        let mut out = [Vec::new(), Vec::new()];
        candidate::<true>(
            &[&src[..split], &side[..split]],
            &mut out,
            marker,
            8 * MS,
            RATE,
        );
        candidate::<true>(
            &[&src[split..], &side[split..]],
            &mut out,
            2 * split - marker,
            8 * MS,
            RATE,
        );
        assert_eq!(out[0].len(), 2 * split);
        assert_eq!(out[1].len(), 2 * split);
        for (i, &value) in expected.iter().enumerate() {
            assert_eq!(
                (out[0][i], out[1][i]),
                (value, -value),
                "marker {marker}, frame {i}"
            );
        }
    }
}

fn drums(target: usize) -> Case {
    let mut audio: Stereo = std::array::from_fn(|channel| {
        (0..RATE)
            .map(|i| {
                let t = i as f64 / RATE as f64;
                (0.065 * (TAU * 82.41 * t + channel as f64 * 0.25).sin()) as f32
            })
            .collect()
    });
    let mut seed = 7531_u32;
    for (beat, at) in HITS.into_iter().enumerate() {
        for i in 0..(RATE - at).min(110 * MS) {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = seed as i32 as f64 / i32::MAX as f64;
            let t = i as f64 / RATE as f64;
            let (sound, pan) = match beat % 4 {
                0 => {
                    let phase = TAU * (53. * t + 2. * (1. - (-80. * t).exp()));
                    (
                        0.6 * phase.sin() * (-30. * t).exp() + 0.33 * noise * (-650. * t).exp(),
                        0.95,
                    )
                }
                2 => (
                    (0.36 * noise + 0.18 * (TAU * 192. * t).sin()) * (-38. * t).exp(),
                    1.25,
                ),
                _ => (0.32 * noise * (-130. * t).exp(), 0.4),
            };
            audio[0][at + i] += sound as f32;
            audio[1][at + i] += (sound * pan) as f32;
        }
    }
    Case {
        audio,
        target,
        hop: 8 * MS,
    }
}

/// Joint stereo waveform error includes gain and image damage. Allow up to
/// one millisecond of timing error, with only one offset for both channels.
fn attacks(case: &Case, output: &Stereo) -> (f64, usize) {
    let (mut error, mut worst_lag) = (0., 0);
    for hit in HITS {
        let expected = (hit * case.target + RATE / 2) / RATE;
        let mut best = (f64::INFINITY, 0);
        for at in expected - MS..=expected + MS {
            let mut residual = 0.;
            let mut signal = 0.;
            for (src, dst) in case.audio.iter().zip(output) {
                for i in 0..6 * MS {
                    signal += f64::from(src[hit + i]).powi(2);
                    residual += f64::from(src[hit + i] - dst[at + i]).powi(2);
                }
            }
            if residual / signal < best.0 {
                best = (residual / signal, expected.abs_diff(at));
            }
        }
        error += best.0;
        worst_lag = worst_lag.max(best.1);
    }
    ((error / HITS.len() as f64).sqrt(), worst_lag)
}

#[test]
fn preserve_stereo_drum_attacks_in_both_directions() {
    for target in [38_400, 67_200] {
        let case = drums(target);
        let baseline = attacks(&case, &case.checked(false));
        let trial = attacks(&case, &case.checked(true));
        eprintln!(
            "drums {target}: (relative attack RMS error, worst lag frames within ±1 ms) production={baseline:?} trial={trial:?}"
        );
        assert!(trial.0 < 0.05 && trial.0 < baseline.0 * 0.5);
        assert!(trial.1 <= MS / 2);
    }
}

const NOTES: [f64; 3] = [220., 275., 330.];

fn chord(target: usize) -> Case {
    // Just major triad, different voicing per channel and gentle tremolo.
    let dry: Stereo = [[0.31, 0.15, 0.07], [0.09, 0.19, 0.27]].map(|gains| {
        (0..RATE)
            .map(|i| {
                let t = i as f64 / RATE as f64;
                let mix = NOTES
                    .into_iter()
                    .zip(gains)
                    .map(|(hz, gain)| gain * (TAU * hz * t).sin())
                    .sum::<f64>();
                (mix * (0.8 + 0.15 * (TAU * 3. * t).sin())) as f32
            })
            .collect()
    });
    // Same delay-compensated +7 semitone front end as process(), prepared
    // once for both paths and excluded from the segment cost measurement.
    let audio = resample_planar(&dry, 1_498_307, 1_000_000)
        .unwrap()
        .try_into()
        .unwrap();
    Case {
        audio,
        target,
        hop: 36 * MS,
    }
}

fn width_db(audio: &Stereo) -> f64 {
    let mut mid = 0.;
    let mut side = 0.;
    for (&l, &r) in audio[0].iter().zip(&audio[1]) {
        mid += f64::from(l + r).powi(2);
        side += f64::from(l - r).powi(2);
    }
    10. * (side / mid).log10()
}

/// Hann-windowed projection at each expected pitch, plus a local frequency
/// scan. The power fraction guards against a weak peak in noisy output.
fn chord_metrics(case: &Case, audio: &Stereo) -> (f64, f64, f64) {
    let n = RATE / 2;
    let start = (case.target - n) / 2;
    let mut windowed = vec![0.; n];
    let mut worst_hz: f64 = 0.;
    let mut weakest = f64::INFINITY;
    for channel in audio {
        let mut energy = 0.;
        for (i, x) in windowed.iter_mut().enumerate() {
            let w = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
            let sample = f64::from(channel[start + i]);
            *x = sample * w;
            energy += sample * sample * w;
        }
        let mut captured = 0.;
        for expected in NOTES.map(|hz| hz * 2_f64.powf(7. / 12.)) {
            let mut best = (0., 0.);
            for bin in -24..=24 {
                let offset = f64::from(bin) * 0.25;
                let k = 2. * (TAU * (expected + offset) / RATE as f64).cos();
                let (mut a, mut b) = (0., 0.);
                for x in &windowed {
                    (a, b) = (x + k * a - b, a);
                }
                let power = a * a + b * b - k * a * b;
                if bin == 0 {
                    captured += power;
                }
                if power > best.0 {
                    best = (power, offset.abs());
                }
            }
            worst_hz = worst_hz.max(best.1);
        }
        weakest = weakest.min(4. * captured / (n as f64 * energy));
    }
    (worst_hz, weakest, width_db(audio) - width_db(&case.audio))
}

#[test]
fn pitched_chord_keeps_notes_and_stereo_balance() {
    let case = chord(57_600);
    let baseline = chord_metrics(&case, &case.checked(false));
    let trial = chord_metrics(&case, &case.checked(true));
    eprintln!(
        "chord +7: (worst pitch error Hz, min expected power fraction, side/mid drift dB) production={baseline:?} trial={trial:?}"
    );
    assert!(trial.0 <= 1. && trial.1 > 0.9 && trial.2.abs() < 0.5);
    assert!(trial.1 >= baseline.1 - 0.03);
}

#[test]
#[ignore = "paired wall time: run in release with --ignored --nocapture --test-threads=1"]
fn paired_release_cost() {
    for (name, case) in [("drums", drums(67_200)), ("chord", chord(57_600))] {
        for trial in [false, true] {
            black_box(case.checked(trial));
        }
        black_box(case.scalar());
        for baseline in ["production", "scalar"] {
            let time = |trial: bool| {
                let start = Instant::now();
                for _ in 0..4 {
                    black_box(if !trial && baseline == "scalar" {
                        case.scalar()
                    } else {
                        case.render(trial)
                    });
                }
                start.elapsed().as_secs_f64() * 250.
            };
            let mut samples = [[0.; 3]; 11];
            for (i, sample) in samples.iter_mut().enumerate() {
                let (reference, trial) = if i % 2 == 0 {
                    (time(false), time(true))
                } else {
                    let trial = time(true);
                    (time(false), trial)
                };
                *sample = [reference, trial, trial / reference];
            }
            let [reference, trial, ratio] = [0, 1, 2].map(|column| {
                let mut values = samples.map(|row| row[column]);
                values.sort_by(f64::total_cmp);
                values[5]
            });
            eprintln!(
                "{name}: {} stereo frames, median ms/render {baseline}={reference:.3} reused={trial:.3}, median paired ratio={ratio:.2}x",
                case.target
            );
        }
    }
}
