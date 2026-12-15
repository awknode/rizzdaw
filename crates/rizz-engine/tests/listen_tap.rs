//! Simultaneous post-fader track and master capture from one plan.
mod common;

use common::*;
use rizz_core::{Db, TrackId};
use rizz_engine::OfflineRenderer;
use rizz_engine::mix::v2::{Duck, Patch};
use std::sync::Arc;

#[test]
fn live_key_pan_and_fader_survive_capture_at_every_partition() {
    let mut p = Proj::new();
    let kick = p.mono(dc(1., 24000));
    let source = p.add_track(track(vec![clip(kick, 0, BEAT)]).with_pan(1.).unwrap());
    let pad = p.mono(dc(0.4, 24000));
    let patch = Patch {
        duck_from: Some(source),
        duck: Duck {
            amount_db: 12.,
            attack_ms: 3.,
            ..Default::default()
        },
        ..Default::default()
    };
    let bass = hard_left(track(vec![clip(pad, 0, BEAT)]))
        .with_volume_db(Db::new(-6.).unwrap())
        .unwrap();
    let id = p.add_track(patch.apply(&bass).unwrap());
    let frames = 12007;
    let reference = render(p.compile(64), 64, frames);
    for block in [64, 256, 480, 512, 4096] {
        // Force a split inside a caller block as well as a short final block.
        let mut driver = OfflineRenderer::new(Arc::new(p.compile(64)), block).unwrap();
        let mut l = vec![0.; frames];
        let mut r = vec![0.; frames];
        let mut post = vec![[f32::NAN; 2]; frames];
        assert_no_alloc(|| {
            driver
                .render_with_track_into(id, &mut l, &mut r, &mut post)
                .unwrap()
        });
        assert_eq!(l, reference.0);
        assert_eq!(r, reference.1);
        assert!(r.iter().all(|&x| x == 1.));
        assert!(post.iter().zip(l).all(|(&a, b)| a == [b, 0.]));
        assert!((post[12000][0] - 0.4 * 10_f32.powf(-18. / 20.)).abs() < 1e-6);
    }
}

#[test]
fn post_fader_alignment_includes_the_parent_and_master_but_not_the_tracks_own_delay() {
    use rizz_core::{BuiltinKind, MasterBus};
    use rizz_engine::mix::v2::Role;
    let mut p = Proj::new();
    let mut factory = TestFactory::default();
    let mut add_delay = |n| {
        let slot = builtin(BuiltinKind::GainPan);
        let id = slot.id();
        factory = std::mem::take(&mut factory).with(id, move || Box::new(LatencyProc::new(n)));
        vec![Arc::new(slot)]
    };
    let bus = Patch {
        role: Role::Group,
        ..Default::default()
    }
    .apply(&track(vec![]).with_devices(add_delay(73)))
    .unwrap();
    let output = Some(p.add_track(bus));
    let media = p.mono(impulse(24000));
    let instrument = track(vec![clip(media, 0, BEAT)]).with_devices(add_delay(41));
    let id = p.add_track(
        Patch {
            output,
            ..Default::default()
        }
        .apply(&instrument)
        .unwrap(),
    );
    p.doc = p
        .doc
        .with_master(Arc::new(MasterBus::new().with_devices(add_delay(191))));
    let plan = p.compile_with(&factory, 64);
    assert_eq!(plan.output_latency(), 305);
    assert_eq!(plan.post_fader_delay(id), Some(264));
    assert_eq!(plan.post_fader_delay(TrackId::new()), None);
    let mut player = OfflineRenderer::new(Arc::new(plan), 480).unwrap();
    let mut post = [[0.; 2]; 515];
    let mut master = [0.; 515];
    assert_no_alloc(|| {
        player
            .render_with_track_into(id, &mut master, &mut [0.; 515], &mut post)
            .unwrap()
    });
    assert_eq!(post.iter().position(|p| p[0] != 0.), Some(41));
    assert_eq!(nonzero(&master), vec![305]);
}

#[test]
fn reject_missing_track_instead_of_substituting_the_master() {
    let mut p = Proj::new();
    let media = p.mono(dc(0.25, 24000));
    p.add_track(track(vec![clip(media, 0, BEAT)]));
    let mut driver = OfflineRenderer::new(Arc::new(p.compile(64)), 64).unwrap();
    assert!(
        driver
            .render_with_track_into(
                TrackId::new(),
                &mut [0.; 8],
                &mut [0.; 8],
                &mut [[0.; 2]; 8]
            )
            .is_err()
    );
}
