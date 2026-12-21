//! Original in-memory fixtures. The reference is the unchanged resident engine.

#[path = "nowait.rs"]
mod nowait;
#[path = "reserve.rs"]
mod reserve;

use super::pool::{Fault, Harness};
use crate::mix::{Patch, Role};
use crate::{
    DspProcessorFactory, EngineConfig, MediaBuffer, MediaProvider, NoPlugins, OfflineRenderer,
    VecMediaBuffer, alloc_guard, compile,
};
use rizz_core::document::Blake3Hex;
use rizz_core::engine_api::EngineCommandSink;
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
        let clip = Clip::new(ClipId::new(), id, Ticks(0), Ticks(1900))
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
    fn plan(&self, block: usize) -> crate::RenderPlan {
        compile(
            &self.doc,
            self,
            &DspProcessorFactory,
            &NoPlugins,
            EngineConfig::new(SR, block),
        )
        .unwrap()
    }

    fn oracle(&self, block: usize) -> OfflineRenderer {
        OfflineRenderer::new(Arc::new(self.plan(block)), block).unwrap()
    }
}

fn routed() -> Fixture {
    use crate::automation::{Lane, Lanes, Parameter, Point, Shape};
    use BuiltinKind::{Compressor, GainPan, Limiter};
    let mut f = fixture(5, 1);
    let mut tracks = f.doc.tracks().to_vec();
    let group = Patch {
        role: Role::Group,
        ..Patch::default()
    }
    .apply(&Track::new(TrackId::new(), "send", Rgb::new(0, 0, 0)))
    .unwrap()
    .with_devices(vec![device(Compressor)]);
    let send = Patch {
        send: Some(group.id()),
        send_db: -6.,
        ..Patch::default()
    };
    let gain = device(GainPan);
    let mut lanes = Lanes::default();
    lanes.lanes.push(Lane {
        device: gain.id(),
        parameter: Parameter::Builtin {
            kind: GainPan,
            key: "gain_db".into(),
        },
        points: vec![
            Point {
                tick: 0,
                value: 0.,
                shape: Shape::Linear,
            },
            Point {
                tick: 20,
                value: -16.,
                shape: Shape::Linear,
            },
        ],
    });
    let a = send
        .apply(&tracks[0])
        .unwrap()
        .with_devices(vec![device(Limiter), gain]);
    tracks[0] = Arc::new(a.clone().with_passthrough(lanes.apply(&a).unwrap()));
    tracks[1] = Arc::new(
        send.apply(&tracks[1])
            .unwrap()
            .with_devices((0..12).map(|_| device(Compressor)).collect()),
    );
    // A sidechain consumer must remain serial, even with native devices.
    tracks[2] = Arc::new(
        Patch {
            duck_from: Some(a.id()),
            ..Patch::default()
        }
        .apply(&tracks[2])
        .unwrap(),
    );
    tracks[3] = Arc::new(send.apply(&tracks[3]).unwrap().with_mute(true));
    tracks[4] = Arc::new(
        Patch {
            output: Some(group.id()),
            ..Patch::default()
        }
        .apply(&tracks[4])
        .unwrap(),
    );
    tracks.insert(0, Arc::new(group));
    f.doc = f.doc.with_tracks(tracks);
    f
}

fn exact(l: &[f32], r: &[f32], expected: &(Vec<f32>, Vec<f32>)) {
    assert_eq!((l.len(), r.len()), (expected.0.len(), expected.1.len()));
    for (i, (a, b)) in l
        .iter()
        .chain(r)
        .zip(expected.0.iter().chain(&expected.1))
        .enumerate()
    {
        assert!(a.is_finite());
        assert_eq!(a.to_bits(), b.to_bits(), "planar index {i}");
    }
}

#[test]
fn sends_delayed_automation_and_hidden_dry_history_survive_repeated_edits() {
    let mut f = routed();
    let block = 64;
    let plan = f.plan(block);
    assert!(plan.report().is_clean(), "{:?}", plan.report());
    assert!(
        plan.tracks
            .iter()
            .flat_map(|t| &t.devices)
            .any(|d| d.arrival == 128 && !d.curves.is_empty())
    );
    let mut reference = f.oracle(block);
    let mut h = Harness::new(&f.doc, &f, block, 8).unwrap();
    for step in 0..24 {
        if step >= 4 {
            // Toggle faster than the limiter latency, while delay lines and
            // compressor envelopes are non-empty. Include a serial fallback.
            let mut tracks = f.doc.tracks().to_vec();
            tracks[0] = Arc::new((*tracks[0]).clone().with_solo(step % 2 == 0));
            f.doc = f.doc.with_tracks(tracks);
            reference
                .handle_mut()
                .submit_plan(Arc::new(f.plan(block)))
                .unwrap();
            h.replace(Harness::new(&f.doc, &f, block, step % 5).unwrap())
                .unwrap();
        }
        let expected = reference.render(block);
        reference.retired().drain();
        if step < 2 {
            assert!(expected.0.iter().all(|&x| x == 0.));
        }
        if step == 2 {
            assert_ne!(expected.0[0], 0.);
        }
        let (mut l, mut r) = ([0.; 64], [0.; 64]);
        h.render(&mut l, &mut r).unwrap();
        exact(&l, &r, &expected);
        if step == 0 {
            assert_eq!(h.worker_blocks(), 4);
        }
    }
}

#[test]
fn restored_bus_clip_starts_with_empty_delay() {
    let mut f = fixture(2, 0);
    let tracks = f.doc.tracks();
    let bus = Patch {
        role: Role::Group,
        ..Patch::default()
    }
    .apply(&tracks[0])
    .unwrap();
    // A silent incoming edge still imposes 128 frames of compensation on
    // the bus clip. Removing only the clip must discard pending samples.
    let source = Patch {
        output: Some(bus.id()),
        ..Patch::default()
    }
    .apply(&tracks[1])
    .unwrap()
    .with_mute(true)
    .with_devices(vec![device(BuiltinKind::Limiter)]);
    let with_clip = f
        .doc
        .clone()
        .with_tracks(vec![Arc::new(bus.clone()), Arc::new(source.clone())]);
    let empty = f
        .doc
        .clone()
        .with_tracks(vec![Arc::new(bus.with_clips(vec![])), Arc::new(source)]);
    f.doc = with_clip.clone();
    let mut reference = f.oracle(128);
    let mut h = Harness::new(&f.doc, &f, 128, 1).unwrap();
    for step in 0..4 {
        if step == 1 || step == 2 {
            f.doc = if step == 1 {
                empty.clone()
            } else {
                with_clip.clone()
            };
            reference
                .handle_mut()
                .submit_plan(Arc::new(f.plan(128)))
                .unwrap();
            h.replace(Harness::new(&f.doc, &f, 128, 1).unwrap())
                .unwrap();
        }
        let expected = reference.render(128);
        assert_eq!(expected.0.iter().any(|&x| x != 0.), step == 3);
        let (mut l, mut r) = ([0.; 128], [0.; 128]);
        h.render(&mut l, &mut r).unwrap();
        exact(&l, &r, &expected);
    }
}

#[test]
fn tempo_edit_preserves_rounded_tick_and_fractional_head() {
    // At 180 bpm tick 1 rounds to frame 17. At 120 bpm the same tick
    // starts at 25 (not 26). Frame 18 is between ticks and maps to 27.
    for (start, mapped) in [(17, 25), (18, 27)] {
        let mut f = fixture(1, 0);
        f.doc = f.doc.with_master(Arc::new(MasterBus::new()));
        let at_120 = f.doc.clone();
        f.doc = f.doc.with_tempo(rizz_core::TempoBpm::new(180.).unwrap());
        let mut reference = f.oracle(64);
        let mut h = Harness::new(&f.doc, &f, 64, 1).unwrap();
        let (mut l, mut r) = ([0.; 64], [0.; 64]);
        h.render(&mut l[..start], &mut r[..start]).unwrap();
        exact(&l[..start], &r[..start], &reference.render(start));
        f.doc = at_120;
        reference
            .handle_mut()
            .submit_plan(Arc::new(f.plan(64)))
            .unwrap();
        h.replace(Harness::new(&f.doc, &f, 64, 1).unwrap()).unwrap();
        let mut fresh = f.oracle(64);
        fresh.start_at(mapped);
        h.render(&mut l, &mut r).unwrap();
        exact(&l, &r, &reference.render(64));
        exact(&l, &r, &fresh.render(64));
    }
}

#[test]
fn final_write_silences_nonfinite_samples_and_clips_finite_peaks() {
    let mut f = fixture(1, 0);
    f.doc = f.doc.with_master(Arc::new(MasterBus::new()));
    let mut samples = vec![0.; 48_000];
    samples[..5].copy_from_slice(&[f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 10., -10.]);
    f.pcm = Arc::new(VecMediaBuffer::new(vec![samples.clone(), samples]));
    let mut oracle = f.oracle(64);
    let mut expected = (vec![0.; 5], vec![0.; 5]);
    alloc_guard::assert_no_alloc(|| oracle.render_into(&mut expected.0, &mut expected.1));
    assert_eq!(expected.0, [0., 0., 0., 1., -1.]);
    nowait::check_final_write(&f, &expected);
    let (mut l, mut r) = ([0.; 5], [0.; 5]);
    Harness::new(&f.doc, &f, 64, 1)
        .unwrap()
        .render(&mut l, &mut r)
        .unwrap();
    exact(&l, &r, &expected);
}

#[test]
fn cancelled_fake_batch_and_disconnected_worker_abort_before_publish() {
    let f = fixture(3, 1);
    for (fault, reason) in [
        (Fault::CancelFake, "cancelled"),
        (Fault::Request, "request disconnected"),
        (Fault::Result, "result disconnected"),
    ] {
        let mut h = Harness::fault(&f.doc, &f, fault);
        let (mut l, mut r) = ([42.; 64], [42.; 64]);
        assert_eq!(h.render(&mut l, &mut r), Err(reason));
        assert_eq!(h.worker_blocks(), 0);
        assert_eq!(h.render(&mut l, &mut r), Err("discard failed export"));
        assert_eq!(l, [42.; 64]);
        assert_eq!(r, [42.; 64]);
        drop(h);
        assert_eq!(Arc::strong_count(&f.pcm), 1);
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
            exact(&l, &r, &expected);
        }
    }
}

#[test]
#[ignore = "diagnostic only: run in release on an idle machine"]
fn paired_service_time() {
    use std::time::Instant;
    const N: usize = 256;
    const WARM: usize = 16;
    const CALLS: usize = 160;
    for (width, depth) in [(1, 1), (8, 1), (32, 1), (64, 1), (1, 16)] {
        let f = fixture(width, depth);
        let expected = f.oracle(N).render((WARM + CALLS) * N);
        for pair in 0..6 {
            for workers in if pair % 2 == 0 { [0, 4] } else { [4, 0] } {
                let mut h = Harness::new(&f.doc, &f, N, workers).unwrap();
                let (mut l, mut r) = (vec![0.; expected.0.len()], vec![0.; expected.0.len()]);
                let mut times = [0u128; CALLS];
                for (i, (left, right)) in l.chunks_mut(N).zip(r.chunks_mut(N)).enumerate() {
                    let start = Instant::now();
                    h.render(left, right).unwrap();
                    if i >= WARM {
                        times[i - WARM] = start.elapsed().as_nanos();
                    }
                }
                exact(&l, &r, &expected);
                assert_eq!(h.worker_blocks(), workers.min(width) * (WARM + CALLS));
                times.sort_unstable();
                let misses = times
                    .iter()
                    .filter(|&&ns| ns > 1_000_000_000 * N as u128 / SR as u128)
                    .count();
                let q = |p: usize| times[(CALLS * p).div_ceil(100) - 1];
                println!(
                    "{width},{depth},{pair},{},{},{},{},{},{},{misses}",
                    workers.min(width),
                    times.iter().sum::<u128>(),
                    q(50),
                    q(95),
                    q(99),
                    q(100)
                );
            }
        }
    }
}
