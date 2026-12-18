//! A downstream gain move must travel with the audio through an upstream delay.
mod common;

use common::*;
use rizz_core::engine_api::EngineCommandSink;
use rizz_core::plugin_api::{ParamEvent, PluginProcessor};
use rizz_core::processor::{ParamBlock, Processor};
use rizz_core::{BuiltinKind, DeviceKind, DeviceSlot, TempoBpm};
use rizz_engine::automation::{Lane, Lanes, Parameter, Point, Shape};
use rizz_engine::{OfflineRenderer, PluginDevice, PluginProvider, compile};
use std::sync::Arc;

// Observe the actual automation target, independent of a gain smoothing law.
struct Target;
impl Processor for Target {
    fn params(&self) -> &'static [rizz_core::params::ParamDesc] {
        GAIN_PARAMS
    }
    fn set_sample_rate(&mut self, _: u32, _: usize) {}
    fn reset(&mut self) {}
    fn process(&mut self, left: &mut [f32], _: &mut [f32], n: usize, params: &ParamBlock) {
        left[..n].fill(params.get(0));
    }
}

const EFFECT: &str = "test.automation";

impl PluginProvider for Target {
    fn processor(
        &self,
        slot: &DeviceSlot,
        rate: u32,
        block: usize,
    ) -> Result<PluginDevice, String> {
        if matches!(slot.kind(), DeviceKind::Clap { plugin_id, .. } if plugin_id == EFFECT) {
            Ok(PluginDevice {
                processor: Box::new(Target),
                latency_samples: 0,
            })
        } else {
            TestPlugins::default().processor(slot, rate, block)
        }
    }
}

impl PluginProcessor for Target {
    fn process(&mut self, _: &[&[f32]], out: &mut [&mut [f32]], n: usize, events: &[ParamEvent]) {
        out[0][..n].fill(0.);
        for event in events {
            assert_eq!(event.param_id, 70001);
            out[0][event.sample_offset as usize] = event.value as f32;
        }
    }
}

fn play(
    block: usize,
    delay: usize,
    shape: Shape,
    edits: &[(usize, f64)],
    plugin: bool,
) -> Vec<f32> {
    let mut p = Proj::new();
    let media = p.mono(dc(0.25, 96000));
    let (gain, parameter) = if plugin {
        (
            plugin_slot(EFFECT),
            Parameter::Plugin {
                plugin_id: EFFECT.into(),
                id: 70001,
            },
        )
    } else {
        (
            builtin(BuiltinKind::GainPan),
            Parameter::Builtin {
                kind: BuiltinKind::GainPan,
                key: "gain_db".into(),
            },
        )
    };
    let factory = TestFactory::default().with(gain.id(), || Box::new(Target));
    let mut lanes = Lanes::default();
    lanes.lanes.push(Lane {
        device: gain.id(),
        parameter,
        points: vec![
            Point {
                tick: 960,
                value: 0.,
                shape,
            },
            Point {
                tick: 964,
                value: -0.5,
                shape: Shape::Step,
            },
        ],
    });
    let mut chain = vec![];
    if delay > 0 {
        chain.push(Arc::new(plugin_slot(&format!("test.latency{delay}"))));
    }
    chain.push(Arc::new(gain));
    let t = hard_left(track(vec![clip(media, 0, BAR)])).with_devices(chain);
    let extra = lanes.apply(&t).unwrap();
    p.add_track(t.with_passthrough(extra));
    let build =
        |p: &Proj| Arc::new(compile(&p.doc, &p.media, &factory, &Target, cfg(block)).unwrap());
    let mut player = OfflineRenderer::new(build(&p), block).unwrap();
    let mut l = vec![0.; 27000 + delay];
    let mut r = vec![0.; l.len()];
    let mut from = 0;
    for &(at, bpm) in edits {
        assert_no_alloc(|| player.render_into(&mut l[from..at], &mut r[from..at]));
        p.doc = p.doc.clone().with_tempo(TempoBpm::new(bpm).unwrap());
        player.handle_mut().submit_plan(build(&p)).unwrap();
        from = at;
    }
    assert_no_alloc(|| player.render_into(&mut l[from..], &mut r[from..]));
    assert!(!player.engine_mut().is_faulted());
    l
}

#[test]
fn in_flight_gain_keeps_its_authored_tempo() {
    check_timing(false);
}

#[test]
fn in_flight_plugin_events_keep_their_authored_tempo() {
    check_timing(true);
}

// Exactly one path to master: two latency buffers per insert and one
// position history shared by every lane. Only a downstream curve adds
// historical tempos. The internal delay allocation limit is 64 MiB.
#[test]
fn delayed_lane_budget_is_inclusive_and_charged_once() {
    for (downstream, limit) in [(false, 2_796_202), (true, 2_097_152)] {
        for delay in [limit, limit + 1] {
            let mut p = Proj::new();
            // Match the full 120 BPM bar at 48 kHz. A short source would
            // contaminate the admission verdict with a SourceClamped warning.
            let media = p.mono(dc(0.25, 96_000));
            let mut devices = vec![Arc::new(plugin_slot(&format!("test.latency{delay}")))];
            let mut lanes = Lanes::default();
            let mut factory = TestFactory::default();
            for _ in 0..2 {
                let gain = builtin(BuiltinKind::GainPan);
                factory = factory.with(gain.id(), || Box::new(Target));
                lanes.lanes.push(Lane {
                    device: gain.id(),
                    parameter: Parameter::Builtin {
                        kind: BuiltinKind::GainPan,
                        key: "gain_db".into(),
                    },
                    points: vec![
                        Point {
                            tick: 0,
                            value: 0.,
                            shape: Shape::Step,
                        },
                        Point {
                            tick: 1,
                            value: -0.5,
                            shape: Shape::Step,
                        },
                    ],
                });
                devices.push(Arc::new(gain));
            }
            if !downstream {
                devices.rotate_left(1);
            }
            let t = hard_left(track(vec![clip(media, 0, BAR)])).with_devices(devices);
            let extra = lanes.apply(&t).unwrap();
            p.add_track(t.with_passthrough(extra));
            let admitted = match compile(&p.doc, &p.media, &factory, &Target, cfg(128)) {
                Ok(plan) => {
                    assert!(plan.report().is_clean(), "{:?}", plan.report());
                    true
                }
                Err(report) => {
                    assert_eq!(report.errors.len(), 1, "{report:?}");
                    assert!(
                        report.errors[0].message.contains("64 MiB of delay storage"),
                        "{report:?}"
                    );
                    false
                }
            };
            println!("downstream={downstream} latency={delay} admitted={admitted}");
            assert_eq!(admitted, delay == limit);
        }
    }
}

fn check_timing(plugin: bool) {
    for shape in [Shape::Step, Shape::Linear] {
        for edits in [&[(24337, 150.)][..], &[(24337, 150.), (24413, 90.)]] {
            let reference = play(512, 0, shape, edits, plugin);
            // 48 kHz, 120 BPM, 960 ticks per beat: tick 964 = sample 24100.
            assert_eq!(reference[24000], 0.);
            if shape == Shape::Linear {
                assert_eq!(reference[24050], -0.25);
            }
            assert_eq!(reference[24100], -0.5);
            for delay in [4353, 337] {
                for block in [64, 127, 512, 4096] {
                    let delayed = play(block, delay, shape, edits, plugin);
                    if let Some(i) = reference
                        .iter()
                        .zip(&delayed[delay..])
                        .position(|(a, b)| a != b)
                    {
                        panic!(
                            "block={block} latency={delay} output={} source={i} expected={} got={}",
                            i + delay,
                            reference[i],
                            delayed[i + delay]
                        );
                    }
                }
            }
        }
    }
}
