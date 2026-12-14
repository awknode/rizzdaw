//! Production insert creation, latency compensation and live plan changes.
mod common;

use common::*;
use rizz_core::{BuiltinKind, ParamValues};
use rizz_engine::{DspProcessorFactory, NoPlugins, RenderPlan, compile};
use std::sync::Arc;

fn crusher() -> Arc<rizz_core::DeviceSlot> {
    Arc::new(
        builtin(BuiltinKind::Crush).with_params(
            ParamValues::new()
                .with("bits", 14.)
                .with("rate_hz", 3000.)
                .with("jitter", 80.),
        ),
    )
}

fn fixture() -> Proj {
    let mut p = Proj::new();
    let wave: Vec<_> = (0..24000).map(|i| (i % 256) as f32 / 512.).collect();
    let media = p.add_media(vec![wave.clone(), wave]);
    p.add_track(track(vec![clip(media, 0, BEAT)]).with_devices(vec![crusher()]));
    p
}

#[test]
fn stereo_jitter_is_track_stable_across_reopen_and_partitions() {
    use rizz_persist::{Extensions, NoCodec, decode_json, to_json_bytes};
    let mut p = fixture();
    let (l, r) = render(plan(&p, 512), 512, 8192);
    assert_eq!(l, r);
    assert!(l.iter().any(|x| *x > 0.1));
    assert!(l.windows(2).filter(|w| w[0] == w[1]).count() > 6000);
    let json = to_json_bytes(&p.doc, &Extensions::default(), &NoCodec, false).unwrap();
    p.doc = (*decode_json(&json, &NoCodec).unwrap().document).clone();
    for block in [64, 256, 480, 512, 4096] {
        assert_eq!(render(plan(&p, block), block, 8192).0, l);
    }
    // Replacing the slot must not change the owner's random sequence.
    let owner = p.doc.tracks()[0].id();
    p.replace_track(p.track(owner).with_devices(vec![crusher()]));
    assert_eq!(render(plan(&p, 512), 512, 8192).0, l);
}

#[test]
fn crush_carries_only_with_same_owner() {
    use rizz_core::engine_api::EngineCommandSink;
    use rizz_engine::{OfflineRenderer, recompile};
    let mut p = fixture();
    let initial = p.doc.clone();
    let original = &initial.tracks()[0];
    let slot = original.devices()[0].clone();
    let moved =
        track(vec![(**original.clips().first().unwrap()).clone()]).with_devices(vec![slot.clone()]);
    let other = initial.clone().with_tracks(vec![Arc::new(moved)]);
    let master = (**initial.master()).clone().with_devices(vec![slot]);
    let bare = (**original).clone().with_devices(vec![]);
    let on_master = initial
        .clone()
        .with_tracks(vec![Arc::new(bare)])
        .with_master(Arc::new(master));
    let reference = render(plan(&p, 256), 256, 8192).0;
    for (same, target) in [(true, initial.clone()), (false, other), (false, on_master)] {
        let active = Arc::new(plan(&p, 256));
        let next = recompile(
            &target,
            &p.media,
            &DspProcessorFactory::new(),
            &NoPlugins,
            cfg(256),
            &active,
        )
        .unwrap();
        let mut live = OfflineRenderer::new(active, 256).unwrap();
        let (mut l, mut r) = (vec![0.; 8192], vec![0.; 8192]);
        assert_no_alloc(|| live.render_into(&mut l[..4096], &mut r[..4096]));
        live.handle_mut().submit_plan(Arc::new(next)).unwrap();
        assert_no_alloc(|| live.render_into(&mut l[4096..], &mut r[4096..]));
        assert!(!live.engine_mut().is_faulted());
        assert_eq!(l, r);
        assert_eq!(l[..4096], reference[..4096]);
        if same {
            assert_eq!(l, reference);
        } else {
            // Periodic source: a fresh owner at sample 4096 sees exactly
            // the same input as at frame zero, but with its own jitter.
            p.doc = target;
            let fresh = render(plan(&p, 256), 256, 4096).0;
            assert_ne!(fresh, reference[..4096]);
            assert_eq!(l[4096..], fresh);
            p.doc = initial.clone();
        }
    }
}

fn plan(p: &Proj, block: usize) -> RenderPlan {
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
    plan
}

#[test]
fn shaper_drives_audio_and_delays_bypass_in_every_mode() {
    for mode in [0., 1., 2.] {
        for enabled in [false, true] {
            let mut p = Proj::new();
            // One full beat at 120 BPM, 48 kHz; the render reads only its prefix.
            let mut input = vec![0.; 24_000];
            input[2000] = 0.25;
            let media = p.mono(input);
            let slot = builtin(BuiltinKind::Shaper)
                .with_enabled(enabled)
                .with_params(
                    ParamValues::new()
                        .with("curve", 1.)
                        .with("drive_db", 18.)
                        .with("oversample", mode),
                );
            let id = slot.id();
            let owner = p.add_track(
                hard_left(track(vec![clip(media, 0, BEAT)])).with_devices(vec![Arc::new(slot)]),
            );
            let run = |block| {
                let compiled = plan(&p, block);
                assert_eq!(compiled.device_available(id), Some(true));
                assert_eq!(compiled.device_latency(id), Some(120));
                assert_eq!(compiled.track_latency(owner), Some(120));
                let (l, r) = render(compiled, block, 8192);
                assert!(r.iter().all(|x| *x == 0.));
                l
            };
            let baseline = run(512);
            if enabled {
                assert!(baseline[2120] > 0.5);
            } else {
                assert_eq!(nonzero(&baseline), vec![2120]);
                assert_eq!(baseline[2120], 0.25);
            }
            for block in [64, 256, 480, 4096] {
                assert_eq!(run(block), baseline);
            }
        }
    }
}
