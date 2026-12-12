//! Resampling accuracy (R-MEDIA-01, T-11 acceptance): 44.1 kHz → 48 kHz of a
//! 1 kHz sine keeps the frequency within 0.1 Hz and the amplitude within 0.1 dB.

use rizz_fixtures::sine;
use rizz_media::{DecodedBuffer, resample_buffer, resample_planar};

/// Frequency from linearly interpolated rising zero crossings.
fn measure_freq(x: &[f32], rate: f64) -> f64 {
    let mut crossings = Vec::new();
    for n in 1..x.len() {
        let (a, b) = (f64::from(x[n - 1]), f64::from(x[n]));
        if a < 0.0 && b >= 0.0 {
            crossings.push((n - 1) as f64 + a / (a - b));
        }
    }
    assert!(crossings.len() > 10);
    let span = crossings.last().unwrap() - crossings[0];
    (crossings.len() - 1) as f64 * rate / span
}

/// Peak amplitude from RMS over a whole number of periods.
fn measure_amp(x: &[f32]) -> f64 {
    let ms = x.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>() / x.len() as f64;
    (2.0 * ms).sqrt()
}

#[test]
fn sine_44k1_to_48k_keeps_frequency_and_amplitude() {
    let amp = 0.5f32;
    let input = sine(1000.0, amp, 44_100, 88_200); // 2 s
    let out = resample_planar(&[input.clone(), input], 44_100, 48_000).unwrap();
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].len(), 96_000);
    // Steady-state middle: 0.25 s .. 1.75 s = 72 000 samples = 1500 periods of 48.
    let mid = &out[0][12_000..84_000];
    let f = measure_freq(mid, 48_000.0);
    assert!((f - 1000.0).abs() < 0.1, "frequency {f} Hz");
    let a = measure_amp(mid);
    let db = 20.0 * (a / f64::from(amp)).log10();
    assert!(db.abs() < 0.1, "amplitude error {db} dB (amp {a})");
    assert_eq!(out[0], out[1]);
}

/// Offset (in output samples) of the first rising zero crossing after
/// `start` relative to the nearest ideal crossing of a phase-zero sine.
fn crossing_lag(x: &[f32], start: usize, period: f64) -> f64 {
    for n in start..x.len() {
        let (p, q) = (f64::from(x[n - 1]), f64::from(x[n]));
        if p < 0.0 && q >= 0.0 {
            let c = (n - 1) as f64 + p / (p - q);
            return c - (c / period).round() * period;
        }
    }
    panic!("no crossing");
}

#[test]
fn resampled_output_is_time_aligned() {
    for (from, to) in [
        (44_100u32, 48_000u32),
        (48_000, 44_100),
        (48_000, 96_000),
        (96_000, 48_000),
    ] {
        let input = sine(100.0, 0.5, from, from as usize);
        let out = resample_planar(&[input], from, to).unwrap();
        let lag = crossing_lag(&out[0], (to / 4) as usize, f64::from(to) / 100.0);
        assert!(lag.abs() <= 0.55, "{from}->{to}: lag {lag} samples");
    }
}

#[test]
fn downsample_48k_to_44k1() {
    let input = sine(1000.0, 0.5, 48_000, 96_000);
    let b = DecodedBuffer::new(vec![input], 48_000).unwrap();
    let out = resample_buffer(&b, 44_100).unwrap();
    assert_eq!(out.sample_rate(), 44_100);
    assert_eq!(out.frames(), 88_200);
    let mid = &out.channel(0)[11_025..77_175]; // 1500 periods of 44.1
    let f = measure_freq(mid, 44_100.0);
    assert!((f - 1000.0).abs() < 0.1, "frequency {f}");
    let db = 20.0 * (measure_amp(mid) / 0.5).log10();
    assert!(db.abs() < 0.1, "amplitude error {db} dB");
}
