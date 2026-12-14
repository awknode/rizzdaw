//! A1: absolute clip gain shared by the recipe and desktop command paths.

use rizz_core::{
    Clip, ClipId, Db, Document, MediaId, MediaRef, ProjectMeta, Rgb, Ticks, Track, TrackId,
    document::Blake3Hex,
    edit::{self, EditCommand},
    undo::UndoStack,
};
use rizz_persist::{Extensions, NoCodec, decode_any, project::to_json_value};
use rizzdaw_cli::{Staging, clip_gain::ClipGain};
use serde_json::{Value, json};
use std::{fs, process::Command, sync::Arc};

const TARGET: &str = "00000000-0000-4000-8000-000000000003";
const SOURCE: &str = "source.rizz.json";
const OUTPUT: &str = "copy.rizz";

fn project() -> Value {
    let id = "00000000-0000-4000-8000-000000000002".parse().unwrap();
    let media = MediaRef::new(
        id,
        "offline.wav",
        Blake3Hex::new("01".repeat(32)).unwrap(),
        2,
        48000,
        192000,
    )
    .unwrap()
    .with_path_relative(Some("takes/offline.wav".into()));
    let clip = |uuid: &str, name: &str| {
        Clip::new(uuid.parse().unwrap(), id, Ticks(480), Ticks(960))
            .unwrap()
            .with_name(name)
            .with_gain_db(Db::new(-2.375).unwrap())
            .unwrap()
    };
    // Tied starts: targeting a clip must not change overlap precedence.
    let track = Track::new(
        "00000000-0000-4000-8000-000000000001".parse().unwrap(),
        "Voice",
        Rgb::new(2, 4, 6),
    )
    .with_clip(clip(TARGET, "Line").into())
    .with_clip(clip("00000000-0000-4000-8000-000000000004", "Other").into());
    let doc = Document::new(ProjectMeta::new(
        "00000000-0000-4000-8000-000000000005".parse().unwrap(),
        "Gain",
        "2026-12-12T00:00:00Z",
        "0.7.1",
    ))
    .with_media(media.into())
    .with_track(track.into());
    let mut data = to_json_value(&doc, &Extensions::default(), &NoCodec).unwrap();
    data["future"] = json!(42);
    data["project"]["tracks"][0]["clips"][0]["future"] = json!({"take":3});
    data
}

struct File(Staging);

impl File {
    fn new(data: &Value) -> Self {
        let dir = Staging::new(&std::env::temp_dir()).unwrap();
        fs::write(dir.path().join(SOURCE), data.to_string()).unwrap();
        Self(dir)
    }

    fn call(&self, args: &[&str], code: i32) -> Value {
        let result = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .current_dir(self.0.path())
            .args(args)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(code), "{result:?}");
        let response: Value = serde_json::from_slice(if code == 0 {
            &result.stdout
        } else {
            &result.stderr
        })
        .unwrap();
        assert_eq!(response["version"], 1);
        assert_eq!(response["ok"], code == 0);
        response
    }

    fn recipe(&self, input: &str, code: i32) -> Value {
        fs::write(self.0.path().join("recipe"), input).unwrap();
        self.call(&["apply", SOURCE, "recipe", OUTPUT], code)
    }
}

fn gain(value: Value) -> Value {
    json!({"op":"clip","track":"Voice","clip":"Line","gain_db":value})
}

#[test]
fn recipe_preview_reopen_and_command_history_match_the_golden_table() {
    let data = project();
    let bytes = data.to_string().into_bytes();
    let base = decode_any(&bytes, &NoCodec).unwrap().document;
    let revision = blake3::hash(&bytes).to_string();
    eprintln!("fixture BLAKE3: {revision}");
    let id = TARGET.parse().unwrap();
    for (request, expected, changed) in [
        (json!(3.5), 3.5, true),
        (json!(-3.0), -3., true),
        (json!("-inf"), f32::NEG_INFINITY, true),
        (json!(-120.0), -120., true),
        (json!(24.0), 24., true),
        (json!(-2.375), -2.375, false),
    ] {
        let file = File::new(&data);
        let dir = file.0.path();
        let recipe =
            json!({"version":1,"revision":revision,"actions":[gain(request.clone())]}).to_string();
        fs::write(dir.join("recipe"), &recipe).unwrap();
        let plan = file.call(&["plan", SOURCE, "recipe"], 0);
        assert_eq!(plan["source_revision"], revision);
        assert_eq!(plan["dry_run"], true);
        assert_eq!(plan["changed"], changed);
        assert_eq!(plan["state"]["tracks"][0]["clips"][0]["gain_db"], request);
        assert_eq!(fs::read_dir(dir).unwrap().count(), 2);

        let after = Db::new(expected).unwrap();
        let change = ClipGain::plan(&base.tracks()[0], id, after).unwrap();
        assert_eq!(change.track(), base.tracks()[0].id());
        assert_eq!(change.clip(), id);
        assert_eq!(change.before().get(), -2.375);
        assert_eq!(change.after(), after);
        let mut history = UndoStack::new(base.clone());
        if let Some(cmd) = change.command() {
            let next = edit::apply(&base, &cmd).unwrap();
            history.push(cmd.label(), next.clone());
            assert!(Arc::ptr_eq(&history.undo().unwrap(), &base));
            assert!(Arc::ptr_eq(&history.redo().unwrap(), &next));
        }
        assert_eq!(history.undo_len(), usize::from(changed));
        let direct = edit::apply(
            &base,
            &EditCommand::SetClipGain {
                clip: id,
                gain_db: after,
            },
        )
        .unwrap();
        assert_eq!(history.current(), &direct);
        assert_eq!(direct.tracks()[0].clips()[0].gain_db().get(), expected);
        assert!(Arc::ptr_eq(
            &direct.tracks()[0].clips()[1],
            &base.tracks()[0].clips()[1]
        ));
        let applied = file.recipe(&recipe, 0);
        assert_eq!(plan["state"], applied["state"]);
        assert_eq!(applied["changed"], changed);
        let output = fs::read(dir.join(OUTPUT)).unwrap();
        assert_eq!(applied["revision"], blake3::hash(&output).to_string());
        let reopened = decode_any(&output, &NoCodec).unwrap();
        assert_eq!(reopened.document.tracks(), direct.tracks());
        assert_eq!(reopened.document.media(), base.media());
        let saved = to_json_value(&reopened.document, &reopened.extensions, &NoCodec).unwrap();
        assert_eq!(saved["future"], 42);
        assert_eq!(
            saved["project"]["tracks"][0]["clips"][0]["future"],
            json!({"take":3})
        );
        assert_eq!(fs::read(dir.join(SOURCE)).unwrap(), bytes);
    }
}

#[test]
fn invalid_requests_publish_nothing_even_after_a_good_step() {
    let data = project();
    let file = File::new(&data);
    let dir = file.0.path();
    let reject = |actions: Value, index: usize| {
        let input = json!({"version":1,"actions":actions}).to_string();
        let error = file.recipe(&input, 64);
        assert_eq!(error["error"]["code"], "invalid_action");
        assert_eq!(error["error"]["index"], index);
    };
    // These out-of-range numbers would round back onto an endpoint in f32.
    for value in [
        json!(-120.0000001),
        json!(24.0000001),
        json!(-1e99),
        json!("-3"),
        json!("NaN"),
        json!("+inf"),
        json!(false),
        Value::Null,
    ] {
        reject(json!([gain(value)]), 0);
    }
    reject(json!([{"op":"clip","track":"Voice","clip":"Line"}]), 0);
    let mut absent = gain(json!(1));
    absent["clip"] = json!("Missing");
    reject(json!([gain(json!(-3)), absent]), 1);
    let mut compound = gain(json!(1));
    compound["fade_in_ticks"] = json!(961);
    reject(json!([compound]), 0);
    let mut unknown = gain(json!(1));
    unknown["extra"] = json!(true);
    reject(json!([unknown]), 0);
    for token in ["NaN", "Infinity", "-Infinity", "1e400"] {
        let input = json!({"version":1,"actions":[gain(json!("bad"))]})
            .to_string()
            .replace("\"bad\"", token);
        assert_eq!(file.recipe(&input, 64)["error"]["code"], "invalid_recipe");
    }
    assert_eq!(
        file.recipe(r#"{"version":1,"actions":[]}"#, 64)["error"]["code"],
        "invalid_recipe"
    );
    let stale = json!({"version":1,"revision":"00".repeat(32),"actions":[gain(json!(-3))]});
    assert_eq!(
        file.recipe(&stale.to_string(), 2)["error"]["code"],
        "stale_revision"
    );
    assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
    assert_eq!(
        fs::read_to_string(dir.join(SOURCE)).unwrap(),
        data.to_string()
    );
}

#[test]
fn frozen_sibling_and_read_only_project_refuse_even_a_no_op() {
    let input = json!({"version":1,"actions":[gain(json!(-2.375))]}).to_string();
    for marker in ["org.rizzdaw.freeze", "org.rizzdaw.flow-freeze"] {
        let mut data = project();
        data["project"]["tracks"][0]["clips"][1][marker] = json!({});
        let file = File::new(&data);
        let doc = decode_any(data.to_string().as_bytes(), &NoCodec)
            .unwrap()
            .document;
        let track = &doc.tracks()[0];
        let clip = &track.clips()[0];
        assert!(ClipGain::plan(track, clip.id(), clip.gain_db()).is_err());
        let error = file.recipe(&input, 64);
        assert!(
            error["error"]["message"]
                .as_str()
                .unwrap()
                .contains("Frozen")
        );
        assert!(!file.0.path().join(OUTPUT).exists());
    }
    let mut data = project();
    data["schema_version"] = json!(999);
    let file = File::new(&data);
    assert_eq!(
        file.recipe(&input, 2)["error"]["message"],
        rizz_persist::READ_ONLY_BANNER
    );
    assert!(!file.0.path().join(OUTPUT).exists());
}

#[test]
fn ambiguous_name_needs_id_and_successful_copy_cannot_be_replaced() {
    let mut data = project();
    data["project"]["tracks"][0]["clips"][1]["name"] = json!("Line");
    let file = File::new(&data);
    let dir = file.0.path();
    let mut recipe = json!({"version":1,"actions":[gain(json!(4))]});
    let error = file.recipe(&recipe.to_string(), 64);
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("ambiguous clip")
    );
    recipe["actions"][0]["clip"] = json!(TARGET);
    let result = file.recipe(&recipe.to_string(), 0);
    let clips = &result["state"]["tracks"][0]["clips"];
    assert_eq!(clips[0]["gain_db"], 4.0);
    assert_eq!(clips[1]["gain_db"], -2.375);
    let saved = fs::read(dir.join(OUTPUT)).unwrap();
    recipe["actions"][0]["gain_db"] = json!(1);
    assert_eq!(
        file.recipe(&recipe.to_string(), 4)["error"]["code"],
        "output_exists"
    );
    assert_eq!(fs::read(dir.join(OUTPUT)).unwrap(), saved);
    fs::create_dir(dir.join("elsewhere")).unwrap();
    let error = file.call(&["apply", SOURCE, "recipe", "elsewhere/new.rizz"], 64);
    assert_eq!(error["error"]["code"], "invalid_output");
    assert!(!dir.join("elsewhere/new.rizz").exists());
}

#[test]
fn one_target_one_command_and_no_history_for_an_unchanged_gain() {
    let id = ClipId::new();
    let clip = Clip::new(id, MediaId::new(), Ticks(0), Ticks(960)).unwrap();
    let track = Track::new(TrackId::new(), "Voice", Rgb::new(2, 4, 6)).with_clip(clip.into());
    let change = ClipGain::plan(&track, id, Db::NEG_INF).unwrap();
    assert_eq!(change.before(), Db::UNITY);
    assert_eq!(change.after(), Db::NEG_INF);
    assert!(
        matches!(change.command(), Some(EditCommand::SetClipGain { clip, gain_db })
        if clip == id && gain_db == Db::NEG_INF)
    );
    assert!(
        ClipGain::plan(&track, id, Db::UNITY)
            .unwrap()
            .command()
            .is_none()
    );
    assert!(ClipGain::plan(&track, ClipId::new(), Db::UNITY).is_err());
    for outside in [-120.125, 24.125] {
        assert!(ClipGain::plan(&track, id, Db::new(outside).unwrap()).is_err());
    }
}
