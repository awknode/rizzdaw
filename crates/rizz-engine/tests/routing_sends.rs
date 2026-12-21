//! B1: delayed parallel copies and pre-fader isolation on the real callback.
mod common;
use common::*;
use rizz_core::BuiltinKind;
use rizz_core::engine_api::EngineCommandSink;
use rizz_engine::OfflineRenderer;
use rizz_engine::mix::v2::{Patch, Role, Send, Tap};
use std::sync::Arc;

#[test]
fn changing_solo_never_reveals_hidden_dry_audio() {
    for delayed in [false, true] {
        let mut p = Proj::new();
        let device = builtin(BuiltinKind::GainPan);
        let factory = TestFactory::default().with(device.id(), || Box::new(LatencyProc::new(64)));
        let mut silent = track(vec![]);
        if delayed {
            silent = silent.with_devices(vec![Arc::new(device)]);
        }
        let b = p.add_track(silent);
        let a = p.add_track(
            Patch {
                role: Role::Return,
                ..Default::default()
            }
            .apply(&track(vec![]).with_solo(true))
            .unwrap(),
        );
        let media = p.mono(dc(0.25, 24000));
        p.add_track(
            Patch {
                sends: vec![Send {
                    target: a,
                    db: 0.,
                    tap: Tap::PreFader,
                }],
                ..Default::default()
            }
            .apply(&hard_left(track(vec![clip(media, 0, BEAT)])))
            .unwrap(),
        );
        let mut r = OfflineRenderer::new(Arc::new(p.compile_with(&factory, 97)), 97).unwrap();
        let (mut l, mut right) = ([0.; 512], [0.; 512]);
        assert_no_alloc(|| r.render_into(&mut l, &mut right));
        assert_eq!((l[511], right[511]), (0.25, 0.25));
        p.replace_track(p.track(a).with_solo(false));
        p.replace_track(p.track(b).with_solo(true));
        r.handle_mut()
            .submit_plan(Arc::new(p.compile_with(&factory, 97)))
            .unwrap();
        assert_no_alloc(|| r.render_into(&mut l, &mut right));
        // Only the stereo return's pending compensation may reach master.
        let pending = if delayed { 64 } else { 0 };
        assert!(right[..pending].iter().all(|&s| s == 0.25));
        assert!(right[pending..].iter().all(|&s| s == 0.));
        assert_eq!(l, right);
    }
}

#[test]
fn eight_sends_align_at_master_under_allocation_guard() {
    let mut p = Proj::new();
    let device = Arc::new(builtin(BuiltinKind::GainPan));
    let factory = TestFactory::default().with(device.id(), || Box::new(LatencyProc::new(64)));
    let mut patch = Patch::default();
    for index in 0..8 {
        let mut bus = track(vec![]);
        if index == 0 {
            bus = bus.with_devices(vec![device.clone()]);
        }
        let target = p.add_track(
            Patch {
                role: Role::Return,
                ..Default::default()
            }
            .apply(&bus)
            .unwrap(),
        );
        patch.sends.push(Send {
            target,
            db: 0.,
            tap: if index < 2 {
                Tap::PreFader
            } else {
                Tap::PostFader
            },
        });
    }
    let mut x = vec![0.; 24000];
    x[0] = 0.0625;
    x[4095] = -0.03125;
    let media = p.mono(x);
    p.add_track(
        patch
            .apply(&hard_left(track(vec![clip(media, 0, BEAT)])))
            .unwrap(),
    );
    // Two stereo pre copies, six hard-left post copies and hard-left dry.
    let mut left = vec![0.; 4201];
    let mut right = left.clone();
    left[64] = 0.5625;
    right[64] = 0.125;
    left[4159] = -0.28125;
    right[4159] = -0.0625;
    let expected = (left, right);
    for block in [1, 64, 97, 256, 480, 512, 4096] {
        // common::render guards every process_block call.
        assert_eq!(
            render(p.compile_with(&factory, block), block, 4201),
            expected,
            "block {block}"
        );
    }
}

#[test]
fn solo_return_preserves_pending_pre_send_across_swap_without_dry_leak() {
    let mut p = Proj::new();
    let bus = Patch {
        role: Role::Return,
        ..Default::default()
    };
    let target = p.add_track(bus.apply(&track(vec![]).with_solo(true)).unwrap());
    let device = builtin(BuiltinKind::GainPan);
    let factory = TestFactory::default().with(device.id(), || Box::new(LatencyProc::new(64)));
    let mut patch = Patch {
        sends: vec![Send {
            target,
            db: 0.,
            tap: Tap::PostFader,
        }],
        ..Default::default()
    };
    p.add_track(
        patch
            .apply(&track(vec![]).with_devices(vec![Arc::new(device)]))
            .unwrap(),
    );
    patch.sends[0].tap = Tap::PreFader;
    let media = p.mono(impulse(24000));
    p.add_track(
        patch
            .apply(&hard_left(track(vec![clip(media, 0, BEAT)])))
            .unwrap(),
    );
    let plan = || Arc::new(p.compile_with(&factory, 97));
    let mut r = OfflineRenderer::new(plan(), 97).unwrap();
    let (mut l, mut right) = ([0.; 150], [0.; 150]);
    assert_no_alloc(|| r.render_into(&mut l[..31], &mut right[..31]));
    r.handle_mut().submit_plan(plan()).unwrap();
    assert_no_alloc(|| r.render_into(&mut l[31..], &mut right[31..]));
    assert_eq!(nonzero(&l), [64]);
    assert_eq!(l, right);
    assert_eq!(l[64], 1.);
}
