use super::{Engine, EngineConfig, EngineParts, Ticks, TransportCmd};
use crate::{DspProcessorFactory, MediaBuffer, MediaProvider, NoPlugins, alloc_guard, compile};
use rizz_core::document::Blake3Hex;
use rizz_core::engine_api::EngineCommandSink;
use rizz_core::{
    Clip, ClipId, Document, MediaId, MediaRef, ProjectId, ProjectMeta, Rgb, Track, TrackId,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

// A hard-left ramp encodes the source sample in the actual audio, even on
// a plain clip plan that has no internal automation clock.
struct Ramp {
    samples: [f32; 256],
    fault_on_second_read: bool,
    read: AtomicBool,
}

impl MediaBuffer for Ramp {
    fn channel_count(&self) -> usize {
        1
    }

    fn frames(&self) -> usize {
        self.samples.len()
    }

    fn channel(&self, _: usize) -> &[f32] {
        assert!(
            !(self.fault_on_second_read && self.read.swap(true, Ordering::Relaxed)),
            "injected second-chunk render fault"
        );
        &self.samples
    }
}

impl MediaProvider for Arc<Ramp> {
    fn decoded(&self, _: &MediaRef, _: u32) -> Option<Arc<dyn MediaBuffer>> {
        Some(self.clone())
    }
}

fn fixture(fault_on_second_read: bool) -> EngineParts {
    assert!(alloc_guard::is_installed());
    let media = Arc::new(Ramp {
        samples: std::array::from_fn(|k| k as f32 / 256.0),
        fault_on_second_read,
        read: AtomicBool::new(false),
    });
    let id = MediaId::new();
    let source = MediaRef::new(
        id,
        "ramp.wav",
        Blake3Hex::new("42".repeat(32)).unwrap(),
        1,
        48_000,
        256,
    )
    .unwrap();
    let clip = Clip::new(ClipId::new(), id, Ticks(0), Ticks(10)).unwrap();
    let track = Track::new(TrackId::new(), "ramp", Rgb::new(1, 2, 3))
        .with_pan(-1.0)
        .unwrap()
        .with_clip(Arc::new(clip));
    let doc = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "positions",
        "2026-12-19T00:00:00Z",
        "1",
    ))
    .with_media(Arc::new(source))
    .with_track(Arc::new(track));
    let cfg = EngineConfig::new(48_000, 17);
    let plan = compile(&doc, &media, &DspProcessorFactory, &NoPlugins, cfg).unwrap();
    let mut parts = Engine::create(cfg).unwrap();
    parts.handle.submit_plan(Arc::new(plan)).unwrap();
    parts
}

#[test]
fn queued_seek_and_two_wraps_match_audio_across_chunks() {
    let mut p = fixture(false);
    p.engine.start_without_fade();
    // 25 samples/tick. Start at 75 in [50, 100); neither wrap is on
    // a 17-frame chunk boundary.
    p.handle.transport(TransportCmd::Seek(Ticks(3))).unwrap();
    p.handle
        .transport(TransportCmd::SetLoop(Some((Ticks(2), Ticks(4))), true))
        .unwrap();
    let (mut left, mut right, mut positions) = ([0.; 86], [0.; 86], [-9; 86]);
    alloc_guard::assert_no_alloc(|| {
        p.engine
            .process_block_with_positions(&mut [&mut left, &mut right], 86, &mut positions);
    });
    for (i, expected) in (75..100).chain(50..100).chain(50..61).enumerate() {
        assert_eq!(positions[i], expected, "frame {i}");
        assert_eq!(left[i], expected as f32 / 256.0, "frame {i}");
    }
    assert_eq!(p.engine.position_samples(), 61);
}

#[test]
fn stop_during_start_fade_reports_the_last_fade_sample_then_clears() {
    let mut p = fixture(false);
    let (mut out, mut positions) = ([1.; 40], [77; 40]);
    p.handle.transport(TransportCmd::Play).unwrap();
    alloc_guard::assert_no_alloc(|| {
        p.engine
            .process_block_with_positions(&mut [&mut out], 32, &mut positions);
    });
    assert!(positions[..32].iter().copied().eq(0..32));
    assert_eq!(positions[32..], [-1; 8]);

    p.handle.transport(TransportCmd::Stop).unwrap();
    alloc_guard::assert_no_alloc(|| {
        p.engine
            .process_block_with_positions(&mut [&mut out], 40, &mut positions);
    });
    assert!(positions[..32].iter().copied().eq(32..64));
    assert_eq!(positions[32..], [-1; 8]);
    assert!(out[30] > 0.0);
    assert_eq!(out[31..], [0.; 9]);
    assert_eq!(p.engine.position_samples(), 0);
    alloc_guard::assert_no_alloc(|| {
        p.engine
            .process_block_with_positions(&mut [&mut out], 40, &mut positions);
    });
    assert_eq!(positions, [-1; 40]);
}

#[test]
fn scratch_length_does_not_limit_audio_and_unrendered_slots_are_invalid() {
    let mut p = fixture(false);
    p.engine.start_without_fade();
    let (mut left, mut right, mut positions) = ([0.; 40], [0.; 40], [77; 20]);
    alloc_guard::assert_no_alloc(|| {
        p.engine
            .process_block_with_positions(&mut [&mut left, &mut right], 40, &mut positions);
    });
    assert!(positions.iter().copied().eq(0..20));
    assert_eq!(left[39], 39.0 / 256.0);
    alloc_guard::assert_no_alloc(|| {
        p.engine.process_block_with_positions(
            &mut [&mut left, &mut right[..3]],
            usize::MAX,
            &mut positions,
        );
    });
    assert_eq!(positions[..3], [40, 41, 42]);
    assert_eq!(positions[3..], [-1; 17]);
    p.engine.set_position_samples(i64::MAX - 1);
    alloc_guard::assert_no_alloc(|| {
        p.engine
            .process_block_with_positions(&mut [&mut left], 40, &mut positions);
    });
    assert_eq!(positions[0], i64::MAX - 1);
    assert_eq!(positions[1..], [-1; 19]);
    assert!(!p.engine.is_faulted());
}

#[test]
fn fault_discards_even_completed_chunks_and_clears_reused_scratch() {
    let mut p = fixture(true);
    p.engine.start_without_fade();
    let (mut out, mut positions) = ([1.; 40], [77; 40]);
    // Deliberate unwind outside the guard; the following fallback is guarded.
    p.engine
        .process_block_with_positions(&mut [&mut out], 40, &mut positions);
    assert!(p.engine.is_faulted());
    assert_eq!(out, [0.; 40]);
    assert_eq!(positions, [-1; 40]);
    positions.fill(77);
    out.fill(1.);
    alloc_guard::assert_no_alloc(|| {
        p.engine
            .process_block_with_positions(&mut [&mut out], 40, &mut positions);
    });
    assert_eq!(positions, [-1; 40]);
    assert_eq!(out, [0.; 40]);
}
