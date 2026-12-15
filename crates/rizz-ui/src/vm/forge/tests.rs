use super::*;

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
