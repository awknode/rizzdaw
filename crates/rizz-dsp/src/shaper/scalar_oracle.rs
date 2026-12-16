//! Scalar signal path from 03c09ed7. Keep the three separate iterator sums
//! and single-channel decimation independent of the production FIR loops.
use super::*;
use crate::alloc_guard::assert_no_alloc;

// Preserve the flat history of the original scalar implementation.
struct Reference {
    input: [f64; 121],
    shaped: [f64; 644],
    dc: f64,
}

fn scalar(
    ch: &mut Reference,
    x: f32,
    filters: &Filters,
    curve: usize,
    controls: [f32; 4],
    weights: [f32; 3],
    hp_a: f64,
) -> f32 {
    let [drive, bias, output, mix] = controls.map(f64::from);
    let offset = if curve == 3 { bias.tanh() } else { 0. };
    let shape = |v: f64| transfer(curve, drive * v, bias) - offset;
    ch.input.rotate_right(1);
    ch.input[0] = if x.is_finite() { f64::from(x) } else { 0. };
    ch.shaped.rotate_right(4);
    ch.shaped[3] = shape(ch.input[40]);
    for (slot, taps) in ch.shaped[..3].iter_mut().rev().zip(&filters.up) {
        *slot = shape(taps.iter().zip(&ch.input).map(|(a, b)| a * b).sum());
    }
    let one = ch.shaped[323];
    let mut even = one * filters.down[0];
    let mut odd = 0.;
    for i in 1..=160 {
        let d = 2 * i;
        even += filters.down[d] * (ch.shaped[323 - d] + ch.shaped[323 + d]);
        odd += filters.down[d - 1] * (ch.shaped[324 - d] + ch.shaped[322 + d]);
    }
    let [a, b, c] = weights.map(f64::from);
    let wet = a * one + b * (2. * even) + c * (even + odd);
    let high = hp_a * (wet - ch.dc);
    if wet * wet <= f64::from(f32::MAX) {
        ch.dc = wet - high;
    }
    if ch.dc.abs() < 1e-30 {
        ch.dc = 0.;
    }
    (ch.input[120] * (1. - mix) + high * output * mix)
        .clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32
}

fn signal(n: usize) -> f32 {
    match n % 113 {
        0 => -0.,
        1 => 0.,
        2 => f32::NAN,
        3 => f32::INFINITY,
        4 => f32::NEG_INFINITY,
        5 => f32::from_bits(1),
        _ => (n as f32 * 0.137).sin() * 0.73,
    }
}

#[test]
fn stereo_bits_and_history_across_all_quality_transitions() {
    let mut p = new_shaper();
    p.set_sample_rate(48_000, 480);
    let block = ParamBlock::from_descs(params());
    block.set(BIAS, 0.375);
    block.set(MIX, 75.);
    let filters = Filters::new();
    // All six directed transitions, including reversals inside the 240-frame
    // fade. Reset with both a live tail and an unfinished fade on each pass.
    for chunk in [31, 1, 257, 7, 8, 9, 480] {
        assert_no_alloc(|| p.reset());
        let mut reference: [Reference; 2] = std::array::from_fn(|_| Reference {
            input: [0.; 121],
            shaped: [0.; 644],
            dc: 0.,
        });
        let mut weights = [Smoother::new(0., 240); 3];
        let mut start = 0;
        for (curve, (mode, len)) in [
            (2, 347),
            (0, 279),
            (1, 53),
            (2, 19),
            (1, 317),
            (0, 33),
            (2, 129),
        ]
        .into_iter()
        .enumerate()
        {
            block.set(CURVE, curve as f32);
            block.set(OVERSAMPLE, mode as f32);
            for (i, weight) in weights.iter_mut().enumerate() {
                weight.snap(weight.current());
                weight.set_target(if i == mode { 1. } else { 0. });
            }
            let mut left: Vec<_> = (start..start + len).map(signal).collect();
            let mut right: Vec<_> = (start..start + len).map(|n| signal(3 * n + 17)).collect();
            assert_no_alloc(|| {
                for (l, r) in left.chunks_mut(chunk).zip(right.chunks_mut(chunk)) {
                    p.process(l, r, l.len(), &block);
                }
            });
            for (n, (&l, &r)) in (start..).zip(left.iter().zip(&right)) {
                let w = weights.each_mut().map(Smoother::next_value);
                for (ch, (input, actual)) in reference
                    .iter_mut()
                    .zip([(signal(n), l), (signal(3 * n + 17), r)])
                {
                    let controls = [db_to_lin(block.get(DRIVE)), 0.375, 1., 0.75];
                    let expected = scalar(ch, input, &filters, curve, controls, w, p.hp_a);
                    assert_eq!(
                        actual.to_bits(),
                        expected.to_bits(),
                        "chunk {chunk}, frame {n}"
                    );
                }
            }
            for (ch, expected) in p.channels.iter().zip(&reference) {
                assert_eq!(ch.dc.to_bits(), expected.dc.to_bits());
                for (i, &sample) in expected.input.iter().enumerate() {
                    assert_eq!(ch.input[i].to_bits(), sample.to_bits());
                }
                for (i, &sample) in expected.shaped.iter().enumerate() {
                    assert_eq!(ch.shaped[i % 4][i / 4].to_bits(), sample.to_bits());
                }
            }
            assert_eq!(p.weights, weights);
            start += len;
        }
    }
}

#[test]
fn interrupted_controls_match_scalar_across_packet_edges() {
    let mut p = new_shaper();
    p.set_sample_rate(48_000, 480);
    let block = ParamBlock::from_descs(params());
    block.set(CURVE, 3.);
    let mut reference: [Reference; 2] = std::array::from_fn(|_| Reference {
        input: [0.; 121],
        shaped: [0.; 644],
        dc: 0.,
    });
    let filters = Filters::new();
    // 20 ms ramps at 48 kHz. Exercise the asymmetric bias offset while
    // interrupting all four controls, then let the last ramp finish.
    let mut ramps = [Smoother::new(0., 960); 4];
    let mut start = 0;
    let lengths = [247, 7, 8, 9, 15, 16, 17, 31, 481, 1133];
    for (i, len) in lengths.into_iter().enumerate() {
        let targets = if i % 2 == 0 {
            [3., -0.75, -9., 27.]
        } else {
            [14., 0.5, 3., 93.]
        };
        for (index, value) in [DRIVE, BIAS, OUTPUT, MIX].into_iter().zip(targets) {
            block.set(index, value);
        }
        let [drive, bias, output, mix] = targets;
        let linear = [db_to_lin(drive), bias, db_to_lin(output), mix * 0.01];
        for (ramp, value) in ramps.iter_mut().zip(linear) {
            ramp.set_target(value);
        }
        let mut left: Vec<_> = (start..start + len).map(signal).collect();
        let mut right: Vec<_> = (start..start + len).map(|n| signal(3 * n + 7)).collect();
        assert_no_alloc(|| p.process(&mut left, &mut right, len, &block));
        for (n, (l, r)) in (start..).zip(left.into_iter().zip(right)) {
            let controls = ramps.each_mut().map(Smoother::next_value);
            let pair = [(signal(n), l), (signal(3 * n + 7), r)];
            for (ch, (input, sample)) in reference.iter_mut().zip(pair) {
                let expected = scalar(ch, input, &filters, 3, controls, [0., 0., 1.], p.hp_a);
                assert_eq!(sample.to_bits(), expected.to_bits(), "frame {n}");
            }
        }
        start += len;
    }
}
