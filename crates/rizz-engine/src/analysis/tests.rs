use super::{Analysis, analyze};
use std::f64::consts::TAU;

fn measure(rate: u32, channels: u16, samples: impl Iterator<Item = f64>) -> Analysis {
    analyze(rate, channels, None, samples.map(Ok::<_, &str>)).unwrap()
}

fn near(actual: Option<f64>, expected: f64, tolerance: f64) {
    assert!(
        actual.is_some_and(|x| (x - expected).abs() < tolerance),
        "{actual:?} vs {expected}"
    );
}

#[test]
fn mono_anchor_and_stereo_calibration() {
    // ITU-R BS.1770-5 Annex 1 and EBU Tech 3341 calibration tones.
    let phase = (0..96_000).map(|n| TAU * f64::from(n) / 48_000.);
    let mono = measure(48_000, 1, phase.clone().map(|t| (997. * t).sin()));
    near(mono.integrated_lufs, -3.01, 0.1);
    near(mono.rms_dbfs, -3.0103, 0.0001);
    assert_eq!(mono.stereo_correlation, None);
    let stereo = measure(
        48_000,
        2,
        phase.flat_map(|t| [10_f64.powf(-0.9) * (1000. * t).sin(); 2]),
    );
    near(stereo.integrated_lufs, -18., 0.1);
    near(stereo.rms_dbfs, -21.0103, 0.0001);
    near(stereo.sample_peak_dbfs, -18., 0.0001);
    near(stereo.stereo_correlation, 1., 1e-10);
}

#[test]
fn weighting_tracks_export_rates() {
    // Independent FFmpeg ebur128 reference: 50 Hz + 3 kHz at all export rates.
    for rate in [44100, 48000, 88200, 96000, 192000] {
        let signal = (0..2 * rate).map(|n| {
            let t = TAU * f64::from(n) / f64::from(rate);
            0.5 * (50. * t).sin() + 0.25 * (3000. * t).sin()
        });
        near(measure(rate, 1, signal).integrated_lufs, -9.7, 0.1);
    }
}

#[test]
fn both_gates_and_complete_windows_only() {
    let tone = (0..192_000).map(|n| (TAU * 997. * f64::from(n) / 48_000.).sin());
    let short = measure(48000, 1, tone.clone().take(19_199));
    assert_eq!(short.integrated_lufs, None);
    near(
        measure(48000, 1, tone.clone().take(19_200)).integrated_lufs,
        -3.01,
        0.1,
    );
    let quiet = measure(48000, 1, tone.clone().map(|x| x * 0.0001));
    assert_eq!(quiet.integrated_lufs, None);
    near(quiet.rms_dbfs, -83.01, 0.01);
    let step = tone
        .enumerate()
        .map(|(i, x)| x * if i < 96_000 { 0.01 } else { 0.5 });
    // FFmpeg ebur128: first 2 s passes the absolute gate but not the relative one.
    near(measure(48000, 1, step).integrated_lufs, -9.4, 0.1);
}

#[test]
fn silence_and_one_sided_audio() {
    let silence = measure(48000, 2, std::iter::repeat_n(0., 96_000));
    assert_eq!(silence.frames, 48_000);
    assert_eq!(silence.sample_peak, 0.);
    assert_eq!(silence.sample_peak_dbfs, None);
    assert_eq!(silence.rms_dbfs, None);
    assert_eq!(silence.stereo_correlation, None);
    assert_eq!(silence.integrated_lufs, None);
    assert_eq!(silence.clipped_samples, 0);
    assert!(silence.advice[0].contains("silent"));
    let right = measure(48000, 2, [0., -0.5, 0., 0.5].into_iter());
    assert_eq!(right.stereo_correlation, None);
    near(right.rms_dbfs, -9.0309, 0.0001);
    assert!(right.advice[0].contains("pan"));
}
