//! Observe incoming pan controls directly, before any processor smoothing.
mod common;
use common::*;
use rizz_core::{
    BuiltinKind, Passthrough, TrackId,
    processor::{ParamBlock, Processor},
};
use rizz_engine::{
    NoPlugins, OfflineRenderer, ProcessorFactory,
    automation::{Point, Shape},
    compile,
    mix::{MusicRack, RackChain, RackControl, RackStage},
    rack::macro_lanes::{Lane, Lanes},
};
use serde_json::json;
use std::sync::Arc;

struct Meter;
impl Processor for Meter {
    fn params(&self) -> &'static [rizz_core::params::ParamDesc] {
        rizz_dsp::builtin_params(BuiltinKind::GainPan)
    }
    fn set_sample_rate(&mut self, _: u32, _: usize) {}
    fn reset(&mut self) {}
    fn process(&mut self, l: &mut [f32], _: &mut [f32], n: usize, p: &ParamBlock) {
        l[..n].fill(p.get(1));
    }
}
impl ProcessorFactory for Meter {
    fn create(
        &self,
        k: BuiltinKind,
        _: &rizz_core::DeviceSlot,
    ) -> Result<Box<dyn Processor>, String> {
        match k {
            BuiltinKind::Compressor => Ok(Box::new(LatencyProc::new(64))),
            BuiltinKind::GainPan => Ok(Box::new(Meter)),
            _ => Err("Unexpected stage".into()),
        }
    }
}
fn setup(manual: f32, lane: bool, moving: bool) -> (Proj, TrackId) {
    let mut p = Proj::new();
    let media = p.mono(dc(0., 24000));
    let chain = |delay: bool| {
        let mut stages = vec![];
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
            name: "Lane".into(),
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
        name: "Test".into(),
        instrument: false,
        bypass: false,
        labels: Default::default(),
        macros: [manual; 8],
        chains: vec![chain(false), chain(true)],
    };
    let mut fields = json!({(MusicRack::KEY):rack});
    if moving {
        fields[rizz_engine::modulators::KEY] = json!({"version":1,"modulators":[{"slot":0,"source":{"type":"lfo","shape":"square","sync":"1/64","retrigger":"transport"},"targets":[{"param":"rack.macro.8","depth":0.125,"polarity":"bipolar"}]}]});
    }
    let mut owner = track(vec![clip(media, 0, BEAT)])
        .with_passthrough(Passthrough::from_json(fields.to_string()));
    if lane {
        let mut lanes = Lanes::default();
        lanes.lanes.push(Lane {
            target: "rack.macro.8".into(),
            points: vec![
                Point {
                    tick: 0,
                    value: 0.25,
                    shape: Shape::Step,
                },
                Point {
                    tick: 20,
                    value: 0.75,
                    shape: Shape::Linear,
                },
            ],
        });
        let data = lanes.apply(&owner).unwrap();
        owner = owner.with_passthrough(data);
    }
    let id = p.add_track(owner);
    (p, id)
}

fn render(manual: f32, lane: bool, moving: bool, monitor: Option<f32>, block: usize) -> Vec<f32> {
    let (p, id) = setup(manual, lane, moving);
    let plan = Arc::new(compile(&p.doc, &p.media, &Meter, &NoPlugins, cfg(block)).unwrap());
    assert_eq!(plan.output_latency(), 64);
    plan.preview_macro(id, "rack.macro.8", monitor);
    let mut driver = OfflineRenderer::new(plan.clone(), block).unwrap();
    let (mut l, mut r) = (vec![0.; 13000], vec![0.; 13000]);
    assert_no_alloc(|| driver.render_into(&mut l, &mut r));
    assert!(!driver.engine_mut().is_faulted());
    if lane {
        assert_eq!(plan.rack_macro_ranges(id)[7].unwrap()[1], 0.75);
    }
    l
}

#[test]
fn disappearing_mappings_leave_the_lane_dormant_until_restored() {
    let (mut p, id) = setup(0.5, true, true);
    let original = p.track(id);
    let lanes = Lanes::read(&original).unwrap();
    let mut data: serde_json::Value =
        serde_json::from_str(original.passthrough().as_json().unwrap()).unwrap();
    let mut rack = MusicRack::read(&original).unwrap().unwrap();
    for chain in &mut rack.chains {
        let pan = chain
            .stages
            .last_mut()
            .unwrap()
            .params
            .get_mut("pan")
            .unwrap();
        pan.mapping = None;
        pan.value = 0.125;
    }
    data[MusicRack::KEY] = json!(rack);
    p.replace_track(
        original
            .clone()
            .with_passthrough(Passthrough::from_json(data.to_string())),
    );
    let dormant = Arc::new(compile(&p.doc, &p.media, &Meter, &NoPlugins, cfg(512)).unwrap());
    assert_eq!(dormant.rack_macro_ranges(id), [None; 8]);
    dormant.preview_macro(id, "rack.macro.8", Some(1.));
    let mut driver = OfflineRenderer::new(dormant, 512).unwrap();
    let (mut l, mut r) = ([0.; 1024], [0.; 1024]);
    assert_no_alloc(|| driver.render_into(&mut l, &mut r));
    assert!(l[64..].iter().all(|&v| v == 0.25));
    assert_eq!(Lanes::read(&p.track(id)).unwrap(), lanes);
    p.replace_track(original);
    let restored = Arc::new(compile(&p.doc, &p.media, &Meter, &NoPlugins, cfg(512)).unwrap());
    let mut driver = OfflineRenderer::new(restored.clone(), 512).unwrap();
    assert_no_alloc(|| driver.render_into(&mut l, &mut r));
    assert_eq!((l[563], l[564], l[814]), (0.25, -0.75, -0.25));
    assert_eq!(
        restored.rack_macro_ranges(id)[7],
        Some([0.625, 0.75, 0.875])
    );
}

#[test]
fn compensated_steps_match_manual_with_no_modulators() {
    let low = render(0.25, false, false, None, 256);
    let high = render(0.75, false, false, None, 256);
    for block in [64, 71, 256, 480, 512, 4096] {
        let a = render(0.5, true, false, None, block);
        // 20 ticks at 120 BPM = 500 frames plus 64 frames of PDC.
        assert_eq!(&a[64..564], &low[64..564]);
        assert_eq!(&a[564..], &high[564..]);
        assert_eq!((a[563], a[564]), (0.5, -0.5));
        // Without M2 offsets there is no coincidental equality at expiry:
        // 250 ms at 48 kHz, starting after 64 frames of compensation.
        let monitored = render(0.5, true, false, Some(1.), block);
        assert_eq!((monitored[12063], monitored[12064]), (-1., -0.5));
    }
}
#[test]
fn macro_base_before_m2_and_independent_monitor_leases() {
    for block in [64, 480] {
        let a = render(0.5, true, true, None, block);
        assert_eq!((a[64], a[564], a[814]), (0.25, -0.75, -0.25));
        let b = render(0.5, true, true, Some(1.), block);
        assert_eq!(b[100], -1.);
        assert_eq!(b[814], -0.75);
        assert_eq!(b[12063], -0.75);
        assert_eq!(b[12064], -0.75);
        assert_eq!(&b[12064..], &a[12064..]);
    }
}
