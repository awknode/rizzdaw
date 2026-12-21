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

const BLOCKS: [usize; 5] = [64, 256, 480, 512, 4096];

#[test]
fn legacy_delay_budget_admits_exactly_two_bypass_buffers_and_one_history() {
    // Three stereo frames per sample; floor(2^23 / 3) = 2,796,202.
    for latency in [2_796_202, 2_796_203] {
        let mut p = Proj::new();
        let delay = Arc::new(plugin_slot(&format!("test.latency{latency}")));
        p.add_track(track(vec![]).with_devices(vec![delay.clone()]));
        let result = compile(
            &p.doc,
            &p.media,
            &DspProcessorFactory::new(),
            &TestPlugins::default(),
            cfg(64),
        );
        if latency == 2_796_202 {
            let plan = result.unwrap();
            assert_eq!(plan.device_latency(delay.id()), Some(2_796_202));
        } else {
            let error = result.unwrap_err();
            assert_eq!(
                error.errors[0].kind,
                rizz_engine::CompileIssueKind::Validation
            );
            assert!(error.errors[0].message.contains("64 MiB"));
        }
    }
}

fn depth_lane(t: rizz_core::Track, id: rizz_core::DeviceId) -> rizz_core::Track {
    use rizz_engine::automation::{Lane, Lanes, Parameter, Point, Shape};
    let mut lanes = Lanes::default();
    lanes.lanes.push(Lane {
        device: id,
        parameter: Parameter::Builtin {
            kind: BuiltinKind::Pump,
            key: "depth".into(),
        },
        // The second step is in flight during the tempo swap: sample 24100
        // at 120 BPM, but 19280 at 150 BPM.
        points: [(0, 100.), (964, 0.), (984, 100.)]
            .into_iter()
            .map(|(tick, value)| Point {
                tick,
                value,
                shape: Shape::Step,
            })
            .collect(),
    });
    let extra = lanes.apply(&t).unwrap();
    t.with_passthrough(extra)
}

// TestPlugins supplies sample-exact delays; Pump uses the shipping factory.
fn delayed_plan(p: &Proj, block: usize) -> rizz_engine::RenderPlan {
    let plan = compile(
        &p.doc,
        &p.media,
        &DspProcessorFactory::new(),
        &TestPlugins::default(),
        cfg(block),
    )
    .unwrap();
    assert!(plan.report().warnings.is_empty(), "{:?}", plan.report());
    plan
}

fn assert_null(out: &[f32], reference: &[f32], block: usize) {
    assert_eq!(out.len(), reference.len());
    let first = out
        .iter()
        .zip(reference)
        .position(|(x, y)| x.to_bits() != y.to_bits());
    assert_eq!(first, None, "first mismatch with {block} frames");
}

#[test]
fn padding_does_not_prime_keyed_pump_or_its_depth_control() {
    for automated in [false, true] {
        let mut p = Proj::new();
        let key = p.add_media(vec![dc(0., 24000), impulse(24000)]);
        let source = p.add_track(track(vec![clip(key, 0, BEAT)]).with_mute(true));
        let main = p.mono(dc(0.5, 24000));
        let params = ParamValues::new()
            .with("depth", if automated { 0. } else { 100. })
            .with("smoothing_ms", 5.);
        let device = Arc::new(pump().with_params(params));
        let patch = Patch {
            device_keys: vec![DeviceKey {
                device: device.id(),
                source,
                tap: Tap::PreFader,
            }],
            ..Default::default()
        };
        let t = hard_left(track(vec![clip(main, 0, BEAT)])).with_devices(vec![device.clone()]);
        let mut t = patch.apply(&t).unwrap();
        if automated {
            t = depth_lane(t, device.id());
        }
        p.add_track(t.clone());
        let reference = run(&p, 512, 9017);
        assert_eq!(reference[0], 0.);
        assert!(reference[9000] > 0. && reference[9000] < 0.5);
        p.replace_track(t.with_devices(vec![Arc::new(plugin_slot("test.latency337")), device]));
        for block in BLOCKS {
            let (out, r) = render(delayed_plan(&p, block), block, 337 + reference.len());
            assert!(nonzero(&r).is_empty() && nonzero(&out[..337]).is_empty());
            assert_eq!(out[337], 0., "automated={automated}, block={block}");
            assert_null(&out[337..], &reference, block);
        }
    }
}

fn pad(delay: usize, automated: bool) -> Proj {
    let mut p = Proj::new();
    let main = p.mono(dc(0.5, 96000));
    let device = pump();
    let id = device.id();
    let mut chain = vec![];
    if delay != 0 {
        chain.push(Arc::new(plugin_slot(&format!("test.latency{delay}"))));
    }
    chain.push(Arc::new(device));
    let t = hard_left(track(vec![clip(main, 0, BAR)])).with_devices(chain);
    p.add_track(if automated { depth_lane(t, id) } else { t });
    p
}

fn swap_render(
    p: &mut Proj,
    block: usize,
    frames: usize,
    edits: &[(usize, rizz_core::Document)],
) -> Vec<f32> {
    use rizz_core::engine_api::EngineCommandSink;
    let plan = Arc::new(delayed_plan(p, block));
    let mut renderer = rizz_engine::OfflineRenderer::new(plan, block).unwrap();
    let (mut l, mut r) = (vec![0.; frames], vec![0.; frames]);
    let mut start = 0;
    for (at, doc) in edits {
        assert_no_alloc(|| renderer.render_into(&mut l[start..*at], &mut r[start..*at]));
        p.doc = doc.clone();
        renderer
            .handle_mut()
            .submit_plan(Arc::new(delayed_plan(p, block)))
            .unwrap();
        start = *at;
    }
    assert_no_alloc(|| renderer.render_into(&mut l[start..], &mut r[start..]));
    assert!(!renderer.engine_mut().is_faulted());
    assert!(nonzero(&r).is_empty());
    l
}

#[test]
fn disabled_master_pump_does_not_erase_track_history_on_growth_or_shrink() {
    for (latency, looping) in [(337, false), (337, true), (4353, true)] {
        for block in BLOCKS {
            let mut p = pad(latency, false);
            if looping {
                p.set_loop(0, 966); // Wrap at 24150, inside the pending suffix.
            }
            let delay = Arc::new(plugin_slot("test.latency64"));
            let master = (**p.doc.master()).clone().with_devices(vec![delay.clone()]);
            p.doc = p.doc.with_master(Arc::new(master.clone()));
            let (reference, _) = render(delayed_plan(&p, block), block, 26000 + latency);
            let beat = 24000 + latency + 64;
            assert_eq!(reference[beat], 0.);
            let extra = master.with_devices(vec![delay, Arc::new(pump().with_enabled(false))]);
            let edits = [
                (24337, p.doc.clone().with_master(Arc::new(extra))),
                (24750, p.doc.clone()),
            ];
            let out = swap_render(&mut p, block, reference.len(), &edits);
            assert_eq!(out[beat], 0.);
            assert_null(&out, &reference, block);
        }
    }
}

#[test]
fn pending_pump_phase_and_depth_keep_the_tempo_that_generated_the_audio() {
    for automated in [false, true] {
        let run = |block, delay| {
            let mut p = pad(delay, automated);
            let faster = p.doc.clone().with_tempo(TempoBpm::new(150.).unwrap());
            swap_render(&mut p, block, 27000 + delay, &[(24337, faster)])
        };
        let reference = run(512, 0);
        assert_eq!(reference[24000], 0.);
        for delay in [337, 4353] {
            for block in BLOCKS {
                let out = run(block, delay);
                assert_eq!(out[24000 + delay], 0.);
                assert_null(&out[delay..], &reference, block);
            }
        }
    }
}

#[test]
fn entering_and_leaving_timed_plans_preserves_wrapped_legacy_automation() {
    use rizz_engine::mix::{Patch as Mix, Point};
    for latency in [1023, 1024, 1025, 4095, 4096, 4353] {
        let mut p = Proj::new();
        let m = p.mono(dc(0.5, 24000));
        let delay = Arc::new(plugin_slot(&format!("test.latency{latency}")));
        let t = hard_left(track(vec![clip(m, 0, BEAT)])).with_devices(vec![delay]);
        let mix = Mix {
            volume: vec![
                Point { tick: 0, value: 0. },
                Point {
                    tick: 13,
                    value: -20.,
                },
            ],
            ..Mix::default()
        };
        p.add_track(mix.apply(&t).unwrap());
        p.set_loop(0, 13); // 325 samples, many wraps within the retained suffix.
        let master_delay = Arc::new(plugin_slot("test.latency1025"));
        let master = (**p.doc.master())
            .clone()
            .with_devices(vec![master_delay.clone()]);
        p.doc = p.doc.with_master(Arc::new(master.clone()));
        let legacy = p.doc.clone();
        let extra = master.with_devices(vec![master_delay, Arc::new(pump().with_enabled(false))]);
        let timed = legacy.clone().with_master(Arc::new(extra));
        let (reference, _) = render(delayed_plan(&p, 512), 512, 22000);
        assert_eq!(reference[latency + 1025], 0.5);
        assert!(reference[latency + 1025 + 324] < 0.06);
        let edits = [
            (6337, timed.clone()),
            (6549, legacy.clone()),
            (11111, timed),
            (16345, legacy.clone()),
        ];
        for block in BLOCKS {
            p.doc = legacy.clone();
            let out = swap_render(&mut p, block, reference.len(), &edits);
            assert_null(&out, &reference, block);
        }
    }
}

#[test]
fn tempo_edit_and_history_resize_keep_pending_phase_and_depth_together() {
    for block in BLOCKS {
        let mut p = pad(4353, true);
        let delay = Arc::new(plugin_slot("test.latency1025"));
        let master = (**p.doc.master()).clone().with_devices(vec![delay.clone()]);
        p.doc = p.doc.with_master(Arc::new(master.clone()));
        let original = p.doc.clone();
        let faster = original.clone().with_tempo(TempoBpm::new(150.).unwrap());
        let reference = swap_render(&mut p, block, 32000, &[(24337, faster.clone())]);
        assert_eq!(reference[24000 + 4353 + 1025], 0.);
        p.doc = original;
        let extra = master.with_devices(vec![delay, Arc::new(pump().with_enabled(false))]);
        let edits = [
            (24337, faster.clone().with_master(Arc::new(extra))),
            (24750, faster),
        ];
        let out = swap_render(&mut p, block, reference.len(), &edits);
        assert_null(&out, &reference, block);
    }
}
