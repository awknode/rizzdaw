//! CR-draft-T-295: exercise the borrowed wire prototype at an engine boundary.
//! Keep the actual catalog above score-wire. No production v2 admission here.
mod common;
#[path = "../../rizz-score-wire/tests/k4/mod.rs"]
mod k4;
#[path = "k4/legato.rs"]
mod legato;
#[path = "k4/print.rs"]
mod print;
#[path = "../../rizz-score-wire/tests/k4/project_v1.rs"]
mod project_v1;
#[path = "k4/projection.rs"]
mod projection;

use common::*;
use k4::Status;
use rizz_core::Passthrough;
use rizz_engine::inspire::Tone;
use rizz_score_wire::Invalid;
use serde_json::{Value, json};

// Called only after the closed wire shape, ranges and duplicate keys pass.
// A known name with an illegal override must never become opaque.
fn resolve(raw: &str) -> Result<k4::Tone, Invalid> {
    let value: Value = serde_json::from_str(raw).map_err(|_| Invalid)?;
    let name = value
        .as_str()
        .or_else(|| value["preset"].as_str())
        .ok_or(Invalid)?;
    if Tone::named(name).is_none() {
        return Ok(k4::Tone::Unknown);
    }
    serde_json::from_value::<Tone>(value).map_err(|_| Invalid)?;
    Ok(k4::Tone::Validated)
}

fn pattern(tone: &str) -> String {
    format!(
        r#"{{"version":2,"instrument":"synth","midi":{{"version":2,"tone":{tone},"bars":1,"step":240,"root":0,"scale":"Minor","notes":[{{"start":0,"duration":960,"key":60,"velocity":100}}]}}}}"#
    )
}

#[test]
fn catalog_strings_and_complete_edits_reach_the_same_tone_on_both_paths() {
    let mut count = 0;
    for preset in Tone::presets() {
        let mut accepted = vec![(json!(preset.name()), preset)];
        if let Some(mut patch) = preset.patch() {
            patch.cutoff = if patch.cutoff == 0 { 100 } else { 0 };
            accepted.push((
                json!({"preset":preset.name(),"patch":patch}),
                preset.edited(patch).unwrap(),
            ));
        }
        for (value, expected) in accepted {
            let raw = value.to_string();
            let outer = pattern(&raw);
            let Status::Checked {
                midi,
                tone,
                downgrade: true,
                ..
            } = k4::outer(outer.as_bytes(), resolve).unwrap()
            else {
                panic!("catalog entry was not editable: {raw}");
            };
            assert_eq!(tone, raw);
            assert_eq!(serde_json::from_str::<Tone>(tone).unwrap(), expected);
            assert_eq!(
                k4::inner(midi.as_bytes(), resolve).unwrap(),
                Status::Checked {
                    token: midi,
                    midi,
                    tone,
                    downgrade: true
                }
            );
            count += 1;
        }
    }
    assert_eq!(count, 107 + 104); // Three Classic tones have no patch.
}

#[test]
fn opaque_is_reserved_for_structurally_valid_missing_names() {
    for tone in [
        r#""Missing Tone""#,
        r#"{"preset":"Missing\u0020Tone", "patch": {"blend":0}}"#,
    ] {
        let outer = pattern(tone);
        assert_eq!(
            k4::outer(outer.as_bytes(), resolve),
            Ok(Status::Opaque(&outer))
        );
        let midi = rizz_score_wire::field(&outer, "midi").unwrap().unwrap();
        assert_eq!(k4::inner(midi.as_bytes(), resolve), Err(Invalid));
        assert_eq!(project_v1::unexpressed(outer.as_bytes(), resolve), Ok(None));
    }
    for tone in [
        r#"{"preset":"Silk","patch":{}}"#,
        r#"{"preset":"Prism","patch":{"cutoff":10}}"#,
        r#"{"preset":"Holl\u006fw","patch":{"blend":0}}"#,
        r#"{"preset":"Missing Tone","patch":{"blend":101}}"#,
        r#"{"preset":"Missing Tone","patch":{"blend":1,"bl\u0065nd":2}}"#,
        r#"{"preset":"Nova","patch":{"cutoff":-1}}"#,
    ] {
        assert_eq!(
            k4::outer(pattern(tone).as_bytes(), resolve),
            Err(Invalid),
            "{tone}"
        );
    }
}

fn stereo(wrapper: Value, block: usize) -> Vec<[u32; 2]> {
    let mut p = Proj::new();
    let silent = p.mono(dc(0., 96_000));
    let data = json!({"org.rizzdaw.pattern": wrapper});
    let source = clip(silent, 0, BAR).with_passthrough(Passthrough::from_json(data.to_string()));
    p.add_track(track(vec![source]));
    let (left, right) = render(p.compile(block), block, 31_000);
    assert_eq!((left.len(), right.len()), (31_000, 31_000));
    left.into_iter()
        .zip(right)
        .map(|(l, r)| [l.to_bits(), r.to_bits()])
        .collect()
}

#[test]
fn partial_and_empty_overrides_keep_wire_shape_and_v1_audio() {
    let nova = Tone::named("Nova").unwrap();
    for partial in [false, true] {
        let raw = if partial {
            r#"{"preset":"N\u006fva", "patch":{"cutoff":0}}"#
        } else {
            r#"{"preset":"Nova", "patch":{}}"#
        };
        let input = pattern(raw);
        let Status::Checked {
            token,
            tone,
            downgrade: true,
            ..
        } = k4::outer(input.as_bytes(), resolve).unwrap()
        else {
            panic!("unexpressed patch not eligible for v1");
        };
        assert_eq!(tone, raw);
        let mut runtime = nova;
        if partial {
            let mut patch = nova.patch().unwrap();
            patch.cutoff = 0;
            runtime = nova.edited(patch).unwrap();
        }
        // Explicit v1 compatibility projection, before any render key exists.
        let v1 = project_v1::unexpressed(token.as_bytes(), resolve)
            .unwrap()
            .unwrap();
        let projected: Value = serde_json::from_str(&v1).unwrap();
        assert_eq!(projected["version"], 1);
        assert_eq!(projected["midi"]["version"], 1);
        assert_eq!(
            projected["midi"]["tone"],
            serde_json::from_str::<Value>(raw).unwrap()
        );
        assert_ne!(projected["midi"]["tone"], json!(runtime));
        let reference = json!({"version":1,"instrument":"synth","midi":{
            "version":1,"tone":runtime,"bars":1,"root":0,"scale":"Minor","step":240,
            "notes":[{"start":0,"duration":960,"velocity":100,"key":60}]}});
        let expected = stereo(reference, 512);
        assert!(
            expected
                .iter()
                .any(|v| v.iter().all(|&bits| f32::from_bits(bits).abs() > 0.0001))
        );
        for (frame, (actual, wanted)) in stereo(projected, 71).iter().zip(&expected).enumerate() {
            assert_eq!(actual, wanted, "{raw} at frame {frame}");
        }
    }
}
