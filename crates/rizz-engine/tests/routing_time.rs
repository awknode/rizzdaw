//! R-ENG-04/05: transport and mix automation on delayed paths.
mod common;

use common::*;
use rizz_core::engine_api::{EngineCommandSink, TransportCmd};
use rizz_core::{BuiltinKind, Track};
use rizz_engine::OfflineRenderer;
use rizz_engine::mix::{Patch, Point, Role};
use std::sync::Arc;

fn source(p: &mut Proj, samples: Vec<f32>) -> Track {
    let media = p.mono(samples);
    hard_left(track(vec![clip(media, 0, BEAT)]))
}

fn falling() -> Vec<Point> {
    vec![
        Point { tick: 0, value: 0. },
        Point {
            tick: 1,
            value: -20.,
        },
    ]
}

#[test]
fn impulse_uses_its_own_gain_after_device_latency() {
    let mut p = Proj::new();
    let device = builtin(BuiltinKind::GainPan);
    let factory = TestFactory::default().with(device.id(), || Box::new(LatencyProc::new(37)));
    let input = source(&mut p, impulse(24000)).with_devices(vec![Arc::new(device)]);
    let patch = Patch {
        volume: falling(),
        ..Patch::default()
    };
    p.add_track(patch.apply(&input).unwrap());
    let (l, _) = render(p.compile_with(&factory, 64), 64, 128);
    assert_eq!(nonzero(&l), [37]);
    assert_eq!(l[37], 1.);
}

#[test]
fn group_lane_follows_actual_wraps_in_flight_across_swap_and_seek() {
    let mut p = Proj::new();
    let a = builtin(BuiltinKind::GainPan);
    let b = builtin(BuiltinKind::GainPan);
    let factory = TestFactory::default()
        .with(a.id(), || Box::new(LatencyProc::new(37)))
        .with(b.id(), || Box::new(LatencyProc::new(21)));
    let group = Patch {
        role: Role::Group,
        volume: falling(),
        ..Patch::default()
    };
    let bus = hard_left(track(vec![])).with_devices(vec![Arc::new(b)]);
    let sum = p.add_track(group.apply(&bus).unwrap());
    let input = source(&mut p, dc(0.5, 24000)).with_devices(vec![Arc::new(a)]);
    let patch = Patch {
        output: Some(sum),
        ..Patch::default()
    };
    p.add_track(patch.apply(&input).unwrap());
    p.set_loop(0, 1); // [0,25), shorter than the 58-frame departure time.
    let mut r = OfflineRenderer::new(Arc::new(p.compile_with(&factory, 13)), 97).unwrap();
    let (mut l, mut right) = ([0.; 250], [0.; 250]);
    assert_no_alloc(|| r.render_into(&mut l[..83], &mut right));
    r.handle_mut()
        .submit_plan(Arc::new(p.compile_with(&factory, 13)))
        .unwrap();
    assert_no_alloc(|| r.render_into(&mut l[83..], &mut right));
    assert!(nonzero(&l[..58]).is_empty());
    let check = |samples: &[f32], start: usize| {
        for (i, &value) in samples.iter().enumerate() {
            let phase = ((start + i) % 25) as f32 / 25.;
            assert!(approx(value, 0.5 * 10f32.powf(-phase), 1e-6), "{i}");
        }
    };
    check(&l[58..], 0);
    r.start_at(17);
    assert_no_alloc(|| r.render_into(&mut l, &mut right));
    check(&l[58..], 17);
    let (whole, _) = render(p.compile_with(&factory, 256), 256, 250);
    check(&whole[58..], 0);
}

#[test]
fn detector_alignment_delays_pan_but_final_master_compensation_does_not() {
    let mut p = Proj::new();
    let a = builtin(BuiltinKind::GainPan);
    let b = builtin(BuiltinKind::GainPan);
    let factory = TestFactory::default()
        .with(a.id(), || Box::new(LatencyProc::new(37)))
        .with(b.id(), || Box::new(LatencyProc::new(11)));
    let key = p.add_track(track(vec![]).with_devices(vec![Arc::new(a)]));
    let lane = Patch {
        duck_from: Some(key),
        pan: vec![Point { tick: 0, value: 0. }, Point { tick: 1, value: 1. }],
        ..Patch::default()
    };
    let input = source(&mut p, dc(0.5, 24000));
    p.add_track(lane.apply(&input).unwrap());
    // Another route has its own 11-frame tap, then 26 frames to master.
    let input = source(&mut p, dc(0.25, 24000)).with_devices(vec![Arc::new(b)]);
    let direct = Patch {
        duck_from: None,
        ..lane
    };
    p.add_track(direct.apply(&input).unwrap());
    let (l, _) = render(p.compile_with(&factory, 7), 97, 120);
    assert_eq!(nonzero(&l), (37..62).collect::<Vec<_>>());
    for (i, &value) in l[37..62].iter().enumerate() {
        assert!(approx(value, 0.75 * (1. - i as f32 / 25.), 1e-6));
    }
}

#[test]
fn stop_fades_stored_echo_once_at_the_output() {
    let mut p = Proj::new();
    let wet = Patch {
        role: Role::Echo,
        // The musical repeat at frame 12000 must use the return's current
        // gain, not the level at the original attack.
        volume: vec![
            Point {
                tick: 0,
                value: -20.,
            },
            Point {
                tick: 480,
                value: 0.,
            },
        ],
        ..Patch::default()
    };
    let echo = p.add_track(
        wet.apply(&hard_left(track(vec![])))
            .unwrap()
            .with_solo(true),
    );
    let input = source(&mut p, dc(0.5, 24000));
    let send = Patch {
        send: Some(echo),
        send_db: 0.,
        ..Patch::default()
    };
    p.add_track(send.apply(&input).unwrap());
    for block in [13, 512] {
        let mut r = OfflineRenderer::new(Arc::new(p.compile(block)), 512).unwrap();
        let (mut l, mut right) = ([0.; 512], [0.; 512]);
        for _ in 0..25 {
            assert_no_alloc(|| r.render_into(&mut l, &mut right));
        }
        assert_eq!(l[511], 0.5);
        r.handle_mut().transport(TransportCmd::Stop).unwrap();
        assert_no_alloc(|| r.render_into(&mut l, &mut right));
        for (i, &value) in l[..240].iter().enumerate() {
            assert!(approx(value, 0.5 * (239 - i) as f32 / 240., 1e-6), "{i}");
        }
        assert!(nonzero(&l[239..]).is_empty());
        assert_no_alloc(|| r.render_into(&mut l, &mut right));
        assert!(nonzero(&l).is_empty());
    }
}
