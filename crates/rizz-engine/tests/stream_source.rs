//! CR-008: verified pages are a sibling to the default resident path.
mod common;

use common::*;
use rizz_core::{MediaId, MediaRef, document::Blake3Hex, engine_api::EngineCommandSink};
use rizz_engine::{
    Engine, MediaBuffer, MediaProvider, OfflineRenderer, PagedRenderer, RenderPlan, StreamWorker,
    VecMediaBuffer, compile,
};
use rizz_media::stream::{Selection, Source, scan};
use std::{fs, io::Write, path::PathBuf, sync::Arc};

struct Wav(PathBuf);

impl Drop for Wav {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn wav(frames: u32) -> Wav {
    let path = std::env::temp_dir().join(format!("rizz-{}.wav", MediaId::new()));
    let mut file = std::io::BufWriter::new(fs::File::create_new(&path).unwrap());
    let bytes = frames * 8;
    file.write_all(b"RIFF").unwrap();
    file.write_all(&(36 + bytes).to_le_bytes()).unwrap();
    file.write_all(b"WAVEfmt \x10\0\0\0\x03\0\x02\0").unwrap();
    file.write_all(&SR.to_le_bytes()).unwrap();
    file.write_all(&(SR * 8).to_le_bytes()).unwrap();
    file.write_all(b"\x08\0\x20\0data").unwrap();
    file.write_all(&bytes.to_le_bytes()).unwrap();
    for i in 0..frames {
        let x = (1 + i % 251) as f32 / 512.;
        file.write_all(&x.to_le_bytes()).unwrap();
        file.write_all(&(-x).to_le_bytes()).unwrap();
    }
    file.flush().unwrap();
    Wav(path)
}

struct Provider<'a>(&'a Proj, &'a [(MediaId, Source)]);
impl MediaProvider for Provider<'_> {
    fn decoded(&self, m: &MediaRef, sr: u32) -> Option<Arc<dyn MediaBuffer>> {
        self.0.media.decoded(m, sr)
    }
    fn paged(&self, m: &MediaRef, _: u32) -> Option<Source> {
        self.1
            .iter()
            .find(|(id, _)| m.id() == *id)
            .map(|(_, s)| s.clone())
    }
}

fn fixture(file: &Wav) -> (Proj, MediaId, Source) {
    let mut p = Proj::new();
    let (id, source) = add_source(&mut p, file);
    (p, id, source)
}

fn add_source(p: &mut Proj, file: &Wav) -> (MediaId, Source) {
    let Selection::Paged { source, .. } = scan(&file.0, SR, None, |_| true).unwrap() else {
        panic!()
    };
    let id = MediaId::new();
    let m = MediaRef::new(
        id,
        file.0.to_string_lossy(),
        Blake3Hex::new(source.hash().to_string()).unwrap(),
        2,
        SR,
        source.frames(),
    )
    .unwrap();
    p.doc = p.doc.clone().with_media(Arc::new(m));
    (id, source)
}

fn paged(p: &Proj, id: MediaId, source: &Source, block: usize) -> RenderPlan {
    paged_sources(p, &[(id, source.clone())], block)
}

fn paged_sources(p: &Proj, sources: &[(MediaId, Source)], block: usize) -> RenderPlan {
    let plan = compile(
        &p.doc,
        &Provider(p, sources),
        &TestFactory::default(),
        &TestPlugins::default(),
        cfg(block),
    )
    .unwrap();
    assert!(plan.has_paged_media());
    plan
}

#[test]
fn offline_requires_checked_driver_and_matches_resident() {
    let file = wav(30001);
    let (mut p, id, source) = fixture(&file);
    let decoded = rizz_media::decode_file(&file.0).unwrap().buffer;
    p.media.buffers.insert(
        id,
        Arc::new(VecMediaBuffer::new(
            decoded.channels().iter().map(|c| c.to_vec()).collect(),
        )),
    );
    let track_id = p.add_track(track(vec![clip(id, 0, 1200)]));
    assert!(OfflineRenderer::new(Arc::new(paged(&p, id, &source, 512)), 512).is_err());
    let expected = render(p.compile(512), 512, 30100);
    let mut offline = PagedRenderer::new(paged(&p, id, &source, 512), 512, 4).unwrap();
    let mut actual = (vec![0.; 30100], vec![0.; 30100]);
    offline.render_into(&mut actual.0, &mut actual.1).unwrap();
    assert_eq!(actual, expected);

    // Span three page boundaries and end mid-block. Check both tap channels
    // independently from the master and refuse incorrect tap lengths/IDs.
    let mut stream = PagedRenderer::new(paged(&p, id, &source, 512), 512, 4).unwrap();
    let mut resident = OfflineRenderer::new(Arc::new(p.compile(512)), 512).unwrap();
    let mut stem = vec![[0.; 2]; 30100];
    let mut reference = stem.clone();
    for id in [track_id, rizz_core::TrackId::new()] {
        assert!(
            stream
                .render_with_track_into(id, &mut [], &mut [], &mut [])
                .is_err()
        );
        assert!(
            resident
                .render_with_track_into(id, &mut [], &mut [], &mut [])
                .is_err()
        );
    }
    assert!(
        stream
            .render_with_track_into(track_id, &mut [0.; 2], &mut [0.; 2], &mut [[0.; 2]])
            .is_err()
    );
    resident
        .render_with_track_into(track_id, &mut actual.0, &mut actual.1, &mut reference)
        .unwrap();
    actual.0.fill(0.);
    actual.1.fill(0.);
    for range in [0..8191, 8191..8193, 8193..16385, 16385..30100] {
        stream
            .render_with_track_into(
                track_id,
                &mut actual.0[range.clone()],
                &mut actual.1[range.clone()],
                &mut stem[range],
            )
            .unwrap();
    }
    assert_eq!(actual, expected);
    assert!(reference[8192][0] != 0. && reference[8192][1] != 0.);
    assert_eq!(stem, reference);
    assert!(
        stream
            .render_with_track_into(
                rizz_core::TrackId::new(),
                &mut [0.],
                &mut [0.],
                &mut [[0.; 2]]
            )
            .is_err()
    );
}

#[test]
fn live_large_block_covers_prime_refill_and_unaligned_seek() {
    const BLOCK: usize = 32_768;
    let file = wav(96_000);
    let (mut p, id, source) = fixture(&file);
    p.add_track(hard_left(track(vec![clip(id, 0, BAR)])));
    let mut plan = paged(&p, id, &source, BLOCK);
    let mut worker = StreamWorker::prepare(&mut plan, 32, 0).unwrap();
    let plan = Arc::new(plan);
    let mut parts = Engine::create(cfg(BLOCK)).unwrap();
    parts.handle.submit_plan(plan.clone()).unwrap();
    parts.engine.start_without_fade();
    let mut l = vec![0.; BLOCK];
    let mut r = vec![0.; BLOCK];
    for pos in [0, BLOCK, 123] {
        if pos == 123 {
            parts.engine.set_position_samples(pos as i64);
            assert_no_alloc(|| parts.engine.process_block(&mut [], 0));
        }
        if pos != 0 {
            assert!(worker.step().unwrap());
        }
        assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], BLOCK));
        assert_eq!(plan.stream_stats().missing_frames, 0, "block at {pos}");
        for (i, &sample) in l.iter().enumerate() {
            assert_eq!(sample, (1 + (pos + i) % 251) as f32 / 512.);
        }
        assert!(r.iter().all(|&x| x == 0.));
    }
    let stats = plan.stream_stats();
    assert_eq!(stats.queue_pressure, 0);
    assert_eq!(stats.recoveries, 0);
    assert!(!stats.failed);
}

#[test]
fn live_large_block_refuses_insufficient_prime_and_reports_partial_refill() {
    use rizz_media::stream::Error;

    const BLOCK: usize = 32_768;
    let file = wav(96_000);
    let (mut p, id, source) = fixture(&file);
    p.add_track(hard_left(track(vec![clip(id, 0, BAR)])));
    let mut plan = paged(&p, id, &source, BLOCK);
    // Three slots cannot prime four pages. Retry the same plan with four.
    assert!(matches!(
        StreamWorker::prepare(&mut plan, 6, 0),
        Err(Error::Busy)
    ));
    let mut worker = StreamWorker::prepare(&mut plan, 8, 0).unwrap();
    let plan = Arc::new(plan);
    let mut parts = Engine::create(cfg(BLOCK)).unwrap();
    parts.handle.submit_plan(plan.clone()).unwrap();
    parts.engine.start_without_fade();
    let mut l = vec![0.; BLOCK];
    let mut r = vec![0.; BLOCK];
    // Moving by one frame makes the next full block touch a fifth page.
    assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 1));
    assert!(matches!(worker.step(), Err(Error::Busy)));
    let pool = worker.pool_stats();
    assert_eq!(pool.pcm_bytes, 8 * 65_536);
    assert_eq!(pool.leases, 8);
    assert_eq!(pool.outstanding, 0);
    assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], BLOCK));
    assert!(l[..BLOCK - 1].iter().all(|&x| x > 0.));
    assert_eq!(l[BLOCK - 1], 0.);
    assert_eq!(plan.stream_stats().missing_frames, 1);
    assert!(plan.stream_stats().failed);
}

#[test]
fn live_eight_tracks_prioritize_audible_pages_over_prefetch() {
    use rizz_media::stream::Error;

    const BLOCK: usize = 480;
    let mut p = Proj::new();
    // Distinct file lengths keep all eight content keys independent.
    let files: Vec<_> = (0..8).map(|i| wav(96_000 + i)).collect();
    let mut sources = Vec::new();
    for file in &files {
        let (id, source) = add_source(&mut p, file);
        let decoded = rizz_media::decode_file(&file.0).unwrap().buffer;
        p.media.buffers.insert(
            id,
            Arc::new(VecMediaBuffer::new(
                decoded.channels().iter().map(|c| c.to_vec()).collect(),
            )),
        );
        p.add_track(track(vec![clip(id, 0, BAR)]));
        sources.push((id, source));
    }
    let expected = render(p.compile(BLOCK), BLOCK, 96_000);
    let build = || paged_sources(&p, &sources, BLOCK);
    let mut plan = build();
    let mut worker = StreamWorker::prepare(&mut plan, 32, 0).unwrap();
    assert_eq!(worker.pool_stats().pinned_pages, 16);
    let plan = Arc::new(plan);
    let mut parts = Engine::create(cfg(BLOCK)).unwrap();
    parts.handle.submit_plan(plan.clone()).unwrap();
    parts.engine.start_without_fade();
    let mut l = [0.; BLOCK];
    let mut r = [0.; BLOCK];
    // The first update sees 24 pages in the lookahead. Only 8 are
    // immediately needed, rising to 16 for a block straddling a boundary.
    for (start, blocks) in [(0, 80), (65_400, 4), (7_950, 4)] {
        if start != 0 {
            parts.engine.set_position_samples(start as i64);
            assert_no_alloc(|| parts.engine.process_block(&mut [], 0));
            worker.step().unwrap();
        }
        for i in 0..blocks {
            let pos = start + i * BLOCK;
            assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], BLOCK));
            let stats = plan.stream_stats();
            assert_eq!(stats.missing_frames, 0, "block at {pos}: {stats:?}");
            assert_eq!(l, expected.0[pos..pos + BLOCK]);
            assert_eq!(r, expected.1[pos..pos + BLOCK]);
            assert!(worker.step().unwrap());
            let pool = worker.pool_stats();
            assert_eq!(pool.pcm_bytes, 32 * 65_536);
            assert!(pool.leases <= 32 && pool.pinned_pages <= 32);
            assert_eq!(pool.outstanding, 0);
            assert_eq!(pool.high_water, 1);
            assert_eq!(pool.pressure, 0);
            assert_eq!(pool.failures, 0);
        }
    }
    let stats = plan.stream_stats();
    assert_eq!(stats.queue_pressure, 0);
    assert_eq!(stats.recoveries, 0);
    assert!(!stats.failed);

    // An unaligned prime must fit the first block, not all of lookahead.
    assert!(StreamWorker::prepare(&mut build(), 32, 7_950).is_ok());
    assert!(matches!(
        StreamWorker::prepare(&mut build(), 30, 7_950),
        Err(Error::Busy)
    ));
    let mut offline = PagedRenderer::new(build(), BLOCK, 15).unwrap();
    offline.start_at(7_950);
    let before = (l, r);
    assert!(matches!(
        offline.render_into(&mut l, &mut r),
        Err(Error::Busy)
    ));
    assert_eq!((l, r), before);
}

#[test]
fn live_stall_hides_earlier_layer_then_recovers_without_rt_frees() {
    assert!(alloc_guard::is_installed());
    let file = wav(96_000);
    let (mut p, id, source) = fixture(&file);
    let under = p.mono(dc(-0.75, 96_000));
    p.add_track(hard_left(track(vec![
        clip(under, 0, BAR),
        clip(id, 1, BAR - 1),
    ])));
    let mut plan = paged(&p, id, &source, 512);
    let mut worker = StreamWorker::prepare(&mut plan, 8, 0).unwrap();
    let plan = Arc::new(plan);
    let mut parts = Engine::create(cfg(512)).unwrap();
    parts.handle.submit_plan(plan.clone()).unwrap();
    parts.engine.start_without_fade();
    let mut l = [0.; 512];
    let mut r = [0.; 512];
    for _ in 0..80 {
        assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
    }
    assert_eq!(l, [0.; 512]);
    assert_eq!(plan.stream_stats().missing_frames, 80 * 512 - 25 - 16384);
    assert!(plan.stream_stats().queue_pressure > 0);
    for _ in 0..4 {
        worker.step().unwrap();
        assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
    }
    assert!(l.iter().all(|x| *x > 0.));
    assert_eq!(plan.stream_stats().recoveries, 1);
    assert_eq!(parts.engine.position_samples(), 84 * 512);
    // The primed page includes the target. A seek still invalidates both
    // the active lease and a racing completion from the previous epoch.
    worker.step().unwrap();
    parts.engine.set_position_samples(42_000);
    assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
    assert_eq!(l, [0.; 512]);
    worker.step().unwrap();
    assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
    assert_eq!(l[0], (1 + (42_512 - 25) % 251) as f32 / 512.);
    assert_eq!(plan.stream_stats().recoveries, 2);
    // Replace while a window is queued, with no extra owner of the plan.
    worker.step().unwrap();
    drop(plan);
    parts.handle.submit_plan(Arc::new(p.compile(512))).unwrap();
    assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
    assert_eq!(parts.retired.drain(), 1);
    assert!(!worker.step().unwrap());
}

#[test]
fn live_read_failure_only_silences_missing_span() {
    let bad = wav(24000);
    let good = wav(48000);
    let (mut p, id, source) = fixture(&bad);
    let healthy = add_source(&mut p, &good);
    let under = p.mono(dc(0.25, 48000));
    p.add_track(hard_left(track(vec![
        clip(under, 0, 1920),
        clip(id, 1, 29),
    ])));
    p.add_track(hard_left(track(vec![clip(healthy.0, 0, 1920)])));
    let sources = [(id, source), healthy];
    let build = || paged_sources(&p, &sources, 512);
    let mut plan = build();
    let mut worker = StreamWorker::prepare(&mut plan, 12, 0).unwrap();
    let plan = Arc::new(plan);
    let mut parts = Engine::create(cfg(512)).unwrap();
    parts.handle.submit_plan(plan.clone()).unwrap();
    parts.engine.start_without_fade();
    let mut l = [0.; 512];
    let mut r = [0.; 512];
    assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
    fs::remove_file(&bad.0).unwrap();
    assert!(worker.step().is_err());
    assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
    // The missing upper clip ends at frame 750. The independent track
    // continues throughout; only then may the lower clip reappear.
    for (i, &sample) in l.iter().enumerate() {
        let frame = 512 + i;
        let x = (1 + frame % 251) as f32 / 512.;
        assert_eq!(sample, x + if frame < 750 { 0. } else { 0.25 });
    }
    assert!(plan.stream_stats().failed);
    assert_eq!(plan.stream_stats().missing_frames, 238);
    assert!(worker.step().unwrap());
    assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
    assert_eq!(l[0], (1 + 1024 % 251) as f32 / 512. + 0.25);
    assert_eq!(plan.stream_stats().recoveries, 1);
    assert_eq!(parts.engine.position_samples(), 1536);

    let mut offline = PagedRenderer::new(build(), 512, 12).unwrap();
    offline.start_at(512);
    let before = (l, r);
    assert!(offline.render_into(&mut l, &mut r).is_err());
    assert_eq!((l, r), before);
}

#[test]
fn live_stop_return_window_survives_immediate_play() {
    use rizz_core::engine_api::TransportCmd;
    let file = wav(48000);
    let (mut p, id, source) = fixture(&file);
    p.add_track(hard_left(track(vec![clip(id, 0, 1920)])));
    let mut plan = paged(&p, id, &source, 512);
    let mut worker = StreamWorker::prepare(&mut plan, 8, 0).unwrap();
    let plan = Arc::new(plan);
    let mut parts = Engine::create(cfg(512)).unwrap();
    parts.handle.submit_plan(plan.clone()).unwrap();
    let mut l = [0.; 512];
    let mut r = [0.; 512];
    parts.handle.transport(TransportCmd::Play).unwrap();
    assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
    let first = l;
    assert!(first[0] > 0.);
    worker.step().unwrap();
    parts.handle.transport(TransportCmd::Stop).unwrap();
    assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
    assert!(l[238] > 0. && l[239..].iter().all(|&x| x == 0.));
    assert_eq!(parts.engine.position_samples(), 0);
    worker.step().unwrap();
    parts.handle.transport(TransportCmd::Play).unwrap();
    assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
    assert_eq!(plan.stream_stats().missing_frames, 0);
    assert_eq!(l, first);
    assert_eq!(parts.engine.position_samples(), 512);
}

#[test]
fn rejects_wrong_identity_short_reads_and_over_budget_before_output() {
    use rizz_core::Samples;
    use rizz_media::stream::Error;
    let file = wav(48000);
    let (mut p, id, source) = fixture(&file);
    p.add_track(track(vec![clip(id, 0, 800)]));
    p.add_track(track(vec![
        clip(id, 0, 800).with_source_offset(Samples(24000)).unwrap(),
    ]));
    let wrong = wav(48001);
    let (_, _, other) = fixture(&wrong);
    assert!(
        compile(
            &p.doc,
            &Provider(&p, &[(id, other)]),
            &TestFactory::default(),
            &TestPlugins::default(),
            cfg(512)
        )
        .is_err()
    );
    let mut l = [1.; 512];
    let mut r = [1.; 512];
    let mut offline = PagedRenderer::new(paged(&p, id, &source, 512), 512, 1).unwrap();
    assert!(matches!(
        offline.render_into(&mut l, &mut r),
        Err(Error::Busy)
    ));
    assert_eq!(l, [1.; 512]);
    let mut offline = PagedRenderer::new(paged(&p, id, &source, 512), 512, 4).unwrap();
    offline.render_into(&mut l, &mut r).unwrap();
    let before = l;
    fs::OpenOptions::new()
        .write(true)
        .open(&file.0)
        .unwrap()
        .set_len(1024)
        .unwrap();
    assert!(offline.render_into(&mut l, &mut r).is_err());
    assert_eq!(before, l);
    assert!(scan(&file.0, SR, Some(source.hash()), |_| true).is_err());
}

#[test]
fn scan_and_index_parity_with_offsets_crossfades_seeks_and_wraps() {
    use rizz_core::{Passthrough, Samples};
    use rizz_engine::ClipLookup;
    let file = wav(96000);
    let (mut p, id, source) = fixture(&file);
    let decoded = rizz_media::decode_file(&file.0).unwrap().buffer;
    p.media.buffers.insert(
        id,
        Arc::new(VecMediaBuffer::new(
            decoded.channels().iter().map(|c| c.to_vec()).collect(),
        )),
    );
    let under = p.mono(dc(0.25, 48000));
    let first = clip(under, 0, 500);
    let pair = serde_json::json!({"org.rizzdaw.crossfade.v1":first.id().to_string()});
    let second = clip(id, 300, 600)
        .with_source_offset(Samples(8170))
        .unwrap()
        .with_passthrough(Passthrough::from_json(pair.to_string()));
    let mut clips = vec![first, second];
    clips.extend((1000..2000).step_by(4).map(|s| clip(id, s, 2)));
    let track_id = p.add_track(track(clips));
    p.add_track(track(vec![
        clip(id, 0, 2000)
            .with_source_offset(Samples(40200))
            .unwrap(),
    ]));
    for looping in [false, true] {
        if looping {
            p.set_loop(325, 327);
        }
        let frames = if looping { 18000 } else { 51000 };
        let reference = render(p.compile(64), 64, frames);
        for block in [64, 256, 480, 512, 4096] {
            for indexed in [false, true] {
                let build = || {
                    let mut plan = paged(&p, id, &source, block);
                    if indexed {
                        plan = plan.with_clip_index();
                        assert_eq!(plan.clip_lookup(track_id), Some(ClipLookup::Indexed));
                    }
                    plan
                };
                let mut offline = PagedRenderer::new(build(), block, 24).unwrap();
                let (mut l, mut r) = (vec![0.; frames], vec![0.; frames]);
                offline.render_into(&mut l, &mut r).unwrap();
                assert_eq!((&l, &r), (&reference.0, &reference.1));
                if !looping {
                    let mut seed = 194u32;
                    for _ in 0..12 {
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                        let pos = seed as usize % 45000;
                        offline.start_at(pos as i64);
                        offline
                            .render_into(&mut l[..block], &mut r[..block])
                            .unwrap();
                        assert_eq!(l[..block], reference.0[pos..pos + block]);
                        assert_eq!(r[..block], reference.1[pos..pos + block]);
                    }
                }
                let mut plan = build();
                let mut worker = StreamWorker::prepare(&mut plan, 24, 0).unwrap();
                let plan = Arc::new(plan);
                let mut parts = Engine::create(cfg(block)).unwrap();
                parts.handle.submit_plan(plan.clone()).unwrap();
                parts.engine.start_without_fade();
                for (a, b) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
                    let n = a.len();
                    assert_no_alloc(|| parts.engine.process_block(&mut [a, b], n));
                    worker.step().unwrap();
                }
                assert_eq!(plan.stream_stats().missing_frames, 0);
                assert_eq!(plan.stream_stats().queue_pressure, 0);
                assert_eq!((&l, &r), (&reference.0, &reference.1));
            }
        }
    }
}

#[test]
fn threaded_worker_and_missing_preparation_do_not_leak_stale_audio() {
    let file = wav(48000);
    let (mut p, id, source) = fixture(&file);
    p.add_track(hard_left(track(vec![clip(id, 0, 1920)])));
    let mut parts = Engine::create(cfg(512)).unwrap();
    let unprepared = Arc::new(paged(&p, id, &source, 512));
    parts.handle.submit_plan(unprepared.clone()).unwrap();
    parts.engine.start_without_fade();
    let mut l = [1.; 512];
    let mut r = [1.; 512];
    assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
    assert!(unprepared.stream_stats().failed);
    assert_eq!(unprepared.stream_stats().missing_frames, 512);
    assert_eq!(l, [0.; 512]);

    let mut plan = paged(&p, id, &source, 512);
    let mut worker = StreamWorker::prepare(&mut plan, 8, 512).unwrap();
    let plan = Arc::new(plan);
    parts.handle.submit_plan(plan.clone()).unwrap();
    let (go, run) = std::sync::mpsc::sync_channel(0);
    let (done, wait) = std::sync::mpsc::sync_channel(0);
    let join = std::thread::spawn(move || {
        while run.recv().is_ok() {
            done.send(worker.step()).unwrap();
        }
    });
    for i in 1..80 {
        assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
        assert_eq!(l[0], (1 + (i * 512) % 251) as f32 / 512.);
        go.send(()).unwrap();
        assert!(wait.recv().unwrap().unwrap());
    }
    assert_eq!(plan.stream_stats().missing_frames, 0);
    fs::remove_file(&file.0).unwrap();
    assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
    go.send(()).unwrap();
    assert!(wait.recv().unwrap().is_err());
    assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
    assert!(plan.stream_stats().failed);
    assert_eq!(l, [0.; 512]);
    drop(go);
    join.join().unwrap();
}

#[cfg(target_os = "linux")]
fn memory_probe(frames: u32) {
    use std::time::Instant;
    fn hwm() -> String {
        fs::read_to_string("/proc/self/status")
            .unwrap()
            .lines()
            .find(|l| l.starts_with("VmHWM:"))
            .unwrap()
            .to_string()
    }
    let file = wav(frames);
    let start = Instant::now();
    let (mut p, id, source) = fixture(&file);
    eprintln!(
        "{frames} hash={} import={:?} index={} {}",
        source.hash(),
        start.elapsed(),
        source.index_bytes(),
        hwm()
    );
    p.add_track(track(vec![clip(id, 0, i64::from(frames / 25))]));
    let mut l = [0.; 512];
    let mut r = [0.; 512];
    let blocks = frames as usize / 512;
    {
        let mut plan = paged(&p, id, &source, 512);
        let mut worker = StreamWorker::prepare(&mut plan, 8, 0).unwrap();
        let plan = Arc::new(plan);
        let mut parts = Engine::create(cfg(512)).unwrap();
        parts.handle.submit_plan(plan.clone()).unwrap();
        parts.engine.start_without_fade();
        let mut times = Vec::with_capacity(blocks);
        let start = Instant::now();
        for _ in 0..blocks {
            let begin = Instant::now();
            assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
            times.push(begin.elapsed().as_nanos());
            worker.step().unwrap();
        }
        let elapsed = start.elapsed();
        times.sort_unstable();
        eprintln!(
            "{blocks} blocks replay={elapsed:?} callback ns sum={} p50={} p95={} p99={} max={} {:?} {:?} {}",
            times.iter().sum::<u128>(),
            times[blocks / 2],
            times[blocks * 95 / 100],
            times[blocks * 99 / 100],
            times[blocks - 1],
            plan.stream_stats(),
            worker.pool_stats(),
            hwm()
        );
        assert_eq!(plan.stream_stats().missing_frames, 0);
        assert_eq!(worker.pool_stats().pcm_bytes, 8 * 8192 * 8);
        let start = Instant::now();
        for i in 0..32 {
            parts
                .engine
                .set_position_samples((i * 12347) % (i64::from(frames) - 512));
            // Process the jump and refill while paused at a zero-frame boundary.
            assert_no_alloc(|| parts.engine.process_block(&mut [], 0));
            worker.step().unwrap();
            assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
            worker.step().unwrap();
            assert!(l[0] > 0. && r[0] < 0.);
        }
        eprintln!(
            "32 seeks={:?} {:?} {}",
            start.elapsed(),
            plan.stream_stats(),
            hwm()
        );
        assert_eq!(plan.stream_stats().missing_frames, 0);
    }
    let start = Instant::now();
    let mut offline = PagedRenderer::new(paged(&p, id, &source, 512), 512, 8).unwrap();
    for _ in 0..blocks {
        offline.render_into(&mut l, &mut r).unwrap();
    }
    eprintln!("export={:?} {}", start.elapsed(), hwm());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "release RSS diagnostic: run separately in fresh test processes"]
fn memory_1x() {
    memory_probe(256000);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "release RSS diagnostic: run separately in fresh test processes"]
fn memory_10x() {
    memory_probe(2560000);
}
