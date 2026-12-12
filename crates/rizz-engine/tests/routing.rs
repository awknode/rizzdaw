//! R-P2-05: exercise the real callback under the allocation guard.
mod common;

use common::*;
use rizz_core::engine_api::{EngineCommandSink, TransportCmd};
use rizz_core::{BuiltinKind, Db, Track, TrackId};
use rizz_engine::mix::{Patch, Point, Role, validate_graph};
use rizz_engine::{MIX_VOLUME_SLOT, OfflineRenderer, compile};
use std::sync::Arc;

fn bus(role: Role) -> Track {
    Patch {
        role,
        ..Patch::default()
    }
    .apply(&track(vec![]))
    .unwrap()
}

fn source(p: &mut Proj, samples: Vec<f32>) -> Track {
    let media = p.mono(samples);
    hard_left(track(vec![clip(media, 0, BEAT)]))
}

fn edit(p: &mut Proj, id: TrackId, change: impl FnOnce(&mut Patch)) {
    let track = p.track(id);
    let mut patch = Patch::read(&track).unwrap();
    change(&mut patch);
    p.replace_track(patch.apply(&track).unwrap());
}

#[test]
fn centered_group_is_transparent_and_balance_only_attenuates_the_opposite_side() {
    let mut p = Proj::new();
    let media = p.add_media(vec![dc(0.5, 24000), dc(-0.25, 24000)]);
    let id = p.add_track(track(vec![clip(media, 0, BEAT)]));
    let direct = render(p.compile(64), 64, 128);
    assert!(approx(direct.0[0], 0.5 * CENTRE, 1e-6));
    assert!(approx(direct.1[0], -0.25 * CENTRE, 1e-6));

    let group = p.add_track(bus(Role::Group));
    edit(&mut p, id, |t| t.output = Some(group));
    assert_eq!(render(p.compile(64), 64, 128), direct);
    for (pan, left, right) in [(-0.5, 1., 0.5), (0.5, 0.5, 1.), (-1., 1., 0.), (1., 0., 1.)] {
        p.replace_track(p.track(group).with_pan(pan).unwrap());
        let (l, r) = render(p.compile(64), 64, 128);
        assert_eq!(l[0], direct.0[0] * left);
        assert_eq!(r[0], direct.1[0] * right);
    }
}

#[test]
fn group_replaces_direct_path_and_send_copies_post_fader() {
    let mut p = Proj::new();
    let dry = p.add_track(
        bus(Role::Group)
            .with_volume_db(Db::new(-12.).unwrap())
            .unwrap(),
    );
    let aux = p.add_track(bus(Role::Group));
    let t = source(&mut p, dc(0.4, 24000));
    let id = p.add_track(t);
    edit(&mut p, id, |a| {
        a.output = Some(dry);
        a.send = Some(aux);
        a.send_db = -6.;
    });
    let plan = p.compile(97);
    assert_eq!(plan.track_ids().collect::<Vec<_>>(), [id, dry, aux]);
    assert_eq!(plan.nodes()[1].deps, [0]);
    assert_eq!(plan.nodes()[2].deps, [0]);
    assert_eq!(plan.nodes()[3].deps, [1, 2]);
    let g = 10f32.powf(-6. / 20.);
    plan.track_mix_params(id).unwrap().set(MIX_VOLUME_SLOT, -6.);
    let (l, r) = render(plan, 512, 1500);
    assert!(approx(l[1499], 0.4 * g * (g * g + g), 1e-6));
    assert!(nonzero(&r).is_empty());
    p.replace_track(p.track(aux).with_solo(true));
    let (l, _) = render(p.compile(64), 64, 64);
    assert!(approx(l[0], 0.4 * g, 1e-6));
    p.replace_track(p.track(aux).with_mute(true));
    assert!(nonzero(&render(p.compile(64), 64, 64).0).is_empty());
    p.replace_track(p.track(id).with_solo(true));
    let (l, _) = render(p.compile(64), 64, 64);
    assert!(approx(l[0], 0.4 * g * g, 1e-6));
    p.replace_track(p.track(id).with_mute(true));
    assert!(nonzero(&render(p.compile(64), 64, 64).0).is_empty());
}

#[test]
fn audio_and_control_edges_share_one_cycle_check() {
    let mut p = Proj::new();
    let a = p.add_track(bus(Role::Group));
    let b = p.add_track(bus(Role::Echo));
    let c = p.add_track(bus(Role::Group));
    edit(&mut p, a, |t| t.send = Some(b));
    edit(&mut p, b, |t| t.output = Some(c));
    validate_graph(&p.doc).unwrap();
    edit(&mut p, a, |t| t.duck_from = Some(c));
    assert!(validate_graph(&p.doc).unwrap_err().contains("cycle"));
    assert!(
        compile(
            &p.doc,
            &p.media,
            &TestFactory::default(),
            &TestPlugins::default(),
            cfg(64)
        )
        .is_err()
    );
    edit(&mut p, a, |t| t.duck_from = None);
    edit(&mut p, c, |t| t.output = Some(a));
    assert!(validate_graph(&p.doc).is_err());
    edit(&mut p, c, |t| t.output = Some(c));
    assert!(validate_graph(&p.doc).is_err());
    edit(&mut p, c, |t| t.output = Some(b));
    assert!(validate_graph(&p.doc).is_err());
    edit(&mut p, c, |t| {
        t.output = Some(a);
        t.send = Some(a);
    });
    assert!(validate_graph(&p.doc).is_err());
}

#[test]
fn dangling_ids_warn_and_recover_at_unity() {
    let mut p = Proj::new();
    let t = source(&mut p, dc(0.25, 24000));
    let id = p.add_track(t);
    edit(&mut p, id, |t| {
        t.output = Some(TrackId::new());
        t.send = Some(TrackId::new());
        t.duck_from = Some(TrackId::new());
    });
    let plan = p.compile(64);
    assert_eq!(plan.report().warnings.len(), 3);
    assert!(plan.report().warnings[0].message.contains("Final Mix"));
    assert_eq!(render(plan, 64, 64).0, [0.25; 64]);
}

#[test]
fn solo_keeps_the_detector_live_without_leaking_its_audio() {
    let mut p = Proj::new();
    let target = source(&mut p, dc(0.4, 24000));
    let id = p.add_track(target.with_solo(true));
    let key = source(&mut p, dc(0.8, 24000));
    let key = p.add_track(key);
    edit(&mut p, id, |t| {
        t.duck_from = Some(key);
        t.duck_db = 12.;
    });
    let plan = p.compile(73);
    assert_eq!(plan.nodes()[1].deps, [0]);
    let (l, _) = render(plan, 97, 5000);
    assert!(l[0] <= 0.4 && l[0] > 0.39);
    assert!(approx(l[4999], 0.4 * 10f32.powf(-12. / 20.), 1e-4));
    p.replace_track(p.track(key).with_mute(true));
    assert_eq!(render(p.compile(73), 97, 5000).0, [0.4; 5000]);
}

#[test]
fn solo_detector_cannot_open_other_inputs_of_an_audible_group() {
    let mut p = Proj::new();
    let group = p.add_track(bus(Role::Group));
    let target = p.add_track(bus(Role::Group).with_solo(true));
    for (level, solo) in [(0.1, true), (0.3, false)] {
        let t = source(&mut p, dc(level, 24000));
        let id = p.add_track(t.with_solo(solo));
        edit(&mut p, id, |t| t.output = Some(group));
    }
    let baseline = render(p.compile(64), 64, 64);
    assert_eq!(baseline.0, [0.1; 64]);
    edit(&mut p, target, |t| t.duck_from = Some(group));
    assert_eq!(render(p.compile(64), 64, 64), baseline);

    // The same isolation must hold one hop upstream of a shared key bus.
    let key = p.add_track(bus(Role::Group));
    edit(&mut p, group, |t| t.output = Some(key));
    edit(&mut p, target, |t| t.duck_from = Some(key));
    assert_eq!(render(p.compile(64), 64, 64), baseline);

    // Explicitly soloing the group still requests both inputs.
    p.replace_track(p.track(group).with_solo(true));
    assert_eq!(render(p.compile(64), 64, 64).0, [0.4; 64]);
}

#[test]
fn clearing_return_solo_does_not_replay_a_pending_dry_impulse() {
    let mut p = Proj::new();
    let delay = builtin(BuiltinKind::GainPan);
    let factory = TestFactory::default().with(delay.id(), || Box::new(LatencyProc::new(37)));
    let group = p.add_track(bus(Role::Group).with_devices(vec![Arc::new(delay)]));
    let t = source(&mut p, impulse(24000));
    let id = p.add_track(t);
    edit(&mut p, id, |t| {
        t.send = Some(group);
        t.send_db = -12.;
    });
    let mut r = OfflineRenderer::new(Arc::new(p.compile_with(&factory, 64)), 64).unwrap();
    let (mut l, mut right) = ([0.; 512], [0.; 512]);
    assert_no_alloc(|| r.render_into(&mut l[..10], &mut right));
    for solo in [true, false] {
        p.replace_track(p.track(group).with_solo(solo));
        r.handle_mut()
            .submit_plan(Arc::new(p.compile_with(&factory, 64)))
            .unwrap();
        assert_no_alloc(|| r.render_into(&mut l, &mut right));
        if solo {
            assert_eq!(nonzero(&l), [27]);
            assert!(approx(l[27], 10f32.powf(-12. / 20.), 1e-6));
        } else {
            assert!(nonzero(&l).is_empty());
        }
        assert!(nonzero(&right).is_empty());
    }
}

#[test]
fn parallel_paths_align_before_group_devices_and_again_at_master() {
    let mut p = Proj::new();
    let a = builtin(BuiltinKind::GainPan);
    let b = builtin(BuiltinKind::GainPan);
    let f = TestFactory::default()
        .with(a.id(), || Box::new(LatencyProc::new(37)))
        .with(b.id(), || Box::new(LatencyProc::new(21)));
    let sum = p.add_track(bus(Role::Group).with_devices(vec![Arc::new(b)]));
    let slow = p.add_track(bus(Role::Group).with_devices(vec![Arc::new(a)]));
    edit(&mut p, slow, |t| t.output = Some(sum));
    let mut input = impulse(24000);
    input[0] = 0.25;
    let t = source(&mut p, input.clone());
    let fork = p.add_track(t);
    edit(&mut p, fork, |t| {
        t.output = Some(sum);
        t.send = Some(slow);
        t.send_db = 0.;
    });
    let t = source(&mut p, input);
    let direct = p.add_track(t);
    let plan = p.compile_with(&f, 13);
    assert_eq!(plan.track_compensation(fork), Some(37));
    assert_eq!(plan.track_compensation(direct), Some(58));
    let (l, _) = render(plan, 71, 200);
    assert_eq!(nonzero(&l), [58]);
    assert_eq!(l[58], 0.75);
}

#[test]
fn seek_discards_pending_compensation_audio() {
    let mut p = Proj::new();
    let delay = builtin(BuiltinKind::GainPan);
    let factory = TestFactory::default().with(delay.id(), || Box::new(LatencyProc::new(37)));
    let sum = p.add_track(bus(Role::Group));
    let slow = p.add_track(bus(Role::Group).with_devices(vec![Arc::new(delay)]));
    edit(&mut p, slow, |t| t.output = Some(sum));
    let t = source(&mut p, impulse(24000));
    let id = p.add_track(t);
    edit(&mut p, id, |t| t.send = Some(sum));
    let mut r = OfflineRenderer::new(Arc::new(p.compile_with(&factory, 13)), 97).unwrap();
    let (mut l, mut right) = ([0.; 100], [0.; 100]);
    assert_no_alloc(|| r.render_into(&mut l[..10], &mut right));
    r.start_at(500);
    assert_no_alloc(|| r.render_into(&mut l, &mut right));
    assert!(nonzero(&l).is_empty());
    r.start_at(0);
    assert_no_alloc(|| r.render_into(&mut l, &mut right));
    assert_eq!(nonzero(&l), [37]);
}

#[test]
fn automation_uses_absolute_samples_even_across_multiple_wraps() {
    let mut p = Proj::new();
    let t = source(&mut p, dc(0.5, 24000));
    let id = p.add_track(t);
    edit(&mut p, id, |t| {
        t.volume = vec![
            Point { tick: 1, value: 0. },
            Point {
                tick: 3,
                value: -20.,
            },
        ]
    });
    p.set_loop(1, 3); // 120 bpm at 48 kHz: samples [25,75).
    let (l, _) = render(p.compile(256), 256, 500);
    assert_eq!(l, render(p.compile(13), 97, 500).0);
    for start in (25..450).step_by(50) {
        assert_eq!(l[start], 0.5);
        assert!(approx(l[start + 25], 0.5 * 10f32.powf(-10. / 20.), 1e-6));
    }
}

#[test]
fn wet_history_survives_plan_swap_and_resets_on_seek_and_stop() {
    let mut p = Proj::new();
    let echo = p.add_track(bus(Role::Echo).with_solo(true));
    let t = source(&mut p, impulse(24000));
    let id = p.add_track(t);
    edit(&mut p, id, |t| {
        t.send = Some(echo);
        t.send_db = -6.;
    });
    let mut r = OfflineRenderer::new(Arc::new(p.compile(123)), 512).unwrap();
    let mut l = vec![0.; 13000];
    let mut right = vec![0.; l.len()];
    assert_no_alloc(|| r.render_into(&mut l[..1234], &mut right));
    p.doc = p
        .doc
        .clone()
        .with_tracks(p.doc.tracks().iter().rev().cloned().collect());
    r.handle_mut()
        .submit_plan(Arc::new(p.compile(123)))
        .unwrap();
    assert_no_alloc(|| r.render_into(&mut l[1234..], &mut right));
    assert_eq!(nonzero(&l), [12000]);
    assert!(approx(l[12000], 10f32.powf(-6. / 20.), 1e-6));
    r.start_at(100);
    assert_no_alloc(|| r.render_into(&mut l, &mut right));
    assert!(nonzero(&l).is_empty() && nonzero(&right).is_empty());
    r.start_at(0);
    assert_no_alloc(|| r.render_into(&mut l[..1234], &mut right));
    r.handle_mut().transport(TransportCmd::Stop).unwrap();
    assert_no_alloc(|| r.render_into(&mut l, &mut right));
    assert!(nonzero(&l).is_empty() && nonzero(&right).is_empty());
}
