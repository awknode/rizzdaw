//! A downstream gain move must travel with the audio through an upstream delay.
mod common;

use common::*;
use rizz_core::engine_api::EngineCommandSink;
use rizz_core::processor::{ParamBlock, Processor};
use rizz_core::{BuiltinKind, TempoBpm};
use rizz_engine::OfflineRenderer;
use rizz_engine::automation::{Lane, Lanes, Parameter, Point, Shape};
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

fn play(block: usize, delay: usize, shape: Shape, edits: &[(usize, f64)]) -> Vec<f32> {
    let mut p = Proj::new();
    let media = p.mono(dc(0.25, 96000));
    let gain = builtin(BuiltinKind::GainPan);
    let factory = TestFactory::default().with(gain.id(), || Box::new(Target));
    let mut lanes = Lanes::default();
    lanes.lanes.push(Lane {
        device: gain.id(),
        parameter: Parameter::Builtin {
            kind: BuiltinKind::GainPan,
            key: "gain_db".into(),
        },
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
    let mut player =
        OfflineRenderer::new(Arc::new(p.compile_with(&factory, block)), block).unwrap();
    let mut l = vec![0.; 27000 + delay];
    let mut r = vec![0.; l.len()];
    let mut from = 0;
    for &(at, bpm) in edits {
        assert_no_alloc(|| player.render_into(&mut l[from..at], &mut r[from..at]));
        p.doc = p.doc.clone().with_tempo(TempoBpm::new(bpm).unwrap());
        player
            .handle_mut()
            .submit_plan(Arc::new(p.compile_with(&factory, block)))
            .unwrap();
        from = at;
    }
    assert_no_alloc(|| player.render_into(&mut l[from..], &mut r[from..]));
    assert!(!player.engine_mut().is_faulted());
    l
}

#[test]
fn in_flight_gain_keeps_its_authored_tempo() {
    for shape in [Shape::Step, Shape::Linear] {
        for edits in [&[(24337, 150.)][..], &[(24337, 150.), (24413, 90.)]] {
            let reference = play(512, 0, shape, edits);
            // 48 kHz, 120 BPM, 960 ticks per beat: tick 964 = sample 24100.
            assert_eq!(reference[24000], 0.);
            assert_eq!(reference[24100], -0.5);
            for delay in [4353, 337] {
                for block in [64, 127, 512, 4096] {
                    let delayed = play(block, delay, shape, edits);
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
