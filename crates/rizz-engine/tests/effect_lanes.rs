//! Parameter probes observe targets, independently of DSP smoothing or the
//! third-party choice to implement intra-block parameter changes.
mod common;

use common::*;
use rizz_core::plugin_api::{ParamEvent, PluginProcessor};
use rizz_core::processor::{ParamBlock, Processor};
use rizz_core::{BuiltinKind, DeviceSlot, Passthrough};
use rizz_engine::automation::{Lane, Lanes, Parameter, Point, Shape};
use rizz_engine::{OfflineRenderer, PluginDevice, PluginProvider, compile};
use rizz_persist::{Extensions, NoCodec, project};
use std::sync::Arc;

fn point(tick: i64, value: f64, shape: Shape) -> Point {
    Point { tick, value, shape }
}

fn gain(device: &DeviceSlot) -> Lane {
    Lane {
        device: device.id(),
        parameter: Parameter::Builtin {
            kind: BuiltinKind::GainPan,
            key: "gain_db".into(),
        },
        points: vec![
            point(0, 0., Shape::Linear),
            point(4, 1., Shape::Step),
            point(5, 0.5, Shape::Step),
        ],
    }
}

struct BuiltinProbe;
impl Processor for BuiltinProbe {
    fn params(&self) -> &'static [rizz_core::params::ParamDesc] {
        GAIN_PARAMS
    }
    fn set_sample_rate(&mut self, _: u32, _: usize) {}
    fn reset(&mut self) {}
    fn process(&mut self, l: &mut [f32], _: &mut [f32], frames: usize, params: &ParamBlock) {
        l[..frames].fill(params.get(0));
    }
}

#[test]
fn builtin_track_is_sample_accurate_across_swap_seek_and_loop_without_mutating_knobs() {
    use rizz_core::engine_api::EngineCommandSink;
    let mut p = Proj::new();
    let dev = builtin(BuiltinKind::GainPan);
    let factory = TestFactory::default().with(dev.id(), || Box::new(BuiltinProbe));
    let mut lanes = Lanes::default();
    lanes.lanes.push(gain(&dev));
    let t = hard_left(track(vec![])).with_devices(vec![Arc::new(dev.clone())]);
    let extra = lanes.apply(&t).unwrap();
    p.add_track(t.with_passthrough(extra));
    p.set_loop(0, 6);
    let plan = Arc::new(p.compile_with(&factory, 71));
    let mut renderer = OfflineRenderer::new(plan.clone(), 71).unwrap();
    let (mut l, mut r) = ([0.; 313], [0.; 313]);
    assert_no_alloc(|| renderer.render_into(&mut l[..65], &mut r));
    assert_eq!(plan.device_params(dev.id()).unwrap().get(0), 0.);
    renderer
        .handle_mut()
        .submit_plan(Arc::new(p.compile_with(&factory, 71)))
        .unwrap();
    assert_no_alloc(|| renderer.render_into(&mut l[65..], &mut r));
    for (i, &v) in l.iter().enumerate() {
        let j = i % 150;
        let expected = if j >= 125 {
            0.5
        } else {
            (j as f32 / 100.).min(1.)
        };
        assert_eq!(v, expected, "frame {i}");
    }
    renderer.start_at(91);
    assert_no_alloc(|| renderer.render_into(&mut l, &mut r));
    assert_eq!(l[0], 0.91);
}

struct Probe;

#[test]
fn write_monitor_expires_and_rejects_out_of_range_values() {
    let mut p = Proj::new();
    let dev = builtin(BuiltinKind::GainPan);
    let factory = TestFactory::default().with(dev.id(), || Box::new(BuiltinProbe));
    let mut lanes = Lanes::default();
    lanes.lanes.push(gain(&dev));
    let t = hard_left(track(vec![])).with_devices(vec![Arc::new(dev.clone())]);
    let extra = lanes.apply(&t).unwrap();
    p.add_track(t.with_passthrough(extra));
    let plan = Arc::new(p.compile_with(&factory, 64));
    let mut r = OfflineRenderer::new(plan.clone(), 64).unwrap();
    plan.preview_lane(dev.id(), 0, Some(0.75));
    let (mut l, mut right) = (vec![0.; 12001], vec![0.; 12001]);
    assert_no_alloc(|| r.render_into(&mut l, &mut right));
    assert!(l[..12000].iter().all(|v| *v == 0.75));
    assert_eq!(l[12000], 0.5);
    plan.preview_lane(dev.id(), 0, Some(25.));
    assert_eq!(r.render(1).0[0], 0.5);
}
impl PluginProvider for Probe {
    fn processor(&self, _: &DeviceSlot, _: u32, _: usize) -> Result<PluginDevice, String> {
        Ok(PluginDevice {
            processor: Box::new(Probe),
            latency_samples: 0,
        })
    }
}
impl PluginProcessor for Probe {
    fn process(&mut self, _: &[&[f32]], out: &mut [&mut [f32]], n: usize, events: &[ParamEvent]) {
        out[0][..n].fill(0.);
        out[1][..n].fill(0.);
        assert!(
            events
                .windows(2)
                .all(|w| w[0].sample_offset <= w[1].sample_offset)
        );
        assert!(events.len() <= 256);
        for e in events {
            let ch = if e.param_id == 70001 { 0 } else { 1 };
            out[ch][e.sample_offset as usize] = e.value as f32;
        }
    }
}

#[test]
fn master_plugin_dense_events_follow_track_and_prior_master_latency() {
    let mut p = Proj::new();
    let effect = plugin_slot("test.effect");
    let mut lanes = Lanes::default();
    lanes.master = true;
    for (id, shape) in [(70001, Shape::Curved), (5, Shape::Step)] {
        lanes.lanes.push(Lane {
            device: effect.id(),
            parameter: Parameter::Plugin {
                plugin_id: "test.effect".into(),
                id,
            },
            points: vec![
                point(0, 1., shape),
                point(4, 0., Shape::Linear),
                point(8, 1., Shape::Linear),
            ],
        });
    }
    let delay = || Arc::new(builtin(BuiltinKind::Compressor)); // TestFactory gives 64 frames
    let t = track(vec![]).with_devices(vec![delay()]);
    let extra = lanes.apply(&t).unwrap();
    p.add_track(t.with_passthrough(extra));
    let master = (**p.doc.master())
        .clone()
        .with_devices(vec![delay(), Arc::new(effect)]);
    p.doc = p.doc.with_master(Arc::new(master));
    let run = |block| {
        render(
            compile(
                &p.doc,
                &p.media,
                &TestFactory::default(),
                &Probe,
                cfg(block),
            )
            .unwrap(),
            block,
            4096,
        )
    };
    let (l, r) = run(4096);
    assert_eq!(run(37), (l.clone(), r.clone()));
    assert_eq!(l[127], 0.);
    assert_eq!(l[128], 1.);
    assert_eq!(l[153], 0.84375);
    assert_eq!(r[227], 1.);
    assert_eq!(r[228], 0.);
    assert_eq!(l[229], 0.01);
    assert_eq!(r[4095], 1.);
}

#[test]
fn project_roundtrip_preserves_unknown_fields_and_rejects_unsafe_edits() {
    let mut p = Proj::new();
    let dev = builtin(BuiltinKind::GainPan);
    let mut data = Lanes::default();
    let mut lane = gain(&dev);
    lane.put(point(4, 0.8, Shape::Curved)).unwrap();
    assert_eq!(lane.points.len(), 3);
    assert!(lane.put(point(1, f64::NAN, Shape::Step)).is_err());
    data.lanes.push(lane.clone());
    let t = track(vec![])
        .with_devices(vec![Arc::new(dev)])
        .with_passthrough(Passthrough::from_json(r#"{"unknown":17}"#));
    let extra = data.apply(&t).unwrap();
    p.add_track(t.clone().with_passthrough(extra));
    let bytes = project::encode_rizz(&p.doc, &Extensions::default(), &NoCodec).unwrap();
    let doc = project::decode_rizz(&bytes, &NoCodec).unwrap().document;
    let reopened = &doc.tracks()[0];
    assert_eq!(Lanes::read(reopened).unwrap(), data);
    assert!(
        reopened
            .passthrough()
            .as_json()
            .unwrap()
            .contains("unknown")
    );
    let future = t.clone().with_passthrough(Passthrough::from_json(
        r#"{"org.rizzdaw.effect-lanes":{"version":2}}"#,
    ));
    assert!(data.apply(&future).is_err());
    data.lanes.push(lane);
    assert!(data.apply(&t).is_err());
}
