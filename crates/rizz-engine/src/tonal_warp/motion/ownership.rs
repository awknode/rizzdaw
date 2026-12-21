//! Diagnose peak locking on unresolved partials. The isolated controls use
//! known source voices, not separation estimated from a production mix.
use super::*;
mod glides;
mod separation;

struct Frame {
    output: usize,
    center: usize,
    owners: [usize; 2],
}

fn trace(input: &Pair, target: usize, hop: usize) -> (Pair, Vec<Frame>) {
    trace_at(input, target, hop, |center| {
        2. + 3. * center as f64 / RATE as f64
    })
}

fn trace_at(
    input: &Pair,
    target: usize,
    hop: usize,
    half_spacing: impl Fn(usize) -> f64,
) -> (Pair, Vec<Frame>) {
    trace_carrier(input, target, hop, BASE, half_spacing)
}

fn trace_carrier(
    input: &Pair,
    target: usize,
    hop: usize,
    carrier: f64,
    half_spacing: impl Fn(usize) -> f64,
) -> (Pair, Vec<Frame>) {
    let mut trace = Vec::new();
    let raw = synthesize_observed(input, target, hop, |output, center, link| {
        if !(HALF..=RATE - HALF).contains(&center) {
            return;
        }
        // Follow the trajectories through their nearest FFT bins. Resolve
        // ties towards the lower peak and verify the applied complex turn.
        let drift = half_spacing(center);
        let owners = [carrier - drift, carrier + drift].map(|hz| {
            let bin = (hz * N as f64 / RATE as f64).round() as usize;
            let &(peak, turn) = link
                .peaks
                .iter()
                .min_by_key(|(k, _)| k.abs_diff(bin))
                .unwrap();
            assert_eq!(turn, link.rotation[bin], "output={output} bin={bin}");
            peak
        });
        trace.push(Frame {
            output,
            center,
            owners,
        });
    });
    (raw, trace)
}

fn isolated(voice: usize) -> Pair {
    std::array::from_fn(|channel| {
        let gain = if voice == channel { 0.32 } else { 0.12 };
        let offset = if voice == 0 { 0. } else { 1.1 };
        (0..RATE)
            .map(|i| (gain * (Motion::Drift.phase(voice, i, RATE) + offset).sin()) as f32)
            .collect()
    })
}

#[test]
#[ignore = "release spectral diagnosis with separate per-voice controls"]
fn moving_pitch_ownership_crossing_and_isolated_reference() {
    let input = Motion::Drift.reference(RATE);
    let low = isolated(0);
    let high = isolated(1);
    for ch in 0..2 {
        for i in 0..RATE {
            assert!((low[ch][i] + high[ch][i] - input[ch][i]).abs() < 1e-7);
        }
    }
    // Independent Hann-window spectral maxima, excluding padded frames.
    // At 48 kHz the boundary between bins 37 and 38 is 439.453125 Hz.
    for (target, hop, count, crossing) in [
        (35_729, 256, 128, (26_880, 36_112)),
        (35_729, 512, 64, (27_136, 36_456)),
        (65_717, 256, 235, (49_408, 36_088)),
        (65_717, 512, 117, (49_664, 36_275)),
    ] {
        let (linked, both) = trace(&input, target, hop);
        let (mut separate, a) = trace(&low, target, hop);
        let (other, b) = trace(&high, target, hop);
        assert_eq!((both.len(), a.len(), b.len()), (count, count, count));
        let first = a
            .iter()
            .find(|f| f.owners[0] == 37)
            .expect("lower peak crossed");
        assert_eq!((first.output, first.center), crossing);
        for ((mix, lower), upper) in both.iter().zip(&a).zip(&b) {
            assert_eq!(mix.owners, [38, 38], "linked at {}", mix.output);
            assert_eq!(
                lower.owners[0],
                if lower.output < crossing.0 { 38 } else { 37 }
            );
            assert_eq!(upper.owners[1], 38);
        }
        // Compare interiors before either closing correction. This excludes
        // differences from independent lag decisions at the segment cuts.
        for (dst, src) in separate.iter_mut().zip(&other) {
            for (x, y) in dst.iter_mut().zip(src) {
                *x += y;
            }
        }
        let metrics = |pair: &Pair| [0, 1].map(|v| tracking(Motion::Drift, pair, v));
        let combined = metrics(&linked);
        let isolated = metrics(&separate);
        let ideal = width_db(&Motion::Drift.reference(target));
        eprintln!(
            "ownership target={target} hop={hop} shared={count} isolated_crossing={crossing:?} rms_p95_Hz linked={combined:?} separate={isolated:?} width_error_dB linked={} separate={}",
            width_db(&linked) - ideal,
            width_db(&separate) - ideal
        );
        for (rms, p95) in isolated {
            assert!(rms.is_finite() && p95.is_finite());
        }
    }
}
