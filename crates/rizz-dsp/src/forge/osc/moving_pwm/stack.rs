//! Coherent detuning: round the configured detunes to distinct integer
//! bins for a periodic reference. Compare the stereo sum before adaptive
//! coherence normalization so gain tracking cannot mask a changed carrier.
use super::super::{OscParams, Stack, advance_phase};
use super::*;
use crate::alloc_guard::assert_no_alloc;

mod service;

type Stereo = [Vec<f64>; 2];

fn empty() -> Stereo {
    std::array::from_fn(|_| vec![0.; N])
}

struct Voice<'a> {
    lane: Lane<'a>,
    case: Case,
    phase: f64,
    pan: [f32; 2],
}

fn voices<'a>(
    bank: &'a Tables,
    kernel: &'a Residual,
    n: usize,
    case: Case,
    spread: f32,
) -> Vec<Voice<'a>> {
    let mut stack = Stack::default();
    stack.update(
        OscParams {
            warp: Warp::PulseWidth,
            amount: 0.,
            unison: n as u8,
            pos: 0.,
            curve: 1.,
            detune_cents: 48.,
            spread,
            blend: 0.4,
            random: 0.,
        },
        n,
    );
    (0..n)
        .map(|i| {
            let bin = (f64::from(case.bin) * stack.ratios[i]).round() as i32;
            let origin = (case.origin + i as f64 * 0.271).fract();
            let case = Case {
                bin,
                origin,
                ..case
            };
            Voice {
                case,
                phase: origin,
                pan: [stack.left[i], stack.right[i]],
                lane: Lane {
                    bank,
                    kernel,
                    rate: f64::from(bin) / N as f64,
                    previous_width: case.coordinate(-1.).1,
                    mip: Mip::default(),
                },
            }
        })
        .collect()
}

fn render<const CORRECT: bool>(voices: &mut [Voice<'_>], amounts: &[f32], out: &mut Stereo) {
    render_using(voices, amounts, out, |lane, p| lane.sample::<CORRECT>(p));
}

fn render_using<'a>(
    voices: &mut [Voice<'a>],
    amounts: &[f32],
    out: &mut Stereo,
    mut sample: impl FnMut(&mut Lane<'a>, Point) -> f32,
) {
    for (i, &amount) in amounts.iter().enumerate() {
        let mut mix = [0_f32; 2];
        for v in voices.iter_mut() {
            let y = sample(
                &mut v.lane,
                Point {
                    phase: v.phase,
                    amount: f64::from(amount),
                },
            );
            v.phase = advance_phase(v.phase, v.lane.rate);
            for (x, k) in mix.iter_mut().zip(v.pan) {
                *x += k * y;
            }
        }
        for (channel, y) in out.iter_mut().zip(mix) {
            channel[i] = f64::from(y);
        }
    }
}

fn reference(voices: &[Voice<'_>], scale: usize) -> Stereo {
    let mut out = empty();
    for voice in voices {
        let pcm = voice.case.reference(scale);
        for (ch, gain) in out.iter_mut().zip(voice.pan) {
            for (y, &x) in ch.iter_mut().zip(&pcm) {
                *y += x * f64::from(gain);
            }
        }
    }
    out
}

fn component([l, r]: &Stereo, sign: f64) -> Vec<f64> {
    l.iter().zip(r).map(|(a, b)| a + sign * b).collect()
}

fn compare_stack(bank: &Tables, kernel: &Residual, n: usize, case: Case, spread: f32) {
    let mut stack = voices(bank, kernel, n, case, spread);
    assert!(
        stack
            .windows(2)
            .all(|pair| pair[0].case.bin != pair[1].case.bin)
    );
    let reference64 = reference(&stack, 64);
    let reference32 = reference(&stack, 32);
    let amounts: Vec<_> = (0..N)
        .map(|i| ((0.5 - case.coordinate(i as f64).1) / 0.49) as f32)
        .collect();
    let mut output = [empty(), empty()];
    let mut times = [[0_u128; 8]; 2];
    for run in 0..10 {
        for side in [run % 2, 1 - run % 2] {
            for v in &mut stack {
                v.phase = v.case.origin;
                v.lane.previous_width = 0.5 - 0.49 * f64::from(amounts[N - 1]);
                v.lane.mip = Mip::default();
            }
            let start = Instant::now();
            assert_no_alloc(|| {
                if side == 0 {
                    render::<false>(&mut stack, &amounts, &mut output[side])
                } else {
                    render::<true>(&mut stack, &amounts, &mut output[side])
                }
            });
            black_box(&output[side]);
            if run >= 2 {
                times[side][run - 2] = start.elapsed().as_nanos();
            }
        }
    }
    let ns = times.map(|mut values| {
        values.sort_unstable();
        (values[3] + values[4]) as f64 / (2. * N as f64)
    });
    let spectrum = |signal: &[f64], rate: f64| {
        signal
            .iter()
            .enumerate()
            .map(|(i, &x)| Complex::from_polar(x, -TAU * i as f64 * rate))
            .sum::<Complex<f64>>()
    };
    let mut worst = [0_f64; 2];
    for voice in &stack {
        for (channel, ideal) in output[1].iter().zip(&reference64) {
            let carrier = spectrum(ideal, voice.lane.rate);
            assert!(carrier.norm() > N as f64 * 0.01);
            let ratio = spectrum(channel, voice.lane.rate) / carrier;
            worst[0] = worst[0].max(20. * ratio.norm().log10().abs());
            worst[1] = worst[1].max(ratio.arg().to_degrees().abs());
        }
    }
    eprintln!("stack {case:?} n={n} spread={spread} ns/frame={ns:?} worst_dB_deg={worst:?}");
    assert!(worst[0] < 0.01 && worst[1] < 0.1);
    for sign in [1., -1.] {
        let ideal = component(&reference64, sign);
        let floor = error(&component(&reference32, sign), &ideal);
        let [raw, trial] = output
            .each_ref()
            .map(|pcm| error(&component(pcm, sign), &ideal));
        let gain = 10. * (power(&component(&output[1], sign)) / power(&ideal)).log10();
        eprintln!("sign={sign} reference={floor:.2} error={raw:.2}->{trial:.2} gain={gain:.6} dB");
        assert!(floor < trial - 30. && trial < raw - 4. && gain.abs() < 0.01);
    }
}

#[test]
fn moving_pwm_stack_unwarped_control_is_bit_exact_at_both_seams() {
    let kernel = Residual::prepare();
    let bank = Tables::build(&[std::array::from_fn(|i| {
        (TAU * i as f64 / CYCLE as f64).sin() as f32
    })])
    .unwrap();
    for bin in [137, -137] {
        let case = Case {
            bin,
            modulation: 0,
            third: 0.,
            origin: 0.,
        };
        let mut raw = voices(&bank, &kernel, 7, case, 0.8);
        let mut trial = voices(&bank, &kernel, 7, case, 0.8);
        let amounts = vec![0.; N];
        let mut a = empty();
        let mut b = empty();
        assert_no_alloc(|| {
            render::<false>(&mut raw, &amounts, &mut a);
            render::<true>(&mut trial, &amounts, &mut b);
        });
        assert!(
            a.iter()
                .flatten()
                .zip(b.iter().flatten())
                .all(|(x, y)| x.to_bits() == y.to_bits())
        );
    }
}

#[test]
#[ignore = "serialized release: coherent detuned stereo and paired junction cost"]
fn moving_pwm_stack_paired_service() {
    let kernel = Residual::prepare();
    for (bin, third) in [(137, 0.2), (-137, 0.), (293, 0.)] {
        let case = Case {
            bin,
            third,
            origin: 0.137,
            modulation: 31,
        };
        let bank = Tables::build(&[std::array::from_fn(|i| {
            case.wave(TAU * i as f64 / CYCLE as f64) as f32
        })])
        .unwrap();
        for (n, spread) in [(3, 0.4), (7, 0.9)] {
            compare_stack(&bank, &kernel, n, case, spread);
        }
    }
}
