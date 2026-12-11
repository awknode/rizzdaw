//! R-DSP-03 acceptance (expected values from SPEC §4.3).

mod common;

use std::sync::atomic::Ordering;

use common::*;
use rizz_core::processor::Processor;
use rizz_dsp::Compressor;

fn comp() -> Compressor {
    let mut c = Compressor::new();
    c.set_sample_rate(SR, 4096);
    c
}

/// Runs a 1 kHz sine with peak `peak_dbfs` for 1 s; returns (output peak in
/// dBFS over the last 100 ms, compressor).
fn steady_sine(values: &[(&str, f32)], peak_dbfs: f32) -> (f32, Compressor) {
    let mut c = comp();
    let b = block_with(&c, values);
    let input = sine(1000.0, 10f32.powf(peak_dbfs / 20.0), SR, SR as usize);
    let (mut l, mut r) = (input.clone(), input);
    run(&mut c, &b, &mut l, &mut r, 512);
    assert_eq!(l, r);
    let tail = &l[l.len() - 4800..];
    (db(peak(tail)), c)
}

#[test]
fn hard_knee_minus_10_in_gives_minus_17_5_out() {
    let (out, _) = steady_sine(
        &[("threshold_db", -20.0), ("ratio", 4.0), ("knee_db", 0.0)],
        -10.0,
    );
    assert!((out + 17.5).abs() <= 0.1, "output peak {out} dBFS");
}

#[test]
fn soft_knee_at_threshold_gives_0_5625_db_reduction() {
    let (_, c) = steady_sine(
        &[("threshold_db", -20.0), ("ratio", 4.0), ("knee_db", 6.0)],
        -20.0,
    );
    let gr = c.gain_reduction_meter().load(Ordering::Relaxed);
    assert!((gr - 0.5625).abs() <= 0.05, "gain reduction {gr} dB");
    assert_eq!(gr, c.gain_reduction_db());
}

#[test]
fn ratio_1_is_identity() {
    let mut c = comp();
    let b = block_with(
        &c,
        &[("threshold_db", -60.0), ("ratio", 1.0), ("knee_db", 24.0)],
    );
    let input = noise(48_000, 3, 1.0);
    let (mut l, mut r) = (input.clone(), noise(48_000, 4, 1.0));
    let r_in = r.clone();
    run(&mut c, &b, &mut l, &mut r, 256);
    for (o, i) in l.iter().zip(&input).chain(r.iter().zip(&r_in)) {
        assert!((o - i).abs() <= 1e-6, "{o} vs {i}");
    }
}

#[test]
fn mix_0_is_dry() {
    let mut c = comp();
    let b = block_with(
        &c,
        &[
            ("threshold_db", -60.0),
            ("ratio", 20.0),
            ("makeup_db", 24.0),
            ("mix", 0.0),
        ],
    );
    let input = noise(48_000, 5, 1.0);
    let (mut l, mut r) = (input.clone(), input.clone());
    run(&mut c, &b, &mut l, &mut r, 256);
    assert_eq!(l, input);
    assert_eq!(r, input);
    assert!(c.gain_reduction_db() > 10.0, "detector still runs at mix 0");
}

#[test]
fn mix_50_is_parallel_blend() {
    let mut c = comp();
    let values = [("threshold_db", -20.0), ("ratio", 4.0), ("knee_db", 0.0)];
    let b = block_with(&c, &values);
    let mut c_wet = comp();
    let input = sine(1000.0, 0.316_227_8, SR, 24_000);
    let (mut wl, mut wr) = (input.clone(), input.clone());
    run(&mut c_wet, &b, &mut wl, &mut wr, 512);
    set(&b, c.params(), "mix", 50.0);
    let (mut l, mut r) = (input.clone(), input.clone());
    run(&mut c, &b, &mut l, &mut r, 512);
    for i in 0..input.len() {
        let expected = 0.5 * input[i] + 0.5 * wl[i];
        assert!((l[i] - expected).abs() <= 1e-6);
    }
}

#[test]
fn makeup_gain_applies() {
    let mut c = comp();
    let b = block_with(&c, &[("ratio", 1.0), ("makeup_db", 6.0)]);
    let input = noise(4800, 9, 0.1);
    let (mut l, mut r) = (input.clone(), input.clone());
    run(&mut c, &b, &mut l, &mut r, 480);
    let g = 10f32.powf(6.0 / 20.0);
    for (o, i) in l.iter().zip(&input) {
        assert!((o - i * g).abs() <= 1e-6);
    }
}

/// Attack 10 ms: a step from -40 to -10 dBFS (T = -20, R = 4, so 7.5 dB of
/// target reduction) reaches 63% ± 5% of the target after 10 ms.
#[test]
fn attack_reaches_63_percent_after_one_time_constant() {
    let mut c = comp();
    let b = block_with(
        &c,
        &[
            ("threshold_db", -20.0),
            ("ratio", 4.0),
            ("knee_db", 0.0),
            ("attack_ms", 10.0),
        ],
    );
    let lo = 10f32.powf(-40.0 / 20.0);
    let hi = 10f32.powf(-10.0 / 20.0);
    let (mut l, mut r) = (vec![lo; 24_000], vec![lo; 24_000]);
    run(&mut c, &b, &mut l, &mut r, 512);
    assert_eq!(c.gain_reduction_db(), 0.0);
    let (mut l, mut r) = (vec![hi; 480], vec![-hi; 480]);
    run(&mut c, &b, &mut l, &mut r, 64);
    let frac = c.gain_reduction_db() / 7.5;
    assert!((frac - 0.632).abs() <= 0.05, "reached {frac} of target");
    // The output gain matches the metered reduction.
    let out_db = db(l[479] / hi);
    assert!((out_db + c.gain_reduction_db()).abs() < 1e-3);
}

#[test]
fn release_decays_with_release_time_constant() {
    let mut c = comp();
    let b = block_with(
        &c,
        &[
            ("threshold_db", -20.0),
            ("ratio", 4.0),
            ("knee_db", 0.0),
            ("release_ms", 100.0),
        ],
    );
    let hi = 10f32.powf(-10.0 / 20.0);
    let (mut l, mut r) = (vec![hi; 48_000], vec![hi; 48_000]);
    run(&mut c, &b, &mut l, &mut r, 512);
    assert!((c.gain_reduction_db() - 7.5).abs() < 1e-3);
    // Drop to silence. The peak follower and the gain smoother both decay
    // with the release coefficient, so the reduction follows a two-pole
    // release. After 100 ms it is between the one-pole value (e^-1) and 1.
    let (mut l, mut r) = (vec![0.0; 4800], vec![0.0; 4800]);
    run(&mut c, &b, &mut l, &mut r, 512);
    let frac = c.gain_reduction_db() / 7.5;
    assert!(frac > 0.30 && frac < 0.80, "after 100 ms: {frac}");
    let (mut l, mut r) = (vec![0.0; 96_000], vec![0.0; 96_000]);
    run(&mut c, &b, &mut l, &mut r, 512);
    assert!(c.gain_reduction_db() < 0.01);
}

#[test]
fn stereo_linked_detector_uses_max_of_channels() {
    let mut c = comp();
    let b = block_with(
        &c,
        &[("threshold_db", -20.0), ("ratio", 4.0), ("knee_db", 0.0)],
    );
    let hi = 10f32.powf(-10.0 / 20.0);
    let (mut l, mut r) = (vec![0.01; 48_000], vec![hi; 48_000]);
    run(&mut c, &b, &mut l, &mut r, 512);
    // Both channels get the same 7.5 dB of reduction.
    assert!((db(r[47_999] / hi) + 7.5).abs() < 1e-3);
    assert!((db(l[47_999] / 0.01) + 7.5).abs() < 1e-3);
}

/// RMS detector (10 ms window): a 1 kHz sine with peak -10 dBFS has RMS
/// -13.01 dBFS, giving (−13.01+20)·(1/4−1) = −5.24 dB of reduction.
#[test]
fn rms_detector_measures_sine_rms() {
    let (out, c) = steady_sine(
        &[
            ("threshold_db", -20.0),
            ("ratio", 4.0),
            ("knee_db", 0.0),
            ("detector", 1.0),
        ],
        -10.0,
    );
    let expected_gr = (20.0 - 10.0 - 3.0103) * 0.75;
    assert!((c.gain_reduction_db() - expected_gr).abs() <= 0.1);
    assert!((out - (-10.0 - expected_gr)).abs() <= 0.1, "out {out}");
}

#[test]
fn meter_slot_is_shared_and_resets() {
    let mut c = comp();
    let slot = c.gain_reduction_meter();
    let b = block_with(&c, &[("threshold_db", -60.0)]);
    let (mut l, mut r) = (vec![0.5; 4800], vec![0.5; 4800]);
    run(&mut c, &b, &mut l, &mut r, 512);
    assert!(slot.load(Ordering::Relaxed) > 1.0);
    c.reset();
    assert_eq!(slot.load(Ordering::Relaxed), 0.0);
}
