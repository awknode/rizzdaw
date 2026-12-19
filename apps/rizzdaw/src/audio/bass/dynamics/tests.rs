use super::*;
use rizz_core::{ParamValues, Rgb, Track, engine_api::EngineCommandSink};
use rizz_engine::{
    EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer, alloc_guard::assert_no_alloc,
    compile, recompile,
};

fn master(devices: Vec<Arc<DeviceSlot>>) -> Document {
    let project = crate::project::untitled();
    project.as_ref().clone().with_master(Arc::new(
        project.master().as_ref().clone().with_devices(devices),
    ))
}

fn slot(id: DeviceId, kind: K) -> DeviceSlot {
    DeviceSlot::new(id, DeviceKind::Builtin(kind))
}

fn media() -> MediaCacheProvider {
    MediaCacheProvider::new(Arc::new(rizz_media::MediaCache::new()))
}

fn render(player: &mut OfflineRenderer) {
    assert_no_alloc(|| player.render_into(&mut [0.; 2048], &mut [0.; 2048]));
}

#[test]
fn x10_virtual_rack_owners_carry_bypass_and_removal() {
    use rizz_core::{Clip, ClipId, Db, MediaId, MediaRef, Passthrough, Ticks, document::Blake3Hex};
    use rizz_engine::mix::{MusicRack, RackControl, RackStage};
    use serde_json::json;

    let asset = MediaId::new();
    let reference = MediaRef::new(
        asset,
        "voice.wav",
        Blake3Hex::new("0".repeat(64)).unwrap(),
        2,
        48000,
        96000,
    )
    .unwrap();
    let voice = |range| {
        let mut rack = crate::session::rack::factory::example(3);
        let control = |value| RackControl {
            value,
            mapping: None,
        };
        rack.chains[0].stages.push(RackStage {
            kind: K::Gate,
            enabled: true,
            params: [
                ("range_db".into(), control(range)),
                ("threshold_db".into(), control(0.)),
            ]
            .into(),
        });
        let pattern = json!({"org.rizzdaw.pattern":{"instrument":"synth","version":1,"midi":{
            "version":1,"root":0,"bars":1,"step":240,"scale":"Major","tone":"Silk",
            "notes":[{"key":60,"velocity":100,"start":0,"duration":480}]
        }}});
        let clip = Clip::new(ClipId::new(), asset, Ticks::ZERO, Ticks(3840))
            .unwrap()
            .with_gain_db(Db::new(-24.).unwrap())
            .unwrap()
            .with_passthrough(Passthrough::from_json(pattern.to_string()));
        Track::new(TrackId::new(), "Voice", Rgb::new(2, 3, 4))
            .with_clip(clip.into())
            .with_passthrough(Passthrough::from_json(
                json!({(MusicRack::KEY):rack}).to_string(),
            ))
    };
    let (a, b) = (voice(11.), voice(27.));
    let doc = master(vec![])
        .with_media(reference.into())
        .with_tracks(vec![a.clone().into(), b.clone().into()]);
    let cfg = EngineConfig::new(48000, 512);
    let media = media();
    let f = Factory::default();
    let first = Arc::new(compile(&doc, &media, &f, &NoPlugins, cfg).unwrap());
    let mut live = f.bind(&doc, &first, None, &Readings::default());
    let mut player = OfflineRenderer::new(first.clone(), 512).unwrap();
    let native = compile(&doc, &media, &DspProcessorFactory, &NoPlugins, cfg).unwrap();
    let expected = OfflineRenderer::new(Arc::new(native), 512)
        .unwrap()
        .render(2048);
    let (mut l, mut r) = ([0.; 2048], [0.; 2048]);
    assert_no_alloc(|| player.render_into(&mut l, &mut r));
    assert!(l.iter().any(|s| s.abs() > 1e-6));
    assert_eq!((l.to_vec(), r.to_vec()), expected);

    let poll = |live: &mut Readings, doc: &Document| {
        assert!(live.poll_dynamics(doc, true).is_empty());
        live.rack_changes().collect::<HashMap<_, _>>()
    };
    let initial = poll(&mut live, &doc);
    assert_eq!(initial.len(), 2);
    assert!((initial[&a.id()] + 11.).abs() < 0.1);
    assert!((initial[&b.id()] + 27.).abs() < 0.1);

    let mut previous = first;
    let mut rack = MusicRack::read(&a).unwrap().unwrap();
    for edit in [
        "stage bypass",
        "restore",
        "rack bypass",
        "restore",
        "remove",
    ] {
        rack.bypass = edit == "rack bypass";
        rack.chains[0].stages[0].enabled = edit != "stage bypass";
        let meta = if edit == "remove" {
            Passthrough::default()
        } else {
            Passthrough::from_json(json!({(MusicRack::KEY):rack}).to_string())
        };
        let changed = doc.clone().with_tracks(vec![
            b.clone().into(),
            a.clone().with_passthrough(meta).into(),
        ]);
        // Even a publication from the outgoing graph must not leak through.
        render(&mut player);
        assert!(!poll(&mut live, &changed).contains_key(&a.id()));
        let f = Factory::default();
        let next = Arc::new(recompile(&changed, &media, &f, &NoPlugins, cfg, &previous).unwrap());
        live = f.bind(&changed, &next, Some(&previous), &live);
        assert!(poll(&mut live, &changed).is_empty());
        player.handle_mut().submit_plan(next.clone()).unwrap();
        render(&mut player);
        let values = poll(&mut live, &changed);
        assert!((values[&b.id()] + 27.).abs() < 0.1, "{edit}");
        assert_eq!(values.contains_key(&a.id()), edit == "restore", "{edit}");
        previous = next;
    }
}

#[test]
fn x10_track_master_selection_and_independent_squash_notifications() {
    let [gate, squash, mb] = std::array::from_fn(|_| DeviceId::new());
    let track = Track::new(TrackId::new(), "Drums", Rgb::new(40, 100, 180)).with_devices(vec![
        Arc::new(slot(gate, K::Gate).with_params(ParamValues::new().with("range_db", 31.))),
        Arc::new(
            slot(mb, K::Multiband).with_params(
                ParamValues::new()
                    .with("mid_makeup_db", -7.)
                    .with("high_makeup_db", 8.),
            ),
        ),
    ]);
    let doc = master(vec![Arc::new(
        slot(squash, K::Squash).with_params(
            ParamValues::new()
                .with("depth", 0.)
                .with("mix", 50.)
                .with("low_gain_db", -6.)
                .with("mid_gain_db", 5.),
        ),
    )])
    .with_tracks(vec![track.into()]);
    let factory = Factory::default();
    let plan = Arc::new(
        compile(
            &doc,
            &media(),
            &factory,
            &NoPlugins,
            EngineConfig::new(48000, 512),
        )
        .unwrap(),
    );
    let mut live = factory.bind(&doc, &plan, None, &Readings::default());
    let mut player = OfflineRenderer::new(plan, 512).unwrap();
    let card = DeviceCardData::builtin(squash, K::Squash, &[]);
    for selected in [true, false] {
        render(&mut player);
        if !selected {
            assert!(live.poll(&[], true).is_empty());
        }
        let values = live.poll_dynamics(&doc, true);
        assert_eq!(values.len(), 3);
        let values: HashMap<_, _> = values.into_iter().collect();
        assert!((values[&gate] + 31.).abs() < 0.1);
        assert!((values[&mb] + 7.).abs() < 0.1);
        // A 50% blend of unity and -6 dB is -2.49 dB, independent of the mid boost.
        assert!((values[&squash] + 2.49).abs() < 0.1);
        if selected {
            assert_eq!(
                live.poll(std::slice::from_ref(&card), true),
                vec![(squash, Reading::SquashDb([-6., 5., 0.]))]
            );
        }
    }
}

#[test]
fn x10_factory_audio_and_external_key_match_native_processors() {
    assert!(rizz_engine::alloc_guard::is_installed());
    for kind in [
        K::Gate,
        K::Compressor,
        K::Squash,
        K::Multiband,
        K::Limiter,
        K::DeEsser,
    ] {
        let id = DeviceId::new();
        let device = slot(id, kind);
        let factory = Factory::default();
        let mut p = factory.create(kind, &device).unwrap();
        let mut native = DspProcessorFactory.create(kind, &device).unwrap();
        let doc = master(vec![Arc::new(device)]);
        let mut live = Readings {
            gains: factory.gains.into_inner(),
            ..Default::default()
        };
        p.set_sample_rate(48000, 8192);
        native.set_sample_rate(48000, 8192);
        assert_eq!(p.params(), native.params());
        assert_eq!(p.latency_samples(), native.latency_samples());
        let b = ParamBlock::from_descs(p.params());
        let set = |key: &str, v| b.set(p.params().iter().position(|d| d.key == key).unwrap(), v);
        match kind {
            K::Gate | K::Squash | K::Compressor => set("key", 1.),
            K::Limiter => set("ceiling_db", -9.),
            K::DeEsser => set("freq_hz", 6000.),
            K::Multiband => {
                set("low_ratio", 1.);
                set("low_makeup_db", -6.);
            }
            _ => unreachable!(),
        }
        let mut signal = vec![if kind == K::Limiter { 1. } else { 0.25 }; 8192];
        if kind == K::DeEsser {
            for (i, sample) in signal.iter_mut().rev().enumerate() {
                *sample = (std::f32::consts::FRAC_PI_4 * (i % 8) as f32).cos();
            }
        }
        let input = signal[8191];
        let key = vec![if kind == K::Gate { 0. } else { 1. }; 8192];
        let run = |proc: &mut dyn Processor| {
            let mut l = signal.clone();
            let mut r = vec![0.; 8192];
            let silence = vec![0.; 8192];
            assert_no_alloc(|| {
                proc.process_with_key(&mut l, &mut r, 8192, &b, Some((&silence, &key)))
            });
            assert!(r.iter().all(|&x| x == 0.));
            l
        };
        let audio = run(p.as_mut());
        assert_eq!(audio, run(native.as_mut()));
        let measured = 20. * (audio[8191] / input).abs().log10();
        let changes = live.poll_dynamics(&doc, true);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].0, id);
        assert!(
            measured < -3. && (changes[0].1 - measured).abs() < 0.1,
            "{kind:?}: {measured} {changes:?}"
        );
        assert_no_alloc(|| p.reset());
        assert!(live.poll_dynamics(&doc, true).is_empty());
    }
}

#[test]
fn x10_stop_disable_expiry_removal_and_identity_require_new_audio() {
    let id = DeviceId::new();
    let device = slot(id, K::Gate);
    let factory = Factory::default();
    let mut p = factory.create(K::Gate, &device).unwrap();
    let b = ParamBlock::from_descs(p.params());
    let mut live = Readings {
        gains: factory.gains.into_inner(),
        ..Default::default()
    };
    let doc = master(vec![Arc::new(device.clone())]);
    let disabled = master(vec![Arc::new(device.with_enabled(false))]);
    let replaced = master(vec![Arc::new(slot(id, K::Limiter))]);
    let removed = master(vec![]);
    for (current, playing) in [
        (&doc, false),
        (&disabled, true),
        (&replaced, true),
        (&removed, true),
    ] {
        p.process(&mut [0.], &mut [0.], 1, &b);
        assert_eq!(live.poll_dynamics(&doc, true).len(), 1);
        p.process(&mut [0.], &mut [0.], 1, &b);
        assert!(live.poll_dynamics(current, playing).is_empty());
        assert!(live.poll_dynamics(&doc, true).is_empty());
    }
    p.process(&mut [0.], &mut [0.], 1, &b);
    let now = Instant::now();
    assert_eq!(live.dynamics_at(&doc, true, now).len(), 1);
    assert_eq!(
        live.dynamics_at(&doc, true, now + Duration::from_millis(100))
            .len(),
        1
    );
    assert!(
        live.dynamics_at(&doc, true, now + Duration::from_millis(151))
            .is_empty()
    );
}

#[test]
fn x10_carry_and_incompatible_prepared_replacement() {
    let id = DeviceId::new();
    let doc = Arc::new(master(vec![Arc::new(slot(id, K::Gate))]));
    let media = media();
    let cfg = EngineConfig::new(48000, 512);
    let f = Factory::default();
    let first = Arc::new(compile(&doc, &media, &f, &NoPlugins, cfg).unwrap());
    let mut old = f.bind(&doc, &first, None, &Readings::default());
    let mut player = OfflineRenderer::new(first.clone(), 512).unwrap();
    render(&mut player);
    assert_eq!(old.poll_dynamics(&doc, true).len(), 1);
    let f = Factory::default();
    let next = Arc::new(recompile(&doc, &media, &f, &NoPlugins, cfg, &first).unwrap());
    let mut carried = f.bind(&doc, &next, Some(&first), &old);
    assert!(Arc::ptr_eq(
        &old.gains[&id].published,
        &carried.gains[&id].published
    ));
    assert!(carried.poll_dynamics(&doc, true).is_empty());
    player.handle_mut().submit_plan(next.clone()).unwrap();
    render(&mut player);
    assert_eq!(carried.poll_dynamics(&doc, true).len(), 1);
    let replacement = Arc::new(master(vec![Arc::new(slot(id, K::Limiter))]));
    let f = Factory::default();
    let draft = recompile(&replacement, &media, &f, &NoPlugins, cfg, &next).unwrap();
    let mut replaced = f.bind(&replacement, &draft, Some(&next), &carried);
    assert!(!Arc::ptr_eq(
        &carried.gains[&id].published,
        &replaced.gains[&id].published
    ));
    render(&mut player);
    assert!(replaced.poll_dynamics(&replacement, true).is_empty());
    for cancel in [true, false] {
        let request = player
            .handle_mut()
            .request_playback(replacement.clone(), 1, 4096);
        let (ready, mut private) = request
            .prepare_observed(&media, Factory::default(), |factory, d, p| {
                factory.bind(d, p, None, &Readings::default())
            })
            .unwrap();
        assert!(private.poll_dynamics(&replacement, true).is_empty());
        let receipt = ready.receipt();
        player.handle_mut().submit_prepared(ready, 1).unwrap();
        if cancel {
            player.handle_mut().cancel_prepared();
        }
        render(&mut player);
        assert_eq!(receipt.settle().is_some(), !cancel);
        assert_eq!(private.poll_dynamics(&replacement, true).is_empty(), cancel);
    }
}
