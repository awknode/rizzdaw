//! Routing v2 agent recipes and Return creation, observed through the CLI.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;

use rizz_core::{
    BuiltinKind, DeviceId, DeviceKind, DeviceSlot, Document, Passthrough, ProjectId, ProjectMeta,
    Rgb, Track, TrackId,
};
use rizz_persist::{Extensions, NoCodec};
use serde_json::{Value, json};

struct Session(PathBuf);

impl Drop for Session {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Session {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "rizz-route-v2-{}-{}",
            std::process::id(),
            ProjectId::new()
        ));
        fs::create_dir(&dir).unwrap();
        let compressor = DeviceSlot::new(
            DeviceId::new(),
            DeviceKind::Builtin(BuiltinKind::Compressor),
        );
        let reverb = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Reverb));
        let mut doc = Document::new(ProjectMeta::new(
            ProjectId::new(),
            "Routing v2",
            "2026-12-12T00:00:00Z",
            "0.1.0",
        ));
        for (name, devices, passthrough) in [
            (
                "Bass",
                vec![Arc::new(compressor)],
                Some(r#"{"future":{"keep":true}}"#),
            ),
            (
                "Lead",
                vec![Arc::new(reverb)],
                Some(r#"{"future":{"keep":true}}"#),
            ),
            ("Kit", vec![], None),
            ("Kick", vec![], None),
            ("Ghost kick", vec![], None),
        ] {
            let mut track = Track::new(TrackId::new(), name, Rgb::new(10, 20, 30));
            if !devices.is_empty() {
                track = track.with_devices(devices);
            }
            if let Some(passthrough) = passthrough {
                track = track.with_passthrough(Passthrough::from_json(passthrough));
            }
            doc = doc.with_track(track.into());
        }
        let data =
            rizz_persist::project::to_json_value(&doc, &Extensions::default(), &NoCodec).unwrap();
        fs::write(dir.join("in.rizz.json"), data.to_string()).unwrap();
        Self(dir)
    }

    fn call(&self, args: &[&str], stdin: &str, ok: bool) -> Value {
        let mut child = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .args(args)
            .current_dir(&self.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert_eq!(result.status.success(), ok, "{args:?}: {result:?}");
        let (content, other) = if ok {
            (result.stdout, result.stderr)
        } else {
            (result.stderr, result.stdout)
        };
        assert!(other.is_empty());
        let value: Value = serde_json::from_slice(&content).unwrap();
        assert_eq!(value["version"], 1);
        assert_eq!(value["ok"], ok);
        value
    }

    fn apply_to(&self, input: &str, output: &str, actions: Value, ok: bool) -> Value {
        self.call(
            &["apply", input, "-", output],
            &json!({"version":1,"actions":actions}).to_string(),
            ok,
        )
    }

    fn data(&self, file: &str) -> Value {
        serde_json::from_slice(&fs::read(self.0.join(file)).unwrap()).unwrap()
    }
}

fn track<'a>(data: &'a Value, name: &str) -> &'a Value {
    data["project"]["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|track| track["name"] == name)
        .unwrap_or_else(|| panic!("missing track {name}"))
}

fn id(data: &Value, name: &str) -> String {
    track(data, name)["id"].as_str().unwrap().to_owned()
}

#[test]
fn v1_acceptance_actions_stay_version_one() {
    let s = Session::new();
    s.apply_to(
        "in.rizz.json",
        "out.rizz.json",
        json!([
            {"op":"bus","name":"Echo","role":"echo"},
            {"op":"insert","track":"Echo","type":"builtin.delay"},
            {"op":"route","track":"Lead","send":"Echo","send_db":-10},
            {"op":"route","track":"Bass","duck_from":"Kit","duck_db":4}
        ]),
        true,
    );
    let out = s.data("out.rizz.json");
    let lead = track(&out, "Lead");
    let mix = &lead["org.rizzdaw.mix"];
    assert_eq!(mix["version"], 1);
    assert_eq!(mix["send"], id(&out, "Echo"));
    assert_eq!(mix["send_db"].as_f64(), Some(-10.));
    assert!(mix.get("sends").is_none());
    assert_eq!(lead["future"]["keep"], true);
    let bass = track(&out, "Bass");
    let mix = &bass["org.rizzdaw.mix"];
    assert_eq!(mix["version"], 1);
    assert_eq!(mix["duck_from"], id(&out, "Kit"));
    assert_eq!(mix["duck_db"].as_f64(), Some(4.));
    assert!(mix.get("duck").is_none());
}

#[test]
fn v2_fields_round_trip_and_v1_edits_preserve_v2_siblings() {
    let s = Session::new();
    let input = s.data("in.rizz.json");
    let compressor = track(&input, "Bass")["devices"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let kick = id(&input, "Kick");
    let ghost = id(&input, "Ghost kick");
    assert_eq!(track(&input, "Bass")["future"]["keep"], true);
    s.apply_to(
        "in.rizz.json",
        "out.rizz.json",
        json!([
            {"op":"add_return","name":"Verb","effect":"reverb"},
            {"op":"bus","name":"Crush bus","role":"group"},
            {"op":"bus","name":"Drum bus","role":"group"},
            {"op":"route","track":"Bass",
                "output":"Drum bus",
                "sends":[{"to":"Verb","db":-14,"tap":"post"},{"to":"Crush bus","db":-6,"tap":"pre"}],
                "duck":{"from":"Ghost kick","db":10,"attack_ms":2,"release_ms":180,"tap":"pre"},
                "key":[{"device":"builtin.compressor","from":"Kick","tap":"pre"}]}
        ]),
        true,
    );
    let out = s.data("out.rizz.json");
    let bass = track(&out, "Bass");
    assert_eq!(bass["future"]["keep"], true);
    let mix = &bass["org.rizzdaw.mix"];
    assert_eq!(mix["version"], 2);
    assert_eq!(mix["role"], "Track");
    assert_eq!(mix["output"], id(&out, "Drum bus"));
    let sends = mix["sends"].as_array().unwrap();
    assert_eq!(sends.len(), 2);
    assert_eq!(sends[0]["target"], id(&out, "Verb"));
    assert_eq!(sends[0]["db"].as_f64(), Some(-14.));
    assert_eq!(sends[0]["tap"], "PostFader");
    assert_eq!(sends[1]["target"], id(&out, "Crush bus"));
    assert_eq!(sends[1]["db"].as_f64(), Some(-6.));
    assert_eq!(sends[1]["tap"], "PreFader");
    assert_eq!(mix["duck_from"], ghost);
    assert_eq!(mix["duck"]["amount_db"].as_f64(), Some(10.));
    assert_eq!(mix["duck"]["attack_ms"].as_f64(), Some(2.));
    assert_eq!(mix["duck"]["release_ms"].as_f64(), Some(180.));
    assert_eq!(mix["duck"]["full_depth_dbfs"].as_f64(), Some(-6.));
    assert_eq!(mix["duck"]["key_tap"], "PreFader");
    assert_eq!(mix["device_keys"][0]["device"], compressor);

    s.apply_to(
        "out.rizz.json",
        "remove-first.rizz.json",
        json!([{"op":"route","track":"Bass","send":null,"send_db":-3}]),
        true,
    );
    let removed = s.data("remove-first.rizz.json");
    let remaining = &track(&removed, "Bass")["org.rizzdaw.mix"];
    assert_eq!(
        remaining["sends"],
        json!([{"target":id(&out,"Crush bus"),"tap":"PreFader","db":-6.0}])
    );
    assert_eq!(remaining["idle_send_db"], -3.0);
    assert_eq!(mix["device_keys"][0]["source"], kick);
    assert_eq!(mix["device_keys"][0]["tap"], "PreFader");

    // A v1-style field updates slot zero and leaves the other v2 fields alone.
    s.apply_to(
        "out.rizz.json",
        "next.rizz.json",
        json!([
            {"op":"route","track":"Bass","send_db":-3},
            {"op":"automate","track":"Bass","lane":"pan","points":[{"tick":240,"value":-0.5}]}
        ]),
        true,
    );
    let next = s.data("next.rizz.json");
    let mix = &track(&next, "Bass")["org.rizzdaw.mix"];
    assert_eq!(mix["version"], 2);
    assert_eq!(mix["output"], id(&out, "Drum bus"));
    assert_eq!(mix["sends"][0]["db"].as_f64(), Some(-3.));
    assert_eq!(mix["pan"], json!([{"tick":240,"value":-0.5}]));
    assert_eq!(mix["sends"][1]["target"], id(&out, "Crush bus"));
    assert_eq!(mix["sends"][1]["tap"], "PreFader");
    assert_eq!(mix["duck_from"], ghost);
    assert_eq!(mix["device_keys"][0]["device"], compressor);

    // Explicit clears replace only their own lists; the custom duck keeps v2.
    s.apply_to(
        "next.rizz.json",
        "clear.rizz.json",
        json!([{"op":"route","track":"Bass","sends":[],"key":[],"duck":null}]),
        true,
    );
    let cleared = s.data("clear.rizz.json");
    let mix = &track(&cleared, "Bass")["org.rizzdaw.mix"];
    assert_eq!(mix["version"], 2);
    assert_eq!(mix["sends"], json!([]));
    assert_eq!(mix["device_keys"], json!([]));
    assert!(mix["duck_from"].is_null());
    assert_eq!(mix["duck"]["amount_db"].as_f64(), Some(10.));
    assert_eq!(mix["duck"]["attack_ms"].as_f64(), Some(2.));
}

#[test]
fn add_return_inserts_wet_reverb_and_delay_or_leaves_empty() {
    let s = Session::new();
    s.apply_to(
        "in.rizz.json",
        "returns.rizz.json",
        json!([
            {"op":"add_return","name":"Verb","effect":"reverb"},
            {"op":"add_return","name":"Echo","effect":"delay"},
            {"op":"add_return","name":"Empty","effect":"none"}
        ]),
        true,
    );
    let out = s.data("returns.rizz.json");
    for (name, device) in [
        ("Verb", Some("builtin.reverb")),
        ("Echo", Some("builtin.delay")),
    ] {
        let returned = track(&out, name);
        assert_eq!(returned["org.rizzdaw.mix"]["version"], 2);
        assert_eq!(returned["org.rizzdaw.mix"]["role"], "Return");
        let devices = returned["devices"].as_array().unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0]["type"], device.unwrap());
        assert_eq!(devices[0]["params"]["mix"].as_f64(), Some(100.));
        assert_eq!(devices[0]["enabled"], true);
    }
    let empty = track(&out, "Empty");
    assert_eq!(empty["org.rizzdaw.mix"]["version"], 2);
    assert_eq!(empty["org.rizzdaw.mix"]["role"], "Return");
    assert_eq!(empty["devices"], json!([]));
}

#[test]
fn invalid_nested_route_fields_are_rejected_without_publication() {
    let s = Session::new();
    let mut too_many = Vec::new();
    for _ in 0..9 {
        too_many.push(json!({"to":"Kick","db":-6,"tap":"post"}));
    }
    let cases = [
        (
            json!({"op":"route","track":"Bass","sends":[{"to":"Kick","db":-6,"tap":"post","extra":1}]}),
            r#"sends[0]: unknown field "extra""#,
        ),
        (
            json!({"op":"route","track":"Bass","sends":[{"to":"Kick","db":-6}]}),
            "sends[0]: missing field tap",
        ),
        (
            json!({"op":"route","track":"Bass","sends":too_many}),
            "At most 8 sends per track",
        ),
        (
            json!({"op":"route","track":"Bass","sends":[{"to":"Kick","db":7,"tap":"post"}]}),
            "sends[0].db must be between -60 and +6",
        ),
        (
            json!({"op":"route","track":"Bass","sends":[{"to":"Kick","db":6.0000001,"tap":"post"}]}),
            "sends[0].db must be between -60 and +6",
        ),
        (
            json!({"op":"route","track":"Bass","duck":{"from":"Kit","db":24.0000001,"tap":"post"}}),
            "Unsupported routing settings",
        ),
        (
            json!({"op":"route","track":"Bass","duck":{"from":"Kit","db":10,"attack_ms":0.099999999,"tap":"pre"}}),
            "Invalid duck attack, release or full depth",
        ),
        (
            json!({"op":"route","track":"Bass","duck":{"from":"Kit","db":10,"release_ms":1000.000001,"tap":"pre"}}),
            "Invalid duck attack, release or full depth",
        ),
        (
            json!({"op":"route","track":"Bass","duck":{"from":"Kit","db":10,"attack_ms":0.05,"tap":"pre"}}),
            "Invalid duck attack, release or full depth",
        ),
        (
            json!({"op":"route","track":"Bass","duck":{"from":"Kit","db":25,"tap":"post"}}),
            "Unsupported routing settings",
        ),
        (
            json!({"op":"route","track":"Bass","duck":{"from":"Kit","db":10,"tap":"post","full_depth_dbfs":-3}}),
            r#"duck: unknown field "full_depth_dbfs""#,
        ),
        (
            json!({"op":"route","track":"Bass","key":[{"device":"builtin.compressor","from":"Kick","tap":"side"}]}),
            "key[0].tap: expected pre or post",
        ),
        (
            json!({"op":"route","track":"Bass","key":[{"device":"builtin.compressor","from":"Kick","tap":"pre","extra":1}]}),
            r#"key[0]: unknown field "extra""#,
        ),
        (
            json!({"op":"add_return","name":"Bass","effect":"none"}),
            "name: choose a unique name distinct from a UUID",
        ),
    ];
    for (i, (action, expected)) in cases.iter().enumerate() {
        let output = format!("bad-{i}.rizz.json");
        let result = s.apply_to("in.rizz.json", &output, json!([action]), false);
        assert_eq!(result["error"]["index"], 0, "{action}");
        assert_eq!(result["error"]["message"], *expected, "{action}");
        assert!(!s.0.join(&output).exists());
    }
}

#[test]
fn invalid_targets_use_the_graph_errors_verbatim() {
    let s = Session::new();
    let cases = [
        (
            json!([{"op":"route","track":"Bass","sends":[{"to":"Kick","db":-6,"tap":"post"}]}]),
            "Bass: send to a different group or effect bus",
        ),
        (
            json!([{"op":"route","track":"Bass","output":"Kick"}]),
            "Bass: choose a group or Final Mix for output",
        ),
        (
            json!([
                {"op":"add_return","name":"Verb","effect":"reverb"},
                {"op":"route","track":"Bass","output":"Verb"}
            ]),
            "Bass: choose a group or Final Mix for output",
        ),
        (
            json!([{"op":"route","track":"Bass","sends":[{"to":"Bass","db":-6,"tap":"post"}]}]),
            "Cannot send to self",
        ),
        (
            json!([
                {"op":"bus","name":"A","role":"group"},
                {"op":"bus","name":"B","role":"group"},
                {"op":"route","track":"A","output":"B"},
                {"op":"route","track":"B","output":"A"}
            ]),
            "Routing cycle: check outputs, sends and duck sources",
        ),
        (
            json!([{"op":"route","track":"Bass","sends":[
                {"to":"Kick","db":-6,"tap":"post"},
                {"to":"Kick","db":-3,"tap":"pre"}
            ]}]),
            "sends[1] duplicates an audio destination",
        ),
    ];
    for (i, (actions, expected)) in cases.iter().enumerate() {
        let output = format!("target-{i}.rizz.json");
        let result = s.apply_to("in.rizz.json", &output, actions.clone(), false);
        assert_eq!(result["error"]["message"], *expected, "{actions}");
        assert!(!s.0.join(&output).exists());
    }
    let input = s.data("in.rizz.json");
    let reverb = track(&input, "Lead")["devices"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let result = s.apply_to(
        "in.rizz.json",
        "unsupported.rizz.json",
        json!([{"op":"route","track":"Lead","key":[
            {"device":"builtin.reverb","from":"Kick","tap":"pre"}
        ]}]),
        false,
    );
    assert_eq!(
        result["error"]["message"],
        format!("Device {reverb} does not support a key")
    );
    assert!(!s.0.join("unsupported.rizz.json").exists());
}
