//! Mix Map filter through the real render graph, under the allocation guard.
mod common;

use common::*;
use rizz_core::engine_api::EngineCommandSink;
use rizz_core::{BuiltinKind, TrackId};
use rizz_engine::OfflineRenderer;
use rizz_engine::mix::{Patch, Point};
use std::sync::Arc;

fn curve(knots: &[(i64, f32)]) -> Patch {
    Patch {
        cutoff: knots
            .iter()
            .map(|&(tick, value)| Point { tick, value })
            .collect(),
        ..Patch::default()
    }
}

fn tone(hz: f64) -> Vec<f32> {
    (0..24000)
        .map(|n| (std::f64::consts::TAU * hz * n as f64 / f64::from(SR)).sin() as f32)
        .collect()
}

fn fixture(samples: Vec<f32>, patch: Patch) -> (Proj, TrackId) {
    let mut p = Proj::new();
    let media = p.mono(samples);
    let input = hard_left(track(vec![clip(media, 0, BEAT)]));
    let id = p.add_track(patch.apply(&input).unwrap());
    (p, id)
}

// Relative to a full-scale sine; use windows of whole cycles.
fn level(samples: &[f32]) -> f32 {
    let power = samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32;
    10. * (2. * power).log10()
}

#[test]
fn cutoff_alone_is_a_two_pole_low_pass_and_clear_is_bit_exact() {
    for hz in [100., 1000., 10000.] {
        let raw = tone(hz);
        let (mut p, id) = fixture(raw.clone(), curve(&[(100, 1000.)]));
        let plan = p.compile(512);
        assert_eq!(plan.track_latency(id), Some(0));
        let (left, right) = render(plan, 512, raw.len());
        assert!(nonzero(&right).is_empty());
        let db = level(&left[12000..]);
        match hz {
            100. => assert!(db.abs() < 0.1),
            1000. => assert!(approx(db, -3.01, 0.1)),
            _ => assert!(db < -35.),
        }
        p.replace_track(Patch::default().apply(&p.track(id)).unwrap());
        assert_eq!(render(p.compile(512), 512, raw.len()).0, raw);
    }
}

#[test]
fn sweep_crosses_geometric_midpoint_and_follows_delayed_audio() {
    let (mut p, id) = fixture(tone(1000.), curve(&[(0, 100.), (BEAT, 10000.)]));
    let (audio, _) = render(p.compile(64), 64, 24000);
    assert!(level(&audio[1200..2400]) < -30.);
    assert!(approx(level(&audio[11760..12240]), -3.01, 0.15));
    assert!(level(&audio[21600..22800]).abs() < 0.1);
    for block in [512, 4096] {
        assert_eq!(audio, render(p.compile(block), block, audio.len()).0);
    }

    let device = builtin(BuiltinKind::GainPan);
    let factory = TestFactory::default().with(device.id(), || Box::new(LatencyProc::new(137)));
    p.replace_track(p.track(id).with_devices(vec![Arc::new(device)]));
    let delayed = render(p.compile_with(&factory, 31), 97, audio.len() + 137).0;
    assert!(nonzero(&delayed[..137]).is_empty());
    assert_eq!(&delayed[137..], audio);
}

#[test]
fn loop_slew_and_stereo_state_survive_swap_and_reset_on_seek() {
    let mut p = Proj::new();
    let media = p.add_media(vec![tone(100.), tone(10000.)]);
    let sweep = curve(&[(0, 20.), (96, 20000.)]);
    p.add_track(sweep.apply(&track(vec![clip(media, 0, BEAT)])).unwrap());
    p.set_loop(0, 96); // wraps every 2400 samples
    let reference = render(p.compile(4096), 4096, 8000);
    assert!(reference.0.iter().chain(&reference.1).all(|x| x.abs() < 2.));
    // The high tone is still audible immediately after the wrap, then closes.
    assert!(level(&reference.1[2400..2448]) > -6.);
    assert!(level(&reference.1[3408..3504]) < -25.);

    let mut r = OfflineRenderer::new(Arc::new(p.compile(64)), 64).unwrap();
    let (mut left, mut right) = ([0.; 8000], [0.; 8000]);
    let split = 2573; // in the middle of the slew
    assert_no_alloc(|| r.render_into(&mut left[..split], &mut right[..split]));
    r.handle_mut().submit_plan(Arc::new(p.compile(64))).unwrap();
    assert_no_alloc(|| r.render_into(&mut left[split..], &mut right[split..]));
    assert_eq!(left[..], reference.0);
    assert_eq!(right[..], reference.1);
    r.start_at(0);
    assert_no_alloc(|| r.render_into(&mut left, &mut right));
    assert_eq!(left[..], reference.0);
    assert_eq!(right[..], reference.1);
}
