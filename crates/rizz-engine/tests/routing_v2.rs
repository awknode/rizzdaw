//! B0 contracts. Exercise the real graph, including v2 input that the writer
//! would downgrade, rather than testing an alternate renderer.
mod common;

use common::*;
use rizz_core::{BuiltinKind, Db, ParamValues, Passthrough, Track, TrackId};
use rizz_engine::mix::v2::{DeviceKey, Duck, Patch, Role, Send, Tap};
use rizz_engine::mix::{Patch as Legacy, validate_graph};
use std::sync::Arc;

fn stereo(p: &mut Proj, left: Vec<f32>, right: Vec<f32>) -> Track {
    let m = p.add_media(vec![left, right]);
    track(vec![clip(m, 0, BEAT)])
}

fn bus(role: Role) -> Track {
    Patch {
        role,
        ..Patch::default()
    }
    .apply(&track(vec![]))
    .unwrap()
}

fn send(target: TrackId, db: f32, tap: Tap) -> Send {
    Send { target, db, tap }
}

fn wire_v2(t: Track, patch: &Patch) -> Track {
    patch.validate_for(&t).unwrap();
    let json = serde_json::json!({"org.rizzdaw.mix":patch});
    t.with_passthrough(Passthrough::from_json(json.to_string()))
}

fn bits(a: &(Vec<f32>, Vec<f32>), b: &(Vec<f32>, Vec<f32>)) {
    for (x, y) in [(&a.0, &b.0), (&a.1, &b.1)] {
        assert!(
            x.iter()
                .map(|s| s.to_bits())
                .eq(y.iter().map(|s| s.to_bits()))
        );
    }
}

#[test]
fn pre_fader_send_ignores_fader() {
    let mut p = Proj::new();
    let target = p.add_track(bus(Role::Return).with_solo(true));
    let t = stereo(&mut p, dc(0.5, 24000), dc(0.5, 24000))
        .with_volume_db(Db::new(-60.).unwrap())
        .unwrap()
        .with_pan(-1.)
        .unwrap();
    let patch = Patch {
        sends: vec![send(target, -12., Tap::PreFader)],
        ..Patch::default()
    };
    p.add_track(patch.apply(&t).unwrap());
    let (l, r) = render(p.compile(64), 64, 512);
    for s in l.iter().chain(&r) {
        assert!((*s - 0.5 * 10f32.powf(-12. / 20.)).abs() <= 1e-6);
    }
}

#[test]
fn post_fader_send_matches_v1_bit_exact() {
    let mut p = Proj::new();
    let dry = p.add_track(
        bus(Role::Group)
            .with_volume_db(Db::new(-12.).unwrap())
            .unwrap(),
    );
    let aux = p.add_track(bus(Role::Group));
    let t = hard_left(stereo(&mut p, dc(0.4, 24000), dc(0., 24000)))
        .with_volume_db(Db::new(-6.).unwrap())
        .unwrap();
    let legacy = Legacy {
        output: Some(dry),
        send: Some(aux),
        send_db: -6.,
        ..Legacy::default()
    };
    p.add_track(legacy.apply(&t).unwrap());
    let reference = render(p.compile(97), 512, 1500);
    assert!(reference.0[1499] > 0.1);
    let patch = Patch::from(legacy);
    assert_eq!(patch.sends, [send(aux, -6., Tap::PostFader)]);
    p.replace_track(wire_v2(t, &patch));
    bits(&reference, &render(p.compile(97), 512, 1500));
}

#[test]
fn eight_sends_sum_with_their_gains() {
    let mut p = Proj::new();
    let sends: Vec<_> = (1..=8)
        .map(|i| send(p.add_track(bus(Role::Return)), -(i as f32), Tap::PostFader))
        .collect();
    let t = hard_left(stereo(&mut p, dc(0.125, 24000), dc(0., 24000)));
    let patch = Patch {
        sends,
        ..Patch::default()
    };
    p.add_track(patch.apply(&t).unwrap());
    let mut sum = 0.125;
    for (i, s) in patch.sends.iter().enumerate() {
        let expected = 0.125 * 10f32.powf(-((i + 1) as f32) / 20.);
        sum += expected;
        let t = p.track(s.target);
        p.replace_track(t.clone().with_solo(true));
        let (l, r) = render(p.compile(64), 64, 128);
        assert_eq!(l, [expected; 128]);
        assert_eq!(r, [0.; 128]);
        p.replace_track(t);
    }
    assert_eq!(render(p.compile(64), 64, 128).0, [sum; 128]);
}

#[test]
fn ghost_key_ducks_while_muted() {
    let mut p = Proj::new();
    let key = stereo(&mut p, dc(0., 24000), dc(-1., 24000)).with_mute(true);
    let key = p.add_track(key);
    let t = hard_left(stereo(&mut p, dc(0.4, 24000), dc(0., 24000)));
    let patch = Patch {
        duck_from: Some(key),
        duck: Duck {
            amount_db: 12.,
            attack_ms: 3.,
            key_tap: Tap::PreFader,
            ..Duck::default()
        },
        ..Patch::default()
    };
    p.add_track(patch.apply(&t).unwrap());
    let (l, r) = render(p.compile(73), 97, 9600);
    assert!(r.iter().all(|&s| s == 0.));
    for s in &l[9000..] {
        assert!((s / 0.4 - 10f32.powf(-12. / 20.)).abs() <= 1e-4);
        assert!((20. * (s / 0.4).log10() + 12.).abs() <= 1e-4);
    }
}

#[test]
fn duck_v1_defaults_are_bit_identical() {
    let mut p = Proj::new();
    let mut trigger = dc(0., 24000);
    trigger[..2880].fill(-1.);
    trigger[9600..].fill(-1.);
    let key = stereo(&mut p, dc(0., 24000), trigger).with_pan(1.).unwrap();
    let key = p.add_track(key);
    let mut l = dc(1., 24000);
    let mut r = dc(-0.5, 24000);
    l[9600..].fill(0.);
    r[2880..].fill(0.);
    let t = stereo(&mut p, l, r).with_solo(true);
    let id = p.add_track(t.clone());
    for amount in [12., 9.] {
        // Group balance is unity on both sides, matching the raw channel fixture.
        let legacy = Legacy {
            role: rizz_engine::mix::Role::Group,
            duck_from: Some(key),
            duck_db: amount,
            ..Legacy::default()
        };
        p.replace_track(legacy.apply(&t).unwrap());
        let reference = render(p.compile(113), 113, 12480);
        if amount == 12. {
            for (i, value) in [(287, 0.41758), (2879, 0.25119), (9599, 0.60155)] {
                assert!((reference.0[i] - value).abs() < 1e-4);
            }
        }
        assert!(
            reference.0[..2880]
                .iter()
                .zip(&reference.1)
                .all(|(&a, &b)| a == -2. * b)
        );
        assert!(
            reference.0[9600..]
                .iter()
                .chain(&reference.1[9600..])
                .all(|&x| x == 0.)
        );
        p.replace_track(wire_v2(p.track(id), &Patch::from(legacy)));
        bits(&reference, &render(p.compile(113), 113, 12480));
    }
}

#[test]
fn device_key_edges_join_the_cycle_check() {
    let mut p = Proj::new();
    let a = p.add_track(bus(Role::Group));
    let compressor = builtin(BuiltinKind::Compressor);
    let key = DeviceKey {
        device: compressor.id(),
        source: a,
        tap: Tap::PreFader,
    };
    let b = track(vec![]).with_devices(vec![Arc::new(compressor)]);
    let patch = Patch {
        sends: vec![send(a, -6., Tap::PostFader)],
        device_keys: vec![key],
        ..Patch::default()
    };
    p.add_track(patch.apply(&b).unwrap());
    let error = validate_graph(&p.doc).unwrap_err();
    assert!(error.contains("Routing cycle"), "{error}");
}

#[test]
fn v1_patch_round_trips_as_v1() {
    let json = r#"{"other":{"future":true}, "org.rizzdaw.mix":{"version":1,"role":"Room","send_db":-18,"duck_db":13,"volume":[],"pan":[]}}"#;
    let t = track(vec![]).with_passthrough(Passthrough::from_json(json));
    let patch = Patch::read(&t).unwrap();
    assert_eq!(patch.as_v1().unwrap().unwrap(), Legacy::read(&t).unwrap());
    assert_eq!(patch.apply(&t).unwrap().passthrough().as_json(), Some(json));
    let aux = TrackId::new();
    let mut patch = Patch {
        sends: vec![send(aux, 6., Tap::PreFader)],
        ..Patch::default()
    };
    let upgraded = patch.apply(&t).unwrap();
    assert_eq!(Patch::read(&upgraded).unwrap(), patch);
    assert!(Legacy::read(&upgraded).unwrap_err().contains("version 2"));
    patch.sends[0] = send(aux, -6., Tap::PostFader);
    let restored = patch.apply(&upgraded).unwrap();
    assert_eq!(Legacy::read(&restored).unwrap().send, Some(aux));
    assert!(restored.passthrough().as_json().unwrap().contains("future"));
}

#[test]
fn v1_shared_dangling_destination_round_trips_but_live_duplicate_fails() {
    let mut p = Proj::new();
    let group = bus(Role::Group);
    let legacy = Legacy {
        output: Some(group.id()),
        send: Some(group.id()),
        ..Legacy::default()
    };
    let source = hard_left(stereo(&mut p, dc(0.25, 24000), dc(0., 24000)));
    let original = legacy.apply(&source).unwrap();
    let patch = Patch::read(&original).unwrap();
    patch.validate_targets(|_| None).unwrap();
    assert_eq!(patch.as_v1().unwrap(), Some(legacy));
    let saved = patch.apply(&original).unwrap();
    assert_eq!(
        saved.passthrough().as_json(),
        original.passthrough().as_json()
    );
    p.add_track(saved);
    let plan = p.compile(64);
    assert_eq!(plan.report().warnings.len(), 2);
    assert_eq!(render(plan, 64, 64).0, [0.25; 64]);

    let id = p.add_track(group);
    assert!(
        patch
            .validate_targets(|t| (t == id).then_some(Role::Group))
            .is_err()
    );
    assert!(validate_graph(&p.doc).is_err());
}

#[test]
fn invalid_routes_cannot_be_written() {
    let t = track(vec![]);
    let mut patch = Patch {
        sends: vec![send(t.id(), 6., Tap::PreFader)],
        ..Patch::default()
    };
    assert!(patch.apply(&t).is_err());
    patch.sends[0].target = TrackId::new();
    assert!(patch.validate_targets(|_| Some(Role::Track)).is_err());
    patch.sends.push(patch.sends[0]);
    assert!(patch.validate().is_err());
    patch.sends = (0..9)
        .map(|_| send(TrackId::new(), -60., Tap::PostFader))
        .collect();
    assert!(patch.validate().is_err());
    patch.sends.truncate(8);
    patch.validate().unwrap();
    for invalid in [-60.01, 6.01, f32::NAN] {
        patch.sends[0].db = invalid;
        assert!(patch.validate().is_err());
    }
    patch.sends.clear();
    let gain = builtin(BuiltinKind::GainPan);
    patch.device_keys.push(DeviceKey {
        device: gain.id(),
        source: TrackId::new(),
        tap: Tap::PostFader,
    });
    assert!(patch.apply(&t.with_devices(vec![Arc::new(gain)])).is_err());
}

#[test]
fn return_insert_runs_after_its_effect() {
    let mut p = Proj::new();
    let reverb = Arc::new(
        builtin(BuiltinKind::Reverb).with_params(
            ParamValues::new()
                .with("mix", 100.)
                .with("predelay_ms", 40.),
        ),
    );
    // TestFactory's pure Gain (no centre-pan attenuation) ramps for 20 ms.
    // A 40 ms pre-delay lets it settle *after* excitation, before wet output.
    let gain = Arc::new(
        builtin(BuiltinKind::GainPan).with_params(ParamValues::new().with("gain_db", -6.)),
    );
    let target = p.add_track(
        bus(Role::Return)
            .with_solo(true)
            .with_devices(vec![reverb.clone()]),
    );
    let mut hit = impulse(24000);
    hit[0] = 0.125;
    let t = hard_left(stereo(&mut p, hit, dc(0., 24000)));
    let patch = Patch {
        sends: vec![send(target, 0., Tap::PostFader)],
        ..Patch::default()
    };
    p.add_track(patch.apply(&t).unwrap());
    let wet = render(p.compile(97), 97, 24000);
    p.replace_track(p.track(target).with_devices(vec![reverb, gain]));
    let out = render(p.compile(97), 97, 24000);
    for (a, b) in [(&wet.0, &out.0), (&wet.1, &out.1)] {
        let peak = a.iter().fold(0_f32, |m, s| m.max(s.abs()));
        assert!((0.001..=0.07).contains(&peak), "wet peak {peak}");
        for (&x, &y) in a.iter().zip(b) {
            assert!((y - x * 0.5012).abs() <= 1e-6);
            if x.abs() >= 0.001 {
                assert!((y / x - 10f32.powf(-6. / 20.)).abs() <= 1e-6);
            }
        }
    }
}
