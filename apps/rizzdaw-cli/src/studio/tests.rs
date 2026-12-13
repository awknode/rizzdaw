use super::*;
use rizz_core::document::Blake3Hex;
use rizz_core::{ClipId, MediaId, ProjectId, ProjectMeta, Ticks, TrackId};
use rizz_persist::{Extensions, NoCodec, decode_rizz, encode_rizz};

fn pattern() -> Value {
    json!({(KEY): {"version":1,"instrument":"synth","midi":{
        "version":1,"bars":1,"tone":"Prism","root":9,"step":120,"scale":"Dorian","notes":[]
    }}, "future":{"marker": [9007199254740993_u64, 0.12345678901234568]}})
}

fn project(extra: &Value) -> Document {
    let media = MediaId::new();
    let backing = MediaRef::new(
        media,
        "/silent.wav",
        Blake3Hex::new("0".repeat(64)).unwrap(),
        2,
        48_000,
        96_000,
    )
    .unwrap();
    let clip = Clip::new(ClipId::new(), media, Ticks(0), Ticks(3840))
        .unwrap()
        .with_name("Verse")
        .with_passthrough(Passthrough::from_json(extra.to_string()));
    let track = Track::new(TrackId::new(), "Lead", Rgb::new(3, 2, 1)).with_clip(Arc::new(clip));
    Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Song",
        "2026-12-12T00:00:00Z",
        "1.0.0",
    ))
    .with_media(Arc::new(backing))
    .with_track(Arc::new(track))
}

fn extra(doc: &Document) -> Value {
    serde_json::from_str(doc.tracks()[0].clips()[0].passthrough().as_json().unwrap()).unwrap()
}

fn render(doc: &Document) -> Vec<f32> {
    let plan = compile(doc, EngineConfig::new(48_000, 64)).unwrap();
    assert!(plan.report().is_clean(), "{:?}", plan.report());
    let mut renderer = rizz_engine::OfflineRenderer::new(Arc::new(plan), 64).unwrap();
    renderer.render(8000).0
}

#[test]
fn replacement_survives_rizz_and_sounds_at_the_requested_tick_without_decoding() {
    let doc = project(&pattern());
    let notes = json!([{"start":120,"duration":3720,"key":69,"velocity":127}]);
    let edited = edit(
        &doc,
        &json!({"op":"notes","track":"Lead","clip":"Verse","notes":notes}),
    )
    .unwrap();
    assert_eq!(doc.media(), edited.media());
    assert_eq!(extra(&doc), pattern());
    let bytes = encode_rizz(&edited, &Extensions::default(), &NoCodec).unwrap();
    let reopened = decode_rizz(&bytes, &NoCodec).unwrap().document;
    let mut expected = pattern();
    expected[KEY]["midi"]["notes"] = notes;
    assert_eq!(extra(&reopened), expected);
    assert_eq!(
        reopened.tracks()[0].clips()[0].id(),
        doc.tracks()[0].clips()[0].id()
    );
    let samples = render(&reopened);
    assert!(samples[..3000].iter().all(|&s| s == 0.));
    assert!(samples[3000..].iter().any(|s| s.abs() > 0.01));
    let cleared = edit(&edited, &json!({"op":"notes","track":"Lead","notes":[]})).unwrap();
    assert!(render(&cleared).iter().all(|&s| s == 0.));
}

#[test]
fn examples_play_and_compose_matches_shared_generator_at_the_clip_length() {
    let mut sounding = pattern();
    sounding[KEY]["midi"]["notes"] = json!([{"start":0,"duration":240,"key":60,"velocity":100}]);
    let doc = project(&sounding);
    for entry in catalog() {
        let edited = edit(&doc, &entry["example"]).unwrap();
        assert!(render(&edited).iter().any(|s| s.abs() > 0.01));
        if entry["op"] == "tone" {
            assert_eq!(
                extra(&edited)[KEY]["midi"]["notes"],
                sounding[KEY]["midi"]["notes"]
            );
            assert_ne!(render(&edited), render(&doc));
        }
    }
    for style in ["chords", "arp", "bass"] {
        let mut spec = json!({"style":style,"root":47,"scale":"minor","swing":57,"tone":"Hollow","progression":[4,1]});
        let edited = edit(&doc, &json!({"op":"compose","track":"Lead","spec":spec})).unwrap();
        spec["bars"] = json!(1);
        let mut expected = pattern();
        expected[KEY]["midi"] = rizz_engine::compose::generate(&spec).unwrap();
        assert_eq!(extra(&edited), expected);
    }
}

#[test]
fn collisions_and_omitted_ambiguous_clip_fail_but_uuids_select_one_copy() {
    let doc = project(&pattern());
    let track = &doc.tracks()[0];
    let clip = &track.clips()[0];
    let sibling = Clip::new(ClipId::new(), clip.media(), Ticks(0), Ticks(3840))
        .unwrap()
        .with_name("Verse");
    let two = doc.clone().with_tracks(vec![Arc::new(
        (**track).clone().with_clip(Arc::new(sibling)),
    )]);
    let mut action = json!({"op":"compose","track":"Lead","spec":{"style":"bass"}});
    assert!(edit(&two, &action).unwrap_err().contains("ambiguous clip"));
    action["clip"] = json!("Verse");
    assert!(edit(&two, &action).unwrap_err().contains("ambiguous clip"));
    let duplicate = two.with_track(Arc::new(Track::new(
        TrackId::new(),
        "Lead",
        Rgb::new(0, 0, 0),
    )));
    assert!(
        edit(&duplicate, &action)
            .unwrap_err()
            .contains("ambiguous track")
    );
    action["track"] = json!(track.id().to_string());
    action["clip"] = json!(clip.id().to_string());
    let edited = edit(&duplicate, &action).unwrap();
    assert_ne!(extra(&edited), pattern());
    assert!(Arc::ptr_eq(
        &edited.tracks()[0].clips()[1],
        &duplicate.tracks()[0].clips()[1]
    ));
}

#[test]
fn malformed_or_future_source_is_never_overwritten() {
    let action = json!({"op":"notes","track":"Lead","notes":[]});
    assert!(edit(&project(&json!({})), &action).is_err());
    for (path, replacement) in [
        ("/version", json!(2)),
        ("/instrument", json!("sampler")),
        ("/midi/step", json!(1)),
        ("/midi/root", json!(12)),
        (
            "/midi/notes",
            json!([{"start":0,"duration":1,"key":60,"velocity":96,"bend":1}]),
        ),
    ] {
        let mut data = pattern();
        *data[KEY].pointer_mut(path).unwrap() = replacement;
        assert!(edit(&project(&data), &action).is_err(), "{path}");
    }
    for path in ["", "/midi"] {
        let mut data = pattern();
        data[KEY].pointer_mut(path).unwrap()["future"] = json!(true);
        assert!(edit(&project(&data), &action).is_err());
    }
}

#[test]
fn edits_cannot_push_a_live_clip_over_the_extension_size_limit() {
    let mut data = pattern();
    data["padding"] = json!("");
    data["padding"] = json!("x".repeat(1024 * 1024 - data.to_string().len()));
    let doc = project(&data);
    edit(&doc, &json!({"op":"notes","track":"Lead","notes":[]})).unwrap();
    let err = edit(
        &doc,
        &json!({"op":"compose","track":"Lead","spec":{"style":"chords"}}),
    )
    .unwrap_err();
    assert!(err.contains("fallback"));
}

#[test]
fn a_locally_valid_edit_cannot_force_fallback_on_another_track() {
    let mut doc = project(&pattern());
    let mut data = pattern();
    let note = json!({"start":0,"duration":960,"key":64,"velocity":100});
    for i in 0..8 {
        // The lead's single reserved lane and these 255 fill the plan.
        data[KEY]["midi"]["notes"] = Value::Array(vec![note.clone(); if i == 0 { 31 } else { 32 }]);
        let other = project(&data);
        doc = doc
            .with_media(other.media().values().next().unwrap().clone())
            .with_track(Arc::new(
                (*other.tracks()[0]).clone().with_name(format!("Pad {i}")),
            ));
    }
    compile(&doc, EngineConfig::new(48_000, 64)).unwrap();
    let err = edit(
        &doc,
        &json!({"op":"notes","track":"Lead","notes":[note,note]}),
    )
    .unwrap_err();
    assert!(err.contains("256 concurrent"), "{err}");
}

#[test]
fn strict_actions_and_notes_reject_out_of_range_edits() {
    let doc = project(&pattern());
    for action in [
        json!({"op":"compose","track":"Lead","spec":{"style":"arp","bars":2}}),
        json!({"op":"compose","track":"Lead","spec":{"style":"arp","unknown":0}}),
        json!({"op":"notes","track":"Lead","clip":null,"notes":[]}),
        json!({"op":"notes","track":"Lead","notes":[],"spec":{}}),
        json!({"op":"notes","track":"Lead"}),
    ] {
        assert!(edit(&doc, &action).is_err(), "{action}");
    }
    let note = json!({"start":3839,"duration":1,"key":127,"velocity":1});
    let replace = |notes: Value| edit(&doc, &json!({"op":"notes","track":"Lead","notes":notes}));
    replace(json!([note])).unwrap();
    for (field, value) in [
        ("start", -1),
        ("start", 3840),
        ("duration", 0),
        ("duration", 2),
        ("key", 128),
        ("velocity", 0),
        ("velocity", 128),
        ("typo", 1),
    ] {
        let mut bad = note.clone();
        bad[field] = json!(value);
        assert!(replace(json!([bad])).is_err(), "{field}: {value}");
    }
    assert!(replace(Value::Array(vec![note.clone(); 4097])).is_err());
    assert!(
        replace(Value::Array(vec![note; 33]))
            .unwrap_err()
            .contains("32 simultaneous")
    );
}
