use super::*;

#[test]
fn factory_pattern_removal_survives_reexpansion() {
    let mut draft = Draft::new(target(), json!({"version":1,"set":{}})).unwrap();
    let pattern = json!({"steps":[{"length":"1/2","rate":"1/4"}]});
    let preset = Preset {
        name: "Bass · Orbit".into(),
        patch: json!({"version":1,"preset":"Orbit","set":{"lfo1.pattern":pattern,"lfo2.pattern":pattern,"lfo1.sync":"1/8"}}),
        mappings: vec![],
    };
    for rate in ["1/4", "1/8", "1/8T", "1/16"] {
        draft.select(&preset).unwrap();
        assert!(draft.wobble_rate("1/32").is_err());
        assert_eq!(draft.patch(), &preset.patch);
        draft.wobble_rate(rate).unwrap();
        let req = draft.request().unwrap();
        assert!(req.replace);
        assert_eq!(req.body["preset"], "Orbit");
        assert_eq!(req.body["set"]["lfo1.sync"], rate);
        assert_eq!(req.body["set"].get("lfo1.pattern"), Some(&Value::Null));
        assert_eq!(req.body["set"]["lfo2.pattern"], pattern);
        assert_eq!(req.grit, None);
    }
    draft.select(&preset).unwrap();
    draft.pattern("lfo2.pattern", None).unwrap();
    let body = draft.request().unwrap().body;
    assert_eq!(body["set"].get("lfo2.pattern"), Some(&Value::Null));
    assert_eq!(body["set"]["lfo1.pattern"], pattern);
}

#[test]
fn performance_ranges_are_distinct_from_registry_and_grit_is_explicit() {
    let map = |label: &str, key: &str| Mapping {
        label: label.into(),
        key: key.into(),
    };
    let grit = map("Grit", "filter1.drive");
    let depth = map("Wobble Depth", "matrix.1.depth");
    let vowel = map("Vowel/Table", "osc1.pos");
    let patch = json!({"version":1,"preset":"Orbit","set":{"filter1.drive":0.75},"route":[{"slot":1,"source":"lfo1","dest":"filter1.cutoff","depth":0.4}]});
    let mut d = Draft::new(target(), patch.clone()).unwrap();
    assert!(d.request().is_none());
    d.set_plain("filter1.drive", 36.).unwrap();
    d.set_plain("matrix.1.depth", -1.).unwrap();
    assert_eq!(d.request().unwrap().grit, None);
    for (m, max) in [(&grit, 18.), (&depth, 0.5), (&vowel, 1.)] {
        assert!(d.performance(m, max + 0.01).is_err());
        assert!(d.performance(m, -0.01).is_err());
    }
    assert_eq!(d.request().unwrap().grit, None);
    d.performance(&depth, 0.5).unwrap();
    d.performance(&vowel, 0.875).unwrap();
    let req = d.request().unwrap();
    assert_eq!(req.body["set"]["matrix.1.depth"], 0.75);
    assert_eq!(req.last_touched, Some("osc1.pos"));
    assert_eq!(req.body["set"]["osc1.pos"], 0.875);
    assert_eq!(req.grit, None);
    assert!(req.body.get("preset").is_none());
    for (db, normalized) in [(0., 0.), (9., 0.5), (18., 1.)] {
        d.performance(&grit, db).unwrap();
        d.set_plain("macro1", 0.125).unwrap();
        let req = d.request().unwrap();
        assert_eq!(req.grit, Some(normalized));
        assert_eq!(req.body["set"]["filter1.drive"], normalized / 2.);
    }
    d.select(&Preset {
        name: "Orbit".into(),
        patch,
        mappings: vec![],
    })
    .unwrap();
    assert_eq!(d.request().unwrap().grit, None);
    d.performance(&grit, 9.).unwrap();
    d.cancel();
    assert!(d.request().is_none());
}

#[test]
fn filter_drive_can_recover_without_discarding_the_draft() {
    let mut d = Draft::new(target(), json!({"version":1,"set":{"filter1.drive":0.25}})).unwrap();
    let grit = Mapping {
        label: "Grit".into(),
        key: "filter1.drive".into(),
    };
    d.performance(&grit, 9.).unwrap();
    assert_eq!(d.request().unwrap().grit, Some(0.5));
    d.unlink_shaper();
    assert!(d.request().is_none());

    d.performance(&grit, 18.).unwrap();
    d.set_plain("filter2.drive", 9.).unwrap();
    assert!(d.set("filter1.drive", json!(-1.)).is_err());
    assert_eq!(d.request().unwrap().grit, Some(1.));
    d.set_plain("filter1.drive", 27.).unwrap();
    let req = d.request().unwrap();
    assert_eq!(req.grit, None);
    assert_eq!(req.body["set"]["filter1.drive"], 0.75);
    assert_eq!(req.body["set"]["filter2.drive"], 0.25);
    d.performance(&grit, 0.).unwrap();
    assert_eq!(d.request().unwrap().grit, Some(0.));
    d.set("filter1.drive", json!(0.)).unwrap();
    assert_eq!(d.request().unwrap().grit, None);
}

#[test]
fn inherited_pattern_requires_explicit_removal_and_preserves_steps() {
    let steps = json!({"steps":[{"length":"1/2","rate":"1/8T"},{"length":"1/4","rate":"hold"}]});
    let patch = json!({"version":1,"set":{"lfo1.sync":"1/4","lfo1.pattern":steps,"lfo1.global":true,"lfo1.step.32.value":0.125}});
    let mut d = Draft::new(target(), patch.clone()).unwrap();
    assert!(d.set("lfo1.origin", json!("note")).is_err());
    assert!(d.set("lfo1.sync", json!("free")).is_err());
    assert!(
        d.pattern("lfo1.pattern", Some(json!({"steps":[]})))
            .is_err()
    );
    assert!(!d.dirty());
    d.set("lfo1.shape", json!("steps")).unwrap();
    d.set_plain("lfo1.step.1.value", -0.5).unwrap();
    d.set_plain("env1.attack", 0.5).unwrap();
    let r = d.request().unwrap();
    assert_eq!(r.body["set"]["env1.attack"], 0.05);
    assert_eq!(r.body["set"]["lfo1.pattern"], steps);
    assert_eq!(r.body["set"]["lfo1.step.1.value"], 0.25);
    assert_eq!(r.body["set"]["lfo1.step.32.value"], 0.125);
    d.pattern("lfo1.pattern", None).unwrap();
    d.set("lfo1.sync", json!("free")).unwrap();
    assert_eq!(
        d.request().unwrap().body["set"].get("lfo1.pattern"),
        Some(&Value::Null)
    );
    d.cancel();
    assert_eq!(d.patch(), &patch);
}

#[test]
fn matrix_overrides_are_normalized_but_routes_are_signed() {
    let a = json!({"slot":1,"source":"lfo1","dest":"filter1.cutoff","depth":-0.5});
    let b = json!({"slot":8,"source":"macro8","via":"env3","dest":"osc2.pos","depth":0.2});
    let mut d = Draft::new(
        target(),
        json!({"version":1,"set":{"matrix.8.depth":0.125},"route":[a,b]}),
    )
    .unwrap();
    assert_eq!(d.plain("matrix.1.depth"), Some(-0.5));
    assert_eq!(d.plain("matrix.8.depth"), Some(-0.75));
    assert!(d.set_plain("matrix.2.depth", 1.).is_err());
    assert!(d.route(1, Some(b.clone())).is_err());
    d.set_plain("matrix.1.depth", 0.5).unwrap();
    let mut edit = a.clone();
    edit["via"] = json!("velocity");
    d.route(1, Some(edit)).unwrap();
    let r = d.request().unwrap();
    assert_eq!(r.body["set"]["matrix.1.depth"], 0.75);
    assert_eq!(r.body["route"][0]["depth"], -0.5);
    assert_eq!(r.body["route"][1], b);
    d.route(1, None).unwrap();
    let request = d.request().unwrap();
    assert!(request.body["set"].get("matrix.1.depth").is_none());
    assert_eq!(request.body["set"]["matrix.8.depth"], 0.125);
    let mut stale = d.target();
    stale.revision += 1;
    assert_ne!(stale, request.target);
}

#[test]
fn oscillator_frames_bounds_and_inactive_warp() {
    let mut d = Draft::new(
        target(),
        json!({"version":1,"set":{"osc1.warp.amount":0.375}}),
    )
    .unwrap();
    assert!(d.set("osc1.unison", json!(17)).is_err());
    d.set("osc1.unison", json!(16)).unwrap();
    d.set("osc1.warp.mode", json!("none")).unwrap();
    assert_eq!(d.plain("osc1.warp.amount"), Some(0.375));
    assert!(d.set("osc1.table", json!("Unknown")).is_err());
    d.set_plain("osc2.pos", 0.25).unwrap();
    assert_eq!(d.last_touched(), Some("osc2.pos"));
    let frames = analysis::Frames::build(rizz_dsp::forge::recipes::find("Basic").unwrap());
    let a = frames.samples(0.);
    let b = frames.samples(0.125);
    let mid = frames.samples(0.0625);
    assert_eq!(a.len(), 2048);
    assert_ne!(a, b);
    assert!(
        a.iter()
            .zip(b)
            .zip(mid)
            .all(|((&x, y), m)| (m - (x + y) * 0.5).abs() < 1e-6)
    );
}

#[test]
fn filter_log_units_real_response_and_bypass() {
    let mut d = Draft::new(target(), json!({"version":1,"set":{}})).unwrap();
    d.set_plain("filter1.cutoff", 200.).unwrap();
    assert!((d.patch()["set"]["filter1.cutoff"].as_f64().unwrap() - 1. / 3.).abs() < 1e-10);
    d.set_plain("filter1.drive", 18.).unwrap();
    assert_eq!(d.patch()["set"]["filter1.drive"], 0.5);
    assert_eq!(d.last_touched(), Some("filter1.cutoff"));
    assert!(d.set_plain("filter1.resonance", -0.01).is_err());
    let low = analysis::Response::read(&d, 1).curve();
    assert!(low[0] > low[127]);
    d.set("filter1.mode", json!("off")).unwrap();
    assert_eq!(analysis::Response::read(&d, 1).curve(), vec![0.; 128]);
    assert_eq!(d.plain("filter1.drive"), Some(18.));
}
fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 19,
    }
}
#[test]
fn simple_is_local_and_target_bound() {
    let t = target();
    let v = json!({"version":1,"set":{"osc1.pos":0.232123456789}});
    let mut d = Draft::new(t, v.clone()).unwrap();
    assert!(d.request().is_none());
    d.set_plain("macro8", 0.625).unwrap();
    assert!(d.set_plain("macro1", 1.1).is_err());
    let r = d.request().unwrap();
    assert_eq!(r.target, t);
    assert_eq!(r.body["set"]["macro8"], 0.625);
    assert_eq!(r.body["set"]["osc1.pos"], v["set"]["osc1.pos"]);
    d.select(&Preset {
        name: "Pulse".into(),
        patch: json!({"version":1,"set":{"macro1":0.2}}),
        mappings: vec![Mapping {
            label: "Wobble Rate".into(),
            key: "lfo1.sync".into(),
        }],
    })
    .unwrap();
    let k = d.mappings(&[])[0].key.clone();
    d.set(&k, json!("1/8T")).unwrap();
    let req = d.request().unwrap();
    assert!(req.replace);
    assert_eq!(req.body["set"]["lfo1.sync"], "1/8T");
    assert!(req.body["set"].get("macro8").is_none());
    d.cancel();
    assert_eq!(d.patch(), &v);
    assert!(d.request().is_none());
}

#[test]
fn reject_unknown_or_malformed_controls() {
    for patch in [
        json!({"version":2,"set":{}}),
        json!({"version":1,"set":{"foo":0}}),
        json!({"version":1,"set":{"macro3":1.1}}),
    ] {
        assert!(Draft::new(target(), patch).is_err());
    }
}
