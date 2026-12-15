//! Isolated wire experiment. Hook outcomes are supplied by each case, not a catalog.
mod k4;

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
