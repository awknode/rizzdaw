//! Isolated wire experiment. Hook outcomes are supplied by each case, not a catalog.
mod k4;
#[path = "k4/project_v1.rs"]
mod project_v1;

use k4::{Status, Tone, inner, outer};
use rizz_score_wire::Invalid;

static SLIDE: &str = include_str!("../../../docs/schema/pattern-v2-slide.json");
const NOTE: &str = r#"{"start":0,"duration":16,"key":0,"velocity":127}"#;

fn midi(notes: &str, tone: &str) -> String {
    format!(
        r#"{{"version":2,"bars":1,"step":240,"root":0,"scale":"Minor","tone":{tone},"notes":[{notes}]}}"#
    )
}

fn wrap(midi: &str) -> String {
    format!(r#"{{"version":2,"instrument":"synth","midi":{midi}}}"#)
}

fn decision(notes: &str) -> Result<bool, Invalid> {
    let text = midi(notes, r#""Hollow""#);
    match inner(text.as_bytes(), |_| Ok(Tone::Validated))? {
        Status::Checked { downgrade, .. } => Ok(downgrade),
        Status::Opaque(_) => panic!("opaque editor import"),
    }
}

fn with(extra: &str) -> String {
    format!("{},{extra}}}", NOTE.strip_suffix('}').unwrap())
}

#[test]
fn explicit_entry_points_borrow_the_original_recipe() {
    let Status::Checked {
        token,
        midi,
        tone,
        downgrade,
    } = outer(SLIDE.as_bytes(), |span| {
        assert_eq!(span, r#""Hollow""#);
        Ok(Tone::Validated)
    })
    .unwrap()
    else {
        panic!("fixture lost")
    };
    assert!(std::ptr::eq(token, SLIDE.trim()));
    assert!(std::ptr::eq(
        midi,
        rizz_score_wire::field(token, "midi").unwrap().unwrap()
    ));
    assert!(!downgrade);
    assert_eq!(
        inner(midi.as_bytes(), |_| Ok(Tone::Validated)),
        Ok(Status::Checked {
            token: midi,
            midi,
            tone,
            downgrade: false
        })
    );
    assert_eq!(inner(token.as_bytes(), |_| unreachable!()), Err(Invalid));
    assert_eq!(outer(midi.as_bytes(), |_| unreachable!()), Err(Invalid));
}

#[test]
fn only_validated_expression_free_midi_can_downgrade() {
    for patch in ["{}", r#"{ "cutoff" : 0 }"#] {
        let tone = format!(r#"{{"preset":"X", "patch":{patch}}}"#);
        let body = midi("", &tone);
        let text = wrap(&body);
        let result = outer(text.as_bytes(), |span| {
            assert_eq!(span, tone);
            Ok(Tone::Validated)
        });
        assert_eq!(
            result,
            Ok(Status::Checked {
                token: &text,
                midi: &body,
                tone: &tone,
                downgrade: true
            })
        );
        assert_eq!(outer(text.as_bytes(), |_| Err(Invalid)), Err(Invalid));
        assert_eq!(
            outer(text.as_bytes(), |_| Ok(Tone::Unknown)),
            Ok(Status::Opaque(&text))
        );
        assert_eq!(inner(body.as_bytes(), |_| Ok(Tone::Unknown)), Err(Invalid));
    }
    assert_eq!(decision(NOTE), Ok(true));
    for zero in [
        r#""pitch":[{"tick":16,"cents":0}]"#,
        r#""pressure":[{"tick":0,"value":0}]"#,
    ] {
        assert_eq!(decision(&with(zero)), Ok(false));
    }
}

#[test]
fn v1_projection_changes_only_the_two_version_spans() {
    use project_v1::unexpressed;
    let shape = |v| {
        format!(
            r#"{{ "midi":{{"tone":{{"preset":"N\u006fva","patch":{{"cutoff":2}}}},
            "bars":2,"step":240,"root":2,"scale":"Minor","notes":[{NOTE}],
            "v\u0065rsion" : {v}}}, "instrument":"synth", "version":{v} }}"#
        )
    };
    let input = shape(2);
    assert_eq!(
        unexpressed(input.as_bytes(), |_| Ok(Tone::Validated)),
        Ok(Some(shape(1)))
    );
    assert_eq!(
        unexpressed(input.as_bytes(), |_| Ok(Tone::Unknown)),
        Ok(None)
    );
    assert_eq!(
        unexpressed(input.as_bytes(), |_| Err(Invalid)),
        Err(Invalid)
    );
    assert_eq!(
        unexpressed(SLIDE.as_bytes(), |_| Ok(Tone::Validated)),
        Ok(None)
    );
    assert_eq!(
        unexpressed(shape(3).as_bytes(), |_| unreachable!()),
        Ok(None)
    );
    for extra in [
        r#""pressure":[{"tick":0,"value":0}]"#,
        r#""pitch":[{"tick":2,"cents":0}]"#,
    ] {
        let expressed = input.replace(NOTE, &with(extra));
        assert_eq!(
            unexpressed(expressed.as_bytes(), |_| Ok(Tone::Validated)),
            Ok(None)
        );
    }
}

#[test]
fn future_versions_are_not_v2_numbers_or_editable_bodies() {
    for version in [3, 1_000_000, u32::MAX] {
        let text = format!(r#"{{"other" : [1e999, -0, "\u0061"], "version":{version}}}"#);
        let result = outer(text.as_bytes(), |_| unreachable!()).unwrap();
        let Status::Opaque(raw) = result else {
            panic!("future record became live")
        };
        assert!(std::ptr::eq(raw, text.as_str()));
        assert_eq!(inner(text.as_bytes(), |_| unreachable!()), Err(Invalid));
    }
    for bad in [
        "-0",
        "0",
        "-3",
        "3e0",
        "3.0",
        "03",
        "4294967296",
        "true",
        "null",
        r#""3""#,
    ] {
        let text = format!(r#"{{"version":{bad}}}"#);
        assert_eq!(
            outer(text.as_bytes(), |_| unreachable!()),
            Err(Invalid),
            "{bad}"
        );
    }
}

#[test]
fn reject_decoded_collisions_before_dispatch_or_tone_lookup() {
    let body = midi(NOTE, r#""X""#);
    for bad in [
        r#"{"version":2,"v\u0065rsion":3}"#.to_owned(),
        r#"{"version":3,"more":[{"x":1,"\u0078":2}]}"#.to_owned(),
        r#"{"version":3,"bad":"\ud800"}"#.to_owned(),
        r#"{"version":3}{}"#.to_owned(),
        r#"{"version":3,"bad":[0,]}"#.to_owned(),
        wrap(&body).replace(r#""midi":"#, r#""midi":{},"m\u0069di":"#),
        wrap(&body.replace(r#""root":0"#, r#""root":0,"roo\u0074":0"#)),
        wrap(&body.replace(r#""key":0"#, r#""key":0,"k\u0065y":1"#)),
        wrap(&midi(
            &with(r#""pressure":[{"tick":0,"value":1,"v\u0061lue":2}]"#),
            r#""X""#,
        )),
        wrap(&midi(
            "",
            r#"{"preset":"X","patch":{"sub":1,"\u0073ub":2}}"#,
        )),
    ] {
        assert_eq!(
            outer(bad.as_bytes(), |_| unreachable!()),
            Err(Invalid),
            "{bad}"
        );
    }
    assert_eq!(
        outer(b"{\"version\":3,\"x\":\"\xff\"}", |_| unreachable!()),
        Err(Invalid)
    );
    let escaped = wrap(&body).replace("version", r#"v\u0065rsion"#);
    assert!(matches!(
        outer(escaped.as_bytes(), |_| Ok(Tone::Validated)),
        Ok(Status::Checked {
            downgrade: true,
            ..
        })
    ));
}

#[test]
fn closed_v2_requires_paired_versions_and_plain_integers() {
    let body = midi(NOTE, r#""X""#);
    let recipe = wrap(&body);
    for (from, to) in [
        (r#""version":2"#, r#""version":1"#),
        (r#""version":2"#, r#""version":2.0"#),
        ("synth", "other"),
        ("Minor", "minor"),
        ("240", "241"),
        (r#""bars":1"#, r#""bars":0"#),
        (r#""bars":1"#, r#""bars":65"#),
        (r#""root":0"#, r#""root":12"#),
        (r#""root":0"#, r#""root":0,"x":0"#),
        (r#""velocity":127"#, r#""velocity":0"#),
        (r#""key":0"#, r#""key":128"#),
    ] {
        let bad = recipe.replacen(from, to, 1);
        assert_ne!(bad, recipe);
        assert_eq!(
            outer(bad.as_bytes(), |_| unreachable!()),
            Err(Invalid),
            "{bad}"
        );
    }
    let mixed = wrap(&body.replace(r#""version":2"#, r#""version":1"#));
    assert_eq!(outer(mixed.as_bytes(), |_| unreachable!()), Err(Invalid));
    for value in [
        "-0",
        "0.0",
        "1e0",
        "01",
        "+1",
        "1000000",
        "18446744073709551616",
        "false",
        "null",
        r#""1""#,
    ] {
        let bad = body.replace(r#""start":0"#, &format!(r#""start":{value}"#));
        assert_eq!(
            inner(bad.as_bytes(), |_| unreachable!()),
            Err(Invalid),
            "{value}"
        );
    }
    for bad in [
        "[0,16,0,127]",
        &with(r#""extra":true"#),
        &with(r#""slide":null"#),
    ] {
        assert_eq!(decision(bad), Err(Invalid));
    }
}

#[test]
fn raw_bytes_and_container_depth_are_inclusive_even_for_opaque_tokens() {
    let nested = |n| {
        format!(
            r#"{{"version":3,"x":{}"[\"{{"{}}}"#,
            "[".repeat(n),
            "]".repeat(n)
        )
    };
    let valid = nested(15);
    assert_eq!(
        outer(valid.as_bytes(), |_| unreachable!()),
        Ok(Status::Opaque(&valid))
    );
    assert_eq!(
        outer(nested(16).as_bytes(), |_| unreachable!()),
        Err(Invalid)
    );
    let mut exact = wrap(&midi("", r#""X""#));
    exact.insert_str(1, &" ".repeat(1_048_576 - exact.len()));
    assert!(matches!(
        outer(exact.as_bytes(), |_| Ok(Tone::Validated)),
        Ok(Status::Checked {
            downgrade: true,
            ..
        })
    ));
    let padded = format!("\t{exact}\r\n");
    assert!(matches!(
        outer(padded.as_bytes(), |_| Ok(Tone::Validated)),
        Ok(Status::Checked { token, .. }) if token == exact
    ));
    exact.insert(1, ' ');
    assert_eq!(outer(exact.as_bytes(), |_| unreachable!()), Err(Invalid));
    let future = exact.replacen(r#""version":2"#, r#""version":3"#, 1);
    assert_eq!(outer(future.as_bytes(), |_| unreachable!()), Err(Invalid));
}

#[test]
fn legacy_inputs_and_invalid_unknowns_never_reach_the_tone_hook() {
    let old = midi(NOTE, r#""Hollow""#).replace(r#""version":2"#, r#""version":1"#);
    let wrapper = wrap(&old).replace(r#""version":2"#, r#""version":1"#);
    // Dispatch of 1/1 belongs to the legacy reader, outside this prototype.
    assert_eq!(inner(old.as_bytes(), |_| unreachable!()), Err(Invalid));
    assert_eq!(outer(wrapper.as_bytes(), |_| unreachable!()), Err(Invalid));
    for extra in [
        r#""slide":{"time_ms":200}"#,
        r#""pressure":[{"tick":17,"value":1}]"#,
    ] {
        let input = wrap(&midi(&with(extra), r#""FutureTone""#));
        assert_eq!(outer(input.as_bytes(), |_| unreachable!()), Err(Invalid));
    }
    for invalid in ["01", "1e+"] {
        let input = format!(r#"{{"version":3,"extension":{invalid}}}"#);
        assert_eq!(outer(input.as_bytes(), |_| unreachable!()), Err(Invalid));
    }
}

fn pitch(n: usize) -> String {
    (0..n)
        .map(|tick| format!(r#"{{"tick":{tick},"cents":0}}"#))
        .collect::<Vec<_>>()
        .join(",")
}

#[test]
fn standalone_charges_the_virtual_wrapper_and_preserves_escape_bytes() {
    // Fill with legal notes, then vary encoded name length without exceeding
    // 128 decoded characters. Both inner tokens fit; only one wrapper fits.
    let note = with(&format!(r#""pitch":[{}]"#, pitch(16)));
    let available = 1_048_576 - wrap(&midi("", r#""""#)).len();
    let notes = vec![note.as_str(); available / (note.len() + 1)].join(",");
    let room = available - notes.len();
    let name = format!("{}{}", r#"\u0061"#.repeat(room / 6), "a".repeat(room % 6));
    let exact = midi(&notes, &format!(r#""{name}""#));
    assert_eq!(wrap(&exact).len(), 1_048_576);
    assert!(matches!(
        inner(exact.as_bytes(), |_| Ok(Tone::Validated)),
        Ok(Status::Checked {
            downgrade: false,
            ..
        })
    ));
    let over = midi(&notes, &format!(r#""{name}a""#));
    assert!(over.len() < 1_048_576);
    assert_eq!(inner(over.as_bytes(), |_| unreachable!()), Err(Invalid));
}

#[test]
fn source_and_note_limits_include_the_last_legal_tick() {
    assert_eq!(decision(&vec![NOTE; 4096].join(",")), Ok(true));
    assert_eq!(decision(&vec![NOTE; 4097].join(",")), Err(Invalid));
    for (start, duration, valid) in [
        (0, 245760, true),
        (245759, 1, true),
        (245760, 1, false),
        (245759, 2, false),
        (0, 0, false),
    ] {
        let note = format!(r#"{{"start":{start},"duration":{duration},"key":127,"velocity":1}}"#);
        let body = midi(&note, r#""X""#).replace(r#""bars":1"#, r#""bars":64"#);
        assert_eq!(
            inner(body.as_bytes(), |_| Ok(Tone::Validated)).is_ok(),
            valid,
            "{note}"
        );
    }
}

#[test]
fn each_curve_has_its_own_strict_clock_and_count() {
    let both = with(&format!(
        r#""pitch":[{}],"pressure":[{}]"#,
        pitch(16),
        pitch(16).replace("cents", "value")
    ));
    assert_eq!(decision(&both), Ok(false));
    assert_eq!(
        decision(&with(&format!(r#""pitch":[{}]"#, pitch(17)))),
        Err(Invalid)
    );
    let edges = with(
        r#""pitch":[{"tick":0,"cents":-2400},{"tick":16,"cents":2400}],"pressure":[{"tick":16,"value":127}]"#,
    );
    assert_eq!(decision(&edges), Ok(false));
    for (from, to) in [
        ("-2400", "-2401"),
        (":2400", ":2401"),
        (":127}]", ":128}]"),
        (":16,\"cents", ":17,\"cents"),
        (":16,\"cents", ":0,\"cents"),
        ("-2400", "-0"),
    ] {
        let bad = edges.replace(from, to);
        assert_ne!(bad, edges);
        assert_eq!(decision(&bad), Err(Invalid), "{bad}");
    }
    for bad in [
        r#""pitch":[]"#,
        r#""pressure":null"#,
        r#""pitch":[[0,1]]"#,
        r#""pitch":[{"tick":2,"cents":0},{"tick":1,"cents":0}]"#,
        r#""pressure":[{"tick":1,"value":false}]"#,
    ] {
        assert_eq!(decision(&with(bad)), Err(Invalid));
    }
}

#[test]
fn slide_requires_two_unique_adjacent_overlapping_onsets_in_time_order() {
    let a = with(r#""slide":{"time_ms":1}"#);
    let at = |note: &str, tick| note.replace(r#""start":0"#, &format!(r#""start":{tick}"#));
    let b = at(NOTE, 15);
    let chain = format!("{},{a},{}", at(NOTE, 30), at(&a, 15));
    assert_eq!(decision(&chain), Ok(false));
    assert_eq!(decision(&format!("{b},{a}")), Ok(false));
    assert_eq!(
        decision(&format!("{b},{}", a.replace(":1}", ":2000}"))),
        Ok(false)
    );
    for bad in [
        a.clone(),
        format!("{a},{NOTE},{b}"),
        format!("{NOTE},{a},{b}"),
        format!("{a},{b},{b}"),
        format!("{a},{}", at(NOTE, 16)),
        format!("{a},{}", at(NOTE, 17)),
        format!("{a},{b},{0},{0}", at(NOTE, 1)),
        format!("{b},{}", a.replace(":1}", ":0}")),
        format!("{b},{}", a.replace(":1}", ":2001}")),
    ] {
        assert_eq!(decision(&bad), Err(Invalid), "{bad}");
    }
}

#[test]
fn malformed_patch_cannot_hide_as_an_unknown_preset() {
    let route = r#"{"source":"Key","target":"Level","depth":-100}"#;
    let matrix = [route; 4].join(",");
    let candidate = |patch: &str| {
        wrap(&midi(
            "",
            &format!(r#"{{"preset":"X","patch":{{{patch}}}}}"#),
        ))
    };
    let valid = candidate(&format!(r#""matrix":[{matrix}]"#));
    assert_eq!(
        outer(valid.as_bytes(), |_| Ok(Tone::Unknown)),
        Ok(Status::Opaque(&valid))
    );
    for bad in [
        valid.replace("-100", "-101"),
        valid.replace("Key", "Other"),
        candidate(&format!(r#""matrix":[{matrix},{route}]"#)),
        candidate(r#""cutoff":1.0"#),
        candidate(r#""attack":0"#),
        candidate(r#""unknown":0"#),
        candidate(r#""filter":"low"#),
        candidate(r#""division":5"#),
    ] {
        assert_eq!(
            outer(bad.as_bytes(), |_| unreachable!()),
            Err(Invalid),
            "{bad}"
        );
    }
    for n in [0, 128, 129] {
        let body = midi("", &format!(r#""{}""#, "音".repeat(n)));
        assert_eq!(
            inner(body.as_bytes(), |_| Ok(Tone::Validated)).is_ok(),
            n == 128
        );
    }
}
