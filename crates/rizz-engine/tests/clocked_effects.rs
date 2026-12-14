//! X5: exercise the real device factory, transport timeline and sidechain bus.
mod common;

use common::*;
use rizz_core::{BuiltinKind, ParamValues, TempoBpm};
use rizz_engine::mix::v2::{DeviceKey, Patch, Tap};
use rizz_engine::{DspProcessorFactory, NoPlugins, compile};
use std::sync::Arc;

fn pump() -> rizz_core::DeviceSlot {
    builtin(BuiltinKind::Pump).with_params(ParamValues::new().with("depth", 100.))
}

fn run(p: &Proj, block: usize, frames: usize) -> Vec<f32> {
    let plan = compile(
        &p.doc,
        &p.media,
        &DspProcessorFactory::new(),
        &NoPlugins,
        cfg(block),
    )
    .unwrap();
    assert!(
        plan.report().warnings.is_empty(),
        "{:?}",
        plan.report().warnings
    );
    let (l, r) = render(plan, block, frames);
    assert!(r.iter().all(|v| *v == 0.));
    l
}

#[test]
fn pump_follows_project_tempo_and_non_beat_loop_wrap_in_every_partition() {
    for (tempo, period) in [(120., 24000), (150., 19200)] {
        let mut p = Proj::new();
        p.doc = p.doc.with_tempo(TempoBpm::new(tempo).unwrap());
        let m = p.mono(dc(0.5, 96000));
        let insert = pump();
        let id = insert.id();
        p.add_track(hard_left(track(vec![clip(m, 0, BAR)])).with_devices(vec![Arc::new(insert)]));
        // A 1.5-beat loop cuts across the duck cycle. Continuing the old phase
        // after wrap would leave the first transient completely exposed.
        p.set_loop(0, BEAT + BEAT / 2);
        let plan = compile(
            &p.doc,
            &p.media,
            &DspProcessorFactory::new(),
            &NoPlugins,
            cfg(512),
        )
        .unwrap();
        assert_eq!(plan.device_available(id), Some(true));
        assert_eq!(plan.device_latency(id), Some(0));
        let cycle = period * 3 / 2;
        let n = 2 * cycle + 307;
        let baseline = run(&p, 512, n);
        for at in [period, cycle, cycle + period, 2 * cycle] {
            assert!(baseline[at].abs() < 1e-6, "expected full duck at {at}");
        }
        assert_eq!(baseline[period * 7 / 8], 0.5);
        for block in [64, 256, 480, 4096] {
            let out = run(&p, block, n);
            let first = out
                .iter()
                .zip(&baseline)
                .position(|(x, y)| x.to_bits() != y.to_bits());
            assert_eq!(first, None, "{tempo} BPM, {block} frames");
        }
    }
}

#[test]
fn pump_uses_muted_pre_key_without_mixing_it_into_the_signal() {
    let mut p = Proj::new();
    let mut hits = vec![0.; 24000];
    hits[4000] = 1.;
    let key = p.add_media(vec![dc(0., 24000), hits]);
    let source = p.add_track(track(vec![clip(key, 0, BEAT)]).with_mute(true));
    let m = p.mono(dc(0.5, 24000));
    let device = pump();
    let patch = Patch {
        device_keys: vec![DeviceKey {
            device: device.id(),
            source,
            tap: Tap::PreFader,
        }],
        ..Default::default()
    };
    let main = hard_left(track(vec![clip(m, 0, BEAT)])).with_devices(vec![Arc::new(device)]);
    p.add_track(patch.apply(&main).unwrap());
    for block in [64, 256, 480, 512, 4096] {
        let out = run(&p, block, 9017);
        assert_eq!(out[3999], 0.5);
        assert!(out[4000].abs() < 1e-6);
        assert!(out[4001] < out[9000] && out[9000] < 0.5);
    }
}

#[test]
fn pump_phase_and_automation_both_follow_delayed_audio() {
    use rizz_engine::ProcessorFactory;
    use rizz_engine::automation::{Lane, Lanes, Parameter, Point, Shape};
    struct Factory;
    impl ProcessorFactory for Factory {
        fn create(
            &self,
            kind: BuiltinKind,
            _: &rizz_core::DeviceSlot,
        ) -> Result<Box<dyn rizz_core::processor::Processor>, String> {
            assert_eq!(kind, BuiltinKind::GainPan);
            Ok(Box::new(LatencyProc::new(337)))
        }
        fn create_clocked(&self, kind: BuiltinKind) -> Option<rizz_dsp::clocked::Effect> {
            DspProcessorFactory::new().create_clocked(kind)
        }
    }
    let mut p = Proj::new();
    let m = p.mono(dc(0.5, 96000));
    let device = Arc::new(pump());
    let mut lanes = Lanes::default();
    lanes.lanes.push(Lane {
        device: device.id(),
        parameter: Parameter::Builtin {
            kind: BuiltinKind::Pump,
            key: "depth".into(),
        },
        points: vec![
            Point {
                tick: 0,
                value: 100.,
                shape: Shape::Step,
            },
            Point {
                tick: 1200,
                value: 0.,
                shape: Shape::Step,
            },
        ],
    });
    let t = hard_left(track(vec![clip(m, 0, BAR)])).with_devices(vec![device.clone()]);
    let t = t.clone().with_passthrough(lanes.apply(&t).unwrap());
    p.add_track(t.clone());
    let reference = run(&p, 512, 51000);
    assert!(reference[24000].abs() < 1e-6);
    assert!((reference[48000] - 0.5).abs() < 1e-5);
    p.replace_track(t.with_devices(vec![Arc::new(builtin(BuiltinKind::GainPan)), device]));
    for block in [64, 256, 480, 512, 4096] {
        let plan = compile(&p.doc, &p.media, &Factory, &NoPlugins, cfg(block)).unwrap();
        let (out, _) = render(plan, block, reference.len() + 337);
        assert!(out[..337].iter().all(|s| *s == 0.));
        let first = out[337..]
            .iter()
            .zip(&reference)
            .position(|(x, y)| x.to_bits() != y.to_bits());
        assert_eq!(first, None, "phase/automation drift with {block} frames");
    }
}
