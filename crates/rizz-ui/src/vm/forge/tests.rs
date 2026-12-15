use super::*;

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
