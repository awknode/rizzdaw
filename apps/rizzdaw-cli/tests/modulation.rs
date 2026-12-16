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
        self.recipe(&json!({"version":1,"actions":actions}), apply, ok);
    }
    fn recipe(&self, recipe: &Value, apply: bool, ok: bool) {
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
            .write_all(recipe.to_string().as_bytes())
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert_eq!(result.status.success(), ok, "{recipe}: {result:?}");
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

#[test]
fn discovery_matches_closed_variants_and_default_expansion() {
    let s = Song::new();
    let out = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .arg("actions")
        .current_dir(s.dir.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    let catalog: Value = serde_json::from_slice(&out.stdout).unwrap();
    let spec = |name: &str| {
        catalog["actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["op"] == name)
            .unwrap()
    };
    let motion = spec("modulate");
    assert_eq!(motion["required"], json!(["track", "source", "targets"]));
    let variants = motion["fields"]["source"]["oneOf"].as_array().unwrap();
    assert_eq!(variants.len(), 3);
    for v in variants {
        let props = &v["properties"];
        assert_eq!(v["additionalProperties"], false);
        let mut src = json!({"type":props["type"]["const"]});
        match src["type"].as_str().unwrap() {
            "lfo" => {
                assert_eq!(props["shape"]["default"], "sine");
                assert_eq!(props["sync"]["default"], "1/4");
                assert_eq!(props["pattern"]["properties"]["mode"]["default"], "reset");
            }
            "steps" => {
                s.reject(json!([route(src.clone())]));
                src["steps"] = json!([0, 1]);
                assert_eq!(props["steps"]["maxItems"], 64);
            }
            "follower" => {
                s.reject(json!([route(src.clone())]));
                src["from"] = json!("Kick");
                assert_eq!(props["attack_ms"]["default"], 10);
                assert_eq!(props["release_ms"]["default"], 100);
            }
            _ => panic!("unexpected variant"),
        }
        s.call(&json!([route(src.clone())]), false, true);
        src["extra"] = json!(true);
        s.reject(json!([route(src)]));
    }
    let automation = spec("automate");
    assert_eq!(automation["oneOf"].as_array().unwrap().len(), 3);
    assert_eq!(
        automation["fields"]["points"]["items"]["additionalProperties"],
        false
    );
    assert_eq!(
        automation["fields"]["generator"]["then"]["required"],
        json!(["steps"])
    );
    for field in ["lane", "points"] {
        let mut op = generated("square");
        op[field] = if field == "lane" {
            json!("volume")
        } else {
            json!([])
        };
        s.reject(json!([op]));
    }
    for (field, value) in [
        ("to_tick", json!(i64::MAX)),
        ("min", json!(-1e100)),
        ("period", json!("1/128")),
    ] {
        let mut op = generated("triangle");
        op["generator"][field] = value;
        s.reject(json!([motion["example"], op]));
    }
    let mut dense = generated("steps");
    dense["generator"]["period"] = json!("1/64T");
    dense["generator"]["steps"] = json!(vec![0.5; 64]);
    s.reject(json!([dense]));
    s.recipe(
        &json!({"version":1,"revision":"0".repeat(64),"actions":[motion["example"]]}),
        true,
        false,
    );
    assert!(!s.dir.path().join("out.rizz").exists());
}

#[test]
fn duplicate_names_require_uuid_and_aliases_cannot_duplicate_a_destination() {
    let s = Song::new();
    let bass = &s.doc.tracks()[0];
    let first = bass.devices()[0].clone();
    let second = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Filter));
    let edited = (**bass)
        .clone()
        .with_devices(vec![first.clone(), second.into()]);
    let other = Track::new(TrackId::new(), "Kick", Rgb::new(1, 2, 3));
    let doc =
        s.doc
            .clone()
            .with_tracks(vec![edited.into(), s.doc.tracks()[1].clone(), other.into()]);
    save_atomic(
        &s.dir.path().join("in.rizz"),
        &doc,
        &Default::default(),
        &NoCodec,
        &Default::default(),
    )
    .unwrap();
    s.reject(json!([generated("triangle")]));
    let mut action = route(json!({"type":"follower","from":"Kick"}));
    action["targets"][0]["device"] = json!(first.id());
    s.reject(json!([action]));
    action["source"]["from"] = json!(doc.tracks()[1].id());
    s.call(&json!([action]), false, true);
    let other = Song::new();
    let mut repeated = route(json!({"type":"lfo"}));
    let mut alias = repeated["targets"][0].clone();
    alias["device"] = json!(other.doc.tracks()[0].devices()[0].id());
    repeated["targets"].as_array_mut().unwrap().push(alias);
    other.reject(json!([repeated]));
}

// Feed the reopened controls a 3 kHz square on the left, and a right-only
// follower key beginning at tick 240. No decoded files or synth are needed.
fn render_controls(mut doc: Document) -> Vec<f32> {
    use rizz_core::{Clip, ClipId, MediaId, MediaRef, Ticks, document::Blake3Hex};
    use rizz_engine::{
        DspProcessorFactory, EngineConfig, MediaBuffer, MediaProvider, NoPlugins, OfflineRenderer,
        VecMediaBuffer, compile,
    };
    use std::sync::Arc;
    struct Signals;
    impl MediaProvider for Signals {
        fn decoded(&self, m: &MediaRef, _: u32) -> Option<Arc<dyn MediaBuffer>> {
            let pcm = if m.path_absolute() == "Bass" {
                (0..24000)
                    .map(|i| if i % 16 < 8 { 0.4 } else { -0.4 })
                    .collect()
            } else {
                vec![0.9; 24000]
            };
            Some(Arc::new(VecMediaBuffer::mono(pcm)))
        }
    }
    let mut tracks = doc.tracks().to_vec();
    for (i, t) in tracks.iter_mut().enumerate() {
        let id = MediaId::new();
        let m = MediaRef::new(
            id,
            t.name(),
            Blake3Hex::new("11".repeat(32)).unwrap(),
            1,
            48000,
            24000,
        )
        .unwrap();
        doc = doc.with_media(m.into());
        let c = Clip::new(
            ClipId::new(),
            id,
            Ticks(if i == 0 { 0 } else { 240 }),
            Ticks(960),
        )
        .unwrap();
        *t = Arc::new(
            (**t)
                .clone()
                .with_clip(c.into())
                .with_pan(if i == 0 { -1. } else { 1. })
                .unwrap(),
        );
    }
    let doc = doc.with_tracks(tracks);
    let plan = compile(
        &doc,
        &Signals,
        &DspProcessorFactory::new(),
        &NoPlugins,
        EngineConfig::new(48000, 256),
    )
    .unwrap();
    assert!(plan.report().warnings.is_empty());
    let mut driver = OfflineRenderer::new(Arc::new(plan), 256).unwrap();
    let mut l = vec![0.; 20000];
    let mut r = l.clone();
    driver.render_into(&mut l, &mut r);
    assert!(!driver.engine_mut().is_faulted());
    l
}

#[test]
fn reopened_lfo_follower_and_generated_lane_change_audio_on_the_musical_grid() {
    let baseline = render_controls(Song::new().doc);
    let render = |ops| render_controls(Song::new().run(ops));
    let energy = |x: &[f32], at: usize| x[at..at + 512].iter().map(|v| v.abs()).sum::<f32>() / 512.;
    assert!(energy(&baseline, 3000) > 0.001);
    let lfo = render(json!([route(json!({"type":"lfo","shape":"square"}))]));
    // Quarter-note clock at 120 BPM: high before 12000, low afterwards.
    assert!(energy(&lfo, 9000) > energy(&baseline, 9000) * 2.);
    assert!(energy(&lfo, 16000) < energy(&baseline, 16000) * 0.5);
    let follow = render(json!([route(json!({"type":"follower","from":"Kick"}))]));
    assert_eq!(&follow[..6000], &baseline[..6000]);
    assert!(energy(&follow, 9000) > 2. * energy(&baseline, 9000));
    let mut lane = generated("square");
    lane["generator"] =
        json!({"shape":"square","period":"1/4","from_tick":0,"to_tick":960,"min":100,"max":12000});
    let moved = render(json!([lane]));
    assert!(energy(&moved, 9000) > energy(&moved, 16000) * 10.);
    let clear =
        json!({"op":"automate","track":"Bass","target":"device:Filter/freq_hz","points":[]});
    let cleared = render(json!([lane, clear]));
    assert_eq!(
        baseline
            .iter()
            .zip(cleared)
            .position(|(a, b)| a.to_bits() != b.to_bits()),
        None
    );
}

mod rack_curves {
    use super::*;
    use rizz_engine::{
        automation::Shape,
        mix::{MusicRack, RackChain, RackControl, RackStage},
        rack::macro_lanes::{KEY, Lanes},
    };

    fn fixture() -> MusicRack {
        let stage = RackStage {
            kind: BuiltinKind::GainPan,
            enabled: true,
            params: [
                (
                    "pan".into(),
                    RackControl {
                        value: 0.,
                        mapping: Some((0, -1., 1.)),
                    },
                ),
                (
                    "gain_db".into(),
                    RackControl {
                        value: 0.,
                        mapping: Some((7, 0., -24.)),
                    },
                ),
            ]
            .into(),
        };
        MusicRack {
            version: 1,
            name: "Motion".into(),
            bypass: false,
            instrument: false,
            labels: Default::default(),
            macros: [0.5; 8],
            chains: vec![RackChain {
                name: "Dry".into(),
                mute: false,
                gain_db: 0.,
                pan: 0.,
                tone: serde_json::from_value(json!("Silk")).unwrap(),
                keys: [0, 127],
                velocities: [1, 127],
                transpose: 0,
                swing: 0.,
                beats: 1,
                stages: vec![stage],
            }],
        }
    }

    fn fields(doc: &Document) -> Value {
        serde_json::from_str(doc.tracks()[0].passthrough().as_json().unwrap()).unwrap()
    }

    // Each transaction starts with a fresh input file and no output file.
    fn input(doc: &Document, rack: &MusicRack) -> Song {
        let mut song = Song::new();
        let mut data = fields(doc);
        data[MusicRack::KEY] = json!(rack);
        let mut tracks = doc.tracks().to_vec();
        tracks[0] = (*tracks[0])
            .clone()
            .with_passthrough(Passthrough::from_json(data.to_string()))
            .into();
        song.doc = doc.clone().with_tracks(tracks);
        save_atomic(
            &song.dir.path().join("in.rizz"),
            &song.doc,
            &Default::default(),
            &NoCodec,
            &Default::default(),
        )
        .unwrap();
        song
    }

    fn action(n: u8, points: Value) -> Value {
        json!({"op":"automate","track":"Bass","target":format!("rack:macro.{n}"),"points":points})
    }

    #[test]
    fn replace_and_clear_reopened_macros_without_losing_siblings() {
        let rack = fixture();
        let song = input(&Song::new().doc, &rack);
        let one = action(
            1,
            json!([{"tick":17,"value":0.25},{"tick":337,"value":0.75}]),
        );
        let eight = action(8, json!([{"tick":31,"value":0.5}]));
        let first = song.run(json!([one, eight, generated("triangle")]));
        let bank = Lanes::read(&first.tracks()[0]).unwrap();
        assert_eq!(bank.lanes.len(), 2);
        assert_eq!(bank.lanes[0].target, "rack.macro.1");
        assert_eq!(bank.lanes[0].at(177), Some(0.5));
        assert_eq!(bank.lanes[1].target, "rack.macro.8");
        let square = json!({"op":"automate","track":"Bass","target":"rack:macro.8","generator":{"shape":"square","min":0,"max":1,"from_tick":17,"to_tick":400,"period":"1/8T"}});
        let changed = input(&first, &rack).run(json!([square]));
        let next = Lanes::read(&changed.tracks()[0]).unwrap();
        assert_eq!(next.lanes.len(), 2);
        assert_eq!(next.lanes[0], bank.lanes[0]);
        let points = &next.lanes[1].points;
        assert!(points.iter().all(|p| p.shape == Shape::Step));
        assert_eq!(
            points.iter().map(|p| (p.tick, p.value)).collect::<Vec<_>>(),
            [(17, 1.), (177, 0.), (337, 1.), (400, 1.)]
        );
        let remaining = input(&changed, &rack).run(json!([action(1, json!([]))]));
        assert_eq!(
            Lanes::read(&remaining.tracks()[0]).unwrap().lanes,
            &next.lanes[1..]
        );
        let mut disabled = rack.clone();
        disabled.chains[0].stages[0].enabled = false;
        let dormant = input(&remaining, &disabled);
        dormant.reject(json!([eight]));
        let cleared = dormant.run(json!([action(8, json!([]))]));
        let mut expected = fields(&first);
        expected.as_object_mut().unwrap().remove(KEY);
        expected[MusicRack::KEY] = json!(disabled);
        assert_eq!(expected["vendor.keep"], 42);
        assert_eq!(fields(&cleared), expected);
    }

    #[test]
    fn invalid_macro_writes_publish_nothing() {
        let doc = Song::new().doc;
        let valid = action(8, json!([{"tick":0,"value":0.5}]));
        for case in ["bypass", "disabled", "constant", "unmapped", "discrete"] {
            let mut rack = fixture();
            let stage = &mut rack.chains[0].stages[0];
            match case {
                "bypass" => rack.bypass = true,
                "disabled" => stage.enabled = false,
                "constant" => stage.params.get_mut("gain_db").unwrap().mapping = Some((7, 0., 0.)),
                "unmapped" => stage.params.get_mut("gain_db").unwrap().mapping = None,
                _ => {
                    stage.kind = BuiltinKind::Filter;
                    stage.params = [(
                        "mode".into(),
                        RackControl {
                            value: 0.,
                            mapping: Some((7, 0., 1.)),
                        },
                    )]
                    .into();
                }
            }
            rack.validate().unwrap();
            let song = input(&doc, &rack);
            let ops = json!([generated("triangle"), valid]);
            song.call(&ops, false, false);
            song.reject(ops);
        }
        let song = input(&doc, &fixture());
        for target in [
            "rack:macro.0",
            "rack:macro.01",
            "rack:macro.9",
            "rack:macro.2",
            "forge:filter1.cutoff",
        ] {
            let mut bad = valid.clone();
            bad["target"] = json!(target);
            song.reject(json!([valid, bad]));
        }
        for value in [-0.01, 1.01] {
            song.reject(json!([valid, action(1, json!([{"tick":0,"value":value}]))]));
        }
    }

    #[test]
    fn inverted_gain_matches_manual_endpoints_on_either_side_of_tick_480() {
        let doc = Song::new().doc;
        let mut rack = fixture();
        let song = input(&doc, &rack);
        let square = json!({"op":"automate","track":"Bass","target":"rack:macro.8",
            "generator":{"shape":"square","min":0,"max":1,"from_tick":0,"to_tick":960,"period":"1/4"}});
        let pcm = render_controls(song.run(json!([square])));
        // At 120 BPM the half-period lands on frame 12000. Compare steady
        // windows well beyond the 20 ms gain smoother against manual renders.
        let level = |x: &[f32], at: usize| x[at..at + 512].iter().map(|v| v.abs()).sum::<f32>();
        for (at, value) in [(9000, 1.), (16000, 0.)] {
            rack.macros[7] = value;
            let reference = render_controls(input(&doc, &rack).doc);
            let expected = level(&reference, at);
            assert!(expected > 0.001);
            assert!((level(&pcm, at) / expected - 1.).abs() < 0.001);
        }
        assert!((level(&pcm, 9000) / level(&pcm, 16000) - 10_f32.powf(-24. / 20.)).abs() < 0.001);
    }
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
