use super::*;
use rizz_core::{
    ClipId, MediaRef, Passthrough, Samples, TempoBpm, Ticks,
    edit::{EditCommand, apply},
};
use serde_json::json;

fn night_market() -> Arc<Document> {
    rizz_persist::decode_json(
        include_bytes!("../../../../../examples/night-market/Night Market.rizz.json"),
        &rizz_persist::NoCodec,
    )
    .unwrap()
    .document
}

#[test]
fn night_market_projects_only_stored_recipes_and_reuses_the_frame() {
    let doc = night_market();
    let mut cache = Cache::default();
    let map = cache.get(&doc);
    assert!(Arc::ptr_eq(&map, &cache.get(&doc)));
    assert_eq!(map.len(), 52);
    assert_eq!(
        map.values()
            .filter(|p| matches!(*p.music, Music::Roll { .. }))
            .count(),
        28
    );
    assert!(!map.contains_key(&doc.tracks()[2].clips()[0].id()));

    let first_light = &map[&doc.tracks()[0].clips()[0].id()];
    assert_eq!((first_light.offset, first_light.span), (0., 15360.));
    let Music::Roll { notes, tone } = first_light.music.as_ref() else {
        panic!()
    };
    assert_eq!(tone, "Hollow");
    assert_eq!(notes.len(), 9);
    assert_eq!(
        notes[0],
        NoteMark {
            tick: 240,
            length: 360,
            key: 64,
            velocity: 87
        }
    );

    let sparks = &map[&doc.tracks()[1].clips()[0].id()];
    assert_eq!((sparks.offset, sparks.span), (0., 3840.));
    let Music::Beat { steps, swing } = sparks.music.as_ref() else {
        panic!()
    };
    assert_eq!((*swing, steps[2][2], steps[2][6]), (11, 93, 86));
}

#[test]
fn split_and_tempo_reuse_source_but_only_drums_keep_fixed_seconds() {
    let mut doc = night_market();
    let mut cache = Cache::default();
    let original = cache.get(&doc);
    let right = [ClipId::new(), ClipId::new()];
    for (track, &new_id) in right.iter().enumerate() {
        let clip = &doc.tracks()[track].clips()[0];
        let id = clip.id();
        doc = apply(
            &doc,
            &EditCommand::SplitClip {
                clip: id,
                at: clip.start() + Ticks(960),
                new_id,
            },
        )
        .unwrap();
        let split = cache.get(&doc);
        assert!(Arc::ptr_eq(&original[&id].music, &split[&new_id].music));
        assert_eq!(split[&id].offset, 0.);
        assert_eq!(split[&new_id].offset, 960.);
    }
    let slow = Arc::new((*doc).clone().with_tempo(TempoBpm::new(90.).unwrap()));
    let map = cache.get(&slow);
    assert_eq!((map[&right[0]].offset, map[&right[0]].span), (720., 15360.));
    assert_eq!((map[&right[1]].offset, map[&right[1]].span), (720., 2880.));
    assert_eq!(cache.get(&doc)[&right[1]].span, 3840.);
}

#[test]
fn same_id_recipe_update_and_media_replacement_invalidate_the_right_data() {
    let doc = night_market();
    let mut cache = Cache::default();
    let original = cache.get(&doc);
    let track = &doc.tracks()[0];
    let first = &track.clips()[0];
    let id = first.id();
    let mut fields: Value = serde_json::from_str(first.passthrough().as_json().unwrap()).unwrap();
    fields["org.rizzdaw.pattern"]["midi"]["notes"][0]["key"] = json!(72);
    let changed = (**first)
        .clone()
        .with_passthrough(Passthrough::from_json(fields.to_string()))
        .with_source_offset(Samples(12_001))
        .unwrap();
    let doc = Arc::new((*doc).clone().with_tracks(vec![Arc::new(
        (**track).clone().with_clips(vec![Arc::new(changed)]),
    )]));
    let edited = cache.get(&doc);
    assert_eq!(edited.len(), 1);
    assert!(!Arc::ptr_eq(&original[&id].music, &edited[&id].music));
    let Music::Roll { notes, .. } = edited[&id].music.as_ref() else {
        panic!()
    };
    assert_eq!(notes[0].key, 72);
    assert!((edited[&id].offset - 480.04).abs() < 1e-9);
    let old = &doc.media()[&first.media()];
    let media = MediaRef::new(
        old.id(),
        "other.wav",
        old.content_hash().clone(),
        1,
        24000,
        192000,
    )
    .unwrap();
    let replaced = Arc::new((*doc).clone().with_media(Arc::new(media)));
    assert!((cache.get(&replaced)[&id].offset - 960.08).abs() < 1e-9);
}

#[test]
fn long_pattern_previews_keep_the_last_tick() {
    let mut pattern = json!({"version":1, "instrument":"synth", "midi":{
        "version":1,"bars":64,"root":11,"tone":"Prism","scale":"Major","step":320,
        "notes":[{"start":245759,"duration":1,"key":62,"velocity":110}]
    }});
    let src = roll(&pattern).unwrap();
    assert_eq!(src.roll_ticks, Some(245_760));
    let Music::Roll { notes, .. } = src.music.as_ref() else {
        panic!("expected roll")
    };
    assert_eq!(notes[0].tick, 245_759);
    pattern["midi"]["bars"] = json!(65);
    assert!(roll(&pattern).is_none());
}

#[test]
fn unsupported_or_partial_data_falls_back_without_guessing() {
    let mut rack = json!(Rack::default());
    rack["pads"][3]["steps"][15] = json!(128);
    assert!(decode(&json!({"org.rizzdaw.rack":rack}).to_string()).is_none());
    assert!(
        decode(
            &json!({"org.rizzdaw.rack":Rack::default(), "org.rizzdaw.pattern":null}).to_string()
        )
        .is_none()
    );
    assert!(decode("{malformed").is_none());

    let mut pattern = json!({"version":1, "instrument":"synth", "midi":{
        "version":1,"bars":1,"root":11,"tone":"Prism","scale":"Major","step":320,
        "notes":[{"start":3839,"duration":1,"key":127,"velocity":1}]
    }});
    assert!(roll(&pattern).is_some());
    for (path, value) in [
        ("/version", json!(2)),
        ("/instrument", json!("sampler")),
        ("/midi/scale", json!("future")),
        ("/midi/step", json!(0)),
        ("/midi/notes/0/start", json!(u64::MAX)),
        ("/midi/notes/0/duration", json!(2)),
        ("/midi/notes/0/velocity", json!(0)),
        ("/midi/notes/0/key", json!(128)),
    ] {
        let mut changed = pattern.clone();
        *changed.pointer_mut(path).unwrap() = value;
        assert!(roll(&changed).is_none(), "{path}");
    }
    pattern["midi"]["notes"] = Value::Array(vec![pattern["midi"]["notes"][0].clone(); 4097]);
    assert!(roll(&pattern).is_none());
}
