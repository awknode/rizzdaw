//! Original in-memory fixtures. The reference is the unchanged resident engine.

use super::pool::Harness;
use crate::{
    DspProcessorFactory, EngineConfig, MediaBuffer, MediaProvider, NoPlugins, OfflineRenderer,
    VecMediaBuffer, alloc_guard, compile,
};
use rizz_core::document::Blake3Hex;
use rizz_core::{
    BuiltinKind, Clip, ClipId, DeviceId, DeviceKind, DeviceSlot, Document, MasterBus, MediaId,
    MediaRef, ProjectId, ProjectMeta, Rgb, Ticks, Track, TrackId,
};
use std::sync::Arc;

const SR: u32 = 48_000;

struct Fixture {
    doc: Document,
    pcm: Arc<VecMediaBuffer>,
}

impl MediaProvider for Fixture {
    fn decoded(&self, _: &MediaRef, _: u32) -> Option<Arc<dyn MediaBuffer>> {
        Some(self.pcm.clone())
    }
}

fn device(kind: BuiltinKind) -> Arc<DeviceSlot> {
    Arc::new(DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(kind)))
}

fn fixture(width: usize, depth: usize) -> Fixture {
    use BuiltinKind::{Compressor, Filter, GainPan};
    let id = MediaId::new();
    let frames = 48_000;
    let source = MediaRef::new(
        id,
        "i3.wav",
        Blake3Hex::new("19".repeat(32)).unwrap(),
        2,
        SR,
        frames,
    )
    .unwrap();
    let mut seed = 196u32;
    let mut noise = || {
        (0..frames)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                seed as i32 as f32 * (0.25 / i32::MAX as f32)
            })
            .collect()
    };
    let mut doc = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "I3",
        "2026-12-14T00:00:00Z",
        "1",
    ))
    .with_media(Arc::new(source))
    .with_master(Arc::new(
        MasterBus::new().with_devices(vec![device(Compressor)]),
    ));
    for i in 0..width {
        let clip = Clip::new(ClipId::new(), id, Ticks(0), Ticks(1920))
            .unwrap()
            .with_source_offset(rizz_core::Samples(i as i64 * 7))
            .unwrap();
        let track = Track::new(TrackId::new(), "root", Rgb::new(1, 2, 3))
            .with_pan((i % 7) as f32 * 0.25 - 0.75)
            .unwrap()
            .with_clip(Arc::new(clip))
            .with_devices(
                (0..depth)
                    .flat_map(|_| [Filter, Compressor, GainPan].map(device))
                    .collect(),
            );
        doc = doc.with_track(Arc::new(track));
    }
    Fixture {
        doc,
        pcm: Arc::new(VecMediaBuffer::new(vec![noise(), noise()])),
    }
}

impl Fixture {
    fn oracle(&self, block: usize) -> OfflineRenderer {
        let plan = compile(
            &self.doc,
            self,
            &DspProcessorFactory,
            &NoPlugins,
            EngineConfig::new(SR, block),
        )
        .unwrap();
        OfflineRenderer::new(Arc::new(plan), block).unwrap()
    }
}

#[test]
fn native_parallel_matches_resident_engine() {
    let f = fixture(7, 1);
    let frames = 4201;
    assert!(alloc_guard::is_installed());
    let expected = f.oracle(64).render(frames);
    assert!(expected.0.iter().any(|x| x.abs() > 0.01));
    for block in [64, 256, 480, 512, 4096] {
        for workers in [0, 1, 2, 4] {
            let mut h = Harness::new(&f.doc, &f, block, workers).unwrap();
            let (mut l, mut r) = (vec![0f32; frames], vec![0f32; frames]);
            for (a, b) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
                h.render(a, b).unwrap();
            }
            assert_eq!(h.worker_blocks(), workers * frames.div_ceil(block));
            for (a, b) in l.iter().chain(&r).zip(expected.0.iter().chain(&expected.1)) {
                assert!(a.is_finite());
                assert_eq!(a.to_bits(), b.to_bits(), "{block}, {workers}");
            }
        }
    }
}
