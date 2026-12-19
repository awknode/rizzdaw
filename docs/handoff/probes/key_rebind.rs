//! LX-KEY-04: a new key source must never inherit another source's queued pulse.
mod common;
use common::*;
use rizz_core::{BuiltinKind, ParamValues, engine_api::EngineCommandSink};
use rizz_engine::{
    OfflineRenderer,
    mix::v2::{DeviceKey, Patch, Tap},
};
use std::sync::Arc;

fn silent(live: &mut OfflineRenderer, n: usize) {
    let (mut l, mut r) = ([0.; 128], [0.; 128]);
    assert_no_alloc(|| live.render_into(&mut l[..n], &mut r[..n]));
    assert!(l.iter().chain(&r).all(|&v| v == 0.));
    assert!(!live.engine_mut().is_faulted());
}

#[test]
fn removing_a_muted_key_drops_queued_pulses_and_restoring_it_realigns() {
    for block in [32, 127, 256] {
        for tap in [Tap::PreFader, Tap::PostFader] {
            let mut p = Proj::new();
            let mut right = dc(0., 24000);
            right[0] = 0.5;
            right[42] = 0.875;
            right[225] = 0.25;
            let media = p.add_media(vec![dc(0., 24000), right]);
            let original = track(vec![clip(media, 0, BEAT)]).with_mute(true);
            let source = original.id();
            let other = track(vec![]).with_mute(true);
            let delay = builtin(BuiltinKind::GainPan);
            let detector =
                builtin(BuiltinKind::Compressor).with_params(ParamValues::new().with("key", 1.));
            let id = detector.id();
            let factory = TestFactory::default()
                .with(delay.id(), || Box::new(LatencyProc::new(64)))
                .with(id, || {
                    rizz_dsp::create_builtin(BuiltinKind::Compressor).unwrap()
                });
            let target = track(vec![]).with_devices(vec![delay.into(), detector.into()]);
            let plan = |p: &mut Proj, key: &rizz_core::Track| {
                let patch = Patch {
                    device_keys: vec![DeviceKey {
                        device: id,
                        source: key.id(),
                        tap,
                    }],
                    ..Default::default()
                };
                p.doc = p.doc.clone().with_tracks(vec![
                    Arc::new(key.clone()),
                    Arc::new(patch.apply(&target).unwrap()),
                ]);
                Arc::new(p.compile_with(&factory, block))
            };
            let expected = |v| if tap == Tap::PreFader { v } else { 0. };
            let first = plan(&mut p, &original);
            let mut live = OfflineRenderer::new(first.clone(), block).unwrap();
            silent(&mut live, 64);
            silent(&mut live, 1);
            assert_eq!(first.device_key_peak(id), Some((source, expected(0.5))));
            // At 65 the old pulse from 42 is in flight, due at 106.
            let rebound = plan(&mut p, &other);
            live.handle_mut().submit_plan(rebound.clone()).unwrap();
            silent(&mut live, 41);
            assert_eq!(rebound.device_key_peak(id), Some((other.id(), 0.)));
            silent(&mut live, 1);
            assert_eq!(rebound.device_key_peak(id), Some((other.id(), 0.)));
            silent(&mut live, 93);
            let restored = plan(&mut p, &original);
            live.handle_mut().submit_plan(restored.clone()).unwrap();
            silent(&mut live, 89);
            assert_eq!(restored.device_key_peak(id), Some((source, 0.)));
            silent(&mut live, 1);
            assert_eq!(restored.device_key_peak(id), Some((source, expected(0.25))));
        }
    }
}
