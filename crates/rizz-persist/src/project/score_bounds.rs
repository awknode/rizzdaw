//! CR-014 byte limits must be checked on the original JSON, before the DTO
//! normalizes escapes and whitespace. Keep oversized tracks opaque on load.
use super::ParamCodec;
use rizz_core::{Document, NativeInstrumentSlot, Track, TrackId};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::collections::BTreeSet;

const ENTRY: usize = 128 * 1024;
const SCORE: usize = 1024 * 1024;

#[derive(Deserialize)]
struct File<'a> {
    #[serde(borrow)]
    project: Project<'a>,
}

#[derive(Deserialize)]
struct Project<'a> {
    #[serde(default, borrow)]
    tracks: Vec<Strip<'a>>,
}

#[derive(Deserialize)]
struct Strip<'a> {
    id: TrackId,
    #[serde(default, borrow)]
    clips: Vec<Clip<'a>>,
}

#[derive(Deserialize)]
struct Clip<'a> {
    #[serde(borrow, rename = "org.rizzdaw.forge-score")]
    score: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct Entries<'a> {
    #[serde(borrow)]
    clips: Vec<&'a RawValue>,
}

fn fits(score: &RawValue) -> bool {
    let text = score.get();
    text.len() <= ENTRY
        || (text.len() <= SCORE
            && serde_json::from_str::<Entries<'_>>(text).is_ok_and(|e| {
                e.clips.len() <= 256 && e.clips.iter().all(|c| c.get().len() <= ENTRY)
            }))
}

// A failed projection (e.g. duplicate fields) never grants permission to lift.
// The normal decoder is still responsible for all schema errors and migration.
fn oversized(bytes: &[u8]) -> Option<BTreeSet<TrackId>> {
    if bytes.len() <= ENTRY {
        return Some(BTreeSet::new());
    }
    let file: File<'_> = serde_json::from_slice(bytes).ok()?;
    Some(
        file.project
            .tracks
            .into_iter()
            .filter(|t| t.clips.iter().filter_map(|c| c.score).any(|s| !fits(s)))
            .map(|t| t.id)
            .collect(),
    )
}

pub(super) fn fits_document(bytes: &[u8], doc: &Document) -> bool {
    oversized(bytes).is_some_and(|ids| {
        doc.tracks()
            .iter()
            .all(|t| t.native_instrument().is_none() || !ids.contains(&t.id()))
    })
}

pub(super) struct CheckedCodec<'a> {
    inner: &'a dyn ParamCodec,
    blocked: Option<BTreeSet<TrackId>>,
}

impl<'a> CheckedCodec<'a> {
    pub(super) fn new(bytes: &[u8], inner: &'a dyn ParamCodec) -> Self {
        Self {
            inner,
            blocked: oversized(bytes),
        }
    }
}

impl ParamCodec for CheckedCodec<'_> {
    fn accepts_forge(&self, doc: &Document, track: &Track, slot: &NativeInstrumentSlot) -> bool {
        self.blocked
            .as_ref()
            .is_some_and(|ids| !ids.contains(&track.id()))
            && self.inner.accepts_forge(doc, track, slot)
    }

    fn choices(&self, device_type: &str, key: &str) -> Option<&'static [&'static str]> {
        self.inner.choices(device_type, key)
    }

    fn models_number(&self, device_type: &str, key: &str) -> bool {
        self.inner.models_number(device_type, key)
    }
}
