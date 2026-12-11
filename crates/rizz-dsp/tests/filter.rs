//! R-DSP-02 acceptance (expected values from SPEC §4.3) and R-DSP-05
//! log-domain frequency smoothing.

// Expected values are the spec literals (e.g. 0.7071), not std constants.
#![allow(clippy::approx_constant)]

mod common;

use common::*;
use rizz_core::processor::Processor;
use rizz_dsp::{Filter, FilterMode, FilterSettings, Slope};

/// Steady-state gain in dB of a filter for a sine at `freq`.
fn measured_gain_db(values: &[(&str, f32)], freq: f64) -> f32 {
    let mut f = Filter::new();
    f.set_sample_rate(SR, 4096);
    let b = block_with(&f, values);
    let n = SR as usize; // 1 s
    let input = sine(freq, 0.5, SR, n);
    let (mut l, mut r) = (input.clone(), input.clone());
    run(&mut f, &b, &mut l, &mut r, 512);
    // The last 0.5 s holds a whole number of periods for 100 Hz, 1 kHz, 10 kHz.
    let tail = n / 2;
    let g = db(rms(&l[tail..]) / rms(&input[tail..]));
    assert_eq!(l, r, "both channels filter identically");
    g
}

const LP: &[(&str, f32)] = &[
    ("mode", 0.0),
    ("freq_hz", 1000.0),
    ("q", 0.7071),
    ("slope", 0.0),
];

#[test]
fn lowpass_1k_100hz_passes() {
    let g = measured_gain_db(LP, 100.0);
    assert!(g.abs() <= 0.1, "100 Hz: {g} dB");
}

#[test]
fn lowpass_1k_cutoff_is_minus_3_01() {
    let g = measured_gain_db(LP, 1000.0);
    assert!((g + 3.01).abs() <= 0.1, "1 kHz: {g} dB");
}

#[test]
fn lowpass_1k_10khz_rejected() {
    let g = measured_gain_db(LP, 10_000.0);
    assert!(g <= -35.0, "10 kHz: {g} dB");
}

const PEAK: &[(&str, f32)] = &[
    ("mode", 4.0),
    ("freq_hz", 1000.0),
    ("q", 1.0),
    ("gain_db", 6.0),
];

#[test]
fn peak_plus_6_at_1k() {
    let g = measured_gain_db(PEAK, 1000.0);
    assert!((g - 6.0).abs() <= 0.1, "1 kHz: {g} dB");
}

#[test]
fn peak_flat_at_100hz() {
    let g = measured_gain_db(PEAK, 100.0);
    assert!(g.abs() <= 0.2, "100 Hz: {g} dB");
}

#[test]
fn slope_24_is_two_cascaded_sections() {
    let lp24 = [
        ("mode", 0.0),
        ("freq_hz", 1000.0),
        ("q", 0.7071),
        ("slope", 1.0),
    ];
    let g = measured_gain_db(&lp24, 1000.0);
    assert!((g + 6.02).abs() <= 0.1, "24 dB/oct at fc: {g} dB");
    let g12 = measured_gain_db(LP, 4000.0);
    let g24 = measured_gain_db(&lp24, 4000.0);
    assert!((g24 - 2.0 * g12).abs() <= 0.1, "{g24} vs 2×{g12}");
}

#[test]
fn magnitude_db_matches_measurement_for_all_modes() {
    for mode in FilterMode::ALL {
        for slope in [Slope::Db12, Slope::Db24] {
            let s = FilterSettings {
                mode,
                freq_hz: 2000.0,
                q: 1.5,
                gain_db: -9.0,
                slope,
            };
            let values = [
                ("mode", mode as u8 as f32),
                ("freq_hz", 2000.0),
                ("q", 1.5),
                ("gain_db", -9.0),
                ("slope", slope as u8 as f32),
            ];
            for freq in [100.0, 1000.0, 4000.0] {
                let predicted = s.magnitude_db(freq as f32, SR);
                let measured = measured_gain_db(&values, freq);
                assert!(
                    (predicted - measured).abs() < 0.05 || (predicted < -60.0 && measured < -60.0),
                    "{mode:?} {slope:?} {freq} Hz: predicted {predicted}, measured {measured}"
                );
            }
        }
    }
}

#[test]
fn instance_magnitude_db_follows_running_filter() {
    let mut f = Filter::new();
    f.set_sample_rate(SR, 4096);
    assert_eq!(f.magnitude_db(1000.0), 0.0, "identity before first process");
    let b = block_with(&f, LP);
    let (mut l, mut r) = (vec![0.0; 64], vec![0.0; 64]);
    f.process(&mut l, &mut r, 64, &b);
    assert!((f.magnitude_db(1000.0) + 3.01).abs() < 0.02);
    assert!(f.magnitude_db(10_000.0) <= -35.0);
}

/// Sweeps `freq_hz` 20 Hz -> 20 kHz over 100 ms (then holds 100 ms) on white
/// noise; returns (peak output, input RMS) and asserts finiteness.
fn sweep(mode: FilterMode, slope: f32, gain_db: f32) -> (f32, f32) {
    let mut f = Filter::new();
    f.set_sample_rate(SR, 4096);
    let b = block_with(
        &f,
        &[
            ("mode", mode as u8 as f32),
            ("freq_hz", 20.0),
            ("q", 18.0),
            ("gain_db", gain_db),
            ("slope", slope),
        ],
    );
    let n = SR as usize / 5;
    let input = noise(n, 7, 0.5);
    let (mut l, mut r) = (input.clone(), input.clone());
    let sweep = SR as usize / 10;
    let chunk = 32;
    let mut i = 0;
    while i < n {
        let t = (i as f32 / sweep as f32).min(1.0);
        b.set(1, 20.0 * 1000f32.powf(t));
        let len = chunk.min(n - i);
        f.process(&mut l[i..i + len], &mut r[i..i + len], len, &b);
        i += len;
    }
    assert!(
        l.iter().chain(r.iter()).all(|v| v.is_finite()),
        "{mode:?} slope {slope} gain {gain_db}: non-finite"
    );
    (peak(&l), rms(&input))
}

/// R-DSP-02 stability: sweeping 20 Hz -> 20 kHz over 100 ms with Q 18 on
/// white noise gives finite output bounded by 100x the input RMS (every
/// mode, default gain, 12 dB/oct).
#[test]
fn fast_sweep_q18_is_stable() {
    for mode in FilterMode::ALL {
        let (p, in_rms) = sweep(mode, 0.0, 0.0);
        assert!(p <= 100.0 * in_rms, "{mode:?}: peak {p} vs rms {in_rms}");
    }
}

/// Worst-case linear magnitude over the swept cutoffs and audio band.
fn static_max_gain(mode: FilterMode, slope: f32, gain_db: f32) -> f32 {
    let slope = if slope >= 0.5 {
        Slope::Db24
    } else {
        Slope::Db12
    };
    let mut max_db = f32::MIN;
    for i in 0..=100 {
        let fc = 20.0 * 1000f32.powf(i as f32 / 100.0);
        let s = FilterSettings {
            mode,
            freq_hz: fc,
            q: 18.0,
            gain_db,
            slope,
        };
        for j in 0..=400 {
            let f = 10.0 * 2399f32.powf(j as f32 / 400.0);
            max_db = max_db.max(s.magnitude_db(f, SR));
        }
    }
    10f32.powf(max_db / 20.0).max(1.0)
}

/// Extra robustness beyond the spec example: 24 dB/oct and +/-24 dB gain
/// with Q 18. These configurations have static gains far above 100x (two
/// cascaded Q-18 resonances, or a +24 dB shelf with a Q-18 bump), so the
/// bound is 100x the input RMS times the worst static gain over the sweep.
/// Time-varying coefficients must add no instability beyond that.
#[test]
fn fast_sweep_extreme_settings_stay_finite() {
    for mode in FilterMode::ALL {
        for slope in [0.0, 1.0] {
            for gain in [-24.0, 24.0] {
                let (p, in_rms) = sweep(mode, slope, gain);
                let static_max = static_max_gain(mode, slope, gain);
                assert!(
                    p <= 100.0 * static_max * in_rms,
                    "{mode:?} {slope} {gain}: peak {p}, static max {static_max}"
                );
            }
        }
    }
}

/// R-DSP-05: frequency is smoothed over 30 ms in the log domain, so halfway
/// through a 100 Hz → 10 kHz step the frequency is near 1 kHz.
#[test]
fn frequency_smoothing_is_log_domain_30ms() {
    let mut f = Filter::new();
    f.set_sample_rate(SR, 4096);
    let b = block_with(&f, &[("freq_hz", 100.0)]);
    let (mut l, mut r) = (vec![0.0; 4800], vec![0.0; 4800]);
    f.process(&mut l, &mut r, 64, &b);
    assert!((f.current_settings().freq_hz - 100.0).abs() < 1e-3);
    b.set(1, 10_000.0);
    // 15 ms = 720 samples into the 1440-sample ramp.
    run(&mut f, &b, &mut l[..720], &mut r[..720], 720);
    let mid = f.current_settings().freq_hz;
    assert!((mid / 1000.0 - 1.0).abs() < 0.05, "midpoint {mid}");
    run(&mut f, &b, &mut l[..800], &mut r[..800], 100);
    assert!((f.current_settings().freq_hz - 10_000.0).abs() < 0.5);
}
