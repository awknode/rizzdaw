//! J7 numerical oracles. `common::render` guards every render_into call.
mod common;
use common::*;
use rizz_core::{BuiltinKind, Db, ParamValues, TempoBpm, Track};
use rizz_engine::{DspProcessorFactory, NoPlugins, compile, mix::v2::*};
use std::sync::Arc;

fn song() -> Proj {
    let mut p = Proj::new();
    p.doc = p.doc.with_tempo(TempoBpm::new(140.).unwrap());
    p
}

fn native(p: &Proj, block: usize, n: usize) -> (Vec<f32>, Vec<f32>) {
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
    render(plan, block, n)
}

fn bus(t: Track) -> Track {
    Patch {
        role: Role::Return,
        ..Default::default()
    }
    .apply(&t)
    .unwrap()
}

#[test]
fn eight_independent_pre_sends_survive_minus_sixty_and_ninth_is_rejected() {
    let mut p = song();
    let media = p.mono(dc(0.125, 83000));
    let drums = hard_left(track(vec![clip(media, 0, BAR)]))
        .with_volume_db(Db::new(-60.).unwrap())
        .unwrap();
    let mut patch = Patch::default();
    let mut expected = 0.125 * 0.001;
    for i in 1..=8 {
        let target = p.add_track(bus(track(vec![])));
        let db = -4. * i as f32;
        patch.sends.push(Send {
            target,
            db,
            tap: Tap::PreFader,
        });
        expected += 0.125 * 10f32.powf(db / 20.);
        let routed = patch.apply(&drums).unwrap();
        if i == 1 {
            p.add_track(routed);
        } else {
            p.replace_track(routed);
        }
        let (left, right) = native(&p, 97, 512);
        assert!(
            (left[511] - expected).abs() < 1e-6,
            "send {i}: {} vs {expected}",
            left[511]
        );
        assert!((right[511] - (expected - 0.000125)).abs() < 1e-6);
    }
    patch.sends.push(Send {
        target: p.add_track(bus(track(vec![]))),
        db: -3.,
        tap: Tap::PostFader,
    });
    assert!(patch.apply(&drums).is_err());
}

#[test]
fn muted_ghost_ducks_two_independent_channels_without_bleed() {
    let mut p = song();
    let m = p.mono(dc(1., 83000));
    let ghost = p.add_track(track(vec![clip(m, 0, BAR)]).with_mute(true));
    let (l, r) = native(&p, 512, 48000);
    assert!(l.iter().chain(&r).all(|&x| x == 0.));
    for (pan, level) in [(-1., 0.25), (1., 0.125)] {
        let m = p.mono(dc(level, 83000));
        let part = track(vec![clip(m, 0, BAR)]).with_pan(pan).unwrap();
        let patch = Patch {
            duck_from: Some(ghost),
            duck: Duck {
                amount_db: 12.,
                key_tap: Tap::PreFader,
                ..Default::default()
            },
            ..Default::default()
        };
        p.add_track(patch.apply(&part).unwrap());
    }
    let (l, r) = native(&p, 97, 48000);
    for (audio, level) in [(l, 0.25), (r, 0.125)] {
        for &sample in &audio[47000..] {
            assert!((20. * (sample / level).log10() + 12.).abs() < 0.1);
        }
    }
}

#[test]
fn external_detector_at_minus_six_has_ten_and_a_half_db_reduction() {
    for peak in [0., 10f32.powf(-6. / 20.)] {
        let mut p = song();
        let square: Vec<_> = (0..83000)
            .map(|i| if i % 96 < 48 { peak } else { -peak })
            .collect();
        let m = p.mono(square.clone());
        let key = p.add_track(track(vec![clip(m, 0, BAR)]).with_mute(true));
        let tone: Vec<_> = (0..83000)
            .map(|i| if i % 48 < 24 { 0.03125 } else { -0.03125 })
            .collect();
        let m = p.mono(tone.clone());
        let compressor = builtin(BuiltinKind::Compressor).with_params(
            ParamValues::new()
                .with("threshold_db", -20.)
                .with("ratio", 4.)
                .with("key", 1.)
                .with("knee_db", 0.),
        );
        let patch = Patch {
            device_keys: vec![DeviceKey {
                device: compressor.id(),
                source: key,
                tap: Tap::PreFader,
            }],
            ..Default::default()
        };
        let signal =
            hard_left(track(vec![clip(m, 0, BAR)])).with_devices(vec![Arc::new(compressor)]);
        p.add_track(patch.apply(&signal).unwrap());
        let (audio, r) = native(&p, 97, 48000);
        assert!(r.iter().all(|&x| x == 0.));
        if peak == 0. {
            assert_eq!(audio, &tone[..48000]);
            continue;
        }
        let x = &audio[24000..];
        let rms = (x.iter().map(|v| v * v).sum::<f32>() / 24000.).sqrt();
        let reduction = 20. * (0.03125 / rms).log10();
        assert!((reduction - 10.5).abs() < 0.5, "{reduction}");
        let dot = x
            .iter()
            .zip(&square[24000..])
            .map(|(a, b)| a * b)
            .sum::<f32>();
        assert!((dot / (24000. * peak * rms)).abs() < 0.01);
    }
}

#[test]
fn gain_after_reverb_scales_the_entire_wet_tail() {
    let mut p = song();
    let fx =
        Arc::new(builtin(BuiltinKind::Reverb).with_params(ParamValues::new().with("mix", 100.)));
    let target = p.add_track(bus(track(vec![])).with_devices(vec![fx.clone()]));
    let media = p.mono(impulse(83000));
    let patch = Patch {
        sends: vec![Send {
            target,
            db: -6.,
            tap: Tap::PreFader,
        }],
        ..Default::default()
    };
    p.add_track(
        patch
            .apply(&track(vec![clip(media, 0, BAR)]).with_mute(true))
            .unwrap(),
    );
    let wet = native(&p, 512, 48000);
    // The native GainPan also applies constant-power balance. Measure each
    // channel at unity pan gain, so the only level change is the -6 dB trim.
    for (pan, x) in [(-1., wet.0), (1., wet.1)] {
        let gain = Arc::new(
            builtin(BuiltinKind::GainPan)
                .with_params(ParamValues::new().with("gain_db", -6.).with("pan", pan)),
        );
        p.replace_track(p.track(target).with_devices(vec![fx.clone(), gain]));
        let (left, right) = native(&p, 97, 48000);
        let y = if pan < 0. { left } else { right };
        assert!(x[500..].iter().any(|v| v.abs() > 1e-4));
        for (a, b) in x.iter().zip(y) {
            assert!((b - 0.5011872 * a).abs() < 1e-6);
        }
    }
}

#[test]
fn delayed_parallel_return_and_dry_impulse_coincide_exactly() {
    let mut p = song();
    let slot = builtin(BuiltinKind::GainPan);
    let factory = TestFactory::default().with(slot.id(), || Box::new(LatencyProc::new(64)));
    let target = p.add_track(bus(track(vec![])).with_devices(vec![Arc::new(slot)]));
    let mut pulse = vec![0.; 83000];
    pulse[211] = 0.25;
    let media = p.mono(pulse);
    let patch = Patch {
        sends: vec![Send {
            target,
            db: 0.,
            tap: Tap::PostFader,
        }],
        ..Default::default()
    };
    p.add_track(
        patch
            .apply(&hard_left(track(vec![clip(media, 0, BAR)])))
            .unwrap(),
    );
    for size in [1, 64, 97, 512] {
        let (left, right) = render(p.compile_with(&factory, size), size, 1024);
        assert_eq!(nonzero(&left), [275]);
        assert_eq!(left[275], 0.5);
        assert!(nonzero(&right).is_empty());
    }
}
