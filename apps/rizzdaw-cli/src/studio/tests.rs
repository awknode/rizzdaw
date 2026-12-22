use super::*;
use rizz_core::document::Blake3Hex;
use rizz_core::{ClipId, MediaId, ProjectId, ProjectMeta, Ticks, TrackId};
use rizz_persist::{Extensions, NoCodec, decode_rizz, encode_rizz};

fn pattern() -> Value {
    json!({(KEY): {"version":1,"instrument":"synth","midi":{
        "version":1,"bars":1,"tone":"Prism","root":9,"step":120,"scale":"Dorian","notes":[]
    }}, "future":{"marker": [9007199254740993_u64, 0.12345678901234568]}})
}

#[test]
fn phrase_selection_respects_original_attacks_and_preserves_geometry_and_metadata() {
    let mut source = pattern();
    source[KEY]["midi"]["notes"] = json!([
        {"start":960,"duration":300,"key":60,"velocity":70},
        {"start":470,"duration":120,"key":62,"velocity":70},
        {"start":110,"duration":160,"key":60,"velocity":70},
        {"start":110,"duration":80,"key":40,"velocity":85},
        {"start":830,"duration":120,"key":65,"velocity":80}]);
    let doc = project(&source);
    let action = json!({"op":"note_edit","track":"Lead","clip":"Verse","edit":{
        "low_key":60,"from_tick":110,"to_tick":960,"velocity_ramp":[100,60],"quantize":true,
        "shift_ticks":960,"transpose":7,"duration_ticks":180,"copy":true}});
    let next = edit(&doc, &action).unwrap();
    let mut expected = source.clone();
    expected[KEY]["midi"]["notes"]
        .as_array_mut()
        .unwrap()
        .extend([
            json!({"start":1440,"duration":180,"key":69,"velocity":80}),
            json!({"start":1080,"duration":180,"key":67,"velocity":100}),
            json!({"start":1800,"duration":180,"key":72,"velocity":60}),
        ]);
    assert_eq!(extra(&doc), source);
    assert_eq!(extra(&next), expected);
    assert_eq!(doc.media(), next.media());
    assert_eq!(
        doc.tracks()[0].clips()[0].id(),
        next.tracks()[0].clips()[0].id()
    );
    assert!(edit(&next, &action).unwrap_err().contains("collision"));
    let mut bad = action;
    for (key, value) in [
        ("velocity_delta", json!(1)),
        ("duration_ticks", json!(4000)),
        ("shift_ticks", json!(-481)),
        ("transpose", json!(63)),
        ("low_key", json!(99)),
        ("copy", Value::Null),
        ("extra", json!(1)),
    ] {
        let old = bad["edit"].clone();
        bad["edit"][key] = value;
        assert!(edit(&doc, &bad).is_err(), "{bad}");
        bad["edit"] = old;
    }
    assert_eq!(extra(&doc), source);
}

#[test]
fn phrase_reflections_mirror_full_spans_and_restore_the_exact_document() {
    let mut source = pattern();
    source[KEY]["midi"]["tone"] = json!({"preset":"Nova","patch":{"cutoff":58}});
    source[KEY]["midi"]["notes"] = json!([
        {"start":880,"duration":120,"key":67,"velocity":51},
        {"start":1000,"duration":30,"key":61,"velocity":67},
        {"start":100,"duration":200,"key":60,"velocity":80},
        {"start":90,"duration":130,"key":62,"velocity":72},
        {"start":700,"duration":400,"key":40,"velocity":99},
        {"start":325,"duration":75,"key":64,"velocity":101}]);
    let doc = project(&source);
    let action = json!({"op":"note_edit","track":"Lead","edit":{
        "from_tick":100,"to_tick":1000,"low_key":60,"high_key":68,
        "invert_key":64,"retrograde":true}});
    let reflected = edit(&doc, &action).unwrap();
    let mut expected = source.clone();
    let notes = &mut expected[KEY]["midi"]["notes"];
    notes[0]["start"] = json!(100);
    notes[0]["key"] = json!(61);
    notes[2]["start"] = json!(800);
    notes[2]["key"] = json!(68);
    notes[5]["start"] = json!(700);
    assert_eq!(extra(&reflected), expected);
    assert_eq!(edit(&reflected, &action).unwrap(), doc);
}

#[test]
fn phrase_copy_reflects_before_snap_shift_resize_and_transpose() {
    let mut source = pattern();
    source[KEY]["midi"]["notes"] = json!([
        {"start":510,"duration":130,"key":65,"velocity":70},
        {"start":110,"duration":70,"key":60,"velocity":90}]);
    let doc = project(&source);
    let action = json!({"op":"note_edit","track":"Lead","edit":{
        "from_tick":100,"to_tick":1000,"invert_key":64,"retrograde":true,
        "quantize":true,"shift_ticks":1001,"duration_ticks":240,
        "transpose":2,"velocity_ramp":[40,110],"copy":true}});
    let next = edit(&doc, &action).unwrap();
    // Mirrored attacks 460 and 920 snap to 480 and 960. The later original
    // attack still receives the final ramp velocity, even after reversal.
    let mut expected = source.clone();
    expected[KEY]["midi"]["notes"]
        .as_array_mut()
        .unwrap()
        .extend([
            json!({"start":1481,"duration":240,"key":65,"velocity":110}),
            json!({"start":1961,"duration":240,"key":70,"velocity":40}),
        ]);
    assert_eq!(extra(&next), expected);
    assert_eq!(extra(&doc), source);
}

#[test]
fn phrase_reflections_reject_bad_types_bounds_and_new_unisons_atomically() {
    let mut source = pattern();
    source[KEY]["midi"]["notes"] = json!([
        {"start":0,"duration":240,"key":60,"velocity":70},
        {"start":120,"duration":120,"key":60,"velocity":80},
        {"start":0,"duration":120,"key":68,"velocity":90}]);
    let doc = project(&source);
    let reject = |mut fields: Value| {
        fields["from_tick"] = json!(0);
        fields["to_tick"] = json!(480);
        edit(
            &doc,
            &json!({"op":"note_edit","track":"Lead","edit":fields}),
        )
        .unwrap_err()
    };
    // Equal releases become equal attacks. A filtered inversion can also
    // hit an unselected pitch; a copy can land on its own original.
    for fields in [
        json!({"retrograde":true}),
        json!({"high_key":60,"invert_key":64}),
        json!({"low_key":68,"invert_key":68,"copy":true}),
    ] {
        assert!(reject(fields).contains("collision"));
    }
    for fields in [
        json!({"invert_key":-1}),
        json!({"invert_key":128}),
        json!({"invert_key":"64"}),
        json!({"invert_key":60.5}),
        json!({"invert_key":null}),
        json!({"retrograde":1}),
        json!({"retrograde":"true"}),
        json!({"retrograde":null}),
        json!({"invert_key":0,"transpose":80}),
        json!({"invert_key":127,"transpose":-80}),
    ] {
        reject(fields);
    }
    let crossing = json!({"op":"note_edit","track":"Lead","edit":{
        "from_tick":120,"to_tick":239,"retrograde":true,"duration_ticks":1,"shift_ticks":100}});
    assert!(
        edit(&doc, &crossing)
            .unwrap_err()
            .contains("ends after to_tick")
    );
    assert_eq!(extra(&doc), source);
}

#[test]
fn phrase_swung_strength_moves_chords_together_on_absolute_grid_with_forward_ties() {
    let mut source = pattern();
    source[KEY]["midi"]["notes"] = json!([
        {"start":389,"duration":55,"key":67,"velocity":90},
        {"start":241,"duration":90,"key":60,"velocity":85},
        {"start":390,"duration":45,"key":69,"velocity":95},
        {"start":241,"duration":60,"key":64,"velocity":70},
        {"start":720,"duration":80,"key":62,"velocity":80},
        {"start":721,"duration":80,"key":70,"velocity":75}]);
    let doc = project(&source);
    let action = json!({"op":"note_edit","track":"Lead","edit":{
        "from_tick":200,"to_tick":721,"quantize":{"grid_ticks":240,"swing":25,"strength":50}}});
    let next = edit(&doc, &action).unwrap();
    // Targets 300, 480, 780. At 390 the later target wins; 344.5 rounds to 345.
    let mut expected = source.clone();
    for (i, start) in [345, 271, 435, 271, 750].into_iter().enumerate() {
        expected[KEY]["midi"]["notes"][i]["start"] = json!(start);
    }
    assert_eq!(extra(&next), expected);
    assert_eq!(edit(&doc, &action).unwrap(), next);
    assert_eq!(extra(&doc), source);
}

#[test]
fn phrase_swing_is_stable_at_full_strength_and_runs_between_scaling_and_shift() {
    let mut source = pattern();
    source[KEY]["midi"]["notes"] = json!([{"start":119,"duration":90,"key":60,"velocity":85}]);
    let doc = project(&source);
    let mut action = json!({"op":"note_edit","track":"Lead","edit":{
        "from_tick":0,"to_tick":480,"quantize":true}});
    let straight = edit(&doc, &action).unwrap();
    action["edit"]["quantize"] = json!({"strength":100});
    assert_eq!(edit(&doc, &action).unwrap(), straight);
    action["edit"]["quantize"] = json!({"swing":60});
    let swung = edit(&doc, &action).unwrap();
    assert_eq!(extra(&swung)[KEY]["midi"]["notes"][0]["start"], 192);
    assert!(
        edit(&swung, &action)
            .unwrap_err()
            .contains("would not change")
    );
    action["edit"]["rhythm_ratio"] = json!([2, 1]);
    action["edit"]["shift_ticks"] = json!(31);
    // 119 doubles to 238, snaps to the even point 240, then shifts.
    assert_eq!(
        extra(&edit(&doc, &action).unwrap())[KEY]["midi"]["notes"][0]["start"],
        271
    );
}

#[test]
fn phrase_grid_catalog_offers_boolean_and_playable_tick_divisions() {
    let op = catalog()
        .into_iter()
        .find(|op| op["op"] == "note_edit")
        .unwrap();
    let forms = &op["fields"]["edit"]["properties"]["quantize"]["oneOf"];
    assert_eq!(forms[0]["type"], "boolean");
    assert_eq!(forms[1]["additionalProperties"], false);
    let fields = &forms[1]["properties"];
    assert_eq!(fields["swing"]["maximum"], 60);
    assert_eq!(fields["strength"]["default"], 100);
    let grids = fields["grid_ticks"]["enum"].as_array().unwrap();
    assert_eq!(grids.len(), 6);
    for grid in grids {
        let mut source = pattern();
        let midi = &mut source[KEY]["midi"];
        midi["notes"] = json!([{"start":105,"duration":80,"key":60,"velocity":85}]);
        phrase::apply(
            midi,
            &json!({"from_tick":0,"to_tick":120,"quantize":{"grid_ticks":grid}}),
        )
        .unwrap();
        let target = match grid.as_u64().unwrap() {
            120 => 120,
            160 => 160,
            240 | 320 | 480 | 960 => 0,
            _ => panic!("unexpected grid {grid}"),
        };
        assert_eq!(midi["notes"][0]["start"], target);
    }
}

#[test]
fn phrase_grid_rejects_invalid_options_collisions_and_past_end_gates_atomically() {
    let mut source = pattern();
    source[KEY]["midi"]["notes"] = json!([
        {"start":240,"duration":80,"key":60,"velocity":85},
        {"start":300,"duration":50,"key":60,"velocity":70},
        {"start":3600,"duration":230,"key":64,"velocity":95}]);
    let reject = |fields: Value| {
        let mut draft = source[KEY]["midi"].clone();
        let err = phrase::apply(&mut draft, &fields).unwrap_err();
        assert_eq!(draft, source[KEY]["midi"], "{fields}");
        err
    };
    let q = json!({"grid_ticks":240,"swing":25});
    assert!(reject(json!({"from_tick":0,"to_tick":300,"quantize":q})).contains("collision"));
    assert!(reject(json!({"from_tick":0,"to_tick":3840,"quantize":q})).contains("bounds"));
    for bad in [
        json!({}),
        json!([240, 25, 50]),
        json!({"grid_ticks":0}),
        json!({"grid_ticks":200}),
        json!({"grid_ticks":null}),
        json!({"strength":0}),
        json!({"strength":101}),
        json!({"swing":-1}),
        json!({"swing":61}),
        json!({"swing":12.5}),
        json!({"strength":50,"unknown":true}),
    ] {
        reject(json!({"from_tick":0,"to_tick":300,"quantize":bad,"transpose":1}));
    }
}

#[test]
fn phrase_chord_inversions_rank_each_attack_without_permuting_the_score() {
    let mut source = pattern();
    source[KEY]["midi"]["tone"] = json!({"preset":"Nova","patch":{"cutoff":58}});
    source[KEY]["midi"]["notes"] = json!([
        {"start":360,"duration":100,"key":65,"velocity":70},
        {"start":120,"duration":90,"key":67,"velocity":80},
        {"start":360,"duration":70,"key":69,"velocity":75},
        {"start":120,"duration":80,"key":60,"velocity":95},
        {"start":480,"duration":90,"key":60,"velocity":77},
        {"start":120,"duration":60,"key":64,"velocity":85},
        {"start":360,"duration":120,"key":62,"velocity":90}]);
    let doc = project(&source);
    let mut action = json!({"op":"note_edit","track":"Lead","edit":{
        "from_tick":120,"to_tick":480,"chord_inversion":2}});
    let raised = edit(&doc, &action).unwrap();
    let mut expected = source.clone();
    for (i, key) in [(0_usize, 77), (3, 72), (5, 76), (6, 74)] {
        expected[KEY]["midi"]["notes"][i]["key"] = json!(key);
    }
    assert_eq!(extra(&raised), expected);
    action["edit"]["chord_inversion"] = json!(-2);
    assert_eq!(edit(&raised, &action).unwrap(), doc);

    // Lower G to 55 before reflecting about 64; copies stay in source order.
    action["edit"] = json!({"from_tick":120,"to_tick":360,"chord_inversion":-1,
        "invert_key":64,"shift_ticks":960,"copy":true});
    let copied = edit(&doc, &action).unwrap();
    source[KEY]["midi"]["notes"]
        .as_array_mut()
        .unwrap()
        .extend([
            json!({"start":1080,"duration":90,"key":73,"velocity":80}),
            json!({"start":1080,"duration":80,"key":68,"velocity":95}),
            json!({"start":1080,"duration":60,"key":64,"velocity":85}),
        ]);
    assert_eq!(extra(&copied), source);
}

#[test]
fn phrase_chord_inversion_rejects_ambiguous_partial_or_unsafe_groups_atomically() {
    let reject = |keys: &[u8], mut fields: Value| {
        let mut source = pattern();
        let notes = source[KEY]["midi"]["notes"].as_array_mut().unwrap();
        for (tick, chord) in [(0, &[60, 64, 67][..]), (120, keys)] {
            for key in chord {
                notes.push(json!({"start":tick,"duration":90,"key":key,"velocity":80}));
            }
        }
        fields["from_tick"] = json!(0);
        fields["to_tick"] = json!(240);
        let mut draft = source[KEY]["midi"].clone();
        let err = phrase::apply(&mut draft, &fields).unwrap_err();
        assert_eq!(draft, source[KEY]["midi"], "{fields}");
        err
    };
    for keys in [&[60][..], &[60, 60, 64], &[60, 72], &[60, 76]] {
        assert!(reject(keys, json!({"chord_inversion":1})).contains("tick 120"));
    }
    assert!(reject(&[62, 65], json!({"chord_inversion":2})).contains("tick 120"));
    assert!(reject(&[62, 65], json!({"chord_inversion":1,"high_key":65})).contains("splits"));
    assert!(reject(&[62, 65], json!({"chord_inversion":1,"copy":true})).contains("collision"));
    for (keys, turns) in [([116, 127], 1), ([0, 11], -1)] {
        assert!(
            reject(
                &keys,
                json!({"chord_inversion":turns,"transpose":-12*turns})
            )
            .contains("MIDI")
        );
    }
    for bad in [
        json!(0),
        json!(-12),
        json!(12),
        json!(1.5),
        json!("1"),
        Value::Null,
    ] {
        reject(&[62, 65], json!({"chord_inversion":bad,"transpose":1}));
    }
}

#[test]
fn phrase_diatonic_copy_adds_thirds_in_the_stored_mode_and_reverses_in_place() {
    let mut source = pattern();
    source[KEY]["midi"]["tone"] = json!({"preset":"Nova","patch":{"cutoff":58}});
    source[KEY]["midi"]["notes"] = json!([
        {"start":360,"duration":100,"key":67,"velocity":70},
        {"start":120,"duration":80,"key":69,"velocity":85},
        {"start":480,"duration":90,"key":65,"velocity":95},
        {"start":240,"duration":60,"key":62,"velocity":75}]);
    let doc = project(&source);
    let mut action = json!({"op":"note_edit","track":"Lead","edit":{
        "from_tick":120,"to_tick":480,"diatonic":{"steps":2},"copy":true}});
    let harmony = edit(&doc, &action).unwrap();
    // A Dorian: G -> B crosses the tonic, A -> C, D -> F# (not F).
    // The off-scale F at the exclusive end is not selected.
    let mut expected = source.clone();
    expected[KEY]["midi"]["notes"]
        .as_array_mut()
        .unwrap()
        .extend([
            json!({"start":360,"duration":100,"key":71,"velocity":70}),
            json!({"start":120,"duration":80,"key":72,"velocity":85}),
            json!({"start":240,"duration":60,"key":66,"velocity":75}),
        ]);
    assert_eq!(extra(&harmony), expected);
    assert_eq!(extra(&doc), source);
    action["edit"]["copy"] = json!(false);
    let raised = edit(&doc, &action).unwrap();
    action["edit"]["diatonic"]["steps"] = json!(-2);
    assert_eq!(edit(&raised, &action).unwrap(), doc);
}

#[test]
fn phrase_explicit_mode_acts_between_inversion_and_transpose_without_rekeying() {
    let mut source = pattern();
    source[KEY]["midi"]["notes"] = json!([
        {"start":0,"duration":80,"key":63,"velocity":90},
        {"start":240,"duration":90,"key":67,"velocity":95}]);
    let action = json!({"op":"note_edit","track":"Lead","edit":{
        "from_tick":0,"to_tick":480,"high_key":67,"invert_key":68,
        "diatonic":{"root":2,"scale":"harmonic-minor","steps":1},"transpose":1}});
    let next = edit(&project(&source), &action).unwrap();
    // Original Eb is outside D harmonic minor. Its reflection C# is valid:
    // C# -> D -> Eb. The second reflection A moves to Bb, then B.
    source[KEY]["midi"]["notes"][0]["key"] = json!(75);
    source[KEY]["midi"]["notes"][1]["key"] = json!(71);
    assert_eq!(extra(&next), source);
}

#[test]
fn phrase_diatonic_rejects_accidentals_range_errors_and_copy_collisions_atomically() {
    let mut source = pattern();
    source[KEY]["midi"]["notes"] = json!([
        {"start":120,"duration":80,"key":62,"velocity":80},
        {"start":240,"duration":80,"key":65,"velocity":80},
        {"start":120,"duration":80,"key":66,"velocity":80},
        {"start":300,"duration":80,"key":0,"velocity":80},
        {"start":400,"duration":80,"key":127,"velocity":80}]);
    let reject = |mut fields: Value| {
        fields["from_tick"] = json!(0);
        fields["to_tick"] = json!(480);
        let mut draft = source[KEY]["midi"].clone();
        let err = phrase::apply(&mut draft, &fields).unwrap_err();
        assert_eq!(draft, source[KEY]["midi"], "{fields}");
        err
    };
    let err = reject(json!({"diatonic":{"steps":2},"copy":true}));
    assert!(err.contains("notes[1]") && err.contains("key 65 is outside the scale"));
    let err = reject(json!({"low_key":62,"high_key":62,"diatonic":{"steps":2},"copy":true}));
    assert!(err.contains("collision"));
    // A later transpose cannot rescue an out-of-bounds scale step.
    for fields in [
        json!({"high_key":0,"diatonic":{"steps":-1},"transpose":12}),
        json!({"low_key":127,"diatonic":{"steps":1},"transpose":-12}),
    ] {
        assert!(reject(fields).contains("diatonic: result outside MIDI"));
    }
    for bad in [
        json!([1, 0, "major"]),
        json!({"root":0,"scale":"major"}),
        json!({"steps":0}),
        json!({"steps":-128}),
        json!({"steps":1.5}),
        json!({"steps":1,"root":0}),
        json!({"steps":1,"scale":"major"}),
        json!({"steps":1,"root":12,"scale":"major"}),
        json!({"steps":1,"root":0,"scale":"Major"}),
        json!({"steps":1,"root":0,"scale":{"major":null}}),
        json!({"steps":1,"root":null,"scale":null}),
        json!({"steps":1,"snap":true}),
    ] {
        reject(json!({"low_key":62,"high_key":62,"transpose":1,"diatonic":bad}));
    }
}

#[test]
fn phrase_diatonic_catalog_lists_the_engine_modes_and_requires_a_paired_override() {
    let entry = catalog()
        .into_iter()
        .find(|op| op["op"] == "note_edit")
        .unwrap();
    let spec = &entry["fields"]["edit"]["properties"]["diatonic"];
    assert_eq!(spec["required"], json!(["steps"]));
    assert_eq!(spec["additionalProperties"], false);
    assert_eq!(
        spec["dependentRequired"],
        json!({"root":["scale"],"scale":["root"]})
    );
    assert_eq!(spec["properties"]["root"]["maximum"], 11);
    assert_eq!(
        spec["properties"]["scale"]["enum"],
        json!(rizz_engine::music::scale::Scale::ALL)
    );
}

#[test]
fn phrase_exact_ratios_round_trip_sparse_unsorted_scores_about_the_selection_start() {
    let mut source = pattern();
    source[KEY]["midi"]["tone"] = json!({"preset":"Nova","patch":{"cutoff":58}});
    source[KEY]["midi"]["notes"] = json!([
        {"start":420,"duration":120,"key":64,"velocity":70},
        {"start":700,"duration":60,"key":62,"velocity":80},
        {"start":140,"duration":80,"key":60,"velocity":90},
        {"start":210,"duration":90,"key":40,"velocity":80},
        {"start":90,"duration":30,"key":61,"velocity":75}]);
    let doc = project(&source);
    let mut action = json!({"op":"note_edit","track":"Lead","edit":{
        "from_tick":100,"to_tick":500,"low_key":60,"rhythm_ratio":[3,2]}});
    let stretched = edit(&doc, &action).unwrap();
    // Row 0 originally releases beyond the selection and stretches past
    // it entirely. Only original attacks determine membership.
    let mut expected = source.clone();
    let notes = &mut expected[KEY]["midi"]["notes"];
    notes[0]["start"] = json!(580);
    notes[0]["duration"] = json!(180);
    notes[2]["start"] = json!(160);
    notes[2]["duration"] = json!(120);
    assert_eq!(extra(&stretched), expected);
    action["edit"]["to_tick"] = json!(700);
    action["edit"]["rhythm_ratio"] = json!([2, 3]);
    assert_eq!(edit(&stretched, &action).unwrap(), doc);

    action["edit"] = json!({"from_tick":100,"to_tick":500,"low_key":60,"length_ratio":[3,4]});
    let shorter = edit(&doc, &action).unwrap();
    let mut expected = source.clone();
    expected[KEY]["midi"]["notes"][0]["duration"] = json!(90);
    expected[KEY]["midi"]["notes"][2]["duration"] = json!(60);
    assert_eq!(extra(&shorter), expected);
    action["edit"]["length_ratio"] = json!([4, 3]);
    assert_eq!(edit(&shorter, &action).unwrap(), doc);
    assert_eq!(extra(&doc), source);
}

#[test]
fn phrase_diminution_rounds_shared_boundaries_once_with_ties_forward() {
    let mut source = pattern();
    source[KEY]["midi"]["notes"] = json!([
        {"start":101,"duration":3,"key":60,"velocity":80},
        {"start":104,"duration":5,"key":60,"velocity":90}]);
    let action = json!({"op":"note_edit","track":"Lead","edit":{
        "from_tick":100,"to_tick":110,"rhythm_ratio":[1,2]}});
    let next = edit(&project(&source), &action).unwrap();
    // Rounding the first duration separately would yield two ticks and an overlap.
    assert_eq!(
        extra(&next)[KEY]["midi"]["notes"],
        json!([
            {"start":101,"duration":1,"key":60,"velocity":80},
            {"start":102,"duration":3,"key":60,"velocity":90}])
    );
}

#[test]
fn phrase_copy_scales_mirrored_spans_before_snap_and_resizes_the_scaled_duration() {
    let mut source = pattern();
    source[KEY]["midi"]["notes"] = json!([
        {"start":510,"duration":130,"key":65,"velocity":70},
        {"start":110,"duration":70,"key":60,"velocity":90}]);
    let action = json!({"op":"note_edit","track":"Lead","edit":{
        "from_tick":100,"to_tick":1000,"retrograde":true,"rhythm_ratio":[3,2],
        "quantize":true,"shift_ticks":1000,"length_ratio":[1,2],"copy":true}});
    let next = edit(&project(&source), &action).unwrap();
    source[KEY]["midi"]["notes"]
        .as_array_mut()
        .unwrap()
        .extend([
            json!({"start":1600,"duration":98,"key":65,"velocity":70}),
            json!({"start":2320,"duration":53,"key":60,"velocity":90}),
        ]);
    assert_eq!(extra(&next), source);
}

#[test]
fn phrase_humanize_replays_after_grid_and_ramp_by_source_index_and_axis() {
    let mut source = pattern();
    source[KEY]["midi"]["notes"] = json!([
        {"start":350,"duration":70,"key":65,"velocity":80},
        {"start":120,"duration":60,"key":40,"velocity":90},
        {"start":235,"duration":55,"key":60,"velocity":70}]);
    let doc = project(&source);
    let mut action = json!({"op":"note_edit","track":"Lead","edit":{
        "from_tick":0,"to_tick":480,"low_key":60,"quantize":true,"velocity_ramp":[60,90],
        "humanize":{"seed":42,"timing_ticks":12,"velocity":7}}});
    let next = edit(&doc, &action).unwrap();
    let mut expected = source.clone();
    let notes = &mut expected[KEY]["midi"]["notes"];
    notes[0]["start"] = json!(369);
    notes[0]["velocity"] = json!(92);
    notes[2]["start"] = json!(230);
    notes[2]["velocity"] = json!(65);
    assert_eq!(extra(&next), expected);
    assert_eq!(edit(&doc, &action).unwrap(), next);
    action["edit"]["humanize"]["seed"] = json!(43);
    assert_ne!(edit(&doc, &action).unwrap(), next);

    // Selecting only row 2 or disabling one axis doesn't reroll the other.
    action["edit"] =
        json!({"from_tick":200,"to_tick":300,"humanize":{"seed":42,"timing_ticks":12}});
    let mut expected = source.clone();
    expected[KEY]["midi"]["notes"][2]["start"] = json!(225);
    assert_eq!(extra(&edit(&doc, &action).unwrap()), expected);
    action["edit"]["humanize"] = json!({"seed":42,"velocity":7});
    let mut expected = source.clone();
    expected[KEY]["midi"]["notes"][2]["velocity"] = json!(75);
    assert_eq!(extra(&edit(&doc, &action).unwrap()), expected);
    assert_eq!(extra(&doc), source);
}

#[test]
fn phrase_ratio_and_humanize_failures_leave_the_midi_snapshot_untouched() {
    let mut source = pattern();
    source[KEY]["midi"]["notes"] = json!([
        {"start":120,"duration":80,"key":60,"velocity":127},
        {"start":121,"duration":1,"key":60,"velocity":70},
        {"start":129,"duration":240,"key":60,"velocity":80},
        {"start":240,"duration":100,"key":60,"velocity":70}]);
    let reject = |mut fields: Value| {
        fields["from_tick"] = json!(0);
        fields["to_tick"] = json!(129);
        let mut draft = source[KEY]["midi"].clone();
        let err = phrase::apply(&mut draft, &fields).unwrap_err();
        assert_eq!(draft, source[KEY]["midi"], "{fields}");
        err
    };
    for fields in [
        json!({"rhythm_ratio":[1,3]}), // distinct attacks round to tick 40
        json!({"rhythm_ratio":[2,1]}), // unselected tick 240
        json!({"humanize":{"seed":42,"timing_ticks":12}}), // unselected tick 129
    ] {
        assert!(reject(fields).contains("collision"));
    }
    for fields in [
        json!({"rhythm_ratio":[1,2],"duration_ticks":100}), // row 1 collapses
        json!({"length_ratio":[1,3]}),
        json!({"rhythm_ratio":[16,1],"shift_ticks":641}),
        json!({"length_ratio":[16,1],"shift_ticks":2441}),
        json!({"humanize":{"seed":42,"velocity":7}}),
        json!({"humanize":{"seed":42,"timing_ticks":12},"shift_ticks":-120}),
    ] {
        assert!(reject(fields).contains("bounds"));
    }
    // A valid transpose would change the score if malformed fields were ignored.
    for mut fields in [
        json!({"rhythm_ratio":[0,1]}),
        json!({"length_ratio":[1,0]}),
        json!({"length_ratio":[17,1]}),
        json!({"rhythm_ratio":[1,17]}),
        json!({"rhythm_ratio":[1,1.5]}),
        json!({"length_ratio":[1]}),
        json!({"length_ratio":[1,2,3]}),
        json!({"rhythm_ratio":null}),
        json!({"length_ratio":[2,1],"duration_ticks":50}),
        json!({"humanize":[42,12,7]}),
        json!({"humanize":{"velocity":2}}),
        json!({"humanize":{"seed":4294967296_u64,"velocity":2}}),
        json!({"humanize":{"seed":0,"timing_ticks":0,"velocity":0}}),
        json!({"humanize":{"seed":0,"timing_ticks":121}}),
        json!({"humanize":{"seed":0,"velocity":33}}),
        json!({"humanize":{"seed":0,"velocity":3,"unused":true}}),
    ] {
        fields["transpose"] = json!(1);
        reject(fields);
    }
}

#[test]
fn phrase_catalog_exposes_bounded_pairs_and_seeded_humanization() {
    let entry = catalog()
        .into_iter()
        .find(|op| op["op"] == "note_edit")
        .unwrap();
    let fields = &entry["fields"]["edit"]["properties"];
    for key in ["rhythm_ratio", "length_ratio"] {
        assert_eq!(fields[key]["type"], "array");
        assert_eq!(fields[key]["minItems"], 2);
        assert_eq!(fields[key]["maxItems"], 2);
        assert_eq!(
            fields[key]["items"],
            json!({"type":"integer","minimum":1,"maximum":16})
        );
    }
    let humanize = &fields["humanize"];
    assert_eq!(humanize["type"], "object");
    assert_eq!(humanize["required"], json!(["seed"]));
    assert_eq!(humanize["additionalProperties"], false);
    assert_eq!(humanize["properties"]["seed"]["maximum"], u32::MAX);
    assert_eq!(humanize["properties"]["timing_ticks"]["maximum"], 120);
    assert_eq!(humanize["properties"]["velocity"]["maximum"], 32);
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
