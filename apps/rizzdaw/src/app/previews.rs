//! UI-only projection of stored Studio recipes. Missing entries use the
//! ordinary waveform; never infer musical content from names or audio.
use std::{
    collections::{HashMap, hash_map::Entry},
    sync::Arc,
};

use rizz_core::{
    Document,
    time::{PPQ, TICKS_PER_BAR},
};
use rizz_engine::rack::Rack;
use rizz_ui::model::visual::{ClipPreview, ClipPreviews, Music, NoteMark};
use serde::Deserialize;
use serde_json::Value;

#[cfg(test)]
mod tests;

// A compact 64-bar pattern with all 4096 notes fits inside 256 KiB. Bound
// both per-recipe parsing and aggregate work when opening a large document.
const MAX_RECIPE_BYTES: usize = 256 * 1024;
const MAX_TOTAL_BYTES: usize = 4 * 1024 * 1024;
const MAX_CLIPS: usize = 16_384;
const MAX_NOTES: usize = 4096;
const MAX_TOTAL_NOTES: usize = 65_536;

#[derive(Clone)]
struct Source {
    music: Arc<Music>,
    // Synth follows tempo; a printed rack retains its duration in frames.
    roll_ticks: Option<u32>,
}

#[derive(Default)]
pub(super) struct Cache {
    doc: Option<Arc<Document>>,
    // Passthrough is Arc<str>, shared even across splits and trims. Keeping
    // the snapshot alive pins each text address until we replace this map.
    sources: HashMap<usize, Option<Source>>,
    previews: Arc<ClipPreviews>,
}

impl Cache {
    pub(super) fn get(&mut self, doc: &Arc<Document>) -> Arc<ClipPreviews> {
        if self.doc.as_ref().is_some_and(|old| Arc::ptr_eq(old, doc)) {
            return self.previews.clone();
        }

        let mut sources = HashMap::new();
        let mut previews = ClipPreviews::new();
        let mut remaining = MAX_TOTAL_BYTES;
        let mut notes_left = MAX_TOTAL_NOTES;
        let ticks_per_second = doc.tempo().get() * PPQ as f64 / 60.;
        for clip in doc.tracks().iter().flat_map(|t| t.clips()).take(MAX_CLIPS) {
            let Some(text) = clip.passthrough().as_json() else {
                continue;
            };
            if text.len() > MAX_RECIPE_BYTES {
                continue;
            }
            let key = text.as_ptr().addr();
            let source = match sources.entry(key) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    // Charge hits as well as misses so limits don't depend on
                    // edit history. Cache malformed/unsupported recipes too.
                    if text.len() > remaining {
                        continue;
                    }
                    remaining -= text.len();
                    entry.insert(
                        self.sources
                            .get(&key)
                            .cloned()
                            .unwrap_or_else(|| decode(text)),
                    )
                }
            };
            let (Some(source), Some(media)) = (source, doc.media().get(&clip.media())) else {
                continue;
            };
            // Keep sub-tick trims. Offsets are native frames even for MIDI,
            // independent of the engine rate and the project sample-rate hint.
            let ticks_per_frame = ticks_per_second / f64::from(media.native_rate());
            let offset = clip.source_offset().get() as f64 * ticks_per_frame;
            let span = source
                .roll_ticks
                .map_or_else(|| media.length_frames() as f64 * ticks_per_frame, f64::from);
            if !(offset >= 0. && offset < span && span.is_finite()) {
                continue;
            }
            if let Music::Roll { notes, .. } = source.music.as_ref() {
                if notes.len() > notes_left {
                    continue;
                }
                notes_left -= notes.len();
            }
            previews.insert(
                clip.id(),
                ClipPreview {
                    music: source.music.clone(),
                    offset,
                    span,
                },
            );
        }
        self.sources = sources;
        self.doc = Some(doc.clone());
        self.previews = Arc::new(previews);
        self.previews.clone()
    }
}

fn decode(text: &str) -> Option<Source> {
    let fields: Value = serde_json::from_str(text).ok()?;
    // Same precedence as Studio::show_clip. An unsupported pattern must
    // never fall through to a rack present in the same metadata.
    if let Some(pattern) = fields.get("org.rizzdaw.pattern") {
        return roll(pattern);
    }
    let recipe = fields.get("org.rizzdaw.rack")?;
    let pads = recipe.get("pads")?.as_array()?;
    if !(4..=16).contains(&pads.len()) || !pads.iter().all(Value::is_object) {
        return None;
    }
    let rack = Rack::deserialize(recipe).ok()?;
    rack.validate().ok()?;
    if rack.version == 2 {
        let rows = rack
            .pads
            .iter()
            .enumerate()
            .map(|(index, pad)| {
                let enabled = rack.active(index);
                let cycle = if pad.cycle == 0 {
                    rack.steps()
                } else {
                    usize::from(pad.cycle)
                };
                (0..rack.steps())
                    .map(|step| {
                        let step = step % cycle;
                        if enabled {
                            pad.page(step / 16)[step % 16]
                        } else {
                            0
                        }
                    })
                    .collect()
            })
            .collect();
        return Some(Source {
            music: Arc::new(Music::Rhythm {
                rows,
                swing: rack.swing,
            }),
            roll_ticks: None,
        });
    }
    Some(Source {
        music: Arc::new(Music::Beat {
            steps: std::array::from_fn(|i| rack.pads[i].steps),
            swing: rack.swing,
        }),
        roll_ticks: None,
    })
}

// Mirror MidiStudio's v1 and the live synth's strict object shapes without
// instantiating an editor. Reject the entire preview on any invalid note.
fn roll(pattern: &Value) -> Option<Source> {
    if pattern.as_object()?.len() != 3
        || pattern["version"] != 1
        || pattern["instrument"] != "synth"
    {
        return None;
    }
    let midi = &pattern["midi"];
    let bars = midi.get("bars")?.as_u64()?;
    let tone = crate::midi::Tone::deserialize(midi.get("tone")?).ok()?;
    let list = midi.get("notes")?.as_array()?;
    if midi.as_object()?.len() != 7
        || midi["version"] != 1
        || !(1..=u64::from(rizz_engine::music::MAX_PATTERN_BARS)).contains(&bars)
        || midi.get("root")?.as_u64()? >= 12
        || !matches!(
            midi.get("step")?.as_u64()?,
            960 | 480 | 320 | 240 | 160 | 120
        )
        || !matches!(
            midi.get("scale")?.as_str()?,
            "Chromatic" | "Major" | "Minor" | "Dorian" | "Pentatonic"
        )
        || list.len() > MAX_NOTES
    {
        return None;
    }
    let ticks = bars * TICKS_PER_BAR as u64;
    let mut notes = Vec::with_capacity(list.len());
    for note in list {
        let tick = note.get("start")?.as_u64()?;
        let length = note.get("duration")?.as_u64()?;
        let key = note.get("key")?.as_u64()?;
        let velocity = note.get("velocity")?.as_u64()?;
        if note.as_object()?.len() != 4
            || tick >= ticks
            || !(1..=ticks - tick).contains(&length)
            || key >= 128
            || !(1..=127).contains(&velocity)
        {
            return None;
        }
        notes.push(NoteMark {
            tick: tick as u32,
            length: length as u32,
            key: key as u8,
            velocity: velocity as u8,
        });
    }
    notes.sort_by_key(|n| n.tick);
    Some(Source {
        music: Arc::new(Music::Roll {
            notes,
            tone: format!("{tone:?}"),
        }),
        roll_ticks: Some(ticks as u32),
    })
}
