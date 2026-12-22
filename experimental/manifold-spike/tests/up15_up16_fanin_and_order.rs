//! UP15 & UP16 differential spike verification against `rizz-engine`:
//! - UP15: 3-, 4-, and 5-input non-associative f32 fan-ins with prime PDC
//!   latencies, requiring bit-for-bit exact track/bus taps AND master.
//! - UP16: Reversed document vs dependency order with pre/post sends, duck
//!   sidechain, device-key sidechain, prime PDC, compiled reduction trace,
//!   bit-for-bit exact taps/master, and explicit dangling-route refusal.

use std::collections::HashMap;
use std::sync::Arc;

use manifold_core::graph::{CompileLimits, GraphError};
use rizz_core::document::Blake3Hex;
use rizz_core::processor::Processor;
use rizz_core::{
    BuiltinKind, Clip, ClipId, Db, DeviceId, DeviceKind, DeviceSlot, Document, MasterBus, MediaId,
    MediaRef, ParamValues, ProjectId, ProjectMeta, Rgb, Ticks, Track, TrackId,
};
use rizz_engine::mix::v2::{
    DeviceKey, Duck, Patch as MixPatch, Role as MixRole, Send as MixSend, Tap as MixTap,
};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaBuffer, MediaProvider, NoPlugins, OfflineRenderer,
    ProcessorFactory, VecMediaBuffer, compile,
};
use rizz_manifold_spike::compiler::{ManifoldDawBackend, SpikeOverrides};

const RATE: u32 = 48_000;
const BEAT: i64 = 960;
const COLOR: Rgb = Rgb::new(100, 140, 200);

#[derive(Default)]
struct MemPool(HashMap<MediaId, Arc<VecMediaBuffer>>);

impl MediaProvider for MemPool {
    fn decoded(&self, media: &MediaRef, _rate: u32) -> Option<Arc<dyn MediaBuffer>> {
        self.0
            .get(&media.id())
            .map(|b| Arc::clone(b) as Arc<dyn MediaBuffer>)
    }
}

struct LatencyFactory(HashMap<DeviceId, usize>);

impl ProcessorFactory for LatencyFactory {
    fn create(&self, kind: BuiltinKind, slot: &DeviceSlot) -> Result<Box<dyn Processor>, String> {
        if let Some(&lat) = self.0.get(&slot.id()) {
            return Ok(Box::new(rizz_dsp::LatencyTestDevice::new(lat as u32)));
        }
        DspProcessorFactory.create(kind, slot)
    }
}

fn add_media(doc: Document, pool: &mut MemPool, l: Vec<f32>, r: Vec<f32>) -> (Document, MediaId) {
    let id = MediaId::new();
    let frames = l.len() as u64;
    let mref = MediaRef::new(
        id,
        "C:/fixtures/up15_16.wav",
        Blake3Hex::new("ab".repeat(32)).unwrap(),
        2,
        RATE,
        frames,
    )
    .unwrap();
    pool.0.insert(id, Arc::new(VecMediaBuffer::new(vec![l, r])));
    (doc.with_media(Arc::new(mref)), id)
}

fn make_doc() -> Document {
    Document::new(ProjectMeta::new(
        ProjectId::new(),
        "up15-up16",
        "2026-12-22T00:00:00Z",
        "0.9.2",
    ))
    .with_master(Arc::new(
        MasterBus::new()
            .with_volume_db(Db::new(-1.0).unwrap())
            .unwrap(),
    ))
}

type StereoVec = (Vec<f32>, Vec<f32>);
type RizzRenderWithTaps = (Vec<f32>, Vec<f32>, HashMap<TrackId, StereoVec>);

fn render_rizz_with_taps(
    doc: &Document,
    pool: &MemPool,
    lat_map: &HashMap<DeviceId, usize>,
    block: usize,
    total_frames: usize,
) -> RizzRenderWithTaps {
    let cfg = EngineConfig::new(RATE, block);
    let factory = LatencyFactory(lat_map.clone());
    let plan = Arc::new(compile(doc, pool, &factory, &NoPlugins, cfg).unwrap());
    let mut renderer = OfflineRenderer::new(plan, block).unwrap();
    let mut master_l = vec![0.0f32; total_frames];
    let mut master_r = vec![0.0f32; total_frames];
    let mut buffers: Vec<(TrackId, Vec<[f32; 2]>)> = doc
        .tracks()
        .iter()
        .map(|t| (t.id(), vec![[0.0; 2]; total_frames]))
        .collect();
    let mut at = 0usize;
    while at < total_frames {
        let n = (total_frames - at).min(block);
        let mut taps: Vec<_> = buffers
            .iter_mut()
            .map(|(id, buf)| (*id, &mut buf[at..at + n]))
            .collect();
        renderer
            .render_taps_block(
                &mut master_l[at..at + n],
                &mut master_r[at..at + n],
                &mut taps,
            )
            .unwrap();
        at += n;
    }
    let mut tap_map = HashMap::new();
    for (id, buf) in buffers {
        let mut l = Vec::with_capacity(total_frames);
        let mut r = Vec::with_capacity(total_frames);
        for [sl, sr] in buf {
            l.push(sl);
            r.push(sr);
        }
        tap_map.insert(id, (l, r));
    }
    (master_l, master_r, tap_map)
}

fn assert_bit_exact(label: &str, al: &[f32], ar: &[f32], bl: &[f32], br: &[f32]) {
    assert_eq!(al.len(), bl.len());
    assert_eq!(ar.len(), br.len());
    let mut non_zero = false;
    for i in 0..al.len() {
        assert!(al[i].is_finite() && ar[i].is_finite());
        if al[i].abs() > 1e-6 || ar[i].abs() > 1e-6 {
            non_zero = true;
        }
        assert_eq!(
            al[i].to_bits(),
            bl[i].to_bits(),
            "{label}: L mismatch at frame {i}: rizz={} (0x{:08x}) vs manifold={} (0x{:08x})",
            al[i],
            al[i].to_bits(),
            bl[i],
            bl[i].to_bits()
        );
        assert_eq!(
            ar[i].to_bits(),
            br[i].to_bits(),
            "{label}: R mismatch at frame {i}: rizz={} (0x{:08x}) vs manifold={} (0x{:08x})",
            ar[i],
            ar[i].to_bits(),
            br[i],
            br[i].to_bits()
        );
    }
    assert!(non_zero, "{label}: output unexpectedly wholly silent");
}

#[test]
fn up15_fanin_3_4_5_non_associative_with_pdc_matches_rizz_taps_and_master_exact() {
    let total_frames = 2048usize;
    let block = 256usize;
    // Mixed-magnitude non-associative amplitudes so `(a + b) + (c + d)` differs in f32
    // rounding from `(((a + b) + c) + d)`.
    let amps = [0.75f32, 1.3e-4, -0.749_8, 3.1e-3, 7.7e-5];
    let freqs = [113.0f32, 277.0, 113.0, 521.0, 887.0];
    let pdc_latencies = [0usize, 17, 43, 89, 131];
    let pans = [-0.5f32, 0.35, -0.2, 0.65, -0.75];

    for fan_in in [3usize, 4, 5] {
        let mut doc = make_doc();
        let mut pool = MemPool::default();
        let mut lat_map = HashMap::new();

        let bus_id = TrackId::new();
        let bus_patch = MixPatch {
            role: MixRole::Group,
            ..Default::default()
        };
        let bus_track = bus_patch
            .apply(&Track::new(bus_id, format!("Bus{fan_in}"), COLOR))
            .unwrap();

        let mut tracks = Vec::with_capacity(fan_in + 1);
        for k in 0..fan_in {
            let l: Vec<f32> = (0..total_frames)
                .map(|i| {
                    (2.0 * std::f32::consts::PI * freqs[k] * i as f32 / RATE as f32).sin() * amps[k]
                })
                .collect();
            let r: Vec<f32> = (0..total_frames)
                .map(|i| {
                    (2.0 * std::f32::consts::PI * (freqs[k] * 1.07) * i as f32 / RATE as f32).cos()
                        * amps[k]
                })
                .collect();
            let (next_doc, mid) = add_media(doc, &mut pool, l, r);
            doc = next_doc;

            let mut devices = Vec::new();
            if pdc_latencies[k] > 0 {
                let lat_slot =
                    DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::GainPan));
                lat_map.insert(lat_slot.id(), pdc_latencies[k]);
                devices.push(Arc::new(lat_slot));
            }
            let clip = Arc::new(Clip::new(ClipId::new(), mid, Ticks(0), Ticks(BEAT)).unwrap());
            let patch = MixPatch {
                output: Some(bus_id),
                ..Default::default()
            };
            let t = Track::new(TrackId::new(), format!("In{k}"), COLOR)
                .with_clips(vec![clip])
                .with_pan(pans[k])
                .unwrap()
                .with_devices(devices);
            tracks.push(Arc::new(patch.apply(&t).unwrap()));
        }
        // Put bus at the end of document (natural order) AND test direct master fan-in on 4/5.
        tracks.push(Arc::new(bus_track));
        doc = doc.with_tracks(tracks);

        let (rl, rr, r_taps) = render_rizz_with_taps(&doc, &pool, &lat_map, block, total_frames);

        let overrides = SpikeOverrides {
            latency_devices: lat_map.clone(),
            use_engine_pan: true,
            ordered_sum: true,
            ..Default::default()
        };
        let mut backend = ManifoldDawBackend::compile_with_taps(
            &doc,
            &pool,
            RATE,
            block,
            1,
            CompileLimits::default(),
            &overrides,
            vec![],
            total_frames,
        )
        .unwrap();
        let (ml, mr) = backend.render(total_frames, block);

        assert_bit_exact(&format!("UP15 fan_in={fan_in} master"), &rl, &rr, &ml, &mr);
        for track in doc.tracks() {
            let (rtl, rtr) = &r_taps[&track.id()];
            let (mtl, mtr) = backend.export_track_tap(track.id(), total_frames).unwrap();
            assert_bit_exact(
                &format!("UP15 fan_in={fan_in} tap({})", track.name()),
                rtl,
                rtr,
                &mtl,
                &mtr,
            );
        }

        // Also test direct-to-master non-associative fan-in (verifying balanced tree diverges on 4/5).
        let mut master_tracks = Vec::with_capacity(fan_in);
        for track in &doc.tracks()[..fan_in] {
            let mut p = MixPatch::read(track).unwrap();
            p.output = None;
            master_tracks.push(Arc::new(p.apply(track).unwrap()));
        }
        let master_doc = doc.clone().with_tracks(master_tracks);
        let (rml, rmr, _) =
            render_rizz_with_taps(&master_doc, &pool, &lat_map, block, total_frames);
        let mut m_ordered = ManifoldDawBackend::compile(
            &master_doc,
            &pool,
            RATE,
            block,
            1,
            CompileLimits::default(),
            &overrides,
            vec![],
        )
        .unwrap();
        let (mol, mor) = m_ordered.render(total_frames, block);
        assert_bit_exact(
            &format!("UP15 direct-master fan_in={fan_in}"),
            &rml,
            &rmr,
            &mol,
            &mor,
        );

        if fan_in >= 4 {
            let tree_overrides = SpikeOverrides {
                ordered_sum: false,
                ..overrides
            };
            let mut m_tree = ManifoldDawBackend::compile(
                &master_doc,
                &pool,
                RATE,
                block,
                1,
                CompileLimits::default(),
                &tree_overrides,
                vec![],
            )
            .unwrap();
            let (mtl, _) = m_tree.render(total_frames, block);
            assert_ne!(
                rml.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                mtl.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                "UP15 non-vacuity: balanced tree must diverge in f32 rounding on {fan_in}-input mixed-magnitude fan-in"
            );
        }
    }
}

#[test]
fn up16_reversed_doc_vs_dependency_order_with_sends_sidechain_and_dangling_refusal() {
    let total_frames = 2048usize;
    let block = 256usize;
    let mut doc = make_doc();
    let mut pool = MemPool::default();
    let mut lat_map = HashMap::new();

    let outer_id = TrackId::new();
    let inner_id = TrackId::new();
    let fx_id = TrackId::new();
    let key_id = TrackId::new();
    let src_c_id = TrackId::new();
    let src_b_id = TrackId::new();
    let src_a_id = TrackId::new();

    let make_sig = |freq: f32, amp: f32| -> (Vec<f32>, Vec<f32>) {
        let l = (0..total_frames)
            .map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / RATE as f32).sin() * amp)
            .collect();
        let r = (0..total_frames)
            .map(|i| {
                (2.0 * std::f32::consts::PI * (freq * 1.13) * i as f32 / RATE as f32).cos() * amp
            })
            .collect();
        (l, r)
    };
    let (doc_1, mid_key) = {
        let (l, r) = make_sig(97.0, 0.65);
        add_media(doc, &mut pool, l, r)
    };
    let (doc_2, mid_c) = {
        let (l, r) = make_sig(211.0, 0.55);
        add_media(doc_1, &mut pool, l, r)
    };
    let (doc_3, mid_b) = {
        let (l, r) = make_sig(349.0, 0.0042);
        add_media(doc_2, &mut pool, l, r)
    };
    let (doc_4, mid_a) = {
        let (l, r) = make_sig(211.0, -0.549_5);
        add_media(doc_3, &mut pool, l, r)
    };
    doc = doc_4;

    // Deliberately REVERSED document order (buses BEFORE their source tracks & sidechain):
    // 0: OuterBus (device-keyed Compressor keyed by KeyTrack; receives InnerBus, FxReturn, pre-send SrcA, post-send SrcB)
    // 1: InnerBus (ducked by KeyTrack; receives SrcA, SrcB, SrcC; post-send to FxReturn; output -> OuterBus)
    // 2: FxReturn (receives pre-send SrcC, post-send InnerBus; output -> OuterBus)
    // 3: KeyTrack (PDC=29; output -> Master)
    // 4: SrcC (PDC=53; output -> InnerBus; pre-send -> FxReturn)
    // 5: SrcB (PDC=11; output -> InnerBus; post-send -> OuterBus)
    // 6: SrcA (PDC=71; output -> InnerBus; pre-send -> OuterBus)
    let outer_comp = DeviceSlot::new(
        DeviceId::new(),
        DeviceKind::Builtin(BuiltinKind::Compressor),
    )
    .with_params(
        ParamValues::new()
            .with("threshold_db", -24.0)
            .with("ratio", 4.0),
    );
    let outer_patch = MixPatch {
        role: MixRole::Group,
        device_keys: vec![DeviceKey {
            device: outer_comp.id(),
            source: key_id,
            tap: MixTap::PostFader,
        }],
        ..Default::default()
    };
    let outer_track = outer_patch
        .apply(&Track::new(outer_id, "OuterBus", COLOR).with_devices(vec![Arc::new(outer_comp)]))
        .unwrap();

    let inner_patch = MixPatch {
        role: MixRole::Group,
        output: Some(outer_id),
        duck_from: Some(key_id),
        duck: Duck {
            amount_db: 6.0,
            attack_ms: 5.0,
            release_ms: 80.0,
            full_depth_dbfs: -12.0,
            key_tap: MixTap::PreFader,
        },
        sends: vec![MixSend {
            target: fx_id,
            db: -4.5,
            tap: MixTap::PostFader,
        }],
        ..Default::default()
    };
    let inner_track = inner_patch
        .apply(&Track::new(inner_id, "InnerBus", COLOR))
        .unwrap();

    let fx_patch = MixPatch {
        role: MixRole::Return,
        output: Some(outer_id),
        ..Default::default()
    };
    let fx_track = fx_patch
        .apply(&Track::new(fx_id, "FxReturn", COLOR))
        .unwrap();

    let mut make_src =
        |id: TrackId, name: &str, mid: MediaId, lat: usize, pan: f32, patch: MixPatch| -> Track {
            let lat_slot =
                DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::GainPan));
            lat_map.insert(lat_slot.id(), lat);
            let clip = Arc::new(Clip::new(ClipId::new(), mid, Ticks(0), Ticks(BEAT)).unwrap());
            let t = Track::new(id, name, COLOR)
                .with_clips(vec![clip])
                .with_pan(pan)
                .unwrap()
                .with_devices(vec![Arc::new(lat_slot)]);
            patch.apply(&t).unwrap()
        };

    let key_track = make_src(key_id, "KeyTrack", mid_key, 29, -0.35, MixPatch::default());

    let c_patch = MixPatch {
        output: Some(inner_id),
        sends: vec![MixSend {
            target: fx_id,
            db: -3.0,
            tap: MixTap::PreFader,
        }],
        ..Default::default()
    };
    let src_c = make_src(src_c_id, "SrcC", mid_c, 53, 0.25, c_patch);

    let b_patch = MixPatch {
        output: Some(inner_id),
        sends: vec![MixSend {
            target: outer_id,
            db: -6.0,
            tap: MixTap::PostFader,
        }],
        ..Default::default()
    };
    let src_b = make_src(src_b_id, "SrcB", mid_b, 11, -0.5, b_patch);

    let a_patch = MixPatch {
        output: Some(inner_id),
        sends: vec![MixSend {
            target: outer_id,
            db: -2.5,
            tap: MixTap::PreFader,
        }],
        ..Default::default()
    };
    let src_a = make_src(src_a_id, "SrcA", mid_a, 71, 0.4, a_patch);

    doc = doc.with_tracks(vec![
        Arc::new(outer_track),
        Arc::new(inner_track),
        Arc::new(fx_track),
        Arc::new(key_track),
        Arc::new(src_c),
        Arc::new(src_b),
        Arc::new(src_a),
    ]);

    let (rl, rr, r_taps) = render_rizz_with_taps(&doc, &pool, &lat_map, block, total_frames);
    let overrides = SpikeOverrides {
        latency_devices: lat_map.clone(),
        use_engine_pan: true,
        ordered_sum: true,
        ..Default::default()
    };
    let mut backend = ManifoldDawBackend::compile_with_taps(
        &doc,
        &pool,
        RATE,
        block,
        1,
        CompileLimits::default(),
        &overrides,
        vec![],
        total_frames,
    )
    .unwrap();

    // Verify compiled topological order matches dependency order (and differs from document order 0..7):
    // [KeyTrack(3), SrcC(4), SrcB(5), SrcA(6), InnerBus(1), FxReturn(2), OuterBus(0)].
    assert_eq!(backend.session.compiled_order, vec![3, 4, 5, 6, 1, 2, 0]);

    let (ml, mr) = backend.render(total_frames, block);
    assert_bit_exact("UP16 reversed-order master", &rl, &rr, &ml, &mr);
    for track in doc.tracks() {
        let (rtl, rtr) = &r_taps[&track.id()];
        let (mtl, mtr) = backend.export_track_tap(track.id(), total_frames).unwrap();
        assert_bit_exact(
            &format!("UP16 reversed-order tap({})", track.name()),
            rtl,
            rtr,
            &mtl,
            &mtr,
        );
    }

    // Dangling-route refusal: missing output, send.target, duck_from, and device_key.source
    // must ALL fail explicitly (never silently dropped by `filter_map`).
    let missing_id = TrackId::new();
    let bad_comp = DeviceSlot::new(
        DeviceId::new(),
        DeviceKind::Builtin(BuiltinKind::Compressor),
    );
    let bad_comp_id = bad_comp.id();
    for (case_name, bad_patch) in [
        (
            "dangling output",
            MixPatch {
                output: Some(missing_id),
                ..Default::default()
            },
        ),
        (
            "dangling send.target",
            MixPatch {
                sends: vec![MixSend {
                    target: missing_id,
                    db: -6.0,
                    tap: MixTap::PostFader,
                }],
                ..Default::default()
            },
        ),
        (
            "dangling duck_from",
            MixPatch {
                duck_from: Some(missing_id),
                ..Default::default()
            },
        ),
        (
            "dangling device_key.source",
            MixPatch {
                device_keys: vec![DeviceKey {
                    device: bad_comp_id,
                    source: missing_id,
                    tap: MixTap::PostFader,
                }],
                ..Default::default()
            },
        ),
    ] {
        let base_track =
            Track::new(TrackId::new(), "Bad", COLOR).with_devices(vec![Arc::new(bad_comp.clone())]);
        let bad_track = bad_patch.apply(&base_track).unwrap();
        let bad_doc = make_doc().with_tracks(vec![Arc::new(bad_track)]);
        let err = ManifoldDawBackend::compile(
            &bad_doc,
            &pool,
            RATE,
            block,
            1,
            CompileLimits::default(),
            &SpikeOverrides::default(),
            vec![],
        )
        .err()
        .unwrap_or_else(|| panic!("{case_name}: dangling route must be refused"));
        assert!(
            matches!(err, GraphError::InvalidPreparation),
            "{case_name}: expected InvalidPreparation, got {err:?}"
        );
    }
}
