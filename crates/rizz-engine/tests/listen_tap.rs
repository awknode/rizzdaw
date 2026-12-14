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
