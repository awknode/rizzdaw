//! Deterministic v1 snapshot shared with the archived writer probe.
use super::common::{TestCodec, sample_document};
use rizz_persist::{Extensions, FileFormat, decode_any, encode};
use serde_json::json;

pub fn encode_snapshot(format: FileFormat) -> Vec<u8> {
    let doc = sample_document();
    let mut ext = Extensions::default();
    for (track, key, patch) in [
        (0, "org.rizzdaw.pattern", json!({"cutoff":0})),
        (1, "org.rizzdaw.freeze", json!({})),
    ] {
        let clip = doc.tracks()[track].clips()[0].id();
        let extra = ext.clips.entry(clip).or_default();
        extra.insert(
            "example.vendor".into(),
            json!({"label":"A \\ B · [1]","value":null}),
        );
        extra.insert(
            key.into(),
            json!({"version":1,"instrument":"synth","midi":{
                "version":1,"bars":track+1,"step":240,"root":0,"scale":"Minor",
                "tone":{"preset":"Nova","patch":patch},
                "notes":[{"start":0,"duration":960,"key":24,"velocity":110},
                         {"start":960,"duration":1440,"key":31,"velocity":100}]
            }}),
        );
    }
    let bytes = encode(&doc, &ext, &TestCodec, format).unwrap();
    let loaded = decode_any(&bytes, &TestCodec).unwrap();
    let saved = encode(&loaded.document, &loaded.extensions, &TestCodec, format).unwrap();
    assert_eq!(saved, bytes);
    bytes
}
