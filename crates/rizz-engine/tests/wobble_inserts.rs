//! Production factories and guarded rendering for X1 and X4.
mod common;
use common::*;
use rizz_core::{BuiltinKind, DeviceId, ParamValues};
use rizz_engine::{DspProcessorFactory, NoPlugins, compile};
use std::sync::Arc;

fn run(p: &Proj, id: DeviceId, block: usize, frames: usize) -> Vec<f32> {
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
    assert_eq!(plan.device_available(id), Some(true));
    assert_eq!(plan.device_latency(id), Some(0));
    let (l, r) = render(plan, block, frames);
    assert!(r.iter().all(|x| *x == 0.));
    l
}

#[test]
fn squash_mid_solo_matches_upward_and_downward_curves() {
    // At 600 Hz, -40 dBFS is lifted 8 dB; -6 dBFS is reduced 13.5 dB.
    for (level, expected) in [(-40., -32.), (-6., -19.5)] {
        let mut p = Proj::new();
        let media = p.mono(
            (0..48000)
                .map(|i| 10_f32.powf(level / 20.) * (std::f32::consts::TAU * i as f32 / 80.).sin())
                .collect(),
        );
        let slot = builtin(BuiltinKind::Squash)
            .with_params(ParamValues::new().with("depth", 100.).with("mid_solo", 1.));
        let id = slot.id();
        p.add_track(hard_left(track(vec![clip(media, 0, BAR)])).with_devices(vec![Arc::new(slot)]));
        let baseline = run(&p, id, 512, 48000);
        let power = baseline[36000..].iter().map(|x| x * x).sum::<f32>() / 12000.;
        let measured = 10. * (2. * power).log10();
        assert!((measured - expected).abs() <= 0.5, "{measured}");
        for size in [64, 256, 480, 4096] {
            assert_eq!(run(&p, id, size, 48000), baseline);
        }
    }
}
