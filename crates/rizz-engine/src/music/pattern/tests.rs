use super::*;
use serde_json::json;

fn note(key: u8) -> Note {
    Note {
        start: 0,
        duration: 240,
        key,
        velocity: 100,
    }
}

#[test]
fn last_tick_is_editable_and_newer_or_oversized_scores_are_refused() {
    let midi = json!({"version":1,"bars":64,"step":320,"root":11,"scale":"Minor","tone":"Hollow",
        "notes":[{"start":245759,"duration":1,"key":127,"velocity":1}]});
    let parsed = Pattern::decode(&midi).unwrap();
    assert_eq!(parsed.tone, Tone::HOLLOW);
    assert_eq!(serde_json::to_value(parsed).unwrap(), midi);
    for (pointer, value) in [
        ("/version", json!(2)),
        ("/scale", json!({"Minor":null})),
        ("/notes/0", json!([0, 240, 60, 100])),
        ("/bars", json!(65)),
        ("/root", json!(12)),
        ("/step", json!(60)),
        ("/tone", json!("Future preset")),
        ("/notes/0/duration", json!(2)),
        ("/notes/0/key", json!(128)),
        ("/notes/0/velocity", json!(0)),
    ] {
        let mut bad = midi.clone();
        *bad.pointer_mut(pointer).unwrap() = value;
        assert!(Pattern::decode(&bad).is_err(), "{pointer}");
    }
    let mut future = midi.clone();
    future["notes"][0]["pressure"] = json!([]);
    assert!(Pattern::decode(&future).is_err());
    let mut full = midi;
    full["notes"] = json!(vec![note(64); 4096]);
    assert_eq!(Pattern::decode(&full).unwrap().notes.len(), 4096);
    full["notes"].as_array_mut().unwrap().push(json!(note(65)));
    assert!(Pattern::decode(&full).is_err());
}

#[test]
fn v1_pitch_membership_and_tie_breaking_match_the_desktop_roll() {
    // Frozen v1 pitch sets, independent of the K1 adapter.
    for (scale, degrees) in [
        (Scale::Major, &[0, 2, 4, 5, 7, 9, 11][..]),
        (Scale::Minor, &[0, 2, 3, 5, 7, 8, 10]),
        (Scale::Dorian, &[0, 2, 3, 5, 7, 9, 10]),
        (Scale::Pentatonic, &[0, 2, 4, 7, 9]),
        (Scale::Chromatic, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
    ] {
        for root in 0..12 {
            let mut p = Pattern {
                scale,
                root,
                notes: (0..128).map(note).collect(),
                ..Default::default()
            };
            let allowed = |k: u8| degrees.contains(&((k + 12 - root) % 12));
            p.conform();
            for (key, n) in (0..128u8).zip(&p.notes) {
                let nearest = (0..128u8)
                    .filter(|&k| allowed(k))
                    .min_by_key(|k| k.abs_diff(key));
                assert_eq!(p.in_scale(key), allowed(key));
                assert_eq!(Some(n.key), nearest);
            }
        }
    }
}

#[test]
fn pitch_and_grid_edits_do_not_repair_invalid_drafts() {
    let mut p = Pattern {
        notes: vec![note(128)],
        scale: Scale::Dorian,
        ..Default::default()
    };
    let original = p.clone();
    assert!(p.transpose(-1).is_err());
    p.conform();
    p.quantize();
    assert_eq!(p, original);
    assert_eq!(nearest(125, 0), 125);
    assert_eq!(nearest(u32::MAX, 960), 4_294_967_040);
}

#[test]
fn quantize_keeps_source_order_and_transpose_is_atomic() {
    let mut p = Pattern {
        bars: 1,
        notes: vec![
            Note {
                start: 3480,
                duration: 360,
                ..note(64)
            },
            Note {
                start: 120,
                ..note(0)
            },
            Note {
                start: 119,
                ..note(127)
            },
        ],
        ..Default::default()
    };
    p.quantize();
    assert_eq!(
        p.notes,
        [
            Note {
                start: 3600,
                ..note(64)
            },
            Note {
                start: 240,
                ..note(0)
            },
            note(127)
        ]
    );
    let original = p.clone();
    for delta in [-1, 1] {
        assert!(p.transpose(delta).is_err());
        assert_eq!(p, original);
    }
    p.notes.pop();
    p.transpose(12).unwrap();
    assert_eq!((p.notes[0].key, p.notes[1].key), (76, 12));
}
