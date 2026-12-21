//! Deterministic MIDI drafts for the editor and headless tools. Control thread only.
use crate::music::scale::Scale;
use rizz_core::time::TICKS_PER_BAR;
use serde_json::{Value, json};

const BAR: u32 = TICKS_PER_BAR as u32;
const EIGHTH: u32 = BAR / 8;

/// Produce Studio v1 pattern JSON, without a clip/extension wrapper.
/// `style` is required: see the Studio compose schema. Optional fields:
/// `root` (MIDI 24..=84, default 60), `scale` (K1 name or minor alias),
/// `tone` (Silk by default, or any [`crate::inspire::Tone`]), `bars` (1..=64, default 4),
/// `progression` (repeating scale degrees 1..=7, default [1,5,6,4]) and
/// `swing` (delay offbeats by 0..=60 percent of an eighth, default 0).
/// Sustained chords start on the bar and have no offbeats to swing.
pub fn generate(spec: &Value) -> Result<Value, String> {
    let fields = spec.as_object().ok_or("Expected a composition object")?;
    for key in fields.keys() {
        if !matches!(
            key.as_str(),
            "style"
                | "root"
                | "scale"
                | "tone"
                | "bars"
                | "progression"
                | "swing"
                | "seed"
                | "section"
        ) {
            return Err(format!("Unknown composition field: {key}"));
        }
    }
    let integer = |name: &str, default: u32, min: u32, max: u32| {
        fields.get(name).map_or(Ok(default), |v| {
            v.as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| (min..=max).contains(n))
                .ok_or_else(|| format!("{name} must be an integer from {min} to {max}"))
        })
    };
    let root = integer("root", 60, 24, 84)?;
    let bars = integer("bars", 4, 1, crate::music::MAX_PATTERN_BARS)?;
    let delay = (integer("swing", 0, 0, 60)? * EIGHTH + 50) / 100;
    let mode: Scale = match fields.get("scale") {
        None => Scale::Major,
        Some(v) if v == "minor" => Scale::NaturalMinor,
        Some(v) => serde_json::from_value(v.clone()).map_err(|e| format!("scale: {e}"))?,
    };
    let intervals = mode.intervals();
    // Studio v1 stores an editor snap mode. Don't snap generated K1 notes
    // to an unrelated mode when there isn't an exact editor equivalent.
    let scale = match mode {
        Scale::Major => "Major",
        Scale::NaturalMinor => "Minor",
        Scale::Dorian => "Dorian",
        _ => "Chromatic",
    };
    let seed = fields
        .get("seed")
        .map_or(Some(0), Value::as_u64)
        .ok_or("expected unsigned seed")?;
    let section = match fields.get("section").map(Value::as_str) {
        None => "",
        Some(Some(name @ ("intro" | "build" | "drop" | "break" | "outro"))) => name,
        _ => return Err("invalid section".into()),
    };
    let tone = fields
        .get("tone")
        .map(|v| serde_json::from_value(v.clone()))
        .transpose()
        .map_err(|e| format!("tone: {e}"))?
        .unwrap_or(crate::inspire::Tone::SILK);
    let default = json!([1, 5, 6, 4]);
    let progression = fields
        .get("progression")
        .unwrap_or(&default)
        .as_array()
        .filter(|a| !a.is_empty() && a.iter().all(|v| matches!(v.as_u64(), Some(1..=7))))
        .ok_or("progression must be a nonempty array of integers from 1 to 7")?;

    // Stack alternate scale degrees, continuing through the next octave.
    let pitch = |i: usize| {
        root + u32::from(intervals[i % intervals.len()]) + 12 * (i / intervals.len()) as u32
    };
    let mut notes = Vec::new();
    for (bar, degree) in progression.iter().cycle().take(bars as usize).enumerate() {
        let i = degree.as_u64().ok_or("Invalid degree")? as usize - 1;
        let (r, third, fifth) = (pitch(i), pitch(i + 2), pitch(i + 4));
        let onset = |step: u32| bar as u32 * BAR + step * EIGHTH + (step % 2) * delay;
        let accent = (seed.rotate_right(bar as u32).wrapping_mul(37) % 11) as u8;
        let mut play = |step, end, key: u32, velocity: u8| {
            let key = match section {
                "intro" if step >= 4 => return,
                "break" if step != 0 => return,
                "outro" if step > 2 => return,
                "intro" | "build" | "break" => key + 12,
                "drop" | "outro" => key - 12,
                _ => key,
            };
            let velocity = velocity + accent;
            let start = onset(step);
            // Leave a short gap, including before the loop wraps.
            let duration = (onset(end) - start) * 9 / 10;
            notes.push(
                json!({"start": start, "duration": duration, "key": key, "velocity": velocity}),
            );
        };
        match spec["style"].as_str() {
            Some("chords") => {
                play(0, 8, r, 92);
                play(0, 8, third, 78);
                play(0, 8, fifth, 84);
            }
            Some("arp") => {
                let line = [r, third, fifth, r + 12, fifth, third, fifth, third];
                for (step, key) in line.into_iter().enumerate() {
                    play(
                        step as u32,
                        step as u32 + 1,
                        key,
                        [104, 72, 88, 78][step % 4],
                    );
                }
            }
            Some("bass") => {
                play(0, 2, r - 12, 108);
                play(3, 4, fifth - 12, 81);
                play(4, 6, r - 12, 98);
                play(7, 8, r, 76);
            }
            Some("wobble_bass") => {
                play(0, 2, r - 12, 110);
                play(3, 4, r - 12, 86);
                play(6, 7, fifth - 12, 96);
            }
            Some("riddim") => {
                for step in [0, 2, 4, 6] {
                    play(step, step + 1, r - 12, 100);
                }
            }
            Some("808") => {
                play(0, 6, r - 12, 112);
                play(6, 8, fifth - 12, 90);
            }
            // The build pickup repeats the root. Leave room for its attack
            // even at zero swing, when the pickup starts at tick 3360.
            Some("reese") => play(0, if section == "build" { 7 } else { 8 }, r - 12, 98),
            Some("pluck") => {
                play(0, 1, r, 94);
                play(3, 4, third, 80);
                play(5, 6, fifth, 88);
            }
            Some("hook") => {
                play(0, 1, r, 100);
                play(1, 2, third, 84);
                play(2, 4, fifth, 96);
                play(4, 5, third, 94);
                play(5, 6, pitch(i + 1), 80);
                play(6, 8, r, 102);
            }
            Some("pad") => {
                play(0, 8, r, 70);
                play(0, 8, fifth, 62);
                play(0, 8, third + 12, 58);
            }
            _ => return Err("unknown composition style".into()),
        }
        if matches!(section, "build" | "drop") {
            // The build pickup is low, the drop answers above the root.
            let key = if section == "build" { r - 12 } else { r + 24 };
            play(7, 8, key, 104);
        }
    }
    Ok(
        json!({"version": 1, "bars": bars, "step": EIGHTH, "root": root % 12,
        "scale": scale, "tone": tone, "notes": notes}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_wrapped_scale_degrees() {
        let p = generate(&json!({"style":"chords"})).unwrap();
        assert_eq!(p["bars"], 4);
        assert_eq!(p["root"], 0);
        assert_eq!(p["tone"], "Silk");
        let keys = |p: &Value| {
            p["notes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n["key"].as_u64().unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(keys(&p), [60, 64, 67, 67, 71, 74, 69, 72, 76, 65, 69, 72]);
        let p = generate(
            &json!({"style":"chords","root":57,"scale":"minor","progression":[1,2],"bars":3}),
        )
        .unwrap();
        assert_eq!(keys(&p), [57, 60, 64, 59, 62, 65, 57, 60, 64]);
        assert_eq!(p["root"], 9);
        assert_eq!(p["notes"][6]["start"], 7680);
    }

    #[test]
    fn swing_moves_only_offbeats_and_shortens_their_gates() {
        for (style, first_offbeat, swung_tick) in [("arp", 1, 768), ("bass", 1, 1728)] {
            let spec = json!({"style":style,"swing":60,"bars":16,"root":84,"progression":[7]});
            let p = generate(&spec).unwrap();
            assert_eq!(p, generate(&spec).unwrap());
            let notes = p["notes"].as_array().unwrap();
            assert_eq!(notes[first_offbeat]["start"], swung_tick);
            assert_eq!(notes[first_offbeat]["duration"], 172);
            assert_eq!(notes[notes.len() / 16]["start"], 3840);
            for n in notes {
                assert!(n["key"].as_u64().unwrap() < 128);
                assert!(n["start"].as_u64().unwrap() + n["duration"].as_u64().unwrap() <= 61440);
            }
        }
    }

    #[test]
    fn rejects_invalid_or_ambiguous_specs() {
        for v in [
            json!(null),
            json!([]),
            json!({}),
            json!({"style":"missing"}),
        ] {
            assert!(generate(&v).is_err());
        }
        for (key, bad) in [
            ("root", json!(23)),
            ("root", json!(85)),
            ("bars", json!(0)),
            ("bars", json!(65)),
            ("seed", json!(-1)),
            ("section", json!("verse")),
            ("tone", json!(null)),
            ("scale", json!("Minor")),
            ("swing", json!(0.2)),
            ("swing", json!(61)),
            ("progression", json!([])),
            ("progression", json!([1, 0])),
            ("progression", json!([8])),
            ("other", json!(true)),
        ] {
            assert!(
                generate(&json!({"style":"bass", (key):bad})).is_err(),
                "{key}"
            );
        }
    }

    #[test]
    fn reese_build_releases_before_the_next_attack() {
        for (swing, pickup) in [(0, 3360), (60, 3648)] {
            let pattern = generate(&json!({"style":"reese", "bars":1, "root":60,
                "section":"build", "swing":swing}))
            .unwrap();
            let notes = &pattern["notes"];
            assert_eq!(notes[0]["key"], 60);
            assert_eq!(notes[1]["key"], 60);
            assert_eq!(notes[1]["start"], pickup);
            assert!(notes[0]["duration"].as_u64().unwrap() < pickup);
        }
    }

    #[test]
    fn seeded_lines() {
        for (style, expected) in [
            (
                "wobble_bass",
                vec![(0, 864, 48, 114), (1440, 432, 48, 90), (2880, 432, 55, 100)],
            ),
            (
                "riddim",
                vec![
                    (0, 432, 48, 104),
                    (960, 432, 48, 104),
                    (1920, 432, 48, 104),
                    (2880, 432, 48, 104),
                ],
            ),
            ("808", vec![(0, 2592, 48, 116), (2880, 864, 55, 94)]),
            ("reese", vec![(0, 3456, 48, 102)]),
            (
                "pluck",
                vec![(0, 432, 60, 98), (1440, 432, 64, 84), (2400, 432, 67, 92)],
            ),
            (
                "hook",
                vec![
                    (0, 432, 60, 104),
                    (480, 432, 64, 88),
                    (960, 864, 67, 100),
                    (1920, 432, 64, 98),
                    (2400, 432, 62, 84),
                    (2880, 864, 60, 106),
                ],
            ),
            (
                "pad",
                vec![(0, 3456, 60, 74), (0, 3456, 67, 66), (0, 3456, 76, 62)],
            ),
        ] {
            let spec = json!({"style":style,"seed":1,"bars":1});
            let pattern = generate(&spec).unwrap();
            assert_eq!(pattern, generate(&spec).unwrap());
            let golden:Vec<_>=expected.into_iter().map(|(start,duration,key,velocity)|json!({"start":start,"duration":duration,"key":key,"velocity":velocity})).collect();
            assert_eq!(pattern["notes"], json!(golden));
            for scale in Scale::ALL {
                for section in ["intro", "build", "drop", "break", "outro"] {
                    let pattern=generate(&json!({"style":style,"scale":scale,"section":section,"root":84,"progression":[7],"bars":64,"swing":60})).unwrap();
                    for n in pattern["notes"].as_array().unwrap() {
                        let key = n["key"].as_u64().unwrap();
                        assert!(key < 128 && crate::music::scale::contains(key as u8, 0, scale));
                        let duration = n["duration"].as_u64().unwrap();
                        assert!(duration > 0 && n["start"].as_u64().unwrap() + duration <= 245760);
                    }
                }
            }
        }
    }
}
