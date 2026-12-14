//! CR-014: an editable score is a single source or falls back as a whole.
mod common;

use common::*;
use rizz_core::{
    Clip, ClipId, ConstantTempoMap, DeviceId, MediaId, Passthrough, Samples, Track,
    document::Blake3Hex,
};
use rizz_engine::forge_score::{self, KEY, Prepared};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn original(media: MediaId, start: i64, notes: Vec<Value>) -> Clip {
    let fields = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
        "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":notes
    }},"other.vendor":{"retain":true}});
    clip(media, start, BAR)
        .with_name("Bass")
        .with_passthrough(Passthrough::from_json(fields.to_string()))
}

fn note(start: i64, duration: i64, velocity: u8) -> Value {
    json!({"start":start,"duration":duration,"key":48,"velocity":velocity})
}

struct Fixture {
    p: Proj,
    source: MediaId,
    print: Clip,
    id: DeviceId,
}

impl Fixture {
    fn new() -> Self {
        let mut p = Proj::new();
        let source = p.add_media_native(vec![vec![]], 44100, 88200);
        let backing = p.add_media_native(vec![vec![], vec![]], 48000, 1_536_000);
        Self {
            p,
            source,
            print: clip(backing, 0, 16 * BAR),
            id: DeviceId::new(),
        }
    }

    fn wire(&self, sources: &[Clip]) -> Value {
        forge_score::extension(
            &self.p.doc,
            self.id,
            sources,
            Blake3Hex::new("cd".repeat(32)).unwrap(),
        )
        .unwrap()
    }

    fn track(&self, value: Value) -> Track {
        track(vec![self.print.clone().with_passthrough(
            Passthrough::from_json(json!({(KEY): value}).to_string()),
        )])
    }

    fn read(&self, t: &Track, ids: &mut BTreeSet<ClipId>) -> Result<Prepared, &'static str> {
        let map = ConstantTempoMap::new(self.p.doc.tempo(), 48000).unwrap();
        forge_score::read(&self.p.doc, t, self.id, &map, ids)
    }
}

#[test]
fn adjacent_and_overlapping_trimmed_equal_keys_keep_original_ticks() {
    let f = Fixture::new();
    // Half a beat of source offset at 44.1 kHz maps to exactly 12,000
    // output frames. Keep a third note on the earlier clip beyond the tie.
    let trim = |notes| {
        original(f.source, 480, notes)
            .with_source_offset(Samples(11025))
            .unwrap()
    };
    let clips = [
        trim(vec![note(0, 960, 104), note(960, 240, 90)]),
        trim(vec![note(240, 960, 72)]),
    ];
    let track = f.track(f.wire(&clips));
    let mut ids = BTreeSet::from([f.print.id()]);
    let result = f.read(&track, &mut ids).unwrap();
    assert_eq!(result.clips, clips);
    assert_eq!(result.render_key.as_str(), "cd".repeat(32));
    let events: Vec<_> = result
        .notes
        .iter()
        .map(|n| (n.start, n.off, n.note_tick, n.lane, n.key, n.velocity))
        .collect();
    assert_eq!(
        events,
        [
            (12000, 24000, 0, 0, 48, 104),
            (12000, 30000, 240, 1, 48, 72),
            (24000, 30000, 960, 0, 48, 90)
        ]
    );
    assert!(
        f.read(&track, &mut ids).is_err(),
        "duplicate track must remap nested IDs"
    );
}

#[test]
fn reject_unsupported_or_malformed_score_atomically() {
    let f = Fixture::new();
    let make = || original(f.source, 0, vec![note(0, 960, 99)]);
    let a = make();
    let wire = f.wire(&[a.clone(), make()]);
    for (field, value) in [
        ("/version", json!(2)),
        ("/device", json!(DeviceId::new())),
        ("/renderKey", json!("bad")),
        ("/clips/1/id", json!(a.id())),
        ("/clips/1/id", json!(f.print.id())),
        ("/clips/1/nativeRate", json!(48000)),
        ("/clips/1/start", json!(i64::MAX)),
        ("/clips/1/fadeIn", json!(-1)),
        ("/clips/1/media", json!(MediaId::new())),
        ("/clips/1/passthrough/org.rizzdaw.pattern/version", json!(2)),
    ] {
        let mut bad = wire.clone();
        *bad.pointer_mut(field).unwrap() = value;
        let mut ids = BTreeSet::from([f.print.id()]);
        assert!(f.read(&f.track(bad), &mut ids).is_err(), "{field}");
        assert_eq!(ids, BTreeSet::from([f.print.id()]));
    }
}

#[test]
fn lane_budget_and_wrapper_edits_require_complete_fallback() {
    let mut f = Fixture::new();
    for n in [32, 33] {
        let t = f.track(f.wire(&[original(f.source, 0, vec![note(0, 960, 90); n])]));
        assert_eq!(f.read(&t, &mut BTreeSet::new()).is_ok(), n == 32);
    }
    let score = f.wire(&[original(f.source, 0, vec![note(0, 240, 100)])]);
    f.print = f.print.with_source_offset(Samples(1)).unwrap();
    assert!(f.read(&f.track(score), &mut BTreeSet::new()).is_err());
}
