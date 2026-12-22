//! Level 3.5 integration spike: RizzDAW Document + lifted `rizz-dsp` running on
//! `manifold-core::ExecutionPlan` with differential acceptance tests against
//! `rizz-engine` under RizzDAW's `alloc_guard`.

pub mod compiler;
pub mod mix_channel;
pub mod nodes;

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::sync::Arc;

    use manifold_core::graph::{CompileLimits, GraphError};
    use manifold_node::{
        CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
        NodeCapabilities,
    };
    use rizz_core::document::Blake3Hex;
    use rizz_core::plugin_api::{ParamEvent, PluginProcessor};
    use rizz_core::processor::Processor;
    use rizz_core::{
        BuiltinKind, Clip, ClipId, Db, DeviceId, DeviceKind, DeviceSlot, Document, MasterBus,
        MediaId, MediaRef, ParamValues, ProjectId, ProjectMeta, Rgb, Ticks, Track, TrackId,
    };
    use rizz_engine::alloc_guard::{CountingAllocator, assert_no_alloc};
    use rizz_engine::{
        DspProcessorFactory, EngineConfig, MediaBuffer, MediaProvider, NoPlugins, OfflineRenderer,
        ProcessorFactory, VecMediaBuffer, compile,
    };

    use crate::compiler::{ManifoldDawBackend, SpikeOverrides};
    use crate::nodes::{RizzPluginNode, TRACK_PARAM_VOLUME_DB};

    #[global_allocator]
    static ALLOC: CountingAllocator = CountingAllocator;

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

    struct Proj {
        doc: Document,
        pool: MemPool,
    }

    impl Proj {
        fn new() -> Self {
            let doc = Document::new(ProjectMeta::new(
                ProjectId::new(),
                "spike",
                "2026-12-22T00:00:00Z",
                "0.9.2",
            ));
            Self {
                doc,
                pool: MemPool::default(),
            }
        }

        fn add_media(&mut self, channels: Vec<Vec<f32>>) -> MediaId {
            let id = MediaId::new();
            let frames = channels[0].len() as u64;
            let ch = channels.len() as u16;
            let mref = MediaRef::new(
                id,
                "C:/fixtures/spike.wav",
                Blake3Hex::new("ab".repeat(32)).unwrap(),
                ch,
                RATE,
                frames,
            )
            .unwrap();
            self.doc = self.doc.clone().with_media(Arc::new(mref));
            self.pool
                .0
                .insert(id, Arc::new(VecMediaBuffer::new(channels)));
            id
        }

        fn add_track(&mut self, track: Track) -> TrackId {
            let id = track.id();
            let mut tracks = self.doc.tracks().to_vec();
            tracks.push(Arc::new(track));
            self.doc = self.doc.clone().with_tracks(tracks);
            id
        }

        fn render_rizz(
            &self,
            factory: &dyn ProcessorFactory,
            block: usize,
            frames: usize,
        ) -> (Vec<f32>, Vec<f32>) {
            let cfg = EngineConfig::new(RATE, block);
            let plan = Arc::new(compile(&self.doc, &self.pool, factory, &NoPlugins, cfg).unwrap());
            let mut r = OfflineRenderer::new(plan, block).unwrap();
            r.render(frames)
        }

        fn render_manifold(
            &self,
            overrides: &SpikeOverrides,
            block: usize,
            frames: usize,
        ) -> (Vec<f32>, Vec<f32>) {
            let mut backend = ManifoldDawBackend::compile(
                &self.doc,
                &self.pool,
                RATE,
                block,
                1,
                CompileLimits::default(),
                overrides,
                vec![],
            )
            .unwrap();
            let mut l = vec![0.0f32; frames];
            let mut r = vec![0.0f32; frames];
            let mut done = 0;
            while done < frames {
                let n = (frames - done).min(block);
                assert_no_alloc(|| {
                    backend.process_block(&mut l[done..done + n], &mut r[done..done + n])
                });
                done += n;
            }
            (l, r)
        }
    }

    fn make_track(name: &str) -> Track {
        Track::new(TrackId::new(), name, COLOR)
    }

    fn make_slot(kind: BuiltinKind) -> DeviceSlot {
        DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(kind))
    }

    fn make_clip(media: MediaId, start: i64, len: i64) -> Arc<Clip> {
        Arc::new(Clip::new(ClipId::new(), media, Ticks(start), Ticks(len)).unwrap())
    }

    fn sine_wave(freq: f32, len: usize, amp: f32) -> Vec<f32> {
        (0..len)
            .map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / RATE as f32).sin() * amp)
            .collect()
    }

    fn max_abs_diff(a: &[f32], b: &[f32]) -> f32 {
        a.iter()
            .zip(b)
            .map(|(x, y)| (x - y).abs())
            .fold(0.0f32, f32::max)
    }

    struct LatencyFactory(HashMap<DeviceId, usize>);
    impl ProcessorFactory for LatencyFactory {
        fn create(
            &self,
            kind: BuiltinKind,
            slot: &DeviceSlot,
        ) -> Result<Box<dyn Processor>, String> {
            if let Some(&lat) = self.0.get(&slot.id()) {
                return Ok(Box::new(rizz_dsp::LatencyTestDevice::new(lat as u32)));
            }
            DspProcessorFactory.create(kind, slot)
        }
    }

    #[test]
    fn diff_pan_volume_mute_solo_matches_rizz_engine() {
        let mut p = Proj::new();
        let m1 = p.add_media(vec![
            sine_wave(220.0, 48_000, 0.5),
            sine_wave(330.0, 48_000, 0.4),
        ]);
        let m2 = p.add_media(vec![sine_wave(440.0, 48_000, 0.3)]);
        let m3 = p.add_media(vec![sine_wave(660.0, 48_000, 0.6)]);

        let t1 = make_track("T1")
            .with_clips(vec![make_clip(m1, 0, 4 * BEAT)])
            .with_volume_db(Db::new(-4.5).unwrap())
            .unwrap()
            .with_pan(-0.35)
            .unwrap();
        let t2 = make_track("T2")
            .with_clips(vec![make_clip(m2, 0, 4 * BEAT)])
            .with_volume_db(Db::new(-2.0).unwrap())
            .unwrap()
            .with_pan(0.6)
            .unwrap();
        let t3 = make_track("T3 muted")
            .with_clips(vec![make_clip(m3, 0, 4 * BEAT)])
            .with_mute(true);

        p.add_track(t1);
        p.add_track(t2);
        p.add_track(t3);
        p.doc = p.doc.clone().with_master(Arc::new(
            MasterBus::new()
                .with_volume_db(Db::new(-3.0).unwrap())
                .unwrap(),
        ));

        let (rl, rr) = p.render_rizz(&DspProcessorFactory, 256, 8192);
        let (ml, mr) = p.render_manifold(&SpikeOverrides::default(), 256, 8192);

        let dl = max_abs_diff(&rl, &ml);
        let dr = max_abs_diff(&rr, &mr);
        assert!(dl < 1e-6 && dr < 1e-6, "pan/vol/mute diff L={dl} R={dr}");
    }

    #[test]
    fn diff_pdc_parallel_64_sample_latency_matches_rizz_engine() {
        let mut p = Proj::new();
        let mut imp = vec![0.0f32; 8192];
        imp[100] = 0.5;
        let m1 = p.add_media(vec![imp.clone()]);
        let m2 = p.add_media(vec![imp]);

        let lat_slot = make_slot(BuiltinKind::GainPan);
        let lat_id = lat_slot.id();
        let t1 = make_track("Latent64")
            .with_clips(vec![make_clip(m1, 0, BEAT)])
            .with_pan(-1.0)
            .unwrap()
            .with_devices(vec![Arc::new(lat_slot)]);
        let t2 = make_track("Dry0")
            .with_clips(vec![make_clip(m2, 0, BEAT)])
            .with_pan(-1.0)
            .unwrap();
        p.add_track(t1);
        p.add_track(t2);

        let mut lat_map = HashMap::new();
        lat_map.insert(lat_id, 64usize);
        let rizz_factory = LatencyFactory(lat_map.clone());
        let overrides = SpikeOverrides {
            latency_devices: lat_map,
            ..Default::default()
        };

        let (rl, rr) = p.render_rizz(&rizz_factory, 128, 1024);
        let (ml, mr) = p.render_manifold(&overrides, 128, 1024);

        // Both impulses must land aligned at 100 + 64 = 164 with amplitude 1.0.
        assert!(
            (ml[164] - 1.0).abs() < 1e-6,
            "expected 1.0 at 164, got {}",
            ml[164]
        );
        let dl = max_abs_diff(&rl, &ml);
        let dr = max_abs_diff(&rr, &mr);
        assert!(dl < 1e-6 && dr < 1e-6, "PDC diff L={dl} R={dr}");
    }

    #[test]
    fn diff_multi_track_lifted_rizz_dsp_chain_matches_rizz_engine() {
        let mut p = Proj::new();
        let m1 = p.add_media(vec![
            sine_wave(110.0, 96_000, 0.5),
            sine_wave(165.0, 96_000, 0.45),
        ]);
        let m2 = p.add_media(vec![
            sine_wave(330.0, 96_000, 0.35),
            sine_wave(440.0, 96_000, 0.35),
        ]);
        let m3 = p.add_media(vec![sine_wave(550.0, 96_000, 0.25)]);

        let filter = make_slot(BuiltinKind::Filter)
            .with_params(ParamValues::new().with("cutoff_hz", 1200.0).with("q", 1.2));
        let comp = make_slot(BuiltinKind::Compressor).with_params(
            ParamValues::new()
                .with("threshold_db", -12.0)
                .with("ratio", 4.0),
        );
        let delay = make_slot(BuiltinKind::Delay);
        let reverb = make_slot(BuiltinKind::Reverb);
        let eq = make_slot(BuiltinKind::Equalizer);
        let master_lim = make_slot(BuiltinKind::Limiter);

        p.add_track(
            make_track("Bass")
                .with_clips(vec![make_clip(m1, 0, 4 * BEAT)])
                .with_devices(vec![Arc::new(filter), Arc::new(comp)]),
        );
        p.add_track(
            make_track("Keys")
                .with_clips(vec![make_clip(m2, 0, 4 * BEAT)])
                .with_devices(vec![Arc::new(eq), Arc::new(delay)]),
        );
        p.add_track(
            make_track("Pad")
                .with_clips(vec![make_clip(m3, 0, 4 * BEAT)])
                .with_devices(vec![Arc::new(reverb)]),
        );
        p.doc = p.doc.clone().with_master(Arc::new(
            MasterBus::new().with_devices(vec![Arc::new(master_lim)]),
        ));

        let (rl, rr) = p.render_rizz(&DspProcessorFactory, 256, 24_000);
        let (ml, mr) = p.render_manifold(&SpikeOverrides::default(), 256, 24_000);

        let dl = max_abs_diff(&rl, &ml);
        let dr = max_abs_diff(&rr, &mr);
        assert!(
            dl < 1e-5 && dr < 1e-5,
            "lifted rizz-dsp chain diff L={dl} R={dr}"
        );
    }

    #[test]
    fn diff_split_block_determinism_r_eng_06() {
        let mut p = Proj::new();
        let m1 = p.add_media(vec![
            sine_wave(220.0, 16_384, 0.45),
            sine_wave(330.0, 16_384, 0.45),
        ]);
        let filter =
            make_slot(BuiltinKind::Filter).with_params(ParamValues::new().with("cutoff_hz", 900.0));
        let comp = make_slot(BuiltinKind::Compressor);
        p.add_track(
            make_track("Det")
                .with_clips(vec![make_clip(m1, 0, 2 * BEAT)])
                .with_devices(vec![Arc::new(filter), Arc::new(comp)]),
        );

        let (l_512, r_512) = p.render_manifold(&SpikeOverrides::default(), 512, 4096);
        let (l_128, r_128) = p.render_manifold(&SpikeOverrides::default(), 128, 4096);

        let mut odd = ManifoldDawBackend::compile(
            &p.doc,
            &p.pool,
            RATE,
            512,
            1,
            CompileLimits::default(),
            &SpikeOverrides::default(),
            vec![],
        )
        .unwrap();
        let mut l_odd = vec![0.0f32; 4096];
        let mut r_odd = vec![0.0f32; 4096];
        let sizes = [73usize, 199, 240];
        let mut pos = 0;
        let mut si = 0;
        while pos < 4096 {
            let n = sizes[si % sizes.len()].min(4096 - pos);
            assert_no_alloc(|| {
                odd.process_block(&mut l_odd[pos..pos + n], &mut r_odd[pos..pos + n])
            });
            pos += n;
            si += 1;
        }

        assert_eq!(l_512, l_128, "1x512 vs 4x128 must be bit-identical");
        assert_eq!(r_512, r_128);
        assert_eq!(
            l_512, l_odd,
            "1x512 vs odd prime blocks must be bit-identical"
        );
        assert_eq!(r_512, r_odd);
    }

    #[test]
    fn zero_alloc_live_swap_preserves_pdc_and_dsp_state() {
        let mut p = Proj::new();
        let m1 = p.add_media(vec![sine_wave(180.0, 16_384, 0.4)]);
        let m2 = p.add_media(vec![sine_wave(360.0, 16_384, 0.3)]);
        let lat_slot = make_slot(BuiltinKind::GainPan);
        let lat_id = lat_slot.id();
        let rev_slot = make_slot(BuiltinKind::Reverb);
        p.add_track(
            make_track("Latent")
                .with_clips(vec![make_clip(m1, 0, 2 * BEAT)])
                .with_devices(vec![Arc::new(lat_slot), Arc::new(rev_slot)]),
        );
        p.add_track(make_track("Dry").with_clips(vec![make_clip(m2, 0, 2 * BEAT)]));

        let mut lat_map = HashMap::new();
        lat_map.insert(lat_id, 64usize);
        let overrides = SpikeOverrides {
            latency_devices: lat_map,
            ..Default::default()
        };

        let mut continuous = ManifoldDawBackend::compile(
            &p.doc,
            &p.pool,
            RATE,
            128,
            1,
            CompileLimits::default(),
            &overrides,
            vec![],
        )
        .unwrap();
        let mut swapped = ManifoldDawBackend::compile(
            &p.doc,
            &p.pool,
            RATE,
            128,
            1,
            CompileLimits::default(),
            &overrides,
            vec![],
        )
        .unwrap();

        let mut cl = vec![0.0f32; 1024];
        let mut cr = vec![0.0f32; 1024];
        let mut sl = vec![0.0f32; 1024];
        let mut sr = vec![0.0f32; 1024];

        for b in 0..4 {
            let s = b * 128;
            continuous.process_block(&mut cl[s..s + 128], &mut cr[s..s + 128]);
            assert_no_alloc(|| swapped.process_block(&mut sl[s..s + 128], &mut sr[s..s + 128]));
        }

        let mut candidate = crate::compiler::compile_document(
            &p.doc,
            &p.pool,
            RATE,
            128,
            2,
            CompileLimits::default(),
            &overrides,
            vec![],
        )
        .unwrap();
        candidate.cursor.set(swapped.session.cursor.get());
        let transferred = assert_no_alloc(|| {
            candidate
                .plan
                .transfer_live_state_from(&mut swapped.session.plan)
        });
        assert!(
            transferred >= 4,
            "expected track strips + devices transferred"
        );
        swapped.session = candidate;

        for b in 4..8 {
            let s = b * 128;
            continuous.process_block(&mut cl[s..s + 128], &mut cr[s..s + 128]);
            assert_no_alloc(|| swapped.process_block(&mut sl[s..s + 128], &mut sr[s..s + 128]));
        }

        let dl = max_abs_diff(&cl[512..], &sl[512..]);
        let dr = max_abs_diff(&cr[512..], &sr[512..]);
        assert!(dl < 1e-6 && dr < 1e-6, "swap discontinuity L={dl} R={dr}");
    }

    #[test]
    fn parameter_transaction_ring_sample_offset_and_stale_gen_rejection() {
        let mut p = Proj::new();
        let m = p.add_media(vec![vec![0.5f32; 4096]]);
        let tid = p.add_track(
            make_track("DC")
                .with_clips(vec![make_clip(m, 0, BEAT)])
                .with_pan(-1.0)
                .unwrap(),
        );
        let mut backend = ManifoldDawBackend::compile(
            &p.doc,
            &p.pool,
            RATE,
            256,
            7,
            CompileLimits::default(),
            &SpikeOverrides::default(),
            vec![],
        )
        .unwrap();
        let strip_node = backend.session.track_strip_nodes[&tid];

        backend
            .transactions
            .submit_single(
                6,
                0,
                manifold_native::parameter_transactions::ParameterEdit {
                    node: strip_node,
                    param_id: TRACK_PARAM_VOLUME_DB,
                    value: -150.0,
                },
            )
            .unwrap();
        backend
            .submit_param(strip_node, TRACK_PARAM_VOLUME_DB, -150.0, 37)
            .unwrap();

        let mut l = vec![0.0f32; 256];
        let mut r = vec![0.0f32; 256];
        assert_no_alloc(|| backend.process_block(&mut l, &mut r));

        assert!((l[0] - 0.5).abs() < 1e-6);
        assert!((l[36] - 0.5).abs() < 1e-6);
        assert!(
            l[37] < 0.5 && l[255] < l[37],
            "expected ramp starting at sample 37"
        );
        let stats = backend.transactions.stats();
        assert_eq!(stats.rejected_stale, 1);
        assert_eq!(stats.accepted_transactions, 1);
    }

    #[test]
    fn non_sync_external_plugin_processor_hosts_and_transfers_without_locks() {
        struct NonSyncFakeClap {
            calls: Cell<u64>,
            gain: f32,
        }
        impl PluginProcessor for NonSyncFakeClap {
            fn process(
                &mut self,
                inputs: &[&[f32]],
                outputs: &mut [&mut [f32]],
                frames: usize,
                _events: &[ParamEvent],
            ) {
                self.calls.set(self.calls.get() + 1);
                for i in 0..frames {
                    outputs[0][i] = inputs[0][i] * self.gain;
                    outputs[1][i] = inputs[1][i] * self.gain;
                }
            }
        }
        struct FakeClapFactory(CustomNodeSpec);
        impl CustomNodeFactory for FakeClapFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn capabilities(&self) -> NodeCapabilities {
                NodeCapabilities {
                    transfers_live_state: true,
                    ..NodeCapabilities::NONE
                }
            }
            fn prepare(
                &self,
                _cfg: &CustomNodeConfig,
                _sr: f32,
                max_frames: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(RizzPluginNode::new(
                    "test.clap.gain".into(),
                    Box::new(NonSyncFakeClap {
                        calls: Cell::new(0),
                        gain: 0.25,
                    }),
                    0,
                    true,
                    max_frames,
                )))
            }
        }

        let spec = Arc::new(CustomNodeSpec {
            type_id: "rizz/clap/test.gain".into(),
            display_name: "Fake CLAP".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        });

        let mut p = Proj::new();
        let m = p.add_media(vec![vec![0.8f32; 2048]]);
        let slot = make_slot(BuiltinKind::GainPan);
        let slot_id = slot.id();
        p.add_track(
            make_track("ClapTrack")
                .with_clips(vec![make_clip(m, 0, BEAT)])
                .with_pan(-1.0)
                .unwrap()
                .with_devices(vec![Arc::new(slot)]),
        );
        let mut overrides = SpikeOverrides::default();
        overrides
            .custom_nodes
            .insert(slot_id, (Arc::clone(&spec), CustomNodeConfig::new()));

        let mut backend = ManifoldDawBackend::compile(
            &p.doc,
            &p.pool,
            RATE,
            128,
            1,
            CompileLimits::default(),
            &overrides,
            vec![Arc::new(FakeClapFactory((*spec).clone()))],
        )
        .unwrap();

        let mut l = vec![0.0f32; 128];
        let mut r = vec![0.0f32; 128];
        assert_no_alloc(|| backend.process_block(&mut l, &mut r));
        assert!((l[0] - 0.2).abs() < 1e-6);

        let mut lat_overrides = SpikeOverrides::default();
        lat_overrides.latency_devices.insert(slot_id, 50_000);
        let m2 = p.add_media(vec![vec![0.1f32; 2048]]);
        p.add_track(make_track("Dry").with_clips(vec![make_clip(m2, 0, BEAT)]));
        let err = ManifoldDawBackend::compile(
            &p.doc,
            &p.pool,
            RATE,
            128,
            1,
            CompileLimits {
                max_pdc_bytes: Some(1024),
            },
            &lat_overrides,
            vec![],
        )
        .err();
        assert!(matches!(err, Some(GraphError::PdcBudgetExceeded { .. })));
    }

    #[test]
    fn manifold_pack_fx_coexists_with_lifted_rizz_dsp_in_same_graph() {
        let mut p = Proj::new();
        let m = p.add_media(vec![
            sine_wave(220.0, 16_384, 0.4),
            sine_wave(220.0, 16_384, 0.4),
        ]);

        let mut fx_reg = manifold_node::NodeRegistry::new();
        manifold_pack_fx::register_all(&mut fx_reg).unwrap();
        let shimmer_factory = Arc::clone(fx_reg.get("manifold/shimmer").unwrap());
        let shimmer_spec = Arc::new(shimmer_factory.spec().clone());

        let rizz_filter = make_slot(BuiltinKind::Filter);
        let manifold_shimmer_slot = make_slot(BuiltinKind::GainPan);
        let shimmer_id = manifold_shimmer_slot.id();

        p.add_track(
            make_track("Hybrid")
                .with_clips(vec![make_clip(m, 0, 2 * BEAT)])
                .with_devices(vec![Arc::new(rizz_filter), Arc::new(manifold_shimmer_slot)]),
        );

        let mut overrides = SpikeOverrides::default();
        overrides
            .custom_nodes
            .insert(shimmer_id, (shimmer_spec, CustomNodeConfig::new()));

        let mut backend = ManifoldDawBackend::compile(
            &p.doc,
            &p.pool,
            RATE,
            256,
            1,
            CompileLimits::default(),
            &overrides,
            vec![shimmer_factory],
        )
        .unwrap();

        let mut l = vec![0.0f32; 2048];
        let mut r = vec![0.0f32; 2048];
        for b in 0..8 {
            let s = b * 256;
            assert_no_alloc(|| backend.process_block(&mut l[s..s + 256], &mut r[s..s + 256]));
        }
        assert!(l.iter().all(|x| x.is_finite()) && r.iter().all(|x| x.is_finite()));
        assert!(
            l.iter().any(|x| x.abs() > 1e-3),
            "expected non-silent hybrid output"
        );
    }
}
