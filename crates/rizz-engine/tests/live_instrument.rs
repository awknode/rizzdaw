//! In-process CLAP, including callback allocation guard and real scan cache.
mod common;
#[path = "../../rizz-plugin-clap/tests/common/mod.rs"]
mod fixture;
#[cfg(any(windows, target_os = "linux"))]
#[path = "../../rizz-plugin-clap/tests/common/vst_fixture.rs"]
mod vst_fixture;

use common::*;
use rizz_core::engine_api::{EngineCommandSink, TransportCmd};
use rizz_core::{DeviceId, DeviceKind, DeviceSlot, Passthrough, PluginInstanceId, Ticks};
use rizz_engine::{Engine, RenderPlan, compile, plugin_node::ClapPluginProvider, recompile};
use rizz_plugin::{CacheEntry, EntryStatus, FileKey, ScanCache};
use rizz_plugin_clap::{host_service::PluginHostService, scan_one};
use serde_json::json;
use std::sync::Arc;

const ID: &str = "org.rizzdaw.test-pulse";

#[test]
fn master_effect_observes_offline_seek_loop_and_tempo_recompile() {
    use rizz_test_plugin::{Action, PARAM_ACTION, PLUGIN_ID};
    let path = fixture::plugin_path(fixture::Variant::Normal);
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(&path).unwrap(),
        status: EntryStatus::Ok {
            plugins: scan_one(&path).unwrap(),
        },
    });
    let mut host = PluginHostService::new_with_clap(cache);
    let instance = host.instantiate(PLUGIN_ID).unwrap();
    let slot = DeviceSlot::new(
        DeviceId::new(),
        DeviceKind::Clap {
            plugin_id: PLUGIN_ID.into(),
            plugin_name: "Timing probe".into(),
            instance,
            state: None,
        },
    );
    let p = Proj::new();
    let master = p
        .doc
        .master()
        .as_ref()
        .clone()
        .with_devices(vec![Arc::new(slot)]);
    let doc = p.doc.with_master(Arc::new(master));
    let provider = ClapPluginProvider::new(&host);
    let plan =
        Arc::new(compile(&doc, &p.media, &TestFactory::default(), &provider, cfg(128)).unwrap());
    host.set_param(
        instance,
        PARAM_ACTION,
        f64::from(Action::MonitorTransport as u32),
    )
    .unwrap();
    let mut render = rizz_engine::OfflineRenderer::new(plan.clone(), 128).unwrap();
    render.start_at(6050);
    render
        .handle_mut()
        .transport(TransportCmd::SetLoop(Some((Ticks(240), Ticks(244))), true))
        .unwrap();
    let (mut beats, mut seconds) = ([0.; 128], [0.; 128]);
    assert_no_alloc(|| render.render_into(&mut beats, &mut seconds));
    // The probe emits the actual CLAP process.transport coordinates at sample 0.
    assert!((beats[0] - 6050. / 24000.).abs() < 1e-6);
    assert_eq!(beats[49], beats[0]);
    assert_eq!(beats[50..], [0.25; 78]);
    assert_eq!(seconds[50..], [0.125; 78]);
    let doc = doc.with_tempo(rizz_core::TempoBpm::new(90.).unwrap());
    let next = recompile(
        &doc,
        &p.media,
        &TestFactory::default(),
        &provider,
        cfg(128),
        &plan,
    )
    .unwrap();
    render.handle_mut().submit_plan(Arc::new(next)).unwrap();
    render
        .handle_mut()
        .transport(TransportCmd::Seek(Ticks(720)))
        .unwrap();
    assert_no_alloc(|| render.render_into(&mut beats, &mut seconds));
    assert_eq!(beats, [0.75; 128]);
    assert_eq!(seconds, [0.5; 128]);
}

fn cache() -> ScanCache {
    let path = fixture::plugin_path(fixture::Variant::Instrument);
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(&path).unwrap(),
        status: EntryStatus::Ok {
            plugins: scan_one(&path).unwrap(),
        },
    });
    cache
}

#[test]
fn consent_is_instance_and_file_specific_and_not_project_state() {
    let id = PluginInstanceId::new();
    let mut host = PluginHostService::new_with_clap(cache());
    assert!(host.instantiate_with_id(ID, id).is_err());
    assert!(
        host.authorize_instrument(id, "/tmp/untrusted.clap")
            .is_err()
    );
    host.authorize_instrument(id, ID).unwrap();
    assert!(host.instantiate(ID).is_err());
    host.clear_instrument_authorizations();
    assert!(host.instantiate_with_id(ID, id).is_err());
    host.authorize_instrument(id, ID).unwrap();
    let mut stale = host.cache().clone();
    stale.entries[0].key.size += 1;
    host.adopt_cache(stale);
    assert!(host.instantiate_with_id(ID, id).is_err());
    assert!(host.authorize_instrument(id, ID).is_err());
}

fn project(id: PluginInstanceId) -> Proj {
    project_with_note(id, 12, 20)
}

fn project_with_note(id: PluginInstanceId, start: u32, duration: u32) -> Proj {
    let mut p = Proj::new();
    let media = p.mono(dc(0.8, 96_000));
    let pattern = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
        "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic",
        "notes":[{"start":start,"duration":duration,"key":64,"velocity":127}]
    }}});
    let steps = json!({"org.rizzdaw.live-params":{"version":1,"instance":id,"points":[
        {"tick":12,"id":73,"value":64.0},{"tick":19,"id":73,"value":32.0}
    ]}});
    let c = clip(media, 0, BAR).with_passthrough(Passthrough::from_json(pattern.to_string()));
    let d = DeviceSlot::new(
        DeviceId::new(),
        DeviceKind::Clap {
            plugin_id: ID.into(),
            plugin_name: "Pulse".into(),
            instance: id,
            state: None,
        },
    );
    p.add_track(
        hard_left(track(vec![c]))
            .with_devices(vec![Arc::new(d)])
            .with_passthrough(Passthrough::from_json(steps.to_string())),
    );
    p
}

fn setup(block: usize) -> (PluginHostService, PluginInstanceId, Proj, RenderPlan) {
    let mut host = PluginHostService::new_with_clap(cache());
    let id = PluginInstanceId::new();
    host.authorize_instrument(id, ID).unwrap();
    host.instantiate_with_id(ID, id).unwrap();
    assert_eq!(host.instrument_automation_ids(id), [73, 75]);
    assert_eq!(host.capture_state(id).unwrap().unwrap(), b"RZP1\x80");
    let p = project(id);
    let plan = compile(
        &p.doc,
        &p.media,
        &TestFactory::default(),
        &ClapPluginProvider::new(&host),
        cfg(block),
    )
    .unwrap();
    assert!(plan.report().is_clean());
    (host, id, p, plan)
}

#[test]
fn native_score_and_parameter_edges_are_sample_exact() {
    for block in [64, 127, 512] {
        let (host, id, _, plan) = setup(block);
        let (left, right) = render(plan, block, 1024);
        // 25 samples/tick, seven frames of plugin latency, five-frame tail.
        assert!(left[..307].iter().all(|v| *v == 0.));
        assert!(left[307..482].iter().all(|v| *v == 0.5));
        assert!(left[482..807].iter().all(|v| *v == 0.25));
        assert!(left[807..812].iter().all(|v| *v == 0.03125));
        assert!(left[812..].iter().all(|v| *v == 0.));
        assert!(right.iter().all(|v| *v == 0.));
        assert_eq!(host.capture_state(id).unwrap().unwrap(), b"RZP1\x20");
    }
}

fn callback(engine: &mut Engine, n: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0.; n], vec![0.; n]);
    assert_no_alloc(|| engine.process_block(&mut [&mut l, &mut r], n));
    l
}

#[test]
#[cfg(any(windows, target_os = "linux"))]
fn vst3_authored_steps_hold_until_the_exact_sample() {
    use vst_fixture::{SYNTH, fixture};
    let path = fixture();
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(path).unwrap(),
        status: EntryStatus::Ok {
            plugins: scan_one(path).unwrap(),
        },
    });
    for block in [64, 127, 256, 480, 512, 4096] {
        let mut host = PluginHostService::new_with_clap(cache.clone());
        let id = PluginInstanceId::new();
        host.authorize_instrument(id, SYNTH).unwrap();
        host.instantiate_with_id(SYNTH, id).unwrap();
        let p = project_with_note(id, 0, 160);
        let slot = DeviceSlot::new(
            DeviceId::new(),
            DeviceKind::Clap {
                plugin_id: SYNTH.into(),
                plugin_name: SYNTH.into(),
                instance: id,
                state: None,
            },
        );
        // Level starts at 0.5. The first step is audible, as are 141
        // subsequent steps, enough to overflow a single 128-point queue.
        let mut points = vec![json!({"tick":12,"id":2,"value":0.75})];
        for tick in 19..160 {
            let value = if tick % 2 == 1 { 0.25 } else { 0.75 };
            points.push(json!({"tick":tick,"id":2,"value":value}));
        }
        let steps = json!({"org.rizzdaw.live-params":{"version":1,"instance":id,"points":points}});
        let track = p.doc.tracks()[0]
            .as_ref()
            .clone()
            .with_devices(vec![Arc::new(slot)])
            .with_passthrough(Passthrough::from_json(steps.to_string()));
        let doc = p.doc.with_tracks(vec![Arc::new(track)]);
        let plan = compile(
            &doc,
            &p.media,
            &TestFactory::default(),
            &ClapPluginProvider::new(&host),
            cfg(block),
        )
        .unwrap();
        assert!(plan.report().is_clean());
        let mut renderer = rizz_engine::OfflineRenderer::new(Arc::new(plan), block).unwrap();
        let (mut left, mut right) = ([0.; 4096], [0.; 4096]);
        assert_no_alloc(|| renderer.render_into(&mut left, &mut right));
        for (frame, sample) in left.iter().enumerate() {
            let expected = match frame {
                0..300 => 0.5,
                300..475 => 0.75,
                475..4000 if (frame / 25) % 2 == 1 => 0.25,
                475..4000 => 0.75,
                _ => 0.,
            };
            assert_eq!(*sample, expected, "block {block}, frame {frame}");
        }
        assert!(right.iter().all(|v| *v == 0.));
        // Seek chases 0.75, then a real manual edit must stay in force
        // until the next scheduled value, including across process calls.
        renderer
            .handle_mut()
            .transport(TransportCmd::Seek(Ticks(13)))
            .unwrap();
        assert_no_alloc(|| renderer.render_into(&mut left[..25], &mut right[..25]));
        assert_eq!(left[..25], [0.75; 25]);
        host.set_param(id, 2, 0.125).unwrap();
        assert_no_alloc(|| renderer.render_into(&mut left[..150], &mut right[..150]));
        assert_eq!(left[..125], [0.125; 125], "manual edit, block {block}");
        assert_eq!(left[125..150], [0.25; 25]);
    }
}

#[test]
#[cfg(any(windows, target_os = "linux"))]
fn vst3_instrument_feeds_effect_in_a_real_plan() {
    use vst_fixture::{FX, SYNTH, fixture};
    let path = fixture();
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(path).unwrap(),
        status: EntryStatus::Ok {
            plugins: scan_one(path).unwrap(),
        },
    });
    for block in [64, 127, 512] {
        let mut host = PluginHostService::new_with_clap(cache.clone());
        let id = PluginInstanceId::new();
        host.authorize_instrument(id, SYNTH).unwrap();
        host.instantiate_with_id(SYNTH, id).unwrap();
        let gain = host.instantiate(FX).unwrap();
        let p = project(id);
        let devices = [(SYNTH, id), (FX, gain)].map(|(plugin, instance)| {
            Arc::new(DeviceSlot::new(
                DeviceId::new(),
                DeviceKind::Clap {
                    plugin_id: plugin.into(),
                    plugin_name: plugin.into(),
                    instance,
                    state: None,
                },
            ))
        });
        let track = p.doc.tracks()[0]
            .as_ref()
            .clone()
            .with_devices(devices.to_vec())
            .with_passthrough(Passthrough::default());
        let doc = p.doc.with_tracks(vec![Arc::new(track)]);
        let plan = compile(
            &doc,
            &p.media,
            &TestFactory::default(),
            &ClapPluginProvider::new(&host),
            cfg(block),
        )
        .unwrap();
        assert!(plan.report().is_clean());
        let (left, right) = render(plan, block, 1024);
        // 25 samples/tick, velocity 127, Level 0.5 through Gain 0.5.
        assert!(left[..300].iter().all(|v| *v == 0.));
        assert!(left[300..800].iter().all(|v| *v == 0.25));
        assert!(left[800..].iter().all(|v| *v == 0.));
        assert!(right.iter().all(|v| *v == 0.));
    }
}

#[test]
fn stopped_keyboard_release_carry_and_loop_chase() {
    let (host, id, p, plan) = setup(128);
    let mut parts = Engine::create(cfg(128)).unwrap();
    let plan = Arc::new(plan);
    parts.handle.submit_plan(plan.clone()).unwrap();
    host.set_param(id, 73, 64.).unwrap();
    host.instrument_note(id, 60, 127).unwrap();
    let l = callback(&mut parts.engine, 128);
    assert_eq!(l[7..], [0.5; 121]);
    let next = recompile(
        &p.doc,
        &p.media,
        &TestFactory::default(),
        &ClapPluginProvider::new(&host),
        cfg(128),
        &plan,
    )
    .unwrap();
    parts.handle.submit_plan(Arc::new(next)).unwrap();
    assert_eq!(callback(&mut parts.engine, 128), [0.5; 128]);
    host.instrument_panic(id);
    assert_eq!(callback(&mut parts.engine, 128)[12..], [0.; 116]);
    parts
        .handle
        .transport(TransportCmd::Seek(Ticks(22)))
        .unwrap();
    parts
        .handle
        .transport(TransportCmd::SetLoop(Some((Ticks(22), Ticks(24))), true))
        .unwrap();
    parts.handle.transport(TransportCmd::Play).unwrap();
    assert_eq!(callback(&mut parts.engine, 1024)[300..], [0.25; 724]);
}
