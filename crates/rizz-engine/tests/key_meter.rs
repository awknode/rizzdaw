//! The meter observes the aligned stereo detector, not the source fader.
mod common;
use common::*;
use rizz_core::{BuiltinKind, ParamValues};
use rizz_engine::OfflineRenderer;
use rizz_engine::mix::v2::{DeviceKey, Patch, Tap};
use std::sync::Arc;

#[test]
fn key_meter_waits_for_alignment_and_does_not_bleed() {
    for tap in [Tap::PreFader, Tap::PostFader] {
        for block in [64, 256, 480, 512, 4096] {
            let mut p = Proj::new();
            let mut right = dc(0., 24000);
            right[17] = -0.5;
            let sample = p.add_media(vec![dc(0., 24000), right]);
            let source = p.add_track(track(vec![clip(sample, 0, BEAT)]).with_mute(true));
            let delay = builtin(BuiltinKind::GainPan);
            let detector =
                builtin(BuiltinKind::Compressor).with_params(ParamValues::new().with("key", 1.));
            let (delay_id, id) = (delay.id(), detector.id());
            let factory = TestFactory::default()
                .with(delay_id, || Box::new(LatencyProc::new(64)))
                .with(id, || {
                    rizz_dsp::create_builtin(BuiltinKind::Compressor).unwrap()
                });
            let patch = Patch {
                device_keys: vec![DeviceKey {
                    device: id,
                    source,
                    tap,
                }],
                ..Default::default()
            };
            let target = track(vec![]).with_devices(vec![delay.into(), detector.into()]);
            p.add_track(patch.apply(&target).unwrap());
            let plan = Arc::new(p.compile_with(&factory, block));
            assert_eq!(plan.device_key_peak(delay_id), None);
            let mut live = OfflineRenderer::new(plan.clone(), block).unwrap();
            let (mut l, mut r) = ([0.; 82], [0.; 82]);
            // The right-only pulse starts at 17. The detector must wait for
            // the 64-frame latency on the main signal before it sees it.
            assert_no_alloc(|| live.render_into(&mut l[..81], &mut r[..81]));
            assert_eq!(plan.device_key_peak(id), Some((source, 0.)));
            assert_no_alloc(|| live.render_into(&mut l[81..], &mut r[81..]));
            let expected = if tap == Tap::PreFader { 0.5 } else { 0. };
            assert_eq!(plan.device_key_peak(id), Some((source, expected)));
            assert!(l.iter().chain(&r).all(|&x| x == 0.));
        }
    }
}
