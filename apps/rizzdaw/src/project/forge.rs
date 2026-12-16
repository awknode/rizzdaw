//! Save workers only. Persist can ask the codec about *every* opaque track
//! during round-trip checks, including when reading an autosave origin. Limit
//! admission to the exact slots already modeled by the captured document.
//! Collect checks the copied files at commit. Other saves verify during
//! serialization and reopen; persistence offers no later media-lock hook.
use super::{Document, DspCodec, ParamCodec, Path};
use rizz_core::{MediaId, NativeInstrumentSlot, Track, TrackId};
use rizz_engine::{DspProcessorFactory, forge_score::KEY};
use rizzdaw_cli::forge::ProjectForge;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Writer<'a> {
    slots: BTreeMap<TrackId, NativeInstrumentSlot>,
    host: ProjectForge<'a>,
}
impl<'a> Writer<'a> {
    pub(super) fn new(doc: &Document, target: &'a Path, dsp: &'a DspProcessorFactory) -> Self {
        Self {
            slots: doc
                .tracks()
                .iter()
                .filter_map(|t| Some((t.id(), t.native_instrument()?.clone())))
                .collect(),
            host: ProjectForge::new(target, &DspCodec, dsp),
        }
    }
}
impl ParamCodec for Writer<'_> {
    fn choices(&self, ty: &str, key: &str) -> Option<&'static [&'static str]> {
        DspCodec.choices(ty, key)
    }
    fn models_number(&self, ty: &str, key: &str) -> bool {
        DspCodec.models_number(ty, key)
    }
    fn accepts_forge(&self, doc: &Document, track: &Track, slot: &NativeInstrumentSlot) -> bool {
        self.slots.get(&track.id()) == Some(slot) && self.host.verify(doc, track, slot).is_ok()
    }
}

pub(super) fn backings(doc: &Document) -> Vec<MediaId> {
    doc.tracks()
        .iter()
        .filter(|t| t.native_instrument().is_some())
        .flat_map(|t| t.clips().iter().map(|c| c.media()))
        .collect()
}

// Preserve nested references even for opaque and archived scores without
// activating them, opening their source files or retaining unrelated undo media.
pub(super) fn embedded(doc: &Document) -> BTreeSet<MediaId> {
    let mut ids = BTreeSet::new();
    for c in doc.tracks().iter().flat_map(|t| t.clips()) {
        let Some(text) = c.passthrough().as_json() else {
            continue;
        };
        let Ok(data) = serde_json::from_str::<serde_json::Value>(text) else {
            continue;
        };
        for score in [&data[KEY], &data["org.rizzdaw.flow-freeze"]["score"]] {
            if let Some(clips) = score["clips"].as_array() {
                ids.extend(
                    clips
                        .iter()
                        .filter_map(|entry| entry["media"].as_str()?.parse::<MediaId>().ok()),
                );
            }
        }
    }
    ids
}

#[cfg(test)]
mod tests;
