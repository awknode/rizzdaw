//! Production factories and guarded rendering for X1 and X4.
mod common;
use common::*;
use rizz_core::{BuiltinKind, DeviceId, ParamValues};
use rizz_engine::{DspProcessorFactory, NoPlugins, compile};
use std::sync::Arc;

fn auto_filter(samples: Vec<f32>, bpm: f64) -> (Proj, DeviceId) {
    let mut p = Proj::new();
    p.doc = p.doc.with_tempo(rizz_core::TempoBpm::new(bpm).unwrap());
    let media = p.mono(samples);
    let effect = builtin(BuiltinKind::AutoFilter).with_params(
        ParamValues::new()
            .with("lfo_sync", 10.)
            .with("lfo_depth", 100.)
            .with("cutoff_hz", 1000.),
    );
    let id = effect.id();
    p.add_track(
        hard_left(track(vec![clip(media, 0, 2 * BAR)])).with_devices(vec![Arc::new(effect)]),
    );
    (p, id)
}

#[test]
fn listen_detects_eighth_on_filtered_pink_noise() {
    use rizz_engine::analysis::{spectral, wobble};
    // Equal-amplitude random streams held at octave-spaced intervals.
    let frames = 164571;
    let mut seed = 246_u32;
    let mut bands = [0.; 12];
    let pink = (0..frames)
        .map(|i| {
            for (k, band) in bands.iter_mut().enumerate() {
                if i & ((1 << k) - 1) == 0 {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    *band = 0.05 * seed as i32 as f32 / i32::MAX as f32;
                }
            }
            bands.iter().sum()
        })
        .collect();
    let (p, id) = auto_filter(pink, 140.);
    let baseline = run(&p, id, 512, frames);
    for block in [64, 256, 480, 4096] {
        assert_eq!(run(&p, id, block, frames), baseline);
    }
    let mono: Vec<_> = baseline.into_iter().map(f64::from).collect();
    let report = spectral::analyze(&mono, SR, 0..frames, Some(140.)).unwrap();
    let db: Vec<_> = report.frames.iter().map(|x| x.wobble_dbfs).collect();
    let got = wobble::detect(&db, 140.);
    assert_eq!(got.division, "1/8", "{got:?}");
    assert!(
        (got.rate_hz.unwrap() / (280. / 60.) - 1.).abs() <= 0.03,
        "{got:?}"
    );
}

#[test]
fn auto_filter_clock_follows_delayed_audio_through_loop_wrap() {
    let tone = (0..153600)
        .map(|i| 0.1 * (std::f32::consts::TAU * i as f32 / 24.).sin())
        .collect();
    let (mut p, id) = auto_filter(tone, 150.);
    p.set_loop(0, 720);
    let reference = run(&p, id, 512, 30000);
    let mut strip = p.track(p.doc.tracks()[0].id());
    let filter = strip.devices()[0].clone();
    // Bypassed Shaper is a pure 120-frame delay. At the loop boundary the
    // final 120 input frames still belong to the previous half-cycle.
    let delay = Arc::new(builtin(BuiltinKind::Shaper).with_enabled(false));
    strip = strip.with_devices(vec![delay, filter]);
    p.replace_track(strip);
    for block in [64, 256, 480, 512, 4096] {
        let delayed = run(&p, id, block, 30120);
        assert!(delayed[..120].iter().all(|x| *x == 0.));
        assert_eq!(&delayed[120..], reference.as_slice());
    }
}

#[test]
fn filter_reanchors_inside_a_block_at_nonintegral_cycle_wrap() {
    // 150 BPM: 720 ticks = 14400 frames = 1.5 cycles. A free-running
    // oscillator would close on the second pass instead of opening again.
    let tone = (0..153600)
        .map(|i| 0.1 * (std::f32::consts::TAU * i as f32 / 24.).sin())
        .collect();
    let (mut p, id) = auto_filter(tone, 150.);
    p.set_loop(0, 720);
    let baseline = run(&p, id, 512, 28800);
    for start in [0_usize, 14400] {
        let power = |i: usize| {
            baseline[start + i..start + i + 960]
                .iter()
                .map(|x| x * x)
                .sum::<f32>()
        };
        assert!(power(1920) > 1. && power(6720) < 0.01);
    }
    for block in [64, 256, 480, 4096] {
        assert_eq!(run(&p, id, block, 28800), baseline);
    }
}

fn run(p: &Proj, id: DeviceId, block: usize, frames: usize) -> Vec<f32> {
    let plan = compile(
        &p.doc,
        &p.media,
        &DspProcessorFactory::new(),
        &NoPlugins,
        cfg(block),
    )
    .unwrap();
    assert!(
        plan.report().warnings.is_empty(),
        "{:?}",
        plan.report().warnings
    );
    assert_eq!(plan.device_available(id), Some(true));
    assert_eq!(plan.device_latency(id), Some(0));
    let (l, r) = render(plan, block, frames);
    assert!(r.iter().all(|x| *x == 0.));
    l
}

#[test]
fn squash_mid_solo_matches_upward_and_downward_curves() {
    // At 600 Hz, -40 dBFS is lifted 8 dB; -6 dBFS is reduced 13.5 dB.
    for (level, expected) in [(-40., -32.), (-6., -19.5)] {
        let mut p = Proj::new();
        let media = p.mono(
            (0..96000)
                .map(|i| 10_f32.powf(level / 20.) * (std::f32::consts::TAU * i as f32 / 80.).sin())
                .collect(),
        );
        let slot = builtin(BuiltinKind::Squash)
            .with_params(ParamValues::new().with("depth", 100.).with("mid_solo", 1.));
        let id = slot.id();
        p.add_track(hard_left(track(vec![clip(media, 0, BAR)])).with_devices(vec![Arc::new(slot)]));
        let baseline = run(&p, id, 512, 48000);
        let power = baseline[36000..].iter().map(|x| x * x).sum::<f32>() / 12000.;
        let measured = 10. * (2. * power).log10();
        assert!((measured - expected).abs() <= 0.5, "{measured}");
        for size in [64, 256, 480, 4096] {
            assert_eq!(run(&p, id, size, 48000), baseline);
        }
    }
}
