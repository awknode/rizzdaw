//! R-DSP-01 / R-ENG-03 (gain, pan law), R-DSP-05 (smoothing), R-DSP-06
//! (metering), and R-DSP-04 (latency kept on bypass). Expected values come
//! from SPEC §4.2 and §4.3.

// Expected values are the spec literals (e.g. 0.7071), not std constants.
#![allow(clippy::approx_constant)]

mod common;

use common::*;
use rizz_core::processor::{ParamBlock, Processor};
use rizz_dsp::meter::{ClipLatch, PeakMeter, RmsMeter, StereoMeter, decay_peak_db};
use rizz_dsp::{Bypass, BypassDelay, Compressor, Filter, GainPan, LatencyTestDevice};

fn gain_pan(values: &[(&str, f32)], l: f32, r: f32) -> (f32, f32) {
    let mut g = GainPan::new();
    g.set_sample_rate(SR, 4096);
    let b = block_with(&g, values);
    let (mut lb, mut rb) = ([l; 8], [r; 8]);
    g.process(&mut lb, &mut rb, 8, &b);
    (lb[7], rb[7])
}

fn close(a: (f32, f32), b: (f32, f32), tol: f32) -> bool {
    (a.0 - b.0).abs() <= tol && (a.1 - b.1).abs() <= tol
}

#[test]
fn pan_law_examples_r_eng_03() {
    assert!(close(
        gain_pan(&[("pan", 0.0)], 1.0, 1.0),
        (0.7071, 0.7071),
        1e-4
    ));
    assert!(close(
        gain_pan(&[("pan", -1.0)], 1.0, 1.0),
        (1.0, 0.0),
        1e-6
    ));
    assert!(close(gain_pan(&[("pan", 1.0)], 1.0, 1.0), (0.0, 1.0), 1e-6));
}

#[test]
fn gain_phase_and_mono_r_dsp_01() {
    let g6 = 10f32.powf(6.0 / 20.0);
    assert!(close(
        gain_pan(&[("gain_db", 6.0), ("pan", -1.0)], 0.5, 0.5),
        (0.5 * g6, 0.0),
        1e-6
    ));
    let c = std::f32::consts::FRAC_1_SQRT_2;
    assert!(close(
        gain_pan(&[("phase_invert_l", 1.0)], 0.5, 0.25),
        (-0.5 * c, 0.25 * c),
        1e-6
    ));
    assert!(close(
        gain_pan(&[("phase_invert_r", 1.0)], 0.5, 0.25),
        (0.5 * c, -0.25 * c),
        1e-6
    ));
    // Mono: (L+R)·0.5 to both sides, before panning.
    assert!(close(
        gain_pan(&[("mono", 1.0), ("pan", -1.0)], 1.0, 0.0),
        (0.5, 0.0),
        1e-6
    ));
    assert!(close(
        gain_pan(&[("mono", 1.0)], 1.0, -1.0),
        (0.0, 0.0),
        1e-6
    ));
    // Full range: -60 dB.
    let (l, _) = gain_pan(&[("gain_db", -60.0), ("pan", -1.0)], 1.0, 1.0);
    assert!((l - 0.001).abs() < 1e-7);
}

/// R-DSP-05: with DC 1.0 input and a gain step from 0 to 1 dB, the maximum
/// per-sample output delta is ≤ (Δlinear / (0.020·sr)) × 1.05.
#[test]
fn gain_step_is_smoothed_r_dsp_05() {
    for sr in [44_100u32, 48_000, 96_000] {
        let mut g = GainPan::new();
        g.set_sample_rate(sr, 4096);
        let b = block_with(&g, &[("pan", -1.0), ("gain_db", 0.0)]);
        let n = sr as usize / 10;
        let (mut l, mut r) = (vec![1.0; n], vec![1.0; n]);
        run(&mut g, &b, &mut l, &mut r, 256);
        let before = l[n - 1];
        set(&b, g.params(), "gain_db", 1.0);
        let (mut l2, mut r2) = (vec![1.0; n], vec![1.0; n]);
        run(&mut g, &b, &mut l2, &mut r2, 256);
        let dlin = 10f32.powf(1.0 / 20.0) - 1.0;
        let limit = dlin / (0.020 * sr as f32) * 1.05;
        let mut prev = before;
        let mut max_delta = 0.0f32;
        for &v in &l2 {
            max_delta = max_delta.max((v - prev).abs());
            prev = v;
        }
        assert!(max_delta <= limit, "sr {sr}: {max_delta} > {limit}");
        assert!(max_delta > 0.0);
        assert!((l2[n - 1] - 10f32.powf(1.0 / 20.0)).abs() < 1e-6, "settles");
        // The ramp lasts 20 ms.
        let ramp = (0.020 * sr as f32).round() as usize;
        assert!(l2[ramp - 2] < l2[ramp - 1] && l2[ramp - 1] == l2[ramp]);
    }
}

#[test]
fn pan_is_smoothed() {
    let mut g = GainPan::new();
    g.set_sample_rate(SR, 4096);
    let b = block_with(&g, &[("pan", -1.0)]);
    let (mut l, mut r) = (vec![1.0; 2000], vec![1.0; 2000]);
    run(&mut g, &b, &mut l, &mut r, 100);
    set(&b, g.params(), "pan", 1.0);
    let (mut l, mut r) = (vec![1.0; 2000], vec![1.0; 2000]);
    run(&mut g, &b, &mut l, &mut r, 100);
    let max_step = l
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    // Pan moves by 2 over 960 samples; the gain slope is at most π/4 per unit pan.
    assert!(
        max_step < 2.0 / 960.0 * std::f32::consts::FRAC_PI_4 * 1.05,
        "{max_step}"
    );
    assert!(l[1999].abs() < 1e-6 && (r[1999] - 1.0).abs() < 1e-6);
}

/// R-DSP-06: a full-scale sine reads -3.01 dBFS RMS over the 300 ms window.
#[test]
fn rms_of_full_scale_sine_is_minus_3_01_dbfs() {
    let mut m = RmsMeter::standard(SR);
    assert_eq!(m.window_len(), 14_400);
    m.process(&sine(1000.0, 1.0, SR, 48_000));
    assert!((db(m.rms()) + 3.01).abs() <= 0.01, "{}", db(m.rms()));
    let mut m = RmsMeter::standard(44_100);
    m.process(&sine(441.0, 1.0, 44_100, 44_100));
    assert!((db(m.rms()) + 3.01).abs() <= 0.01);
}

#[test]
fn peak_meter_instant_attack_and_ui_decay() {
    let mut p = PeakMeter::default();
    p.process(&[0.1, -0.8, 0.3]);
    assert_eq!(p.peak(), 0.8);
    assert_eq!(p.take(), 0.8);
    assert_eq!(p.peak(), 0.0);
    // 20 dB/s decay in the UI.
    assert!((decay_peak_db(-6.0, -40.0, 0.5) + 16.0).abs() < 1e-6);
    assert_eq!(decay_peak_db(-6.0, -3.0, 0.5), -3.0);
}

#[test]
fn clip_latch_holds_until_cleared() {
    let mut c = ClipLatch::default();
    c.process(&[0.999, -0.999]);
    assert!(!c.is_clipped());
    c.process(&[-1.0]);
    assert!(c.is_clipped());
    c.process(&[0.0]);
    assert!(c.is_clipped(), "latched");
    c.clear();
    assert!(!c.is_clipped());
}

#[test]
fn stereo_meter_reading() {
    let mut m = StereoMeter::new(SR);
    let s = sine(1000.0, 0.5, SR, 14_400);
    let silent = vec![0.0; 14_400];
    m.process(&s, &silent);
    let (pl, pr, rl, rr) = m.take_reading();
    assert!((pl - 0.5).abs() < 1e-3 && pr == 0.0);
    assert!((rl - 0.5 / 2f32.sqrt()).abs() < 1e-4 && rr == 0.0);
    assert!(!m.clip.is_clipped());
}

fn impulse_response(dev: &mut dyn Processor, n: usize) -> Vec<f32> {
    let b = ParamBlock::from_descs(dev.params());
    let mut l = vec![0.0; n];
    l[0] = 1.0;
    let mut r = l.clone();
    run(dev, &b, &mut l, &mut r, 16);
    assert_eq!(l, r);
    l
}

/// R-DSP-04: a device with latency 32 delays by 32 samples whether it is
/// enabled or bypassed, and reports 32 in both states.
#[test]
fn bypass_keeps_latency_r_dsp_04() {
    let mut on = Bypass::new(Box::new(LatencyTestDevice::new(32)));
    on.set_sample_rate(SR, 4096);
    let mut off = Bypass::new(Box::new(LatencyTestDevice::new(32)));
    off.set_sample_rate(SR, 4096);
    off.set_enabled(false);
    assert_eq!(on.latency_samples(), 32);
    assert_eq!(off.latency_samples(), 32);
    let a = impulse_response(&mut on, 100);
    let b = impulse_response(&mut off, 100);
    assert_eq!(a, b, "enabled and bypassed outputs are aligned");
    assert_eq!(a.iter().position(|&v| v != 0.0), Some(32));
    assert_eq!(a[32], 1.0);
}

#[test]
fn switching_bypass_both_ways_mid_stream_is_seamless() {
    let mut dev = Bypass::new(Box::new(LatencyTestDevice::new(32)));
    dev.set_sample_rate(SR, 4096);
    let b = ParamBlock::from_descs(dev.params());
    let input = noise(1024, 11, 1.0);
    let (mut l, mut r) = (input.clone(), input.clone());
    dev.process(&mut l[..500], &mut r[..500], 500, &b);
    dev.set_enabled(false);
    dev.process(&mut l[500..], &mut r[500..], 1, &b);
    dev.set_enabled(true);
    dev.process(&mut l[501..], &mut r[501..], 12, &b);
    dev.process(&mut l[513..], &mut r[513..], 511, &b);
    assert_eq!(dev.latency_samples(), 32);
    assert!(l[..32].iter().all(|&v| v == 0.0));
    assert_eq!(
        &l[32..],
        &input[..1024 - 32],
        "output = input delayed by 32"
    );
}

#[test]
fn bypassed_builtins_pass_through_with_zero_latency() {
    let devs: [Box<dyn Processor>; 3] = [
        Box::new(GainPan::new()),
        Box::new(Filter::new()),
        Box::new(Compressor::new()),
    ];
    for d in devs {
        assert_eq!(d.latency_samples(), 0);
        let mut by = Bypass::new(d);
        by.set_sample_rate(SR, 4096);
        by.set_enabled(false);
        assert_eq!(by.latency_samples(), 0);
        let input = noise(256, 2, 1.0);
        let b = ParamBlock::from_descs(by.params());
        let (mut l, mut r) = (input.clone(), input.clone());
        by.process(&mut l, &mut r, 256, &b);
        assert_eq!(l, input);
    }
}

#[test]
fn bypass_delay_zero_and_n() {
    let mut d0 = BypassDelay::new(0);
    let (mut l, mut r) = ([1.0, 2.0], [3.0, 4.0]);
    d0.process(&mut l, &mut r, 2);
    assert_eq!((l, r), ([1.0, 2.0], [3.0, 4.0]));
    let mut d2 = BypassDelay::new(2);
    let (mut l, mut r) = ([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]);
    d2.process(&mut l, &mut r, 3);
    assert_eq!((l, r), ([0.0, 0.0, 1.0], [0.0, 0.0, 4.0]));
}
