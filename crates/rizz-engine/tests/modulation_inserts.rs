//! M2: verify actual insert input values, separate from the processor smoother.
mod common;
use common::*;
use rizz_core::engine_api::EngineCommandSink;
use rizz_core::processor::{ParamBlock, Processor};
use rizz_core::{BuiltinKind, DeviceId, ParamValues, Passthrough, Track};
use rizz_engine::automation::{Lane, Lanes, Parameter, Point, Shape};
use rizz_engine::{DspProcessorFactory, NoPlugins, OfflineRenderer, compile, modulators::KEY};
use serde_json::{Value, json};
use std::sync::Arc;

#[test]
fn registered_formant_tracks_synced_morph_across_host_block_sizes() {
    if rizz_dsp::builtin_params(BuiltinKind::Formant).is_empty() {
        assert!(!rizz_dsp::available_builtins().any(|k| k == BuiltinKind::Formant));
        return;
    }
    let mut p = Proj::new();
    let media = p.mono((0..24000).map(|i| (i % 127) as f32 / 160. - 0.4).collect());
    let vowel = builtin(BuiltinKind::Formant).with_params(ParamValues::new().with("morph", 0.5));
    let id = vowel.id();
    let owner = hard_left(track(vec![clip(media, 0, BEAT)])).with_devices(vec![vowel.into()]);
    p.add_track(owner.clone());
    let play = |p: &Proj, block| {
        let plan = fresh(p, block);
        assert_eq!(plan.device_available(id), Some(true));
        assert!(
            plan.report().warnings.is_empty(),
            "{:?}",
            plan.report().warnings
        );
        guarded(&mut OfflineRenderer::new(plan, block).unwrap(), 24000)
    };
    let dry = play(&p, 256);
    p.replace_track(modulated(owner, vec![slot(1, &[id], "morph", 0.5)]));
    let swept = play(&p, 256);
    assert!(swept.iter().all(|x| x.is_finite()));
    let (windows, tail) = swept.as_chunks::<1500>();
    let (reference, dry_tail) = dry.as_chunks::<1500>();
    assert!(tail.is_empty() && dry_tail.is_empty());
    assert_eq!((windows.len(), reference.len()), (16, 16));
    for (a, b) in windows.iter().zip(reference) {
        assert!(a.iter().zip(b).any(|(x, y)| (x - y).abs() > 0.001));
    }
    for block in [64, 480, 512, 4096] {
        assert!(swept == play(&p, block), "morph differs at block {block}");
    }
}

#[test]
fn formant_square_tracks_both_sides_of_every_half_period() {
    use rizz_persist::{Extensions, ParamCodec, decode_rizz, encode_rizz};

    // Bind modeled numbers and enum tokens to the enabled registry as the
    // project frontends do. NoCodec would preserve morph as an unknown field.
    struct Registry;
    impl ParamCodec for Registry {
        fn models_number(&self, ty: &str, key: &str) -> bool {
            BuiltinKind::from_type_str(ty)
                .is_some_and(|kind| rizz_dsp::builtin_params(kind).iter().any(|d| d.key == key))
        }
        fn choices(&self, ty: &str, key: &str) -> Option<&'static [&'static str]> {
            let kind = BuiltinKind::from_type_str(ty)?;
            let d = rizz_dsp::builtin_params(kind)
                .iter()
                .find(|d| d.key == key)?;
            d.is_discrete().then_some(d.choices)
        }
    }

    if rizz_dsp::builtin_params(BuiltinKind::Formant).is_empty() {
        assert!(!rizz_dsp::available_builtins().any(|k| k == BuiltinKind::Formant));
        return;
    }
    let mut p = Proj::new();
    let media = p.mono((0..24000).map(|i| (i % 127) as f32 / 160. - 0.4).collect());
    let vowel = builtin(BuiltinKind::Formant).with_params(ParamValues::new().with("morph", 0.5));
    let id = vowel.id();
    let owner = hard_left(track(vec![clip(media, 0, BEAT)])).with_devices(vec![vowel.into()]);
    p.add_track(modulated(owner, vec![slot(1, &[id], "morph", 0.5)]));
    let mut original = OfflineRenderer::new(fresh(&p, 256), 256).unwrap();
    let reference = guarded(&mut original, 24000);
    assert!(reference.iter().any(|x| x.abs() > 0.001));
    let bytes = encode_rizz(&p.doc, &Extensions::default(), &Registry).unwrap();
    let loaded = decode_rizz(&bytes, &Registry).unwrap();
    assert!(
        !loaded.read_only && loaded.warnings.is_empty(),
        "{:?}",
        loaded.warnings
    );
    p.doc = Arc::unwrap_or_clone(loaded.document);

    // At 120 bpm and 48 kHz a quarter note lasts 24000 frames. The
    // transport-synced 1/64 square has 16 cycles, starting high. Probe
    // the target, not the smoothed response, on each side of every edge.
    for block in [64, 480, 512, 4096] {
        let plan = fresh(&p, block);
        assert_eq!(plan.device_available(id), Some(true));
        let mut driver = OfflineRenderer::new(plan.clone(), block).unwrap();
        let mut pcm = Vec::with_capacity(24000);
        for half in 0..32 {
            let expected = if half % 2 == 0 { 1.0 } else { 0.0 };
            for frames in [1, 749] {
                pcm.extend(guarded(&mut driver, frames));
                assert_eq!(
                    plan.modulation_reading(id, "morph").unwrap().target_plain,
                    Some(expected),
                    "frame {}, block {block}",
                    pcm.len() - 1
                );
            }
        }
        assert!(pcm == reference, "reloaded morph differs at block {block}");
    }
}

fn moving_filter() -> Proj {
    let mut p = Proj::new();
    let media = p.mono((0..24000).map(|i| (i % 127) as f32 / 160. - 0.4).collect());
    let filter = builtin(BuiltinKind::Filter).with_params(ParamValues::new().with("freq_hz", 900.));
    let mut target = slot(1, &[filter.id()], "freq_hz", 0.3);
    target["source"] = json!({"type":"lfo","shape":"sine","sync":"1/8T","retrigger":"transport"});
    let strip = hard_left(track(vec![clip(media, 0, BEAT)]))
        .with_devices(vec![builtin(BuiltinKind::Shaper).into(), filter.into()]);
    p.add_track(modulated(strip, vec![target]));
    p
}

struct LivePatch;
impl rizz_engine::adapters::ProcessorFactory for LivePatch {
    fn create(
        &self,
        kind: BuiltinKind,
        _: &rizz_core::DeviceSlot,
    ) -> Result<Box<dyn Processor>, String> {
        if kind == BuiltinKind::Compressor {
            return Ok(Box::new(LatencyProc::new(64)));
        }
        rizz_dsp::create_builtin(kind).map_err(str::to_owned)
    }
    fn forge_patch(
        &self,
        _: &rizz_core::Document,
        t: &Track,
        _: &rizz_engine::forge_score::Prepared,
    ) -> Result<rizz_engine::forge_node::Patch, &'static str> {
        let slot = t.native_instrument().ok_or("missing slot")?;
        rizz_engine::forge_patch::RecipeBanks::default()
            .bind(&slot.patch_json)
            .map_err(|_| "bad patch")
    }
}

fn instrument(p: &mut Proj, depth: f64) -> Track {
    use rizz_engine::forge_score;
    let id = DeviceId::new();
    let media = p.mono(dc(0., 96000));
    let backing = p.add_media(vec![dc(0.25, 96000), dc(0., 96000)]);
    let pattern = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
        "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic",
        "notes":[{"start":0,"duration":1920,"key":48,"velocity":100}]}}});
    let original =
        clip(media, 0, BAR).with_passthrough(Passthrough::from_json(pattern.to_string()));
    let score = forge_score::extension(
        &p.doc,
        id,
        &[original],
        rizz_core::document::Blake3Hex::new("cd".repeat(32)).unwrap(),
    )
    .unwrap();
    let wrapper = clip(backing, 0, BAR).with_passthrough(Passthrough::from_json(
        json!({(forge_score::KEY):score}).to_string(),
    ));
    let patch = json!({"version":1,"set":{"osc1.level":0.25},"route":[{"source":"constant","dest":"osc1.level","slot":1,"depth":depth}]});
    hard_left(track(vec![wrapper]))
        .with_solo(true)
        .with_native_instrument(Some(rizz_core::NativeInstrumentSlot {
            id,
            enabled: true,
            patch_json: patch.to_string(),
        }))
}

fn voice_pcm(p: &Proj, block: usize, delay: usize) -> Vec<f32> {
    let plan = compile(&p.doc, &p.media, &LivePatch, &NoPlugins, cfg(block)).unwrap();
    assert!(
        plan.report().warnings.is_empty(),
        "{:?}",
        plan.report().warnings
    );
    assert_eq!(plan.output_latency(), delay);
    let mut player = OfflineRenderer::new(Arc::new(plan), block).unwrap();
    let pcm = guarded(&mut player, 5000 + delay);
    assert!(pcm[..delay].iter().all(|&x| x == 0.));
    pcm[delay..].to_vec()
}

#[test]
fn forge_combines_unclamped_track_and_voice_offsets_before_smoothing() {
    // 0.25 + (0.75 + 0.75) - 1 = 0.75. A premature clamp gives silence.
    let mut reference = Proj::new();
    let voice = instrument(&mut reference, 0.5);
    reference.add_track(voice);
    let expected = voice_pcm(&reference, 256, 0);
    assert!(expected.iter().any(|x| x.abs() > 0.01));
    let mut p = Proj::new();
    let voice = instrument(&mut p, -1.);
    let step = json!({"value":1,"glide":0,"probability":1});
    let routes=[7,1].map(|slot|json!({"slot":slot,"source":{"type":"steps","sync":"1/4","swing":0,"steps":[step,step]},"targets":[{"param":"forge.osc1.level","polarity":"bipolar","depth":0.75}]}));
    p.add_track(modulated(voice, routes.into()));
    for block in [64, 480, 4096] {
        assert_eq!(voice_pcm(&p, block, 0), expected);
    }
}

#[test]
fn forge_follower_delays_the_voice_clock_and_ignores_unavailable_controls() {
    let mut p = Proj::new();
    let voice = instrument(&mut p, 0.);
    let media = p.mono((0..24000).map(|i| if i < 731 { 0. } else { 0.5 }).collect());
    let key = hard_left(track(vec![clip(media, 0, BEAT)]));
    let mut route = follower(key.id(), DeviceId::new());
    route["targets"][0] = json!({"param":"forge.osc1.level","polarity":"unipolar","depth":1});
    p.add_track(modulated(voice.clone(), vec![route.clone()]));
    p.add_track(key.clone());
    let expected = voice_pcm(&p, 256, 0);
    p.replace_track(key.with_devices(vec![builtin(BuiltinKind::Compressor).into()]));
    for block in [64, 480, 4096] {
        assert_eq!(voice_pcm(&p, block, 64), expected);
    }
    route["targets"][0]["param"] = json!("forge.osc1.unison");
    p.replace_track(modulated(voice, vec![route]));
    let dry = voice_pcm(&p, 256, 64);
    assert_eq!(&dry[..731], &expected[..731]);
    assert_ne!(&dry[1000..], &expected[1000..]);
}

fn fresh(p: &Proj, block: usize) -> Arc<rizz_engine::RenderPlan> {
    Arc::new(
        compile(
            &p.doc,
            &p.media,
            &DspProcessorFactory::new(),
            &NoPlugins,
            cfg(block),
        )
        .unwrap(),
    )
}

fn guarded(driver: &mut OfflineRenderer, n: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0.; n], vec![0.; n]);
    assert_no_alloc(|| driver.render_into(&mut l, &mut r));
    assert!(!driver.engine_mut().is_faulted());
    assert!(r.iter().all(|x| *x == 0.));
    l
}

#[test]
fn prepared_filter_matches_linear_pcm_including_delay_and_subsequent_edit() {
    let mut p = moving_filter();
    let mut straight = OfflineRenderer::new(fresh(&p, 256), 256).unwrap();
    let reference = guarded(&mut straight, 18000);
    assert!(reference[12000..].iter().any(|x| x.abs() > 0.05));
    // A worker that followed this loop would never reach the requested prefix.
    p.set_loop(0, 240);
    for block in [64, 256, 480, 512, 4096] {
        let mut live = OfflineRenderer::new(fresh(&p, block), block).unwrap();
        guarded(&mut live, 977);
        let prepared = live
            .handle_mut()
            .request_playback(Arc::new(p.doc.clone()), 42, 12347)
            .prepare(&p.media)
            .unwrap();
        live.handle_mut().submit_prepared(prepared, 42).unwrap();
        let actual = guarded(&mut live, 2049);
        assert_eq!(actual, reference[12347..14396]);
        assert_eq!(live.engine_mut().position_samples(), 14396);
        // Normal swaps must still transfer the restored filter and PDC state.
        live.handle_mut().submit_plan(fresh(&p, block)).unwrap();
        assert_eq!(guarded(&mut live, 1500), reference[14396..15896]);
        assert_eq!(live.retired().drain(), 2);
    }
}

#[test]
fn prepared_jobs_reject_wrong_revision_engine_and_superseded_transport() {
    use rizz_core::{Ticks, engine_api::TransportCmd};
    use rizz_engine::SeekError;
    let p = moving_filter();
    let mut a = OfflineRenderer::new(fresh(&p, 64), 64).unwrap();
    let mut b = OfflineRenderer::new(fresh(&p, 64), 64).unwrap();
    let request = |r: &mut OfflineRenderer| {
        r.handle_mut()
            .request_playback(Arc::new(p.doc.clone()), 3, 1300)
    };
    let job = request(&mut a);
    let ready = request(&mut a).prepare(&p.media).unwrap();
    assert!(matches!(job.prepare(&p.media), Err(SeekError::Stale)));
    assert_eq!(
        a.handle_mut().submit_prepared(ready, 4),
        Err(SeekError::Stale)
    );
    let foreign = request(&mut a).prepare(&p.media).unwrap();
    let _local = request(&mut b);
    assert_eq!(
        b.handle_mut().submit_prepared(foreign, 3),
        Err(SeekError::Stale)
    );
    guarded(&mut a, 64);
    let original = a.engine_mut().active_plan().unwrap().generation();
    let ready = request(&mut a).prepare(&p.media).unwrap();
    a.handle_mut().submit_prepared(ready, 3).unwrap();
    a.handle_mut()
        .transport(TransportCmd::Seek(Ticks(20)))
        .unwrap();
    guarded(&mut a, 64);
    assert_eq!(a.engine_mut().position_samples(), 564);
    assert_eq!(a.engine_mut().active_plan().unwrap().generation(), original);
    let ready = request(&mut a).prepare(&p.media).unwrap();
    a.handle_mut().submit_prepared(ready, 3).unwrap();
    let edit = fresh(&p, 64);
    a.handle_mut().submit_plan(edit.clone()).unwrap();
    guarded(&mut a, 64);
    assert_eq!(
        a.engine_mut().active_plan().unwrap().generation(),
        edit.generation()
    );
    assert_eq!(a.engine_mut().position_samples(), 628);
    assert_eq!(a.retired().drain(), 3);
}

#[test]
fn prepared_retirement_pressure_and_cancellation_never_release_on_callback() {
    use rizz_engine::SeekError;
    let p = moving_filter();
    let mut config = cfg(64);
    config.retire_queue_capacity = 1;
    let plan = compile(
        &p.doc,
        &p.media,
        &DspProcessorFactory::new(),
        &NoPlugins,
        config,
    )
    .unwrap();
    let mut live = OfflineRenderer::new(Arc::new(plan), 64).unwrap();
    guarded(&mut live, 10);
    let queue = |live: &mut OfflineRenderer, at| {
        let ready = live
            .handle_mut()
            .request_playback(Arc::new(p.doc.clone()), 5, at)
            .prepare(&p.media)
            .unwrap();
        live.handle_mut().submit_prepared(ready, 5)
    };
    for at in [100, 200] {
        queue(&mut live, at).unwrap();
        guarded(&mut live, 10);
        assert_eq!(live.engine_mut().position_samples(), at + 10);
    }
    assert!(live.engine_mut().has_held_plan());
    queue(&mut live, 300).unwrap();
    guarded(&mut live, 10);
    assert_eq!(live.engine_mut().position_samples(), 220);
    assert_eq!(queue(&mut live, 400), Err(SeekError::QueueFull));
    live.handle_mut().cancel_prepared();
    assert_eq!(live.retired().drain(), 1);
    guarded(&mut live, 10);
    assert_eq!(live.engine_mut().position_samples(), 230);
    assert_eq!(live.retired().drain(), 1);
    guarded(&mut live, 10);
    assert_eq!(live.retired().drain(), 1);
    assert!(!live.engine_mut().has_held_plan());
    queue(&mut live, 0).unwrap();
    guarded(&mut live, 10);
    assert_eq!(live.engine_mut().position_samples(), 10);
}

#[test]
fn prepared_prefix_bound_and_hosted_slots_fail_closed() {
    use rizz_engine::{Engine, SeekError};
    let mut p = moving_filter();
    let mut handle = Engine::create(cfg(64)).unwrap().handle;
    let long = handle.request_playback(Arc::new(p.doc.clone()), 0, 600 * i64::from(SR) + 1);
    assert!(matches!(
        long.prepare(&p.media),
        Err(SeekError::Unsupported)
    ));
    p.add_track(track(vec![]).with_devices(vec![plugin_slot("unsupported").into()]));
    let plugin = handle.request_playback(Arc::new(p.doc), 1, 0);
    assert!(matches!(
        plugin.prepare(&p.media),
        Err(SeekError::Unsupported)
    ));
}

struct ReadPan;
struct RackProbe;
impl rizz_engine::ProcessorFactory for RackProbe {
    fn create(
        &self,
        kind: BuiltinKind,
        _: &rizz_core::DeviceSlot,
    ) -> Result<Box<dyn Processor>, String> {
        match kind {
            BuiltinKind::GainPan => Ok(Box::new(ReadPan)),
            BuiltinKind::Compressor => Ok(Box::new(LatencyProc::new(64))),
            _ => Err("Unexpected rack stage".into()),
        }
    }
}

fn rack_owner(p: &mut Proj) -> Track {
    use rizz_engine::mix::{MusicRack, RackChain, RackControl, RackStage};
    let chain = |delay: bool| {
        let mut stages = Vec::new();
        if delay {
            stages.push(RackStage {
                kind: BuiltinKind::Compressor,
                enabled: true,
                params: Default::default(),
            });
        }
        stages.push(RackStage {
            kind: BuiltinKind::GainPan,
            enabled: true,
            params: [(
                "pan".into(),
                RackControl {
                    value: 0.,
                    mapping: Some((7, 0.5, -0.5)),
                },
            )]
            .into(),
        });
        RackChain {
            name: "Layer".into(),
            mute: false,
            gain_db: 0.,
            pan: -1.,
            tone: serde_json::from_value(json!("Silk")).unwrap(),
            keys: [0, 127],
            velocities: [1, 127],
            transpose: 0,
            swing: 0.,
            beats: 1,
            stages,
        }
    };
    let rack = MusicRack {
        version: 1,
        name: "Probe".into(),
        bypass: false,
        instrument: false,
        labels: Default::default(),
        macros: [0.25; 8],
        chains: vec![chain(false), chain(true)],
    };
    let media = p.mono(dc(0., 24000));
    track(vec![clip(media, 0, BEAT)])
        .with_solo(true)
        .with_passthrough(Passthrough::from_json(
            json!({(MusicRack::KEY):rack}).to_string(),
        ))
}

fn rack_pcm(p: &Proj, block: usize) -> Vec<f32> {
    let plan = compile(&p.doc, &p.media, &RackProbe, &NoPlugins, cfg(block)).unwrap();
    assert_eq!(plan.output_latency(), 64);
    let mut driver = OfflineRenderer::new(Arc::new(plan), block).unwrap();
    guarded(&mut driver, 2048)
}

#[test]
fn rack_maps_one_clamped_macro_to_reversed_ranges_at_each_stage_clock() {
    let mut p = Proj::new();
    let owner = rack_owner(&mut p);
    let slots=[(7,-0.5),(1,1.)].map(|(slot,depth)|json!({"slot":slot,"source":{"type":"lfo","shape":"square","sync":"1/64","retrigger":"transport"},"targets":[{"param":"rack.macro.8","depth":depth,"polarity":"bipolar"}]}));
    p.add_track(modulated(owner.clone(), slots.into()));
    // At 120 BPM a half-period is 750 samples. Two equal lanes sum to
    // 2*(.5-.75) before the edge and 2*(.5-0) after the edge.
    for block in [64, 256, 480, 512, 4096] {
        let pcm = rack_pcm(&p, block);
        assert!(pcm[64..814].iter().all(|&v| v == -0.5));
        assert!(pcm[814..1564].iter().all(|&v| v == 1.));
    }
    p.replace_track(owner);
    assert_eq!(rack_pcm(&p, 256)[100], 0.5);
}

#[test]
fn rack_shared_follower_advances_once_and_feedback_or_unmapped_slots_are_dormant() {
    let mut p = Proj::new();
    let owner = rack_owner(&mut p);
    let media = p.mono(dc(1., 24000));
    let key = hard_left(track(vec![clip(media, 0, BEAT)]));
    let mut route = follower(key.id(), DeviceId::new());
    route["targets"][0] = json!({"param":"rack.macro.8","depth":0.5,"polarity":"unipolar"});
    p.add_track(modulated(owner.clone(), vec![route.clone()]));
    p.add_track(key);
    for block in [64, 480, 4096] {
        let pcm = rack_pcm(&p, block);
        assert!(
            (pcm[111] - (0.5 - 10_f32.powf(-3. / 20.))).abs() < 1e-5,
            "{}",
            pcm[111]
        );
    }
    let mut unused = route.clone();
    unused["targets"][0]["param"] = json!("rack.macro.1");
    route["source"]["from"] = json!(owner.id());
    // The group feeds its own input lanes only through the invalid follower.
    for dormant in [route, unused] {
        p.replace_track(modulated(owner.clone(), vec![dormant]));
        assert_eq!(rack_pcm(&p, 256)[111], 0.5);
    }
}
impl Processor for ReadPan {
    fn params(&self) -> &'static [rizz_core::params::ParamDesc] {
        rizz_dsp::builtin_params(BuiltinKind::GainPan)
    }
    fn set_sample_rate(&mut self, _: u32, _: usize) {}
    fn reset(&mut self) {}
    fn process(&mut self, left: &mut [f32], _: &mut [f32], n: usize, params: &ParamBlock) {
        left[..n].fill(params.get(1));
    }
}

fn slot(index: u8, targets: &[DeviceId], key: &str, depth: f32) -> Value {
    let targets = targets
        .iter()
        .map(|id| json!({"device":id,"param":key,"depth":depth,"polarity":"bipolar"}))
        .collect::<Vec<_>>();
    json!({"slot":index,"source":{"type":"lfo","shape":"square","sync":"1/64","retrigger":"transport"},"targets":targets})
}

fn modulated(track: Track, slots: Vec<Value>) -> Track {
    let mut data: Value =
        serde_json::from_str(track.passthrough().as_json().unwrap_or("{}")).unwrap();
    data[KEY] = json!({"version":1, "modulators":slots});
    track.with_passthrough(Passthrough::from_json(data.to_string()))
}

fn follower(from: rizz_core::TrackId, id: DeviceId) -> Value {
    json!({"slot":1,"source":{"type":"follower","from":from,"attack_ms":1,"release_ms":100,"gain_db":0},
        "targets":[{"device":id,"param":"pan","depth":0.5,"polarity":"unipolar"}]})
}

#[test]
fn follower_reads_post_fader_right_only_and_aligns_both_latency_directions() {
    // A soloed detector consumer precedes its source in document order. The
    // right-only key must remain audible to the detector, never at the master.
    for (key_delay, main_delay) in [(64, 0), (0, 64), (64, 64)] {
        let mut p = Proj::new();
        let media = p.add_media(vec![dc(0., 24000), dc(1., 24000)]);
        let mut key = track(vec![clip(media, 0, BEAT)])
            .with_pan(1.)
            .unwrap()
            .with_volume_db(rizz_core::Db::new(-6.).unwrap())
            .unwrap();
        if key_delay != 0 {
            key = key.with_devices(vec![builtin(BuiltinKind::Compressor).into()]);
        }
        let pan = builtin(BuiltinKind::GainPan);
        let id = pan.id();
        let factory = TestFactory::default().with(id, || Box::new(ReadPan));
        let mut chain = Vec::new();
        if main_delay != 0 {
            chain.push(builtin(BuiltinKind::Compressor).into());
        }
        chain.push(pan.into());
        let consumer = hard_left(track(vec![])).with_solo(true).with_devices(chain);
        p.add_track(modulated(consumer, vec![follower(key.id(), id)]));
        p.add_track(key.clone());
        let mut reference = None;
        for block in [64, 256, 480, 512, 4096] {
            let plan = p.compile_with(&factory, block);
            assert_eq!(plan.output_latency(), 64);
            let mut driver = OfflineRenderer::new(Arc::new(plan), block).unwrap();
            let mut out = guarded(&mut driver, 87);
            driver
                .handle_mut()
                .submit_plan(Arc::new(p.compile_with(&factory, block)))
                .unwrap();
            out.extend(guarded(&mut driver, 2000));
            assert!(out[..64].iter().all(|x| *x == 0.));
            assert!(out[64] > 0.);
            // At 48 samples the envelope is down 3 dB relative to the -6 dB fader.
            assert!(
                (out[111] - 10_f32.powf(-9. / 20.)).abs() < 1e-5,
                "{}",
                out[111]
            );
            assert!((out[2000] - 10_f32.powf(-6. / 20.)).abs() < 1e-5);
            if let Some(prev) = reference.replace(out.clone()) {
                assert_eq!(out, prev);
            }
        }
        p.replace_track(key.with_mute(true));
        let (l, r) = render(p.compile_with(&factory, 256), 256, 2048);
        assert!(l.iter().chain(&r).all(|x| *x == 0.));
    }
}

#[test]
fn follower_cycles_are_pruned_before_scheduling_and_unrelated_clock_survives() {
    let mut p = Proj::new();
    let a = builtin(BuiltinKind::GainPan);
    let b = builtin(BuiltinKind::GainPan);
    let (ai, bi) = (a.id(), b.id());
    let f = TestFactory::default()
        .with(ai, || Box::new(ReadPan))
        .with(bi, || Box::new(ReadPan));
    let first = hard_left(track(vec![])).with_devices(vec![a.into()]);
    let second = hard_left(track(vec![]))
        .with_devices(vec![builtin(BuiltinKind::Compressor).into(), b.into()]);
    let clock = slot(2, &[ai], "pan", 0.125);
    p.add_track(modulated(first.clone(), vec![clock.clone()]));
    p.add_track(second.clone());
    let baseline = render(p.compile_with(&f, 256), 256, 2000);
    assert_eq!(baseline.0[100], 0.25);
    p.replace_track(modulated(
        first.clone(),
        vec![follower(second.id(), ai), clock],
    ));
    p.replace_track(modulated(second, vec![follower(first.id(), bi)]));
    let plan = p.compile_with(&f, 256);
    assert_eq!(plan.output_latency(), 64);
    assert!(plan.nodes()[..2].iter().all(|node| node.deps.is_empty()));
    assert_eq!(render(plan, 256, 2000), baseline);
}

#[test]
fn focused_follower_survives_swap_and_resets_without_reallocating() {
    use rizz_core::{Ticks, engine_api::TransportCmd};
    let mut p = Proj::new();
    let media = p.mono(
        (0..24000)
            .map(|i| 0.5 * (std::f32::consts::TAU * i as f32 / 48.).sin())
            .collect(),
    );
    let key = p.add_track(hard_left(track(vec![clip(media, 0, BEAT)])));
    let pan = builtin(BuiltinKind::GainPan);
    let id = pan.id();
    let f = TestFactory::default().with(id, || Box::new(ReadPan));
    let mut route = follower(key, id);
    route["source"]["focus_hz"] = json!(1000.);
    p.add_track(modulated(
        hard_left(track(vec![]))
            .with_solo(true)
            .with_devices(vec![pan.into()]),
        vec![route],
    ));
    let plan = || Arc::new(p.compile_with(&f, 256));
    let mut driver = OfflineRenderer::new(plan(), 256).unwrap();
    let first = guarded(&mut driver, 1000);
    assert!(first[999] > 0.3);
    driver.handle_mut().submit_plan(plan()).unwrap();
    let next = guarded(&mut driver, 1000);
    assert!(next[0] > 0.3);
    driver
        .handle_mut()
        .transport(TransportCmd::Seek(Ticks(0)))
        .unwrap();
    assert_eq!(guarded(&mut driver, 1000), first);
    // Same source UUID and latency, different upstream chain. Neither the
    // previous envelope nor its focused filter history may leak across.
    p.replace_track(
        p.track(key)
            .with_devices(vec![builtin(BuiltinKind::GainPan).into()]),
    );
    driver
        .handle_mut()
        .submit_plan(Arc::new(p.compile_with(&f, 256)))
        .unwrap();
    assert!(guarded(&mut driver, 1)[0].abs() < 0.03);
}

#[test]
fn audio_dependency_wins_over_feedback_and_missing_key_is_dormant() {
    use rizz_engine::mix::v2::{Patch, Role};
    let mut p = Proj::new();
    let bus = Patch {
        role: Role::Group,
        ..Patch::default()
    }
    .apply(&track(vec![]))
    .unwrap();
    let pan = builtin(BuiltinKind::GainPan);
    let id = pan.id();
    let factory = TestFactory::default().with(id, || Box::new(ReadPan));
    let dry = hard_left(track(vec![])).with_devices(vec![pan.into()]);
    let send = Patch {
        output: Some(bus.id()),
        ..Patch::default()
    }
    .apply(&dry)
    .unwrap();
    p.add_track(bus.clone());
    p.add_track(send.clone());
    for key in [bus.id(), send.id(), rizz_core::TrackId::new()] {
        let mut route = follower(key, id);
        // A zero-valued but live bipolar detector would write -1 instead.
        route["targets"][0]["polarity"] = json!("bipolar");
        p.replace_track(modulated(send.clone(), vec![route]));
        let compiled = p.compile_with(&factory, 64);
        assert_eq!(compiled.nodes()[1].deps, vec![0]);
        let (l, r) = render(compiled, 64, 257);
        assert!(l.iter().chain(&r).all(|x| *x == 0.));
    }
}

#[test]
fn modulation_ring_uses_resolved_routes_and_follows_fast_writes() {
    use rizz_engine::modulators::InsertRoute;

    let mut p = Proj::new();
    let pan = builtin(BuiltinKind::GainPan);
    let id = pan.id();
    let mut downward = slot(1, &[id], "pan", -0.25);
    downward["targets"][0]["polarity"] = json!("unipolar");
    let upward = slot(2, &[id], "pan", 0.125);
    let mut missing = follower(rizz_core::TrackId::new(), id);
    missing["slot"] = json!(3);
    let original = track(vec![]).with_devices(vec![pan.into()]);
    p.add_track(modulated(original.clone(), vec![upward, missing, downward]));
    let plan = fresh(&p, 512);
    // At centre, the signed unipolar route moves down by at most 1/4;
    // the other source moves in either direction by 1/8. Missing keys do nothing.
    assert_eq!(plan.modulation_range(id, "pan"), Some([0.125, 0.5, 0.625]));
    assert_eq!(plan.modulation_range(id, "gain_db"), None);
    let observed = || plan.modulation_reading(id, "pan").unwrap();
    let initial = observed();
    assert_eq!(initial.generation, plan.generation());
    assert_eq!(initial.device, id);
    assert_eq!(initial.desc.key, "pan");
    assert_eq!(initial.target_plain, None);
    assert_eq!(
        initial.routes,
        &[
            InsertRoute {
                source: (original.id(), 1),
                depth: -0.25,
                bipolar: false
            },
            InsertRoute {
                source: (original.id(), 2),
                depth: 0.125,
                bipolar: true
            },
        ]
    );
    let mut driver = OfflineRenderer::new(plan.clone(), 512).unwrap();
    guarded(&mut driver, 100);
    // Square is high in the first half period. Both routes together
    // subtract 1/8 of the normalized range from the center (plain -0.25).
    assert_eq!(observed().target_plain, Some(-0.25));
    plan.device_params(id).unwrap().set(1, 0.875);
    assert_eq!(plan.modulation_range(id, "pan"), Some([0.5625, 0.9375, 1.]));
    assert_eq!(observed().target_plain, None);
    plan.device_params(id).unwrap().set(1, 0.);
    assert_eq!(observed().target_plain, Some(-0.25));
    plan.device_params(id).unwrap().set(1, 0.875);
    guarded(&mut driver, 100);
    assert_eq!(observed().target_plain, Some(0.625));
    p.replace_track(original);
    assert_eq!(fresh(&p, 512).modulation_range(id, "pan"), None);
}

#[test]
fn windowed_reading_expires_even_if_the_last_target_was_clipped() {
    let mut p = Proj::new();
    let pan = builtin(BuiltinKind::GainPan);
    let id = pan.id();
    let factory = TestFactory::default().with(id, || Box::new(ReadPan));
    let mut motion = slot(7, &[id], "pan", 1.);
    motion["source"]["depth_window"] = json!({"start_tick":2,"end_tick":4});
    let t = hard_left(track(vec![])).with_devices(vec![pan.into()]);
    p.add_track(modulated(t, vec![motion]));
    for size in [64, 256, 480, 512, 4096] {
        let plan = Arc::new(p.compile_with(&factory, size));
        let mut driver = OfflineRenderer::new(plan.clone(), size).unwrap();
        let target = || plan.modulation_reading(id, "pan").unwrap().target_plain;
        // At 120 BPM, the half-open window is exactly samples 50..100.
        assert_eq!(guarded(&mut driver, 50), [0.; 50]);
        assert_eq!(target(), None);
        assert_eq!(guarded(&mut driver, 50), [1.; 50]);
        assert_eq!(target(), Some(1.));
        assert_eq!(guarded(&mut driver, 1), [0.]);
        assert_eq!(target(), None);
    }
}

#[test]
fn last_target_during_seek_padding_is_distinct_from_a_new_write() {
    use rizz_core::{Ticks, engine_api::TransportCmd};
    let mut p = Proj::new();
    let pan = builtin(BuiltinKind::GainPan);
    let id = pan.id();
    let factory = TestFactory::default().with(id, || Box::new(ReadPan));
    let t = hard_left(track(vec![]))
        .with_devices(vec![builtin(BuiltinKind::Compressor).into(), pan.into()]);
    let mut window = slot(7, &[id], "pan", 0.25);
    window["source"]["depth_window"] = json!({"start_tick":0,"end_tick":2});
    let mut missing = follower(rizz_core::TrackId::new(), id);
    missing["slot"] = json!(0);
    let continuous = slot(4, &[id], "pan", 0.125);
    p.add_track(modulated(t, vec![window, missing, continuous]));
    let plan = Arc::new(p.compile_with(&factory, 64));
    let mut driver = OfflineRenderer::new(plan.clone(), 64).unwrap();
    let read = || plan.modulation_reading(id, "pan").unwrap();
    let live = |driver: &mut OfflineRenderer| {
        driver
            .handle_mut()
            .live_modulation(&plan, id, "pan")
            .and_then(|r| r.target_plain)
    };
    let slots = || read().routes.iter().map(|r| r.source.1).collect::<Vec<_>>();
    assert_eq!(slots(), [4, 7]);
    assert_eq!(guarded(&mut driver, 64), [0.; 64]);
    assert_eq!(read().target_plain, None);
    assert_eq!(guarded(&mut driver, 16), [0.75; 16]);
    assert_eq!(read().target_plain, Some(0.75));
    assert_eq!(live(&mut driver), Some(0.75));
    // A seek to sample 100 skips the window. During compensation the old
    // observation remains, while PCM is zero. The first aligned span ends
    // with just slot 4 contributing. Both routes remain in the plan.
    driver
        .handle_mut()
        .transport(TransportCmd::Seek(Ticks(4)))
        .unwrap();
    assert_eq!(live(&mut driver), None);
    assert_eq!(guarded(&mut driver, 64), [0.; 64]);
    assert_eq!(read().target_plain, Some(0.75));
    assert_eq!(live(&mut driver), None);
    assert_eq!(guarded(&mut driver, 16), [0.25; 16]);
    assert_eq!(read().target_plain, Some(0.25));
    assert_eq!(live(&mut driver), Some(0.25));
    assert_eq!(slots(), [4, 7]);

    // Seek backwards twice, including during padding. A generation check
    // alone would still allow the old target until the 65th aligned frame.
    guarded(&mut driver, 4096);
    for _ in 0..2 {
        driver
            .handle_mut()
            .transport(TransportCmd::Seek(Ticks(0)))
            .unwrap();
        assert_eq!(live(&mut driver), None);
        assert_eq!(guarded(&mut driver, 64), [0.; 64]);
        assert!(read().target_plain.is_some());
        assert_eq!(live(&mut driver), None);
    }
    assert_eq!(guarded(&mut driver, 1), [0.75]);
    assert_eq!(live(&mut driver), Some(0.75));
}

#[test]
fn live_marker_survives_short_loops_and_waits_for_the_actual_winning_plan() {
    use rizz_core::{Ticks, engine_api::TransportCmd};
    let mut p = Proj::new();
    let pan = builtin(BuiltinKind::GainPan);
    let id = pan.id();
    let t = hard_left(track(vec![])).with_devices(vec![pan.into()]);
    p.add_track(modulated(t, vec![slot(0, &[id], "pan", 0.125)]));
    p.set_loop(0, 2); // 50 frames at 120 BPM, shorter than one block.
    let plan = fresh(&p, 64);
    let mut driver = OfflineRenderer::new(plan.clone(), 64).unwrap();
    let marker = |driver: &mut OfflineRenderer, plan: &rizz_engine::RenderPlan| {
        driver
            .handle_mut()
            .live_modulation(plan, id, "pan")
            .and_then(|r| r.target_plain)
    };
    assert_eq!(marker(&mut driver, &plan), None);
    guarded(&mut driver, 64);
    assert_eq!(marker(&mut driver, &plan), Some(0.25));
    driver
        .handle_mut()
        .transport(TransportCmd::Seek(Ticks(1)))
        .unwrap();
    assert_eq!(marker(&mut driver, &plan), None);
    for _ in 0..4 {
        guarded(&mut driver, 64);
        assert!(driver.engine_mut().position_samples() < 50);
        assert_eq!(marker(&mut driver, &plan), Some(0.25));
    }
    plan.device_params(id).unwrap().set(1, -0.5);
    assert_eq!(marker(&mut driver, &plan), None);
    guarded(&mut driver, 1);
    assert_eq!(marker(&mut driver, &plan), Some(-0.25));
    let skipped = fresh(&p, 64);
    let winner = fresh(&p, 64);
    for next in [&skipped, &winner] {
        driver.handle_mut().submit_plan(next.clone()).unwrap();
        assert_eq!(marker(&mut driver, next), None);
    }
    guarded(&mut driver, 64);
    assert_eq!(marker(&mut driver, &plan), None);
    assert_eq!(marker(&mut driver, &skipped), None);
    assert_eq!(marker(&mut driver, &winner), Some(0.25));
    driver.handle_mut().transport(TransportCmd::Stop).unwrap();
    assert_eq!(marker(&mut driver, &winner), None);
    guarded(&mut driver, 1); // still fading
    assert_eq!(marker(&mut driver, &winner), None);
    guarded(&mut driver, 256);
    assert_eq!(marker(&mut driver, &winner), None);
    driver.handle_mut().transport(TransportCmd::Play).unwrap();
    assert_eq!(marker(&mut driver, &winner), None);
    guarded(&mut driver, 64);
    assert_eq!(marker(&mut driver, &winner), Some(0.25));
}

fn square_pan() -> (Proj, DeviceId) {
    let mut p = Proj::new();
    let pan = builtin(BuiltinKind::GainPan);
    let id = pan.id();
    let t = hard_left(track(vec![])).with_devices(vec![pan.into()]);
    p.add_track(modulated(t, vec![slot(1, &[id], "pan", 0.25)]));
    (p, id)
}

fn pressure_block(engine: &mut rizz_engine::Engine) {
    assert_no_alloc(|| engine.process_block(&mut [&mut [0.; 64]], 64));
}

#[test]
fn prepared_replay_is_historical_until_the_first_rolling_block() {
    let (p, id) = square_pan();
    let old = fresh(&p, 64);
    let mut driver = OfflineRenderer::new(old.clone(), 64).unwrap();
    guarded(&mut driver, 64);
    let handle = driver.handle_mut();
    assert!(handle.live_modulation(&old, id, "pan").is_some());
    let ready = handle
        .request_playback(Arc::new(p.doc.clone()), 1, 1000)
        .prepare(&p.media)
        .unwrap();
    let pin = ready.receipt();
    handle.submit_prepared(ready, 1).unwrap();
    assert_no_alloc(|| driver.engine_mut().process_block(&mut [], 0));
    let plan = pin.settle().unwrap();
    let handle = driver.handle_mut();
    assert_eq!(handle.installed_generation(), Some(plan.generation()));
    assert_eq!(
        plan.modulation_reading(id, "pan").unwrap().target_plain,
        Some(-0.5)
    );
    assert!(handle.live_modulation(&old, id, "pan").is_none());
    assert!(handle.live_modulation(&plan, id, "pan").is_none());
    guarded(&mut driver, 1);
    let reading = driver
        .handle_mut()
        .live_modulation(&plan, id, "pan")
        .unwrap();
    assert_eq!(reading.target_plain, Some(-0.5));
}

#[test]
fn a_consumed_seek_stays_hidden_while_retirement_defers_its_install() {
    use rizz_core::{Ticks, engine_api::TransportCmd};
    let (p, id) = square_pan();
    let mut config = cfg(64);
    config.retire_queue_capacity = 1;
    let parts = rizz_engine::Engine::create(config).unwrap();
    let (mut engine, mut handle, mut retired) = (parts.engine, parts.handle, parts.retired);
    let old = fresh(&p, 64);
    handle.submit_plan(old.clone()).unwrap();
    handle.transport(TransportCmd::Play).unwrap();
    pressure_block(&mut engine);
    assert!(handle.live_modulation(&old, id, "pan").is_some());
    let winner = fresh(&p, 64);
    for plan in [fresh(&p, 64), fresh(&p, 64), winner.clone()] {
        handle.submit_plan(plan).unwrap();
    }
    handle.transport(TransportCmd::Seek(Ticks(40))).unwrap();
    for _ in 0..2 {
        pressure_block(&mut engine);
        assert!(engine.has_held_plan());
        assert_eq!(handle.installed_generation(), Some(old.generation()));
        assert_eq!(
            old.modulation_reading(id, "pan").unwrap().target_plain,
            Some(0.5)
        );
        assert!(handle.live_modulation(&old, id, "pan").is_none());
        assert!(handle.live_modulation(&winner, id, "pan").is_none());
    }
    assert_eq!(retired.drain(), 1);
    pressure_block(&mut engine);
    assert_eq!(engine.position_samples(), 1064);
    assert_eq!(
        handle
            .live_modulation(&winner, id, "pan")
            .unwrap()
            .target_plain,
        Some(-0.5)
    );
}

#[test]
fn a_fault_after_observation_hides_the_retained_graph_until_recovery() {
    use rizz_core::engine_api::TransportCmd;
    let (p, id) = square_pan();
    let mut config = cfg(64);
    config.retire_queue_capacity = 1;
    let parts = rizz_engine::Engine::create(config).unwrap();
    let (mut engine, mut handle, mut retired) = (parts.engine, parts.handle, parts.retired);
    for _ in 0..2 {
        let plan = fresh(&p, 64);
        handle.submit_plan(plan.clone()).unwrap();
        handle.transport(TransportCmd::Play).unwrap();
        pressure_block(&mut engine);
        assert!(handle.live_modulation(&plan, id, "pan").is_some());
    }

    // Fill the observation mailbox before the next processor fails. The
    // full retirement queue leaves this graph resident even after the fault.
    let mut bad = Proj::new();
    let pan = builtin(BuiltinKind::GainPan);
    let target = pan.id();
    let broken = builtin(BuiltinKind::Filter);
    let factory = TestFactory::default()
        .with(target, || Box::new(ReadPan))
        .with(broken.id(), || Box::new(PanicProc));
    let t = track(vec![]).with_devices(vec![pan.into(), broken.into()]);
    bad.add_track(modulated(t, vec![slot(0, &[target], "pan", 0.25)]));
    let failed = Arc::new(bad.compile_with(&factory, 64));
    handle.submit_plan(failed.clone()).unwrap();
    engine.process_block(&mut [&mut [0.; 64]], 64); // injected panic unwinds
    assert!(engine.is_faulted() && engine.has_held_plan());
    assert_eq!(
        engine.active_plan().unwrap().generation(),
        failed.generation()
    );
    assert_eq!(
        failed
            .modulation_reading(target, "pan")
            .unwrap()
            .target_plain,
        Some(0.5)
    );
    assert!(handle.live_modulation(&failed, target, "pan").is_none());
    assert_eq!(retired.drain(), 1);
    pressure_block(&mut engine);
    assert_eq!(retired.drain(), 1);
    let recovered = fresh(&p, 64);
    handle.submit_plan(recovered.clone()).unwrap();
    handle.transport(TransportCmd::Play).unwrap();
    pressure_block(&mut engine);
    assert!(!engine.is_faulted());
    assert!(handle.live_modulation(&failed, target, "pan").is_none());
    assert!(handle.live_modulation(&recovered, id, "pan").is_some());
}

#[test]
fn direct_seek_and_a_rejected_command_do_not_leak_or_strand_the_marker() {
    use rizz_core::engine_api::{SinkError, TransportCmd};

    let (p, id) = square_pan();
    let plan = fresh(&p, 64);
    let mut driver = OfflineRenderer::new(plan.clone(), 64).unwrap();
    let live = |d: &mut OfflineRenderer| {
        d.handle_mut()
            .live_modulation(&plan, id, "pan")
            .and_then(|r| r.target_plain)
    };
    guarded(&mut driver, 64);
    assert_eq!(live(&mut driver), Some(0.5));
    driver.start_at(1000); // second half of the 1/64 square at 120 BPM
    assert_eq!(live(&mut driver), None);
    guarded(&mut driver, 1);
    assert_eq!(live(&mut driver), Some(-0.5));

    for _ in 0..plan.config().command_queue_capacity {
        driver.handle_mut().transport(TransportCmd::Play).unwrap();
    }
    assert_eq!(
        driver.handle_mut().transport(TransportCmd::Stop),
        Err(SinkError::QueueFull)
    );
    assert_eq!(live(&mut driver), None);
    guarded(&mut driver, 1);
    assert_eq!(live(&mut driver), Some(-0.5));
}

#[test]
fn delayed_lanes_sum_before_clamping_across_loops_and_swaps() {
    let mut p = Proj::new();
    let pan = builtin(BuiltinKind::GainPan);
    let id = pan.id();
    let factory = TestFactory::default().with(id, || Box::new(ReadPan));
    let mut lanes = Lanes::default();
    lanes.lanes.push(Lane {
        device: id,
        parameter: Parameter::Builtin {
            kind: BuiltinKind::GainPan,
            key: "pan".into(),
        },
        points: vec![
            Point {
                tick: 0,
                value: 0.5,
                shape: Shape::Step,
            },
            Point {
                tick: 40,
                value: -0.5,
                shape: Shape::Step,
            },
        ],
    });
    let t = hard_left(track(vec![]))
        .with_devices(vec![builtin(BuiltinKind::Compressor).into(), pan.into()]);
    let data = lanes.apply(&t).unwrap();
    p.add_track(modulated(
        t.with_passthrough(data),
        vec![slot(6, &[id], "pan", -0.375), slot(1, &[id], "pan", 0.5)],
    ));
    p.set_loop(0, 60);
    for size in [64, 71, 512, 2048] {
        let plan = Arc::new(p.compile_with(&factory, size));
        let mut renderer = OfflineRenderer::new(plan.clone(), size).unwrap();
        let (mut left, mut right) = ([0.; 3601], [0.; 3601]);
        assert_eq!(plan.modulation_range(id, "pan"), None);
        assert_no_alloc(|| renderer.render_into(&mut left[..780], &mut right[..780]));
        // Flow's +0.5 pan base is three quarters through the descriptor;
        // display the possible travel, not the current modulated sample.
        assert_eq!(plan.modulation_range(id, "pan"), Some([0., 0.75, 1.]));
        let reading = plan.modulation_reading(id, "pan").unwrap();
        assert_eq!(
            (reading.base_plain, reading.target_plain),
            (0.5, Some(0.75))
        );
        let next = Arc::new(p.compile_with(&factory, size));
        assert_ne!(reading.generation, next.generation());
        assert_eq!(next.modulation_reading(id, "pan"), None);
        renderer.handle_mut().submit_plan(next.clone()).unwrap();
        assert_no_alloc(|| renderer.render_into(&mut left[780..], &mut right[780..]));
        assert_eq!(
            next.modulation_reading(id, "pan").unwrap().target_plain,
            Some(0.75)
        );
        assert_eq!(plan.modulation_reading(id, "pan"), Some(reading));
        assert_eq!(plan.device_params(id).unwrap().get(1), 0.);
        // 120 BPM at 48 kHz: 25 samples/tick. The compressor delays the
        // timeline by 64 samples. Two signed depths sum to ±1/8 of travel.
        for (frame, &value) in left.iter().enumerate().skip(64) {
            let expected = match (frame - 64) % 1500 {
                0..750 => 0.75,
                750..1000 => 0.25,
                _ => -0.75,
            };
            assert_eq!(value, expected, "block {size} frame {frame}");
        }
    }
}

#[test]
fn actual_filter_changes_pcm_and_dormant_targets_preserve_it() {
    let mut p = Proj::new();
    let media = p.mono(
        (0..24000)
            .map(|n| if n % 16 < 8 { 0.4 } else { -0.4 })
            .collect(),
    );
    let filter = builtin(BuiltinKind::Filter).with_params(ParamValues::new().with("freq_hz", 800.));
    let id = filter.id();
    let t = hard_left(track(vec![clip(media, 0, BEAT)])).with_devices(vec![filter.into()]);
    p.add_track(t.clone());
    let pcm = |p: &Proj, size| {
        let plan = compile(
            &p.doc,
            &p.media,
            &DspProcessorFactory::new(),
            &NoPlugins,
            cfg(size),
        )
        .unwrap();
        render(plan, size, 16000).0
    };
    let plain = pcm(&p, 512);
    let mut target = slot(1, &[id], "freq_hz", 0.2);
    target["source"] = json!({"type":"lfo","shape":"sine","sync":"1/8T","retrigger":"transport"});
    p.replace_track(modulated(t.clone(), vec![target.clone()]));
    let moving = pcm(&p, 512);
    assert!(moving.iter().zip(&plain).any(|(x, y)| (x - y).abs() > 0.05));
    for size in [64, 71, 480, 4096] {
        assert_eq!(pcm(&p, size), moving);
    }
    target["targets"][0]["device"] = json!(DeviceId::new());
    p.replace_track(modulated(t, vec![target]));
    assert_eq!(pcm(&p, 512), plain);
}

#[test]
#[ignore = "release-only guarded playback budget; run with --include-ignored --nocapture"]
fn profile_live_modulation_against_identical_unrouted_inserts() {
    use std::time::Instant;
    assert!(alloc_guard::is_installed());
    // Keep devices, media and mix identical. Only the extension differs.
    // Each trial includes one untimed callback for plan installation.
    const FRAMES: usize = 96000;
    for (name, width, kind, key, depth) in [
        ("Filter", 1, BuiltinKind::Filter, "freq_hz", 0.3),
        ("8x8x8", 8, BuiltinKind::GainPan, "pan", 0.03125),
    ] {
        let mut p = Proj::new();
        let media = p.mono(
            (0..FRAMES + 512)
                .map(|n| if n % 16 < 8 { 0.04 } else { -0.04 })
                .collect(),
        );
        let mut routed = Vec::new();
        let mut bindings = Vec::new();
        for _ in 0..width {
            let devices: Vec<_> = (0..width)
                .map(|_| {
                    let device = builtin(kind);
                    Arc::new(if kind == BuiltinKind::Filter {
                        device.with_params(ParamValues::new().with(key, 800.))
                    } else {
                        device
                    })
                })
                .collect();
            let ids: Vec<_> = devices.iter().map(|d| d.id()).collect();
            bindings.extend_from_slice(&ids);
            let strip = track(vec![clip(media, 0, BAR * 2)]).with_devices(devices);
            p.add_track(strip.clone());
            let sources=(0..width).map(|index|{
                let mut s=slot(index,&ids,key,depth);
                s["source"]=json!({"type":"lfo","shape":"sine","sync":"1/8T","phase_deg":index*10,"retrigger":"transport"});
                s
            }).collect();
            routed.push(Arc::new(modulated(strip, sources)));
        }
        let dry = p.doc.clone();
        let wet = dry.clone().with_tracks(routed);
        for block in [64, 256, 480] {
            let mut measure = |active: bool| {
                p.doc = if active { wet.clone() } else { dry.clone() };
                let plan = fresh(&p, block);
                assert_eq!(plan.has_modulation(), active);
                for &id in &bindings {
                    assert_eq!(plan.device_available(id), Some(true));
                    let range = plan.modulation_range(id, key);
                    assert_eq!(range.is_some(), active);
                    if active && width == 8 {
                        assert_eq!(range, Some([0.25, 0.5, 0.75]));
                    }
                }
                let mut driver = OfflineRenderer::new(plan, block).unwrap();
                let (mut l, mut r) = (vec![0.; FRAMES], vec![0.; FRAMES]);
                let engine = driver.engine_mut();
                assert_no_alloc(|| {
                    engine.process_block(&mut [&mut l[..block], &mut r[..block]], block)
                });
                let start = Instant::now();
                assert_no_alloc(|| {
                    for (a, b) in l.chunks_exact_mut(block).zip(r.chunks_exact_mut(block)) {
                        engine.process_block(&mut [a, b], block);
                    }
                });
                let elapsed = start.elapsed().as_secs_f64();
                assert!(!engine.is_faulted());
                l.extend(r);
                assert!(l.iter().all(|x| x.is_finite()));
                assert!(
                    l.chunks_exact(block)
                        .all(|span| span.iter().any(|x| x.abs() > 1e-6))
                );
                (elapsed, l)
            };
            let (base, plain) = measure(false);
            let (cost, moving) = measure(true);
            let delta = plain
                .iter()
                .zip(moving)
                .map(|(x, y)| (x - y).abs())
                .fold(0f32, f32::max);
            assert!(delta > 0.001);
            let audio = FRAMES as f64 / f64::from(SR);
            let period = 1e6 * block as f64 / f64::from(SR);
            eprintln!(
                "M2 {name} {SR}Hz block={block} audio={audio:.3}s bypass={base:.6}s active={cost:.6}s ratio={:.2}x mean={:.2}us period={period:.2}us budget={:.2}% incremental={:.2}% peak_change={delta:.6}",
                cost / base,
                cost / audio * period,
                100. * cost / audio,
                100. * (cost - base) / audio
            );
        }
    }
}

#[test]
fn eight_tracks_eight_sources_eight_targets_render_without_allocating() {
    let mut p = Proj::new();
    let media = p.mono(dc(0.25, 24000));
    for _ in 0..8 {
        let devices: Vec<_> = (0..8)
            .map(|_| Arc::new(builtin(BuiltinKind::GainPan)))
            .collect();
        let ids: Vec<_> = devices.iter().map(|d| d.id()).collect();
        let slots = (0..8).map(|n| slot(n, &ids, "pan", 0.0625)).collect();
        p.add_track(modulated(
            track(vec![clip(media, 0, BEAT)]).with_devices(devices),
            slots,
        ));
    }
    let plan = compile(
        &p.doc,
        &p.media,
        &DspProcessorFactory::new(),
        &NoPlugins,
        cfg(256),
    )
    .unwrap();
    let (l, r) = render(plan, 256, 4096);
    assert!(l.iter().chain(&r).all(|x| x.is_finite()));
    assert!(r[..750].iter().any(|x| x.abs() > 0.1));
    assert!(l[..750].iter().all(|x| x.abs() < 1e-6));
}
