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

struct Provider<'a>(&'a Proj, MediaId, Source);
impl MediaProvider for Provider<'_> {
    fn decoded(&self, m: &MediaRef, sr: u32) -> Option<Arc<dyn MediaBuffer>> {
        self.0.media.decoded(m, sr)
    }
    fn paged(&self, m: &MediaRef, _: u32) -> Option<Source> {
        (m.id() == self.1).then(|| self.2.clone())
    }
}

fn fixture(file: &Wav) -> (Proj, MediaId, Source) {
    let Selection::Paged { source, .. } = scan(&file.0, SR, None, |_| true).unwrap() else {
        panic!()
    };
    let mut p = Proj::new();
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
    p.doc = p.doc.with_media(Arc::new(m));
    (p, id, source)
}

fn paged(p: &Proj, id: MediaId, source: &Source, block: usize) -> RenderPlan {
    let plan = compile(
        &p.doc,
        &Provider(p, id, source.clone()),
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
    p.add_track(track(vec![clip(id, 0, 1200)]));
    assert!(OfflineRenderer::new(Arc::new(paged(&p, id, &source, 512)), 512).is_err());
    let expected = render(p.compile(512), 512, 30100);
    let mut offline = PagedRenderer::new(paged(&p, id, &source, 512), 512, 4).unwrap();
    let mut actual = (vec![0.; 30100], vec![0.; 30100]);
    offline.render_into(&mut actual.0, &mut actual.1).unwrap();
    assert_eq!(actual, expected);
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
    assert!(plan.stream_stats().missing_frames > 0);
    assert!(plan.stream_stats().queue_pressure > 0);
    for _ in 0..4 {
        worker.step().unwrap();
        assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 512));
    }
    assert!(l.iter().all(|x| *x > 0.));
    assert_eq!(plan.stream_stats().recoveries, 1);
}
