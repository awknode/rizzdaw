//! Public draft API through the real binder and opt-in CR-014 host.
use rizz_core::{DeviceId, NativeInstrumentSlot};
use rizz_dsp::forge::params::{RATE_PATTERNS, Registry, Taper, V1};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer, compile,
    forge_node, forge_patch::RecipeBanks,
};
use rizz_persist::{NoCodec, open_project, save_atomic};
use rizzdaw_cli::{
    Staging,
    forge::ProjectForge,
    forge_edit::{WOBBLE, patch},
};
use serde_json::{Value, json};
use std::{process::Command, sync::Arc};

fn route(slot: usize) -> Value {
    json!({"slot":slot,"source":"env3","via":"macro8","dest":"osc2.pos","depth":-0.5})
}

#[test]
fn every_scalar_and_pattern_binds_with_exact_destination_ids() {
    let mut set = json!({});
    for d in V1.descriptors() {
        assert_eq!(
            V1::destination(d.key),
            forge_node::control_id(d.key),
            "{}",
            d.key
        );
        let (default, bad) = match d.taper {
            Taper::Integer => (json!(d.default as u32), json!(d.max as u32 + 1)),
            Taper::Choice(_) if d.is_boolean() => (json!(d.default == 1.), json!("true")),
            Taper::Choice(items) => (json!(items[d.default as usize]), json!("unknown")),
            _ => (
                json!(d.normalize(f64::from(d.default)).unwrap()),
                json!(1.01),
            ),
        };
        set[d.key] = default;
        let err = patch(None, &json!({"set":{(d.key):bad}})).unwrap_err();
        assert!(err.contains(&format!("set.{}", d.key)), "{err}");
    }
    assert_eq!(set.as_object().unwrap().len(), 394);
    for key in RATE_PATTERNS {
        set[key] = json!({"mode":"continuous","steps":[{"length":"1/4","rate":"1/8T"},{"length":"1/8D","rate":"hold"}]});
    }
    let routes: Vec<_> = (1..=16).map(route).collect();
    let raw = patch(
        None,
        &json!({"op":"forge","track":"Bass","set":set,"route":routes}),
    )
    .unwrap();
    let mut banks = RecipeBanks::default();
    let p = banks.bind(&raw).unwrap();
    let stock = banks.bind(r#"{"version":1,"set":{}}"#).unwrap();
    assert_eq!(p.voices.polyphony, 32);
    assert_eq!(p.levels, [0.5, 0.]);
    assert_eq!(p.filter_enabled, [true, false]);
    assert_eq!(p.global, [false; 4]);
    assert_eq!(p.macros, [0.; 8]);
    assert!(p.patterns.iter().all(Option::is_some));
    assert!(p.routes.iter().flatten().all(|r| r.depth == 0.));
    for i in 0..2 {
        assert_eq!(p.tables[i].fingerprint(), stock.tables[i].fingerprint());
        assert!((p.filters[i].cutoff_hz - stock.filters[i].cutoff_hz).abs() < 0.001);
        assert_eq!(p.oscillators[i].detune_cents, 10.);
        assert_eq!(p.oscillators[i].curve, 1.);
    }
    for env in p.envelopes {
        assert!((env.attack_s - 0.005).abs() < 1e-7);
        assert!((env.release_s - 0.2).abs() < 1e-6);
        assert_eq!(env.curves, [0.; 3]);
    }
}

#[test]
fn replacement_resets_depth_overrides_and_validates_input_order() {
    let first = patch(
        None,
        &json!({"preset":WOBBLE,"set":{"matrix.1.depth":0.25,"macro1":0.75}}),
    )
    .unwrap();
    let mut banks = RecipeBanks::default();
    assert_eq!(
        banks.bind(&first).unwrap().routes[0]
            .as_ref()
            .unwrap()
            .depth,
        -0.5
    );
    let change = json!({"route":[route(16),route(1)],"set":{"osc2.level":0.125}});
    let replaced = patch(Some(&first), &change).unwrap();
    let mut reversed = change.clone();
    reversed["route"].as_array_mut().unwrap().reverse();
    assert_eq!(replaced, patch(Some(&first), &reversed).unwrap());
    let data: Value = serde_json::from_str(&replaced).unwrap();
    assert!(data["set"].get("matrix.1.depth").is_none());
    assert_eq!(data["set"]["macro1"], 0.75);
    assert_eq!(data["set"]["osc2.level"], 0.125);
    assert_eq!(data["route"], json!([route(1), route(16)]));
    let cleared = patch(Some(&replaced), &json!({"route":[]})).unwrap();
    assert!(
        banks
            .bind(&cleared)
            .unwrap()
            .routes
            .iter()
            .all(Option::is_none)
    );
    for (key, bad) in [
        ("slot", json!(16)),
        ("slot", json!(0)),
        ("source", json!("lfo01")),
        ("via", json!("macro9")),
        ("via", Value::Null),
        ("depth", json!(-1.1)),
        ("dest", json!("filter1.resonance")),
        ("extra", json!(true)),
    ] {
        let mut action = change.clone();
        action["route"][1][key] = bad;
        let err = patch(Some(&first), &action).unwrap_err();
        assert!(err.contains(&format!("route[1].{key}")), "{err}");
    }
}

#[test]
fn j1_draft_is_self_contained_and_reopens_as_verified_live_or_identical_print() {
    let raw = patch(None, &json!({"preset":"Wobble 1/8T"})).unwrap();
    let mut expanded: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(expanded["set"]["lfo1.sync"], "1/8T");
    assert_eq!(expanded["set"]["filter1.cutoff"], 0.534);
    assert_eq!(expanded["route"][0]["depth"], 0.32);
    expanded.as_object_mut().unwrap().remove("preset");
    let sound = RecipeBanks::default().bind(&expanded.to_string()).unwrap();
    assert!((sound.filters[0].cutoff_hz - 20. * 1000_f32.powf(0.534)).abs() < 0.001);
    assert_eq!(sound.routes[0].as_ref().unwrap().dest.0, 0);

    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let creation = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .current_dir(dir.path())
        .args(["new-song", "Seed", "--bars", "1"])
        .output()
        .unwrap();
    assert!(creation.status.success(), "{creation:?}");
    let path = dir.path().join("Seed/Song.rizz");
    let doc = open_project(&path, &NoCodec).unwrap().document;
    let bass = doc.tracks().iter().find(|t| t.name() == "Bass").unwrap();
    let id = bass.id();
    let isolated = (*doc).clone().with_tracks(vec![bass.clone()]);
    let factory = DspProcessorFactory::new();
    let host = ProjectForge::new(&path, &NoCodec, &factory);
    let slot = NativeInstrumentSlot {
        id: DeviceId::new(),
        enabled: true,
        patch_json: raw,
    };
    let live = host.convert(&isolated, id, slot.clone(), 48000).unwrap();
    let saved = path.with_file_name("Verified.rizz");
    save_atomic(
        &saved,
        &live,
        &Default::default(),
        &host,
        &Default::default(),
    )
    .unwrap();
    let reader = ProjectForge::new(&saved, &NoCodec, &factory);
    let verified = open_project(&saved, &reader).unwrap().document;
    assert_eq!(verified.track(id).unwrap().native_instrument(), Some(&slot));
    let legacy = open_project(&saved, &NoCodec).unwrap().document;
    let owner = legacy.track(id).unwrap();
    assert!(owner.native_instrument().is_none());
    assert_eq!(owner.clips().len(), 1);
    let media = &legacy.media()[&owner.clips()[0].media()];
    let cache = Arc::new(rizz_media::MediaCache::new());
    rizz_media::import_blocking(
        &saved.parent().unwrap().join(media.path_relative().unwrap()),
        &rizz_media::ImportOptions {
            media_id: Some(media.id()),
            engine_rate: Some(48000),
            peaks: None,
            cache: Some(cache.clone()),
        },
    )
    .unwrap();
    let render = |project: &rizz_core::Document, cache, block, availability| {
        let plan = compile(
            project,
            &MediaCacheProvider::new(cache),
            &reader,
            &NoPlugins,
            EngineConfig::new(48000, block),
        )
        .unwrap();
        assert_eq!(plan.device_available(slot.id), availability);
        let mut player = OfflineRenderer::new(Arc::new(plan), block).unwrap();
        let mut left = vec![0.; 48000];
        let mut right = left.clone();
        player.render_into(&mut left, &mut right);
        left.extend(right);
        left
    };
    let native = render(
        &verified,
        Arc::new(rizz_media::MediaCache::new()),
        256,
        Some(true),
    );
    let print = render(&legacy, cache, 480, None);
    assert!(native.iter().any(|x| x.abs() > 0.001));
    assert_eq!(
        native
            .iter()
            .zip(print)
            .position(|(x, y)| x.to_bits() != y.to_bits()),
        None
    );
}
