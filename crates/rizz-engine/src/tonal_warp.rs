//! Offline tonal segment experiment, here to reuse the existing FFT dependency.
//! Phase vocoder and peak locking background: Driedger & Müller, 2016,
//! doi:10.3390/app6020057. Run on a single trim after any pitch resampling.
//! Keep transients out of this experiment: spectral windows can smear them.
use rizz_media::{DecodedBuffer, stretch};
use rustfft::{FftPlanner, num_complex::Complex64 as C};
use std::{f64::consts::TAU, hint::black_box, time::Instant};

const RATE: usize = 48_000;
const N: usize = 4096;
const HALF: usize = N / 2;
const HOP: usize = 512;
type Pair = [Vec<f32>; 2];
mod closing;
mod motion;

struct Link {
    previous: [Vec<C>; 2],
    rotation: Vec<C>,
    power: Vec<f64>,
    peaks: Vec<(usize, C)>,
    hold: Option<Hold>,
}

// Experimental, measured in *source* samples so a shorter synthesis hop
// cannot silently change the persistence time. Only a genuine local maximum
// can rearm a bin. Never carry the previous frame's complex value forward:
// the retained bin must still supply motion from the current stereo FFT.
struct Hold {
    remaining: Vec<usize>,
    retained: usize,
}

impl Hold {
    fn new() -> Self {
        Self {
            remaining: vec![0; HALF + 1],
            retained: 0,
        }
    }

    fn accept(&mut self, k: usize, peak: bool, power: &[f64], advance: usize) -> bool {
        if peak {
            self.remaining[k] = 1024;
            return true;
        }
        let left = self.remaining[k];
        if left == 0 {
            return false;
        }
        let neighbor = power[k - 1].max(power[k + 1]);
        if advance == 0 || advance > left || power[k] <= 0. || power[k] * 2. < neighbor {
            self.remaining[k] = 0;
            return false;
        }
        self.remaining[k] -= advance;
        self.retained += 1;
        true
    }
}

impl Link {
    fn new() -> Self {
        Self {
            previous: std::array::from_fn(|_| vec![C::default(); HALF + 1]),
            rotation: vec![C::new(1., 0.); HALF + 1],
            power: vec![0.; HALF + 1],
            peaks: Vec::with_capacity(HALF),
            hold: None,
        }
    }

    fn propagate(&mut self, bins: &mut [Vec<C>; 2], advance: usize, synthesis_hop: usize) {
        // Neither the peak map nor the motion estimate folds L+R. A signal
        // entirely in the side channel must still drive the common clock.
        for (k, energy) in self.power.iter_mut().enumerate() {
            *energy = bins[0][k].norm_sqr() + bins[1][k].norm_sqr();
        }
        self.peaks.clear();
        for k in 1..HALF {
            let level = self.power[k];
            let peak = level > self.power[k - 1] && level >= self.power[k + 1];
            let accepted = match &mut self.hold {
                None => peak,
                Some(hold) => hold.accept(k, peak, &self.power, advance),
            };
            if !accepted {
                continue;
            }
            let motion =
                bins[0][k] * self.previous[0][k].conj() + bins[1][k] * self.previous[1][k].conj();
            let turn = if advance == 0 || motion.norm_sqr() == 0. {
                C::new(1., 0.)
            } else {
                // Remove the expected bin advance before unwrapping. The
                // current spectrum already includes the analysis advance;
                // accumulate only the difference to the synthesis hop.
                let da = advance as f64;
                let center = TAU * k as f64 / N as f64;
                let residual = (motion * C::from_polar(1., -center * da)).arg();
                let omega = center + residual / da;
                self.rotation[k] * C::from_polar(1., omega * (synthesis_hop as f64 - da))
            };
            self.peaks.push((k, turn));
        }
        // Retain analysis phases, never the rotated synthesis phases.
        for (prev, channel) in self.previous.iter_mut().zip(bins.iter()) {
            prev.copy_from_slice(&channel[..=HALF]);
        }
        if self.peaks.is_empty() {
            self.rotation.fill(C::new(1., 0.));
            return;
        }
        let mut owner = 0;
        for k in 1..HALF {
            if owner + 1 < self.peaks.len() && 2 * k > self.peaks[owner].0 + self.peaks[owner + 1].0
            {
                owner += 1;
            }
            // Same rotation for both channels, preserving phase within each
            // peak's neighborhood and the input's inter-channel phase.
            self.rotation[k] = self.peaks[owner].1;
            for channel in &mut *bins {
                channel[k] *= self.rotation[k];
                channel[N - k] = channel[k].conj();
            }
        }
    }
}

fn synthesize(input: &Pair, target: usize) -> Pair {
    synthesize_at(input, target, HOP)
}

// Keep the analysis window and both cut blends fixed while varying the
// spacing between frames. Only the propagation clock and overlap change.
fn synthesize_at(input: &Pair, target: usize, synthesis_hop: usize) -> Pair {
    synthesize_observed(input, target, synthesis_hop, |_, _, _| {})
}

fn synthesize_observed(
    input: &Pair,
    target: usize,
    synthesis_hop: usize,
    observe: impl FnMut(usize, usize, &Link),
) -> Pair {
    synthesize_trial(input, target, synthesis_hop, false, observe)
}

fn synthesize_trial(
    input: &Pair,
    target: usize,
    synthesis_hop: usize,
    hold: bool,
    mut observe: impl FnMut(usize, usize, &Link),
) -> Pair {
    assert!(matches!(synthesis_hop, 256 | 512));
    let frames = input[0].len();
    assert_eq!(frames, input[1].len());
    assert!((N..=16_000_000).contains(&frames));
    assert!((N..=16_000_000).contains(&target));
    assert!(target <= 2 * frames && frames <= 2 * target);
    let mut planner = FftPlanner::<f64>::new();
    let forward = planner.plan_fft_forward(N);
    let inverse = planner.plan_fft_inverse(N);
    let scratch = forward
        .get_inplace_scratch_len()
        .max(inverse.get_inplace_scratch_len());
    let mut work = vec![C::default(); scratch];
    let mut link = Link::new();
    link.hold = hold.then(Hold::new);
    let mut bins = std::array::from_fn(|_| vec![C::default(); N]);
    let window: Vec<_> = (0..N)
        .map(|i| 0.5 - 0.5 * (TAU * i as f64 / N as f64).cos())
        .collect();
    let mut weights = vec![0.; target];
    let mut out = [vec![0f64; target], vec![0f64; target]];
    let mut previous = 0;
    for at in (0..target).step_by(synthesis_hop) {
        // Round absolute positions instead of rounding a fixed hop. Use
        // the actual advance for the frequency estimate at each frame.
        let center = ((at as u64 * frames as u64 + target as u64 / 2) / target as u64) as usize;
        for (plane, src) in bins.iter_mut().zip(input) {
            plane.fill(C::default());
            let first = center.saturating_sub(HALF);
            for (i, &sample) in src[first..(center + HALF).min(frames)].iter().enumerate() {
                let j = first + i + HALF - center;
                plane[j].re = f64::from(sample) * window[j];
            }
            forward.process_with_scratch(plane, &mut work);
        }
        link.propagate(&mut bins, center - previous, synthesis_hop);
        observe(at, center, &link);
        previous = center;
        for plane in &mut bins {
            inverse.process_with_scratch(plane, &mut work);
        }
        let first = at.saturating_sub(HALF);
        for (offset, weight) in weights[first..(at + HALF).min(target)]
            .iter_mut()
            .enumerate()
        {
            let i = first + offset;
            let j = i + HALF - at;
            *weight += window[j] * window[j];
            for (dst, plane) in out.iter_mut().zip(&bins) {
                dst[i] += plane[j].re * window[j];
            }
        }
    }
    // Restore the first cut with a short raised-cosine blend. Retain the
    // normalized synthesis tail for the closing alignment experiment.
    // No look across marker boundaries, even for the first and last FFT.
    std::array::from_fn(|ch| {
        (0..target)
            .map(|i| {
                let y = out[ch][i] / (N as f64 * weights[i]);
                if i >= HOP {
                    return y as f32;
                }
                let x = input[ch][i];
                let t = 0.5 - 0.5 * (std::f64::consts::PI * i as f64 / HOP as f64).cos();
                (f64::from(x) * (1. - t) + y * t) as f32
            })
            .collect()
    })
}

fn stretch_pair(input: &Pair, target: usize) -> Pair {
    let mut output = synthesize(input, target);
    closing::finish(input, &mut output, true);
    output
}

fn tone(hz: f64, phase: f64) -> Vec<f32> {
    (0..RATE)
        .map(|i| (0.4 * (TAU * hz * i as f64 / RATE as f64 + phase).sin()) as f32)
        .collect()
}

#[test]
fn non_divisor_hops_preserve_side_and_trim() {
    let left = tone(443.7, 0.2);
    let input = [left.clone(), left.iter().map(|x| -x).collect()];
    for target in [35_729, RATE, 65_717] {
        let out = stretch_pair(&input, target);
        for (channel, src) in out.iter().zip(&input) {
            assert_eq!(channel.len(), target);
            assert_eq!((channel.first(), channel.last()), (src.first(), src.last()));
            assert!(channel.iter().all(|x| x.is_finite()));
            if target == RATE {
                assert!(channel.iter().zip(src).all(|(a, b)| (a - b).abs() < 1e-6));
            }
        }
        assert!(
            out[0]
                .iter()
                .zip(&out[1])
                .all(|(a, b)| (a + b).abs() < 1e-6)
        );
        assert!(out[0][N..target - N].iter().any(|s| s.abs() > 0.3));
    }
    let silent = [vec![0.; N], vec![0.; N]];
    assert!(
        stretch_pair(&silent, N + 1)
            .iter()
            .flatten()
            .all(|x| *x == 0.)
    );
}

// Independent narrowband measurement; the renderer never sees these pitches.
fn coefficient(samples: &[f32], hz: f64) -> C {
    let n = RATE / 2;
    let start = (samples.len() - n) / 2;
    let step = C::from_polar(1., -TAU * hz / RATE as f64);
    let mut phase = C::new(1., 0.);
    let mut sum = C::default();
    for (i, &x) in samples[start..start + n].iter().enumerate() {
        let window = 1. - (TAU * i as f64 / n as f64).cos();
        sum += phase * (window * f64::from(x));
        phase *= step;
    }
    sum * (2. / n as f64)
}

fn measure(src: &Pair, out: &Pair, notes: &[f64]) -> (f64, f64, f64) {
    let (mut detune, mut phase, mut db) = (0f64, 0f64, 0f64);
    for &hz in notes {
        let dry = src.each_ref().map(|ch| coefficient(ch, hz));
        let wet = out.each_ref().map(|ch| coefficient(ch, hz));
        let left_right = |v: [C; 2]| v[0] * v[1].conj();
        phase = phase.max((left_right(wet) * left_right(dry).conj()).arg().abs());
        for ((x, y), channel) in dry.into_iter().zip(wet).zip(out) {
            assert!(x.norm() > 0.01 && y.norm() > 0.01);
            db = db.max((20. * (y.norm() / x.norm()).log10()).abs());
            let mut best = (0., 0.);
            for i in -12..=12 {
                let offset = f64::from(i) * 0.25;
                let level = coefficient(channel, hz + offset).norm_sqr();
                if level > best.0 {
                    best = (level, offset);
                }
            }
            detune = detune.max(best.1.abs());
        }
    }
    (detune, phase, db)
}

#[test]
fn stereo_phase_survives_fractional_duration() {
    let input = [tone(443.7, 0.), tone(443.7, 1.3)];
    for target in [35_729, 65_717] {
        let out = stretch_pair(&input, target);
        let (hz, phase, db) = measure(&input, &out, &[443.7]);
        eprintln!("target={target} detune_hz={hz} phase_rad={phase} level_db={db}");
        assert!(hz <= 0.25 && phase < 0.01 && db < 0.25);
    }
}

#[test]
fn resolved_pair_keeps_beat_rate() {
    // Two equal-amplitude partials 48 Hz apart. Their squared waveform
    // has a 48 Hz difference term of amplitude 0.4² in each channel,
    // independent of their starting phases and of the stretch ratio.
    let input = [0., 1.1].map(|phase| {
        tone(401., phase)
            .into_iter()
            .zip(tone(449., -phase))
            .map(|(a, b)| a + b)
            .collect()
    });
    for target in [35_729, 65_717] {
        let out = stretch_pair(&input, target);
        for channel in &out {
            let power: Vec<_> = channel.iter().map(|x| x * x).collect();
            let beat = coefficient(&power, 48.).norm();
            let shifted = coefficient(&power, 48. * RATE as f64 / target as f64).norm();
            eprintln!("target={target} beat={beat} shifted={shifted}");
            assert!((0.14..0.18).contains(&beat) && shifted < 0.01);
        }
    }
}

#[test]
#[ignore = "paired tonal worker cost; release only, run alone"]
fn tonal_chord_cost_and_image() {
    // Same three tones and +7 front end as stretch::experiment::measurements.
    const NOTES: [f64; 3] = [220., 275., 330.];
    let dry: Pair = [[0.31, 0.15, 0.07], [0.09, 0.19, 0.27]].map(|gains| {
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
    let input: Pair = rizz_media::resample_planar(&dry, 1_498_307, 1_000_000)
        .unwrap()
        .try_into()
        .unwrap();
    let source = DecodedBuffer::new(input.to_vec(), RATE as u32).unwrap();
    let notes = NOTES.map(|hz| hz * 2f64.powf(7. / 12.));
    for target in [25_600, 57_600] {
        let render = |trial| -> Pair {
            if trial {
                // Include the same trim copy and finite scans as the worker.
                let trim = input.clone();
                assert!(trim.iter().flatten().all(|x| x.is_finite()));
                let result = stretch_pair(&trim, target);
                assert!(result.iter().flatten().all(|x| x.is_finite()));
                return result;
            }
            let settings = stretch::Transform {
                mode: stretch::Mode::Tonal,
                ..Default::default()
            };
            stretch::process(&source, 0, input[0].len(), target, &settings)
                .unwrap()
                .try_into()
                .unwrap()
        };
        let baseline = measure(&input, &render(false), &notes);
        let trial = measure(&input, &render(true), &notes);
        let mut times = [[0.; 9]; 2];
        // Paired measurement order is deliberate: each repetition times both
        // variants in alternating sequence and indexes `times[j][i]`; the loop
        // is over repetitions, not over the data being indexed.
        #[allow(clippy::needless_range_loop)]
        for i in 0..9 {
            for j in [i % 2, 1 - i % 2] {
                let start = Instant::now();
                black_box(render(j == 1));
                times[j][i] = start.elapsed().as_secs_f64() * 1000.;
            }
        }
        for row in &mut times {
            row.sort_by(f64::total_cmp);
        }
        eprintln!(
            "+7 target={target} (worst detune Hz, phase rad, level dB) production={baseline:?} linked={trial:?} median ms={} -> {}",
            times[0][4], times[1][4]
        );
        assert!(trial.0 <= 1. && trial.1 < 0.05 && trial.2 < 1.);
    }
}
