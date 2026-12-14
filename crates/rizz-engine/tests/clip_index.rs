//! T-180: same compiled clip semantics through scan and indexed playback.

mod common;

use std::sync::Arc;

use common::*;
use rizz_core::engine_api::{EngineCommandSink, TransportCmd};
use rizz_core::{Passthrough, Samples, TempoBpm, Ticks};
use rizz_engine::{ClipLookup, CompileIssueKind, Engine, RenderPlan};
use serde_json::json;

const BLOCKS: [usize; 5] = [64, 256, 480, 512, 4096];

fn indexed(p: &Proj, block: usize) -> RenderPlan {
    let plan = p.compile(block).with_clip_index();
    assert_eq!(
        plan.clip_lookup(p.doc.tracks()[0].id()),
        Some(ClipLookup::Indexed)
    );
    plan
}

type Stereo = (Vec<f32>, Vec<f32>);

fn exact(a: &Stereo, b: &Stereo) {
    for (left, right) in [(&a.0, &b.0), (&a.1, &b.1)] {
        assert_eq!(left.len(), right.len());
        for (i, (x, y)) in left.iter().zip(right).enumerate() {
            assert!(x.is_finite());
            assert_eq!(x.to_bits(), y.to_bits(), "frame {i}");
        }
    }
}

fn parity(p: &Proj, frames: usize) -> Stereo {
    let reference = render(p.compile(64), 64, frames);
    assert!(reference.0.iter().any(|s| s.abs() > 0.01));
    for block in BLOCKS {
        let scan = render(p.compile(block), block, frames);
        exact(&reference, &scan);
        for _ in 0..2 {
            exact(&scan, &render(indexed(p, block), block, frames));
        }
    }
    reference
}

fn next(seed: &mut u32, n: u32) -> i64 {
    *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
    i64::from((*seed >> 8) % n)
}

fn seeded() -> Proj {
    let mut p = Proj::new();
    let mut seed = 180;
    let m = p.add_media(vec![
        (0..8192)
            .map(|_| next(&mut seed, 1024) as f32 / 2048.)
            .collect(),
        (0..8192)
            .map(|_| next(&mut seed, 1024) as f32 / -2048.)
            .collect(),
    ]);
    let clips = (0..768)
        .map(|_| {
            clip(m, next(&mut seed, 3200), 1 + next(&mut seed, 100))
                .with_source_offset(Samples(next(&mut seed, 6000)))
                .unwrap()
        })
        .collect();
    p.add_track(track(clips));
    p
}

#[test]
fn seeded_stereo_same_bits_across_blocks_and_multiple_wraps() {
    assert!(alloc_guard::is_installed());
    let mut p = seeded();
    parity(&p, 84_000);
    p.set_loop(10, 12);
    let audio = parity(&p, 8500);
    assert_eq!(&audio.0[250..300], &audio.0[300..350]);
    assert_ne!(&audio.0[250..300], &[0.; 50]);
}

#[test]
fn random_live_seeks_and_plan_switch_both_directions_under_guard() {
    let p = seeded();
    let id = p.doc.tracks()[0].id();
    let reference = render(p.compile(512), 512, 85_000);
    let mut parts = Engine::create(cfg(4096)).unwrap();
    parts.engine.start_without_fade();
    let mut seed = 180;
    for enabled in [false, true, false] {
        let plan = if enabled {
            indexed(&p, 4096)
        } else {
            p.compile(4096)
        };
        if !enabled {
            assert_eq!(plan.clip_lookup(id), Some(ClipLookup::Scan));
        }
        parts.handle.submit_plan(Arc::new(plan)).unwrap();
        for i in 0..100 {
            let tick = next(&mut seed, 3200);
            let start = tick as usize * 25;
            let n = BLOCKS[i % 5];
            parts
                .handle
                .transport(TransportCmd::Seek(Ticks(tick)))
                .unwrap();
            let mut output = (vec![0.; n], vec![0.; n]);
            assert_no_alloc(|| {
                parts
                    .engine
                    .process_block(&mut [&mut output.0, &mut output.1], n)
            });
            exact(
                &output,
                &(
                    reference.0[start..start + n].to_vec(),
                    reference.1[start..start + n].to_vec(),
                ),
            );
        }
    }
}

#[test]
fn cross_leaf_crossfade_and_unavailable_middle_layer() {
    let mut p = Proj::new();
    let a = p.mono(dc(0.5, 1000));
    let b = p.mono(dc(0.25, 1000));
    let missing = p.mono(dc(-0.25, 1000));
    p.media.buffers.remove(&missing);
    let mut clips: Vec<_> = (0..15).map(|i| clip(a, i * 2, 1)).collect();
    for start in [32, 64] {
        let outgoing = clip(a, start, 16);
        let pair = json!({"org.rizzdaw.crossfade.v1":outgoing.id().to_string()});
        clips.push(outgoing);
        if start == 64 {
            clips.push(clip(missing, start + 4, 4));
        }
        clips.push(
            clip(b, start + 8, 16).with_passthrough(Passthrough::from_json(pair.to_string())),
        );
    }
    clips.extend((100..300).step_by(2).map(|i| clip(a, i, 1)));
    p.add_track(hard_left(track(clips)));
    assert!(
        indexed(&p, 64)
            .report()
            .warnings
            .iter()
            .any(|w| w.kind == CompileIssueKind::MediaUnavailable)
    );
    let (l, _) = parity(&p, 8000);
    assert_eq!(l[25], 0.);
    assert_eq!(l[1000], 0.5);
    assert!(approx(l[1100], 0.75 * CENTRE, 1e-6));
    assert_eq!(l[1800], 0.25);
}

#[test]
fn absolute_boundary_rounding_and_source_clamps() {
    let mut p = Proj::new();
    p.doc = p.doc.with_tempo(TempoBpm::new(124.0).unwrap());
    let m = p.mono(dc(0.5, 92_903));
    let short = p.mono(dc(0.25, 125));
    let mut clips: Vec<_> = (0..80).map(|i| clip(m, i * BAR, BAR)).collect();
    clips.push(clip(short, 0, 12).with_source_offset(Samples(25)).unwrap());
    p.add_track(hard_left(track(clips)));
    let plan = indexed(&p, 512);
    assert_eq!(
        plan.report()
            .warnings
            .iter()
            .filter(|w| w.kind == CompileIssueKind::SourceClamped)
            .count(),
        1
    );
    let (l, _) = render(plan, 512, 278_711);
    assert_eq!(&l[99..101], &[0.25, 0.5]);
    assert_eq!(&l[278_708..], &[0.5, 0., 0.5]);
    assert_eq!(l, render(p.compile(480), 480, 278_711).0);
}

#[test]
fn synth_and_fixed_audio_fallback_are_both_scheduled() {
    let mut p = Proj::new();
    let m = p.mono(dc(0.25, 96_000));
    let pattern = |start, voices| {
        let notes: Vec<_> = (0..voices)
            .map(|i| json!({"start":0,"duration":960,"key":48+i,"velocity":80}))
            .collect();
        let data = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
            "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":notes
        }}});
        clip(m, start, BAR).with_passthrough(Passthrough::from_json(data.to_string()))
    };
    let mut clips = vec![pattern(0, 1), pattern(100, 33)];
    clips.extend((4000..4100).map(|i| clip(m, i, 1)));
    p.add_track(hard_left(track(clips)));
    assert!(
        indexed(&p, 64)
            .report()
            .warnings
            .iter()
            .any(|w| w.kind == CompileIssueKind::SynthBudgetExceeded)
    );
    let (l, _) = parity(&p, 5000);
    assert!(l[..2500].iter().any(|v| *v < -0.01));
    assert!(l[2500..].iter().all(|v| *v == 0.25));
}

#[test]
fn dense_and_small_schedules_scan() {
    let mut p = Proj::new();
    let m = p.mono(dc(0.25, 1000));
    let small = p.add_track(track(vec![clip(m, 0, 1)]));
    let dense = p.add_track(track((0..128).map(|_| clip(m, 0, 10)).collect()));
    let plan = p.compile(256).with_clip_index();
    assert_eq!(plan.clip_lookup(small), Some(ClipLookup::Small));
    assert_eq!(plan.clip_lookup(dense), Some(ClipLookup::Dense));
    exact(&render(plan, 256, 512), &render(p.compile(256), 256, 512));
}
