//! Deterministic MIDI drafts for the editor and headless tools. Control thread only.
use rizz_core::time::TICKS_PER_BAR;
use serde_json::{Value, json};

const BAR: u32 = TICKS_PER_BAR as u32;
const EIGHTH: u32 = BAR / 8;

/// Produce Studio v1 pattern JSON, without a clip/extension wrapper.
/// `style` is required: `chords`, `arp` or `bass`. Optional fields:
/// `root` (MIDI 24..=84, default 60), `scale` (major by default, or minor),
/// `tone` (Silk by default, Prism or Hollow), `bars` (1..=16, default 4),
/// `progression` (repeating scale degrees 1..=7, default [1,5,6,4]) and
/// `swing` (delay offbeats by 0..=60 percent of an eighth, default 0).
/// Sustained chords start on the bar and have no offbeats to swing.
pub fn generate(spec: &Value) -> Result<Value, String> {
    let fields = spec.as_object().ok_or("Expected a composition object")?;
    for key in fields.keys() {
        if !matches!(
            key.as_str(),
            "style" | "root" | "scale" | "tone" | "bars" | "progression" | "swing"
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
    let bars = integer("bars", 4, 1, 16)?;
    let delay = (integer("swing", 0, 0, 60)? * EIGHTH + 50) / 100;
    let (scale, intervals) = match fields.get("scale").map(Value::as_str) {
        None | Some(Some("major")) => ("Major", [0, 2, 4, 5, 7, 9, 11]),
        Some(Some("minor")) => ("Minor", [0, 2, 3, 5, 7, 8, 10]),
        _ => return Err("scale must be major or minor".into()),
    };
    let tone = match fields.get("tone").map(Value::as_str) {
        None => "Silk",
        Some(Some(tone @ ("Silk" | "Prism" | "Hollow"))) => tone,
        _ => return Err("tone must be Silk, Prism or Hollow".into()),
    };
    let default = json!([1, 5, 6, 4]);
    let progression = fields
        .get("progression")
        .unwrap_or(&default)
        .as_array()
        .filter(|a| !a.is_empty() && a.iter().all(|v| matches!(v.as_u64(), Some(1..=7))))
        .ok_or("progression must be a nonempty array of integers from 1 to 7")?;

    // Stack alternate scale degrees, continuing through the next octave.
    let pitch = |i: usize| root + intervals[i % 7] + 12 * (i / 7) as u32;
    let mut notes = Vec::new();
    for (bar, degree) in progression.iter().cycle().take(bars as usize).enumerate() {
        let i = degree.as_u64().ok_or("Invalid degree")? as usize - 1;
        let (r, third, fifth) = (pitch(i), pitch(i + 2), pitch(i + 4));
        let onset = |step: u32| bar as u32 * BAR + step * EIGHTH + (step % 2) * delay;
        let mut play = |step, end, key: u32, velocity: u8| {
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
            _ => return Err("style must be chords, arp or bass".into()),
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
        for v in [json!(null), json!([]), json!({}), json!({"style":"pad"})] {
            assert!(generate(&v).is_err());
        }
        for (key, bad) in [
            ("root", json!(23)),
            ("root", json!(85)),
            ("bars", json!(0)),
            ("bars", json!(17)),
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
}
