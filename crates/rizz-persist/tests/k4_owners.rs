//! CR-draft-T-295: isolate owner and re-encoding checks from production v1.
mod common;
#[path = "../../rizz-score-wire/tests/k4/mod.rs"]
mod k4;
#[path = "k4/legacy.rs"]
mod legacy;
#[path = "k4/owners.rs"]
mod owners;
#[path = "../../rizz-score-wire/tests/k4/project_v1.rs"]
mod project_v1;
#[path = "k4/writers.rs"]
mod writers;

use common::{TestCodec, id, sample_document};
use owners::{FROZEN, LIVE, restore, tokens};
use rizz_persist::{Extensions, FileFormat, container, decode_any, encode};
use rizz_score_wire::{Invalid, KEY, field};
use serde_json::{Value, json};
use uuid::Uuid;

const FUTURE: &str = r#"{ "version" : 3, "other" : ["\u0061", 1e2] }"#;
const SLIDE: &str = include_str!("../../../docs/schema/pattern-v2-slide.json");

fn uuid(n: u128) -> Uuid {
    Uuid::from_u128(id(n))
}

fn project(first: &str, second: &str) -> String {
    let doc = sample_document();
    let mut ext = Extensions::default();
    for (i, marker) in ["FIRST", "SECOND"].iter().enumerate() {
        let clip = doc.tracks()[i].clips()[0].id();
        ext.clips
            .entry(clip)
            .or_default()
            .insert("marker".into(), json!(marker));
    }
    let bytes = encode(&doc, &ext, &TestCodec, FileFormat::Rizz).unwrap();
    let source = String::from_utf8(container::decode(&bytes).unwrap()).unwrap();
    assert!(source.contains(r#""marker":"FIRST""#) && source.contains(r#""marker":"SECOND""#));
    source
        .replace(r#""marker":"FIRST""#, first)
        .replace(r#""marker":"SECOND""#, second)
}

fn entry(n: u128, recipe: &str) -> String {
    format!(
        r#"{{"id":"{}","passthrough":{{"{LIVE}":{recipe}}}}}"#,
        uuid(n)
    )
}

// The score is a wire fixture, not a playable Forge slot.
fn score(entries: &str) -> String {
    format!(
        r#"{{"version":1,"device":"{}","clips":[{entries}],"renderKey":"{}"}}"#,
        uuid(42),
        "ab".repeat(32)
    )
}

fn repack(text: &str, format: FileFormat) -> Vec<u8> {
    match format {
        FileFormat::Json => text.as_bytes().to_vec(),
        FileFormat::Rizz => container::encode(text.as_bytes()).unwrap(),
    }
}

fn unpack(bytes: &[u8], format: FileFormat) -> String {
    String::from_utf8(match format {
        FileFormat::Json => bytes.to_vec(),
        FileFormat::Rizz => container::decode(bytes).unwrap(),
    })
    .unwrap()
}

#[test]
fn unrelated_title_edit_preserves_opaque_owners_through_both_containers() {
    let midi = field(SLIDE, "midi").unwrap().unwrap();
    assert!(matches!(
        k4::inner(midi.as_bytes(), |_| Ok(k4::Tone::Validated)),
        Ok(k4::Status::Checked {
            downgrade: false,
            ..
        })
    ));
    // The fixture's final line ending is a separator, outside the token.
    // Exercise that distinction without trimming any interior whitespace.
    let unknown = SLIDE
        .trim_end_matches(['\r', '\n'])
        .replace("Hollow", "Unlisted Tone");
    let nested = score(&format!("{},{}", entry(51, FUTURE), entry(52, &unknown)));
    for (owner, raw) in [(FROZEN, unknown.as_str()), (KEY, nested.as_str())] {
        let input = project(
            &format!(r#""{LIVE}":{FUTURE}"#),
            &format!("\"{owner}\":{raw}\n"),
        );
        let original = tokens(&input).unwrap();
        assert_eq!(
            original.values().copied().collect::<Vec<_>>(),
            [FUTURE, raw]
        );
        for format in [FileFormat::Rizz, FileFormat::Json] {
            let loaded = decode_any(&repack(&input, format), &TestCodec).unwrap();
            let mut meta = loaded.document.meta().clone();
            meta.title = "New title".into();
            let edited = (*loaded.document).clone().with_meta(meta);
            let proposed = encode(&edited, &loaded.extensions, &TestCodec, format).unwrap();
            let candidate = unpack(&proposed, format);
            let restored = restore(&input, &candidate).unwrap();
            let output = repack(&restored, format);
            assert_eq!(tokens(&unpack(&output, format)).unwrap(), original);
            let reopened = decode_any(&output, &TestCodec).unwrap();
            assert_eq!(*reopened.document, edited);
            assert_eq!(reopened.extensions, loaded.extensions);
        }
    }
}

#[test]
fn equal_values_with_different_spelling_follow_ids_across_track_reorder() {
    let other = r#"{"version":3,"other":["a",100.0]}"#;
    let input = project(
        &format!(r#""{LIVE}":{FUTURE}"#),
        &format!(r#""{LIVE}":{other}"#),
    );
    let mut doc: Value = serde_json::from_str(&input).unwrap();
    let tracks = doc["project"]["tracks"].as_array_mut().unwrap();
    assert_eq!(tracks[0]["clips"][0][LIVE], tracks[1]["clips"][0][LIVE]);
    tracks.reverse();
    let reordered = restore(&input, &doc.to_string()).unwrap();
    assert!(reordered.find(other).unwrap() < reordered.find(FUTURE).unwrap());
    assert_eq!(tokens(&input).unwrap(), tokens(&reordered).unwrap());
    for changed in [
        input.replacen(LIVE, FROZEN, 1),
        input.replace("1e2", "1e3"),
        input.replace(FUTURE, r#"{"version":1}"#),
        input.replace(&uuid(10).to_string(), &uuid(11).to_string()),
        input.replace(&uuid(30).to_string(), &uuid(50).to_string()),
        input.replace(&uuid(40).to_string(), &uuid(50).to_string()),
    ] {
        assert_eq!(restore(&input, &changed), Err(Invalid));
    }
}

#[test]
fn opaque_score_cannot_be_rebound_to_a_different_source_device_or_render_key() {
    let original = score(&entry(50, FUTURE));
    let input = project(&format!(r#""{KEY}":{original}"#), r#""vendor":null"#);
    assert_eq!(tokens(&input).unwrap().len(), 1);
    for changed in [
        input.replace(&uuid(50).to_string(), &uuid(51).to_string()),
        input.replace(&uuid(42).to_string(), &uuid(43).to_string()),
        input.replace(&"ab".repeat(32), &"ba".repeat(32)),
        input.replace("\"renderKey\":", r#""renderK\u0065y":null,"renderKey":"#),
    ] {
        assert_eq!(restore(&input, &changed), Err(Invalid));
    }
}

#[test]
fn duplicate_paths_or_conflicting_sources_cannot_hide_behind_a_last_value() {
    let input = project(
        &format!(r#""{LIVE}":{FUTURE}"#),
        r#""vendor":{"org.rizzdaw.pattern":null}"#,
    );
    assert_eq!(tokens(&input).unwrap().len(), 1);
    let wrapper = score(&entry(50, FUTURE));
    for extra in [
        r#""org.rizzdaw.patt\u0065rn":{"version":1}"#.to_owned(),
        format!(r#""{FROZEN}":{FUTURE}"#),
        format!(r#""{KEY}":{wrapper}"#),
        format!(r#""i\u0064":"{}""#, uuid(10)),
    ] {
        let bad = input.replacen(FUTURE, &format!("{FUTURE},{extra}"), 1);
        assert_eq!(tokens(&bad), Err(Invalid));
    }
    for (key, duplicate) in [
        ("project", r#"proje\u0063t"#),
        ("tracks", r#"trac\u006bs"#),
        ("clips", r#"cli\u0070s"#),
    ] {
        let bad = input.replacen(
            &format!(r#""{key}":"#),
            &format!(r#""{duplicate}":null,"{key}":"#),
            1,
        );
        assert_eq!(tokens(&bad), Err(Invalid));
    }
    let direct = entry(50, FUTURE);
    for later in [
        direct.clone(),
        entry(51, r#"{"version":2,"version":3}"#),
        entry(51, r#"{"version":1,"midi":{"version":2}}"#),
        entry(51, FUTURE).replace(
            "\"passthrough\":",
            r#""passthrough":{},"pass\u0074hrough":"#,
        ),
        entry(51, FUTURE).replace(FUTURE, &format!(r#"{FUTURE},"{KEY}":{wrapper}"#)),
    ] {
        let nested = score(&format!("{direct},{later}"));
        let bad = project(&format!(r#""{KEY}":{nested}"#), r#""vendor":null"#);
        assert_eq!(tokens(&bad), Err(Invalid));
    }
}

fn pad(raw: &str, bytes: usize) -> String {
    let mut result = raw.to_owned();
    result.insert_str(1, &" ".repeat(bytes - raw.len()));
    result
}

#[test]
fn whole_forge_entry_and_score_limits_precede_compaction() {
    let source = entry(50, FUTURE);
    let inspect = |raw: &str| {
        let text = project(&format!(r#""{KEY}":{raw}"#), r#""vendor":null"#);
        tokens(&text).map(|found| found.len())
    };
    for (size, expected) in [(131072, Ok(1)), (131073, Err(Invalid))] {
        assert_eq!(inspect(&score(&pad(&source, size))), expected);
    }
    for (size, expected) in [(1048576, Ok(1)), (1048577, Err(Invalid))] {
        assert_eq!(inspect(&pad(&score(&source), size)), expected);
    }
    let mut entries = (0..256).map(|i| entry(i + 100, FUTURE)).collect::<Vec<_>>();
    assert_eq!(inspect(&score(&entries.join(","))), Ok(1));
    entries.push(entry(356, FUTURE));
    assert_eq!(inspect(&score(&entries.join(","))), Err(Invalid));
}

#[test]
fn mixed_score_counts_all_known_notes_and_never_interprets_future_bodies() {
    let source = |id, version, n| {
        let note = json!({"start":0,"duration":1,"key":31,"velocity":100});
        let recipe = json!({"version":version,"instrument":"synth","midi":{
            "version":version,"bars":1,"step":240,"root":0,"scale":"Minor",
            "tone":"Hollow","notes":vec![note;n]
        }});
        let raw = entry(id, &recipe.to_string());
        assert!(raw.len() < 131_072);
        raw
    };
    let future = entry(90, r#"{"version":3,"midi":"different format"}"#);
    for (last, expected) in [(1024, Ok(1)), (1025, Err(Invalid))] {
        let clips = [
            source(51, 1, 1024),
            source(52, 2, 1024),
            future.clone(),
            source(53, 2, 1024),
            source(54, 1, last),
        ];
        let raw = score(&clips.join(","));
        assert!(raw.len() < 1_048_576);
        let text = project(&format!(r#""{KEY}":{raw}"#), r#""other":null"#);
        assert_eq!(tokens(&text).map(|m| m.len()), expected);
    }
}

#[test]
fn flattened_metadata_charges_wire_bytes_but_not_modeled_fields_or_separators() {
    for name in [r#"org.rizzdaw.patt\u0065rn"#, FROZEN] {
        // Include the key spelling, colon padding, raw vendor value and
        // comma. The surrounding document's indentation is not a member.
        let prefix = format!(r#""{name}" : {FUTURE}"#);
        let vendor = r#""vendor" : "🎹""#;
        let used = 2 + prefix.len() + 1 + vendor.len();
        for (bytes, expected) in [(1_048_576, Ok(1)), (1_048_577, Err(Invalid))] {
            let padded = vendor.replacen(':', &format!(":{}", " ".repeat(bytes - used)), 1);
            let fields = format!("\n  {prefix}  , \n {padded}\t ");
            let input = project(&fields, r#""vendor":null"#).replacen(
                r#""name":"Kick 1""#,
                r#""n\u0061me":"Kick 1""#,
                1,
            );
            assert!(input.contains(r#""n\u0061me":"Kick 1""#));
            assert_eq!(tokens(&input).map(|m| m.len()), expected);
            let memory = format!("{{{prefix},{padded}}}");
            assert_eq!(memory.len(), bytes);
            assert_eq!(owners::passthrough(&memory), expected.map(|_| ()));
        }
    }
}

fn nested(n: usize) -> String {
    // Delimiters and an escaped quote inside a string do not change depth.
    format!(r#"{}"[\"{{}}]"{}"#, "[".repeat(n), "]".repeat(n))
}

#[test]
fn project_and_passthrough_depth_include_their_own_root_containers() {
    for (n, expected) in [(31, Ok(1)), (32, Err(Invalid))] {
        let vendor = format!(r#""vendor":{}"#, nested(n));
        let fields = format!(r#""{LIVE}":{FUTURE},{vendor}"#);
        let source = entry(55, FUTURE).replace(FUTURE, &format!("{FUTURE},{vendor}"));
        let wrapper = format!(r#""{KEY}":{}"#, score(&source));
        for raw in [&fields, &wrapper] {
            let text = project(raw, r#""other":null"#);
            assert_eq!(tokens(&text).map(|m| m.len()), expected);
        }
    }
    for (n, expected) in [(63, Ok(1)), (64, Err(Invalid))] {
        let text = project(&format!(r#""{FROZEN}":{FUTURE}"#), r#""other":null"#);
        let input = format!(r#"{{"vendor":{},{}"#, nested(n), &text[1..]);
        assert_eq!(tokens(&input).map(|m| m.len()), expected);
        let v1 = input.replace(
            FUTURE,
            r#"{"version":1,"instrument":"synth","midi":{"version":1}}"#,
        );
        assert!(tokens(&v1).unwrap().is_empty());
    }
}

#[test]
fn restored_spelling_must_still_fit_the_edited_clip() {
    let original = pad(FUTURE, 1_048_500);
    let source = project(&format!(r#""{LIVE}":{original}"#), r#""other":null"#);
    let compact = r#"{"other":["a",100.0],"version":3}"#;
    let candidate = source.replace(
        &original,
        &format!(r#"{compact},"vendor":"{}""#, "x".repeat(80)),
    );
    assert_eq!(tokens(&source).unwrap().len(), 1);
    assert_eq!(tokens(&candidate).unwrap().len(), 1);
    // The original token and new vendor data would overflow together.
    assert_eq!(restore(&source, &candidate), Err(Invalid));
}

#[test]
fn v1_writer_bytes_pass_through_the_guard_unchanged() {
    let old = r#"{"version":1,"instrument":"synth","midi":{"version":1,"bars":1,"step":240,"root":0,"scale":"Minor","tone":"Hollow","notes":[]}}"#;
    let input = project(
        &format!(r#""{LIVE}":{old}"#),
        &format!(r#""{FROZEN}":{old}"#),
    );
    assert!(tokens(&input).unwrap().is_empty());
    let loaded = decode_any(input.as_bytes(), &TestCodec).unwrap();
    for format in [FileFormat::Json, FileFormat::Rizz] {
        let original = encode(&loaded.document, &loaded.extensions, &TestCodec, format).unwrap();
        let candidate = unpack(&original, format);
        assert_eq!(
            repack(&restore(&input, &candidate).unwrap(), format),
            original
        );
    }
}
