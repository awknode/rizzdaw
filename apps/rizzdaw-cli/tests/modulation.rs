//! Exercise the public recipe boundary and read back the engine's own wire.
use rizz_core::{
    BuiltinKind, DeviceId, DeviceKind, DeviceSlot, Document, Passthrough, ProjectId, ProjectMeta,
    Rgb, Track, TrackId,
};
use rizz_persist::{NoCodec, open_project, save_atomic};
use rizzdaw_cli::Staging;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};

struct Song {
    dir: Staging,
    doc: Document,
}
impl Song {
    fn new() -> Self {
        let dir = Staging::new(&std::env::temp_dir()).unwrap();
        let mut doc = Document::new(ProjectMeta::new(
            ProjectId::new(),
            "Test",
            "2026-12-15T00:00:00Z",
            "0.9.0",
        ));
        for name in ["Bass", "Kick"] {
            let filter = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Filter));
            let t = Track::new(TrackId::new(), name, Rgb::new(20, 30, 40))
                .with_devices(vec![filter.into()])
                .with_passthrough(Passthrough::from_json(r#"{"vendor.keep":42}"#));
            doc = doc.with_track(t.into());
        }
        save_atomic(
            &dir.path().join("in.rizz"),
            &doc,
            &Default::default(),
            &NoCodec,
            &Default::default(),
        )
        .unwrap();
        Self { dir, doc }
    }
    fn call(&self, actions: &Value, apply: bool, ok: bool) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"));
        if apply {
            command.args(["apply", "in.rizz", "-", "out.rizz"]);
        } else {
            command.args(["plan", "in.rizz", "-"]);
        }
        let mut child = command
            .current_dir(self.dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(
                json!({"version":1,"actions":actions})
                    .to_string()
                    .as_bytes(),
            )
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert_eq!(result.status.success(), ok, "{actions}: {result:?}");
        let reply: Value =
            serde_json::from_slice(if ok { &result.stdout } else { &result.stderr }).unwrap();
        assert_eq!(reply["ok"], ok);
    }
    fn run(&self, actions: Value) -> Document {
        self.call(&actions, false, true);
        self.call(&actions, true, true);
        (*open_project(&self.dir.path().join("out.rizz"), &NoCodec)
            .unwrap()
            .document)
            .clone()
    }
    fn reject(&self, actions: Value) {
        let input = self.dir.path().join("in.rizz");
        let before = fs::read(&input).unwrap();
        self.call(&actions, true, false);
        assert!(!self.dir.path().join("out.rizz").exists());
        assert_eq!(before, fs::read(input).unwrap());
    }
}
#[test]
fn flow_limit_counts_later_tracks_and_allows_replacement_and_clear() {
    use rizz_engine::automation::{Lane, Lanes, Parameter, Point, Shape};

    let mut song = Song::new();
    // 63 independent controls live after the two tracks edited below.
    for n in 0..9 {
        let mut bank = Lanes::default();
        let mut devices = Vec::new();
        for _ in 0..7 {
            let device = DeviceId::new();
            let kind = BuiltinKind::Filter;
            devices.push(DeviceSlot::new(device, DeviceKind::Builtin(kind)).into());
            bank.lanes.push(Lane {
                device,
                parameter: Parameter::Builtin {
                    kind,
                    key: "freq_hz".into(),
                },
                points: vec![Point {
                    tick: 0,
                    value: 300.,
                    shape: Shape::Linear,
                }],
            });
        }
        let track = Track::new(TrackId::new(), format!("Later {n}"), Rgb::new(40, 60, 80))
            .with_devices(devices);
        let data = bank.apply(&track).unwrap();
        song.doc = song.doc.with_track(track.with_passthrough(data).into());
    }
    save_atomic(
        &song.dir.path().join("in.rizz"),
        &song.doc,
        &Default::default(),
        &NoCodec,
        &Default::default(),
    )
    .unwrap();
    let add = generated("triangle");
    let kick = json!({"op":"automate","track":"Kick","target":"device:Filter/freq_hz",
                      "points":[{"tick":0,"value":440}]});
    let over = json!([add, kick]);
    song.call(&over, false, false);
    song.reject(over);
    let clear =
        json!({"op":"automate","track":"Bass","target":"device:Filter/freq_hz","points":[]});
    let reopened = song.run(json!([add, generated("square"), clear, kick]));
    let counts: Vec<_> = reopened
        .tracks()
        .iter()
        .map(|t| Lanes::read(t).unwrap().lanes.len())
        .collect();
    assert_eq!(counts, [0, 1, 7, 7, 7, 7, 7, 7, 7, 7, 7]);
}

fn route(source: Value) -> Value {
    json!({"op":"modulate","track":"Bass","source":source,"targets":[{"device":"Filter","param":"freq_hz","depth":0.5}]})
}

fn generated(shape: &str) -> Value {
    json!({"op":"automate","track":"Bass","target":"device:Filter/freq_hz","generator":{"shape":shape,"from_tick":17,"to_tick":337,"period":"1/8T","min":200,"max":800}})
}

#[test]
fn exact_device_points_survive_plan_apply_reopen() {
    use rizz_engine::automation::{Lanes, Shape};
    for (shape, expected) in [
        ("triangle", vec![(17, 200.), (177, 800.), (337, 200.)]),
        ("square", vec![(17, 800.), (177, 200.), (337, 800.)]),
        ("ramp_up", vec![(17, 200.), (336, 800.), (337, 200.)]),
        ("ramp_down", vec![(17, 800.), (336, 200.), (337, 800.)]),
        (
            "steps",
            vec![
                (17, 200.),
                (97, 350.),
                (177, 500.),
                (257, 800.),
                (337, 200.),
            ],
        ),
        (
            "sine",
            vec![
                (17, 500.),
                (97, 800.),
                (177, 500.),
                (257, 200.),
                (337, 500.),
            ],
        ),
    ] {
        let s = Song::new();
        let mut op = generated(shape);
        if shape == "steps" {
            op["generator"]["steps"] = json!([0, 0.25, 0.5, 1]);
        }
        let doc = s.run(json!([{"op":"tempo","bpm":137},op]));
        let lanes = Lanes::read(&doc.tracks()[0]).unwrap();
        let lane = &lanes.lanes[0];
        assert_eq!(lane.device, s.doc.tracks()[0].devices()[0].id());
        let step = matches!(shape, "steps" | "square");
        assert!(
            lane.points
                .iter()
                .all(|p| p.shape == if step { Shape::Step } else { Shape::Linear })
        );
        let stride = if shape == "sine" {
            assert_eq!(lane.points.len(), 17);
            4
        } else {
            1
        };
        assert_eq!(
            lane.points
                .iter()
                .step_by(stride)
                .map(|p| (p.tick, p.value))
                .collect::<Vec<_>>(),
            expected
        );
    }
    let s = Song::new();
    let target = format!("device:{}/freq_hz", s.doc.tracks()[0].devices()[0].id());
    let doc=s.run(json!([generated("sine"),{"op":"automate","track":"Bass","target":target,"points":[{"tick":7,"value":400},{"tick":87,"value":1000}]}]));
    let lanes = Lanes::read(&doc.tracks()[0]).unwrap();
    assert_eq!(lanes.lanes.len(), 1);
    assert_eq!(lanes.lanes[0].at(47), Some(700.));
}

#[test]
fn invalid_automation_rejects_the_entire_recipe() {
    let s = Song::new();
    for (key, value) in [
        ("period", json!("1/3")),
        ("to_tick", json!(1_000_000_000)),
        ("from_tick", json!(-1)),
        ("min", json!(900)),
        ("steps", json!([1, 0])),
        ("extra", json!(1)),
        ("shape", json!("steps")),
    ] {
        let mut op = generated("sine");
        op["generator"][key] = value;
        s.reject(json!([generated("triangle"), op]));
    }
    for points in [
        json!([{"tick":0,"value":300},{"tick":0,"value":500}]),
        json!([{"tick":0,"value":1}]),
        json!([{"tick":1,"value":400,"extra":0}]),
    ] {
        s.reject(json!([{"op":"automate","track":"Bass","target":"device:Filter/freq_hz","points":points}]));
    }
    for target in [
        "rack:macro.1",
        "forge:filter1.cutoff",
        "device:Filter/no_such_key",
    ] {
        s.reject(json!([{"op":"automate","track":"Bass","target":target,"points":[]}]));
    }
}

#[test]
fn legacy_lane_bytes_survive_device_actions() {
    let s = Song::new();
    let mut actions = Vec::new();
    for (lane, value) in [("volume", -6.), ("pan", 0.25), ("cutoff", 400.)] {
        actions.push(
            json!({"op":"automate","track":"Bass","lane":lane,"points":[{"tick":7,"value":value}]}),
        );
    }
    actions.push(generated("square"));
    actions
        .push(json!({"op":"automate","track":"Bass","target":"device:Filter/freq_hz","points":[]}));
    let doc = s.run(Value::Array(actions));
    let track = &doc.tracks()[0];
    assert!(
        rizz_engine::automation::Lanes::read(track)
            .unwrap()
            .lanes
            .is_empty()
    );
    let fields: Value = serde_json::from_str(track.passthrough().as_json().unwrap()).unwrap();
    for (key, expected) in [
        ("volume", r#"[{"tick":7,"value":-6.0}]"#),
        ("pan", r#"[{"tick":7,"value":0.25}]"#),
        ("cutoff", r#"[{"tick":7,"value":400.0}]"#),
    ] {
        assert_eq!(fields["org.rizzdaw.mix"][key].to_string(), expected);
    }
}

#[test]
fn modulate_resolves_ids_and_expands_defaults() {
    let s = Song::new();
    let id = s.doc.tracks()[0].devices()[0].id();
    let mut steps = route(json!({"type":"steps","steps":[-1,1]}));
    steps["targets"][0]["device"] = json!(id);
    steps["track"] = json!(s.doc.tracks()[0].id());
    let reopened = s.run(json!([
        route(json!({"type":"lfo"})),
        steps,
        route(json!({"type":"follower","from":"Kick"}))
    ]));
    let data: Value =
        serde_json::from_str(reopened.tracks()[0].passthrough().as_json().unwrap()).unwrap();
    assert_eq!(data["vendor.keep"], 42);
    let slots = &data[rizz_engine::modulators::KEY]["modulators"];
    assert_eq!(
        slots[0],
        json!({"slot":0,"source":{"type":"lfo","sync":"1/4","shape":"sine","retrigger":"transport"},"targets":[{"device":id,"param":"freq_hz","polarity":"bipolar","depth":0.5}]})
    );
    assert_eq!(
        slots[1]["source"],
        json!({"type":"steps","sync":"1/4","swing":0,"steps":[{"value":-1,"glide":0,"probability":1},{"value":1,"glide":0,"probability":1}]})
    );
    assert_eq!(
        slots[2]["source"],
        json!({"type":"follower","from":s.doc.tracks()[1].id(),"attack_ms":10,"release_ms":100,"gain_db":0})
    );
    assert_eq!(slots[2]["targets"][0]["polarity"], "unipolar");
}

#[test]
fn invalid_or_cyclic_modulation_never_publishes() {
    let s = Song::new();
    let valid = route(json!({"type":"lfo"}));
    for source in [
        json!({"type":"follower","from":"Bass"}),
        json!({"type":"follower","from":"gone"}),
        json!({"type":"lfo","sync":"1/7"}),
        json!({"type":"steps","steps":[1,{"value":0,"extra":1}]}),
        json!({"type":"steps","steps":[1]}),
        json!({"type":"lfo","unknown":1}),
    ] {
        s.reject(json!([valid, route(source)]));
    }
    let mut duplicate = valid.clone();
    let second = duplicate["targets"][0].clone();
    duplicate["targets"].as_array_mut().unwrap().push(second);
    s.reject(json!([duplicate]));
    s.reject(Value::Array(vec![valid.clone(); 9]));
    let follow = route(json!({"type":"follower","from":"Kick"}));
    let mut reverse = route(json!({"type":"follower","from":"Bass"}));
    reverse["track"] = json!("Kick");
    s.reject(json!([follow, reverse]));
    s.reject(json!([{"op":"route","track":"Kick","duck_from":"Bass"},follow]));
    for (key, value) in [
        ("device", json!(s.doc.tracks()[1].devices()[0].id())),
        ("param", json!("rack.macro.1")),
        ("depth", json!(1.1)),
        ("extra", json!(true)),
    ] {
        let mut bad = valid.clone();
        bad["targets"][0][key] = value;
        s.reject(json!([bad]));
    }
}
