//! Production insert creation, latency compensation and live plan changes.
mod common;

use common::*;
use rizz_core::{BuiltinKind, ParamValues};
use rizz_engine::{DspProcessorFactory, NoPlugins, RenderPlan, compile};
use std::sync::Arc;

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
