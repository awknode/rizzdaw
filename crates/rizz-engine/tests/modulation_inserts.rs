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
        assert_no_alloc(|| renderer.render_into(&mut left[..780], &mut right[..780]));
        renderer
            .handle_mut()
            .submit_plan(Arc::new(p.compile_with(&factory, size)))
            .unwrap();
        assert_no_alloc(|| renderer.render_into(&mut left[780..], &mut right[780..]));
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
