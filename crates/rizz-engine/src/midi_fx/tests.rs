use super::*;
use crate::music::scale::Scale;
use rizz_core::{Rgb, TrackId};
use serde_json::json;

fn note(start: i64, duration: i64, key: u8, velocity: u8) -> Note {
    Note {
        start,
        duration,
        key,
        velocity,
    }
}

fn run(effect: Effect, input: &[Note]) -> Vec<Note> {
    Chain::new(vec![effect])
        .unwrap()
        .transform(input, 3840, None)
        .unwrap()
        .into_owned()
}

fn arp(mode: Mode, seed: u64) -> Effect {
    Effect::Arp {
        mode,
        division: "1/16".into(),
        gate: 100,
        swing: 0,
        octaves: 1,
        seed,
    }
}

#[test]
fn arp_modes_keep_press_order_and_do_not_double_the_turnaround() {
    let input = [
        note(0, 960, 67, 90),
        note(0, 960, 60, 90),
        note(0, 960, 64, 90),
    ];
    for (mode, keys) in [
        (Mode::Up, [60, 64, 67, 60]),
        (Mode::Down, [67, 64, 60, 67]),
        (Mode::UpDown, [60, 64, 67, 64]),
        (Mode::AsPlayed, [67, 60, 64, 67]),
        (Mode::Random, [67, 64, 60, 67]),
    ] {
        let expected = [
            note(0, 240, keys[0], 90),
            note(240, 240, keys[1], 90),
            note(480, 240, keys[2], 90),
            note(720, 240, keys[3], 90),
        ];
        assert_eq!(run(arp(mode, 0), &input), expected);
        assert_eq!(run(arp(mode, 0), &input), expected);
    }
    assert_ne!(
        run(arp(Mode::Random, 1), &input),
        run(arp(Mode::Random, 0), &input)
    );
}

#[test]
fn swung_chord_samples_held_notes_and_restarts_after_gap() {
    let effect = Effect::Arp {
        mode: Mode::Chord,
        division: "1/8T".into(),
        gate: 50,
        swing: 25,
        octaves: 2,
        seed: 0,
    };
    let input = [
        note(20, 440, 60, 80),
        note(200, 400, 120, 77),
        note(620, 60, 61, 99),
    ];
    assert_eq!(
        run(effect, &input),
        [
            note(20, 200, 60, 80),
            note(20, 200, 72, 80),
            note(420, 40, 60, 80),
            note(420, 120, 120, 77),
            note(420, 40, 72, 80),
            note(620, 60, 61, 99),
            note(620, 60, 73, 99)
        ]
    );
    let octaves = Effect::Arp {
        mode: Mode::Up,
        division: "1/16D".into(),
        gate: 1,
        swing: 0,
        octaves: 4,
        seed: 0,
    };
    assert_eq!(
        run(octaves, &[note(0, 1440, 60, 100)]),
        [
            note(0, 4, 60, 100),
            note(360, 4, 72, 100),
            note(720, 4, 84, 100),
            note(1080, 4, 96, 100)
        ]
    );
}

#[test]
fn chord_and_scale_use_project_degrees_and_drop_outside_midi() {
    let raw = Effect::Chord {
        intervals: vec![4, 7, -12],
    };
    assert_eq!(
        run(raw, &[note(0, 90, 124, 50)]),
        [note(0, 90, 124, 50), note(0, 90, 112, 50)]
    );
    let scale = Chain::new(vec![Effect::Scale {}]).unwrap();
    let dm = Some(ProjectKey::new(2, Scale::NaturalMinor).unwrap());
    let notes = [note(0, 960, 63, 100)];
    assert!(scale.transform(&notes, 960, None).is_err());
    assert_eq!(
        &*scale.transform(&notes, 960, dm).unwrap(),
        &[note(0, 960, 62, 100)]
    );
    let triad = Chain::new(vec![Effect::Chord {
        intervals: vec![2, 4, -1],
    }])
    .unwrap();
    assert_eq!(
        &*triad.transform(&notes, 960, dm).unwrap(),
        &[
            note(0, 960, 62, 100),
            note(0, 960, 65, 100),
            note(0, 960, 69, 100),
            note(0, 960, 60, 100)
        ]
    );
    assert_eq!(
        &*triad.transform(&[note(0, 10, 0, 1)], 10, dm).unwrap(),
        &[note(0, 10, 0, 1), note(0, 10, 4, 1), note(0, 10, 7, 1)]
    );
}

#[test]
fn ratchet_clips_at_release_and_orders_interleaved_hits() {
    let repeat = Effect::Ratchet {
        division: "1/16T".into(),
        count: 4,
        ramp: -30,
    };
    assert_eq!(
        run(repeat, &[note(150, 175, 65, 8), note(0, 650, 48, 100)]),
        [
            note(0, 160, 48, 100),
            note(150, 160, 65, 8),
            note(160, 160, 48, 90),
            note(310, 15, 65, 1),
            note(320, 160, 48, 80),
            note(480, 160, 48, 70)
        ]
    );
}

#[test]
fn velocity_curves_scatter_and_humanize_are_reproducible() {
    let input = [note(0, 60, 60, 64), note(100, 60, 62, 64)];
    let velocity = |curve, random| Effect::Velocity {
        curve,
        min: 40,
        max: 95,
        random,
        seed: 0,
    };
    assert_eq!(
        run(velocity(Curve::Soft, 0), &input),
        [note(0, 60, 60, 40), note(100, 60, 62, 40)]
    );
    assert_eq!(
        run(velocity(Curve::Hard, 0), &input),
        [note(0, 60, 60, 95), note(100, 60, 62, 95)]
    );
    let human = |seed| Effect::Humanize {
        timing: 10,
        velocity: 10,
        seed,
    };
    for _ in 0..2 {
        assert_eq!(
            run(velocity(Curve::Linear, 10), &input),
            [note(0, 60, 60, 72), note(100, 60, 62, 63)]
        );
        assert_eq!(
            run(human(0), &input),
            [note(8, 60, 60, 63), note(90, 60, 62, 74)]
        );
    }
    assert_ne!(run(human(0), &input), run(human(1), &input));
    assert_eq!(
        run(human(0), &[note(3780, 60, 60, 1)]),
        [note(3780, 60, 60, 1)]
    );
}

#[test]
fn order_changes_the_score() {
    let chord = Effect::Chord { intervals: vec![7] };
    let up = arp(Mode::Up, 0);
    let input = [note(0, 480, 60, 100)];
    let play = |effects| {
        Chain::new(effects)
            .unwrap()
            .transform(&input, 480, None)
            .unwrap()
            .into_owned()
    };
    assert_eq!(
        play(vec![chord.clone(), up.clone()]),
        [note(0, 240, 60, 100), note(240, 240, 67, 100)]
    );
    assert_eq!(
        play(vec![up, chord]),
        [
            note(0, 240, 60, 100),
            note(0, 240, 67, 100),
            note(240, 240, 60, 100),
            note(240, 240, 67, 100)
        ]
    );
}

#[test]
fn every_stage_enforces_the_limit_even_if_later_effects_reduce_it() {
    let repeat = Effect::Ratchet {
        division: "1/64T".into(),
        count: 32,
        ramp: 0,
    };
    let chain = Chain::new(vec![repeat.clone()]).unwrap();
    let input = vec![note(0, 1280, 60, 100); 128];
    assert_eq!(chain.transform(&input, 1280, None).unwrap().len(), 4096);
    let mut extra = input.clone();
    extra.push(note(0, 1, 60, 100));
    let ordered = Chain::new(vec![repeat, arp(Mode::Down, 0)]).unwrap();
    assert!(
        ordered
            .transform(&extra, 1280, None)
            .unwrap_err()
            .contains("4096")
    );
    let up = Chain::new(vec![arp(Mode::Up, 0)]).unwrap();
    assert!(up.transform(&extra, 1280, None).is_err());
    assert!(up.transform(&vec![input[0]; 4097], 1280, None).is_err());
    let fast = Chain::new(vec![Effect::Arp {
        mode: Mode::Up,
        division: "1/64T".into(),
        gate: 100,
        swing: 0,
        octaves: 1,
        seed: 0,
    }])
    .unwrap();
    assert!(
        fast.transform(&[note(0, 245760, 60, 80)], 245760, None)
            .is_err()
    );
    for bad in [
        note(-1, 1, 0, 1),
        note(i64::MAX, 1, 0, 1),
        note(0, 0, 0, 1),
        note(1, i64::MAX, 0, 1),
        note(0, 1, 128, 1),
        note(0, 1, 0, 0),
        note(0, 1, 0, 128),
    ] {
        assert!(up.transform(&[bad], 3840, None).is_err());
    }
}

fn track(data: Value) -> Track {
    Track::new(TrackId::new(), "Keys", Rgb::new(4, 5, 6))
        .with_passthrough(Passthrough::from_json(data.to_string()))
}

#[test]
fn v1_round_trip_preserves_other_fields_and_absence_is_borrowed() {
    let original = track(json!({"other":{"keep":true}}));
    let empty = Chain::read(&original).unwrap().unwrap_or_default();
    let input = [note(30, 10, 62, 99), note(0, 20, 60, 100)];
    let Cow::Borrowed(unchanged) = empty.transform(&input, 40, None).unwrap() else {
        panic!("expected borrowed notes")
    };
    assert!(std::ptr::eq(unchanged, &input[..]));
    let wire = json!({"version":1,"effects":[
        {"type":"arp","mode":"up-down","division":"1/8T","gate":70,"swing":15,"octaves":2,"seed":9},
        {"type":"chord","intervals":[2,4]}, {"type":"scale"},
        {"type":"ratchet","division":"1/16","count":2,"ramp":12},
        {"type":"velocity","curve":"soft","min":1,"max":127,"random":3,"seed":1},
        {"type":"humanize","timing":12,"velocity":5,"seed":7}]});
    let chain = Chain::from_value(wire.clone()).unwrap();
    let saved = chain.apply(&original).unwrap();
    assert!(
        saved
            .passthrough()
            .as_json()
            .unwrap()
            .contains(r#""other":{"keep":true}"#)
    );
    assert_eq!(Chain::read(&saved).unwrap().unwrap().to_value(), wire);
    assert_eq!(
        Chain::read(&empty.apply(&saved).unwrap()).unwrap(),
        Some(empty)
    );
    assert_eq!(Chain::read(&original).unwrap(), None);
}

#[test]
fn wire_keeps_unrelated_bytes_and_rejects_duplicates() {
    let original = track(json!({})).with_passthrough(Passthrough::from_json(
        r#"{"other": 1.2300, "org.rizzdaw.midi-fx":{"version":1,"effects":[]}}"#.to_owned(),
    ));
    let chain = Chain::new(vec![Effect::Scale {}]).unwrap();
    let changed = chain.apply(&original).unwrap();
    assert!(
        changed
            .passthrough()
            .as_json()
            .unwrap()
            .starts_with(r#"{"other": 1.2300,"#)
    );
    assert_eq!(Chain::read(&changed).unwrap(), Some(chain.clone()));
    let unrelated = track(json!({"other":"a".repeat(MAX_BYTES+1)}));
    assert_eq!(Chain::read(&unrelated).unwrap(), None);
    for raw in [
        r#"{"org.rizzdaw.midi-fx":null,"org.rizzdaw.midi-fx":{"version":1,"effects":[]}}"#,
        r#"{"org.rizzdaw.midi-fx":{"version":2,"version":1,"effects":[]}}"#,
        r#"{"org.rizzdaw.midi-fx":{"version":1,"effects":[{"type":"scale","extra":1}]}}"#,
    ] {
        let bad = original
            .clone()
            .with_passthrough(Passthrough::from_json(raw.to_owned()));
        assert!(Chain::read(&bad).is_err());
        assert!(chain.apply(&bad).is_err());
    }
}

#[test]
fn hosted_edges_apply_repeat_before_sub_tick_trim_and_charge_even_hidden_notes() {
    use crate::instrument::Score;
    use rizz_core::{
        Clip, ClipId, ConstantTempoMap, Document, MediaId, ProjectId, ProjectMeta, Samples,
        TempoBpm, Ticks,
    };
    let doc = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Steps",
        "2026-12-15T00:00:00Z",
        "0.9.0",
    ));
    let fx = Chain::new(vec![Effect::Ratchet {
        division: "1/16".into(),
        count: 4,
        ramp: -30,
    }])
    .unwrap();
    let t = fx.apply(&track(json!({}))).unwrap();
    let motion = Resolved::read(&doc, &t).unwrap();
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let data = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
        "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic",
        "notes":[{"start":0,"duration":960,"key":60,"velocity":100}]
    }}});
    let c = Clip::new(ClipId::new(), MediaId::new(), Ticks(480), Ticks(960))
        .unwrap()
        .with_source_offset(Samples(6001))
        .unwrap()
        .with_passthrough(Passthrough::from_json(data.to_string()));
    let mut score = Score::default();
    let mut budget = 3;
    assert!(score.pattern(&c, &map, 6001, &mut budget, &motion).is_err());
    assert!(score.onsets().next().is_none());
    let mut budget = 4;
    assert!(score.pattern(&c, &map, 6001, &mut budget, &motion).unwrap());
    assert_eq!(budget, 0);
    score.finish();
    assert_eq!(
        score
            .onsets()
            .map(|(lane, n)| (lane, n.start, n.off, n.note_tick, n.velocity))
            .collect::<Vec<_>>(),
        vec![
            (0, 12000, 17999, 480, 90),
            (0, 17999, 23999, 720, 80),
            (0, 23999, 29999, 960, 70)
        ]
    );
}

#[test]
fn sampled_pool_and_wire_have_independent_limits() {
    let chain = Chain::new(vec![arp(Mode::Up, 0)]).unwrap();
    let mut notes = vec![note(0, 480, 60, 100); 128];
    assert!(chain.transform(&notes, 480, None).is_ok());
    notes.push(note(0, 1, 61, 100));
    assert!(chain.transform(&notes, 480, None).is_err());
    notes[128].start = 1;
    assert!(chain.transform(&notes, 480, None).is_ok());

    let short = chain.to_value().to_string();
    let padded = short.replacen(
        '{',
        &format!("{{{}", " ".repeat(MAX_BYTES - short.len())),
        1,
    );
    assert_eq!(decode(&padded).unwrap(), chain);
    assert!(decode(&padded.replacen('{', "{ ", 1)).is_err());
    let mut invalid = chain.to_value();
    invalid["effects"][0]["mode"] = json!({"up":null});
    assert!(Chain::from_value(invalid).is_err());
    let mut oversized = chain.to_value();
    oversized["effects"][0]["division"] = json!("1".repeat(MAX_BYTES));
    assert!(Chain::from_value(oversized).unwrap_err().contains("16 KiB"));
}

#[test]
fn reject_invalid_or_future_records_without_overwriting_them() {
    let eight = vec![Effect::Scale {}; 8];
    assert!(Chain::new(eight).is_ok());
    for bad in [
        json!(null),
        json!([1, []]),
        json!({"version":2,"effects":[]}),
        json!({"version":1,"effects":[],"extra":0}),
        json!({"version":1,"effects":vec![json!({"type":"scale"});9]}),
    ] {
        let protected = track(json!({(KEY):bad}));
        assert!(Chain::read(&protected).is_err());
        assert!(Chain::default().apply(&protected).is_err());
    }
    for bad in [
        json!({"type":"unknown"}),
        json!({"type":"scale","extra":true}),
        json!({"type":"chord","intervals":[3,3]}),
        json!({"type":"chord","intervals":[0]}),
        json!({"type":"chord","intervals":vec![1;13]}),
        json!({"type":"ratchet","division":"1/08","count":2,"ramp":0}),
        json!({"type":"ratchet","division":"1/4","count":33,"ramp":0}),
        json!({"type":"arp","mode":"random","division":"1/8","gate":0,"swing":0,"octaves":1}),
        json!({"type":"velocity","curve":"hard","min":90,"max":10,"random":0}),
        json!({"type":"humanize","timing":961,"velocity":0}),
        json!({"type":"humanize","timing":1,"velocity":0,"seed":-1}),
    ] {
        assert!(Chain::from_value(json!({"version":1,"effects":[bad]})).is_err());
    }
}
