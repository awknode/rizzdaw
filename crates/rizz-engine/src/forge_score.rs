//! Worker-side Forge score preparation. This checks score structure and
//! compiles note edges; a host must also verify the patch, render key and
//! backing media contents before activating a native slot (CR-014).

use crate::{instrument::Score, plan::rescale, synth::SynthBudget};
use rizz_core::{
    Clip, ClipId, ConstantTempoMap, Db, DeviceId, DeviceKind, Document, FadeShape, MediaId,
    Passthrough, Rgb, Samples, Ticks, TimeMap, Track, document::Blake3Hex,
};
use rizz_score_wire::{MAX_BYTES, MAX_CLIPS, MAX_ENTRY, field};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeSet;

/// Clip extension carrying the editable sources of a single compatibility print.
pub use rizz_score_wire::KEY;
const PATTERN: &str = "org.rizzdaw.pattern";
const MAX_NOTES: usize = 4096;

/// Absolute trimmed half-open frame interval; note_tick is the *original*
/// project tick before trimming. Lanes are zero-based; velocity is MIDI 1–127.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct CompiledNote {
    pub start: i64,
    pub off: i64,
    pub note_tick: i64,
    pub lane: u8,
    pub key: u8,
    pub velocity: u8,
}

/// The original passthrough object includes the pattern. There is no second
/// copy of the pattern that could disagree with it after an edit.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    id: ClipId,
    media: MediaId,
    native_rate: u32,
    start: Ticks,
    length: Ticks,
    source_offset: Samples,
    gain_db: Db,
    fade_in: Ticks,
    fade_out: Ticks,
    fade_shape: FadeShape,
    name: String,
    color: Option<Rgb>,
    passthrough: Map<String, Value>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Wire {
    version: u32,
    device: DeviceId,
    clips: Vec<Entry>,
    render_key: Blake3Hex,
}

/// Retain original editable sources as well as the render schedule. The
/// original clip order breaks ties for otherwise simultaneous notes.
#[derive(Debug)]
pub struct Prepared {
    pub clips: Vec<Clip>,
    pub notes: Vec<CompiledNote>,
    pub render_key: Blake3Hex,
    pub(crate) plan_cost: usize,
}

const INVALID: &str = "Invalid Forge source clip";
const BACKING: &str = "Edited or unavailable Forge compatibility print";
const LIMIT: &str = "Forge score exceeds its size or note budget";

fn object(clip: &Clip, limit: usize) -> Result<Map<String, Value>, &'static str> {
    let text = clip.passthrough().as_json().ok_or(INVALID)?;
    if text.len() > limit {
        return Err(LIMIT);
    }
    serde_json::from_str(text).map_err(|_| INVALID)
}

// A serde Value drops spacing and normalizes escapes. Bound each original
// JSON object before constructing its typed representation, including for
// in-memory paste/duplicate operations that did not go through persistence.
struct RawScore<'a> {
    score: &'a str,
    pattern: bool,
    device: DeviceId,
    clips: Vec<&'a str>,
}

fn raw_score(clip: &Clip) -> Result<RawScore<'_>, &'static str> {
    let text = clip.passthrough().as_json().ok_or(BACKING)?;
    if text.len() > MAX_BYTES + MAX_ENTRY {
        return Err(LIMIT);
    }
    let score = field(text, KEY).map_err(|_| BACKING)?.ok_or(BACKING)?;
    let clips = rizz_score_wire::entries(score).map_err(|_| LIMIT)?;
    let pattern = field(text, PATTERN).map_err(|_| INVALID)?.is_some();
    if field(score, "version") != Ok(Some("1")) {
        return Err(INVALID);
    }
    let id = field(score, "device")
        .map_err(|_| INVALID)?
        .ok_or(INVALID)?;
    let device = serde_json::from_str(id).map_err(|_| INVALID)?;
    Ok(RawScore {
        score,
        pattern,
        device,
        clips,
    })
}

impl Entry {
    fn source(&self) -> Result<Clip, &'static str> {
        // Clip::end and check_fades add ticks. Reject overflow *before* either
        // is called; the input is untrusted even on an otherwise valid track.
        self.start
            .get()
            .checked_add(self.length.get())
            .ok_or(INVALID)?;
        self.fade_in
            .get()
            .checked_add(self.fade_out.get())
            .ok_or(INVALID)?;
        if self.passthrough.contains_key(KEY) || !self.passthrough.contains_key(PATTERN) {
            return Err(INVALID);
        }
        let json = serde_json::to_string(&self.passthrough).map_err(|_| INVALID)?;
        Clip::new(self.id, self.media, self.start, self.length)
            .and_then(|c| c.with_source_offset(self.source_offset))
            .and_then(|c| c.with_gain_db(self.gain_db))
            .and_then(|c| c.with_fades(self.fade_in, self.fade_out, self.fade_shape))
            .map(|c| {
                c.with_color(self.color)
                    .with_name(&self.name)
                    .with_passthrough(Passthrough::from_json(json))
            })
            .map_err(|_| INVALID)
    }
}

impl Wire {
    fn compile(
        &self,
        doc: &Document,
        map: &ConstantTempoMap,
        backing: MediaId,
        occupied: &BTreeSet<ClipId>,
        fx: &crate::midi_fx::Resolved,
    ) -> Result<Prepared, &'static str> {
        if self.version != 1 || self.clips.is_empty() || self.clips.len() > MAX_CLIPS {
            return Err(INVALID);
        }
        let mut ids = BTreeSet::new();
        let mut remaining = MAX_NOTES;
        let mut clips = Vec::with_capacity(self.clips.len());
        let mut notes = Vec::new();
        for entry in &self.clips {
            if serde_json::to_vec(entry).map_err(|_| INVALID)?.len() > MAX_ENTRY {
                return Err(LIMIT);
            }
            if !ids.insert(entry.id) || occupied.contains(&entry.id) || entry.media == backing {
                return Err("Repeated Forge source identity or recursive backing reference");
            }
            let media = doc.media().get(&entry.media).ok_or(INVALID)?;
            if media.native_rate() != entry.native_rate || entry.native_rate == 0 {
                return Err(INVALID);
            }
            let clip = entry.source()?;
            let src = rescale(
                clip.source_offset().get(),
                map.sample_rate(),
                entry.native_rate,
            );
            if map.ticks_to_samples(clip.end()).get() > i64::from(map.sample_rate()) * 3600
                || clip.source_offset().get() as u64 > media.length_frames()
            {
                return Err(INVALID);
            }
            let mut pattern = SynthBudget::parse(&clip, map, src, fx)?.ok_or(INVALID)?;
            // Charge the larger of encoded and emitted counts before trimming.
            remaining = remaining.checked_sub(pattern.cost).ok_or(LIMIT)?;
            Score::place(&mut pattern.notes, &clip, map, src);
            notes.extend(pattern.notes);
            clips.push(clip);
        }
        // An earlier clip can contain a note later than the next clip's
        // first note. Allocate lanes only after the global stable sort.
        notes.sort_by_key(|n| n.start);
        let mut score = Score::default();
        score.allocate(notes)?;
        score.finish();
        let notes: Vec<_> = score
            .onsets()
            .map(|(lane, n)| CompiledNote {
                start: n.start,
                off: n.off,
                note_tick: n.note_tick,
                lane,
                key: n.key,
                velocity: n.velocity,
            })
            .collect();
        Ok(Prepared {
            // Existing projects reserve only audible edges. An active chain
            // additionally pays for the full expansion, even behind a trim.
            plan_cost: if fx.active() {
                MAX_NOTES - remaining
            } else {
                notes.len()
            },
            clips,
            notes,
            render_key: self.render_key.clone(),
        })
    }
}

/// All document identities plus any nested ID that has multiple owners.
/// Compute before eligibility checks: a disabled slot, an orphaned wrapper
/// or a stale print must not change which of two ambiguous scores wins.
pub(crate) fn blocked_ids(doc: &Document) -> BTreeSet<ClipId> {
    let mut blocked = BTreeSet::from([ClipId::from_uuid(doc.meta().id.as_uuid())]);
    blocked.extend(doc.media().keys().map(|id| ClipId::from_uuid(id.as_uuid())));
    let mut nested = BTreeSet::new();
    for track in doc.tracks() {
        blocked.insert(ClipId::from_uuid(track.id().as_uuid()));
        if let Some(slot) = track.native_instrument() {
            blocked.insert(ClipId::from_uuid(slot.id.as_uuid()));
        }
        for clip in track.clips() {
            blocked.insert(clip.id());
            let Some(text) = clip.passthrough().as_json() else {
                continue;
            };
            if !text.contains(KEY) && !text.contains("\\u") {
                continue;
            }
            let Ok(score) = raw_score(clip) else {
                continue;
            };
            // Include device references even while the slot is still opaque
            // during load. Only nested clip IDs introduce new definitions.
            blocked.insert(ClipId::from_uuid(score.device.as_uuid()));
            #[derive(Deserialize)]
            struct Identity {
                id: ClipId,
            }
            for entry in score.clips {
                if let Ok(Identity { id }) = serde_json::from_str(entry)
                    && !nested.insert(id)
                {
                    blocked.insert(id);
                }
            }
        }
    }
    for device in doc
        .tracks()
        .iter()
        .flat_map(|t| t.devices())
        .chain(doc.master().devices())
    {
        blocked.insert(ClipId::from_uuid(device.id().as_uuid()));
        if let DeviceKind::Clap { instance, .. } = device.kind() {
            blocked.insert(ClipId::from_uuid(instance.as_uuid()));
        }
    }
    blocked
}

/// Prepare the single wrapper on a dedicated track. The project namespace is
/// checked even for single-track edits. `occupied` is for any additional IDs
/// reserved by a caller staging several operations outside the document.
///
/// # Errors
/// Use the entire compatibility print on failure. Never play a partial score.
pub fn read(
    doc: &Document,
    track: &Track,
    device: DeviceId,
    map: &ConstantTempoMap,
    occupied: &mut BTreeSet<ClipId>,
) -> Result<Prepared, &'static str> {
    let mut blocked = blocked_ids(doc);
    blocked.extend(occupied.iter().copied());
    let fx = crate::midi_fx::Resolved::read(doc, track).map_err(|_| "Invalid MIDI effects")?;
    let result = read_indexed(doc, track, device, map, &blocked, &fx)?;
    occupied.extend(result.clips.iter().map(Clip::id));
    Ok(result)
}

pub(crate) fn read_indexed(
    doc: &Document,
    track: &Track,
    device: DeviceId,
    map: &ConstantTempoMap,
    blocked: &BTreeSet<ClipId>,
    fx: &crate::midi_fx::Resolved,
) -> Result<Prepared, &'static str> {
    let [wrapper] = track.clips() else {
        return Err(BACKING);
    };
    let print = doc.media().get(&wrapper.media()).ok_or(BACKING)?;
    if wrapper.start() != Ticks::ZERO
        || wrapper.source_offset() != Samples::ZERO
        || wrapper.gain_db() != Db::UNITY
        || wrapper.fade_in() != Ticks::ZERO
        || wrapper.fade_out() != Ticks::ZERO
        || print.channels() != 2
        || print.native_rate() == 0
        || print.length_frames() > u64::from(print.native_rate()) * 3600
        || print.length_frames() > (2_u64 << 30) / 8
    {
        return Err(BACKING);
    }
    let native = ConstantTempoMap::new(map.tempo(), print.native_rate()).map_err(|_| BACKING)?;
    if native.ticks_to_samples(wrapper.length()).get() != print.length_frames() as i64 {
        return Err(BACKING);
    }
    let raw = raw_score(wrapper)?;
    if raw.pattern || raw.device != device {
        return Err(BACKING);
    }
    let wire: Wire = serde_json::from_str(raw.score).map_err(|_| INVALID)?;
    // A caller can supply a new track that isn't in the document yet.
    if wire.clips.iter().any(|entry| {
        entry.id == wrapper.id()
            || entry.id.as_uuid() == device.as_uuid()
            || entry.id.as_uuid() == track.id().as_uuid()
    }) {
        return Err("Repeated Forge source identity");
    }
    wire.compile(doc, map, wrapper.media(), blocked, fx)
}

/// Build the editable extension for a newly rendered print. Pass original
/// source clips, in order, and the digest computed by the print worker.
///
/// # Errors
/// Missing original media, absent patterns, unsupported data or oversized score.
pub fn extension(
    doc: &Document,
    device: DeviceId,
    clips: &[Clip],
    render_key: Blake3Hex,
) -> Result<Value, &'static str> {
    if clips.is_empty() || clips.len() > MAX_CLIPS {
        return Err(LIMIT);
    }
    let mut entries = Vec::with_capacity(clips.len());
    let mut remaining = MAX_BYTES;
    for c in clips {
        let entry = Entry {
            id: c.id(),
            media: c.media(),
            native_rate: doc.media().get(&c.media()).ok_or(INVALID)?.native_rate(),
            start: c.start(),
            length: c.length(),
            source_offset: c.source_offset(),
            gain_db: c.gain_db(),
            fade_in: c.fade_in(),
            fade_out: c.fade_out(),
            fade_shape: c.fade_shape(),
            name: c.name().to_owned(),
            color: c.color(),
            passthrough: object(c, MAX_ENTRY)?,
        };
        let bytes = serde_json::to_vec(&entry).map_err(|_| INVALID)?.len();
        if bytes > MAX_ENTRY {
            return Err(LIMIT);
        }
        remaining = remaining.checked_sub(bytes).ok_or(LIMIT)?;
        entry.source()?;
        entries.push(entry);
    }
    let wire = Wire {
        version: 1,
        device,
        clips: entries,
        render_key,
    };
    if serde_json::to_vec(&wire).map_err(|_| INVALID)?.len() > MAX_BYTES {
        return Err(LIMIT);
    }
    serde_json::to_value(wire).map_err(|_| INVALID)
}
