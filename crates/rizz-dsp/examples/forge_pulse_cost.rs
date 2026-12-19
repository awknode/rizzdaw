//! Compare the two fixed-width grids through the canonical cached oscillator.
use rizz_dsp::forge::{
    osc::{Osc, OscParams, Oscillator, Warp},
    recipes,
    tables::Tables,
};
use std::{f64::consts::TAU, hint::black_box, time::Instant};

const FRAMES: usize = 16_384;

fn run(bank: &Tables, lanes: u8, steps: &[f64], output: &mut [[f32; 2]]) -> f64 {
    let params = OscParams {
        pos: 0.4375,
        unison: lanes,
        detune_cents: 13.,
        curve: 1.,
        spread: 0.8,
        blend: 0.5,
        random: 0.,
        amount: 0.,
        warp: Warp::None,
    };
    let mut osc = Osc::default();
    let start = Instant::now();
    for (sample, &step) in output.iter_mut().zip(steps) {
        *sample = osc.next(bank, step, params);
    }
    let elapsed = start.elapsed().as_secs_f64();
    black_box(&*output);
    assert!(output.iter().flatten().all(|v| v.is_finite()));
    elapsed * 1e9 / output.len() as f64
}

fn main() {
    let frames = recipes::find("Basic").unwrap().frames();
    let banks = [
        Tables::build_static_pulse(&frames, 0.875).unwrap(),
        Tables::build_static_pulse_dense(&frames, 0.875).unwrap(),
    ];
    // One integrated analytic glide; increments telescope to 450 full cycles.
    let phase = |i| {
        let t = i as f64 / FRAMES as f64;
        450. * t - 380. * (TAU * 7. * t).sin() / (TAU * 7.)
    };
    let glide: Vec<_> = (0..FRAMES).map(|i| phase(i + 1) - phase(i)).collect();
    let hold = vec![440. / 48000.; FRAMES];
    let mut output = vec![[0.; 2]; FRAMES];
    for (name, steps) in [("hold", hold), ("glide", glide)] {
        for lanes in [1, 16] {
            let mut expected = Vec::new();
            for bank in &banks {
                run(bank, lanes, &steps, &mut output);
                expected.push(output.clone());
            }
            assert_ne!(expected[0], expected[1]);
            for pair in 0..8 {
                let mut ns = [0.; 2];
                for i in [pair % 2, 1 - pair % 2] {
                    ns[i] = run(&banks[i], lanes, &steps, &mut output);
                    assert_eq!(output, expected[i]);
                }
                println!("{name},{lanes},{pair},{:.3},{:.3}", ns[0], ns[1]);
            }
        }
    }
}
