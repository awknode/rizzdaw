use super::*;

#[test]
fn compile_reorder_carry_and_remove_clocked_devices() {
    use rizz_engine::{EngineConfig, MediaCacheProvider, NoPlugins, compile, recompile};
    let original = crate::project::untitled();
    let slot = |kind| Arc::new(DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(kind)));
    let a = slot(K::Pump);
    let b = slot(K::AutoFilter);
    let c = slot(K::Pump);
    let project = |slots| {
        original.as_ref().clone().with_master(Arc::new(
            original.master().as_ref().clone().with_devices(slots),
        ))
    };
    let doc = project(vec![a.clone(), b.clone()]);
    let media = MediaCacheProvider::new(Arc::new(rizz_media::MediaCache::new()));
    let cfg = EngineConfig::new(48000, 512);
    let first = Factory::default();
    let plan = compile(&doc, &media, &first, &NoPlugins, cfg).unwrap();
    let old = first.bind(&doc, &plan, None, &Readings::default());
    assert_eq!(old.taps[&b.id()].kind(), K::AutoFilter);
    let doc = project(vec![c.clone(), a.clone()]);
    let second = Factory::default();
    let next = recompile(&doc, &media, &second, &NoPlugins, cfg, &plan).unwrap();
    let new = second.bind(&doc, &next, Some(&plan), &old);
    assert_eq!(new.taps.len(), 2);
    assert_eq!(new.taps[&c.id()].kind(), K::Pump);
    assert_eq!(new.taps[&a.id()].kind(), K::Pump);
    assert!(!new.taps.contains_key(&b.id()));
}
use rizz_core::{ConstantTempoMap, TempoBpm, processor::ParamBlock};

#[test]
fn clocked_taps_follow_rendered_samples_and_clear_after_stop() {
    let factory = Factory::default();
    let mut pump = factory.create_clocked(K::Pump).unwrap();
    let mut filter = factory.create_clocked(K::AutoFilter).unwrap();
    let pump_id = DeviceId::new();
    let filter_id = DeviceId::new();
    let mut cards = [
        DeviceCardData::builtin(pump_id, K::Pump, &[]),
        DeviceCardData::builtin(filter_id, K::AutoFilter, &[]),
    ];
    let mut live = Readings {
        taps: [pump_id, filter_id]
            .into_iter()
            .zip(factory.clocked.into_inner())
            .collect(),
        ..Default::default()
    };
    assert!(live.poll(&cards, true).is_empty());
    let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), 48000).unwrap();
    let gain = ParamBlock::from_descs(pump.processor().params());
    let controls = ParamBlock::from_descs(filter.processor().params());
    controls.set(8, 0.); // LFO depth zero leaves the base cutoff untouched.
    for start in [0, 12000] {
        pump.process_at(&mut [1.; 2], &mut [1.; 2], &gain, start, &map);
        filter.process_at(&mut [1.; 2], &mut [1.; 2], &controls, start, &map);
        let values: HashMap<_, _> = live.poll(&cards, true).into_iter().collect();
        let Reading::PumpTick(tick) = values[&pump_id] else {
            panic!()
        };
        assert!((tick - (start + 1) as f64 * 0.04).abs() < 1e-7);
        let Reading::AutoFilter(trace) = &values[&filter_id] else {
            panic!()
        };
        assert_eq!(trace.len(), if start == 0 { 1 } else { 2 });
        for &(lfo, hz) in trace.iter() {
            assert!((-1.0..=1.).contains(&lfo));
            assert!((hz - 1000.).abs() < 0.01);
        }
    }
    cards[0].enabled = false;
    assert_eq!(live.poll(&cards, true).len(), 1);
    assert!(live.poll(&cards, false).is_empty());
    assert!(live.poll(&cards, true).is_empty());
}

#[test]
fn observed_crush_preserves_track_seed_and_only_reports_applied_mix() {
    let id = DeviceId::new();
    let owner = Some(TrackId::new());
    let slot = DeviceSlot::new(id, DeviceKind::Builtin(K::Crush));
    let factory = Factory::default();
    let mut observed = factory.create_crush(&slot, owner).unwrap();
    let mut native = DspProcessorFactory.create_crush(&slot, owner).unwrap();
    let params = ParamBlock::from_descs(native.params());
    params.set(1, 6600.);
    params.set(2, 94.);
    params.set(4, 25.);
    let mut live = Readings {
        taps: factory.direct.into_inner(),
        ..Default::default()
    };
    let cards = [DeviceCardData::builtin(id, K::Crush, &[])];
    assert!(live.poll(&cards, true).is_empty());
    let render = |p: &mut dyn Processor| {
        p.set_sample_rate(48000, 2048);
        let mut left: Vec<_> = (0..2048).map(|x| x as f32 / 2048.).collect();
        p.process(&mut left, &mut [0.; 2048], 2048, &params);
        left
    };
    assert_eq!(render(observed.as_mut()), render(native.as_mut()));
    assert_eq!(live.poll(&cards, true), vec![(id, Reading::CrushWet(0.25))]);
    live.displays
        .get_mut(&id)
        .unwrap()
        .latest
        .as_mut()
        .unwrap()
        .0 -= Duration::from_secs(1);
    assert!(live.poll(&cards, true).is_empty());
}

#[test]
fn squash_reports_three_real_trims_on_silence() {
    let id = DeviceId::new();
    let factory = Factory::default();
    let slot = DeviceSlot::new(id, DeviceKind::Builtin(K::Squash));
    let mut p = factory.create(K::Squash, &slot).unwrap();
    let block = ParamBlock::from_descs(p.params());
    block.set(0, 0.);
    block.set(11, -3.);
    block.set(18, 1.);
    block.set(25, 2.);
    let mut live = Readings {
        taps: factory.direct.into_inner(),
        ..Default::default()
    };
    let cards = [DeviceCardData::builtin(id, K::Squash, &[])];
    assert!(live.poll(&cards, true).is_empty());
    p.process(&mut [0.; 2048], &mut [0.; 2048], 2048, &block);
    assert_eq!(
        live.poll(&cards, true),
        vec![(id, Reading::SquashDb([-3., 1., 2.]))]
    );
}
