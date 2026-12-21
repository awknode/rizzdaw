//! Worker-side Forge score preparation. This checks score structure and
//! compiles note edges. CR-014 wrappers additionally require render-key and
//! backing media verification. Only explicitly marked MIDI tracks omit a print.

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
pub const LIVE_MIDI_KEY: &str = "org.rizzdaw.live-midi";
const PATTERN: &str = "org.rizzdaw.pattern";
const FORGE: &str = "org.rizzdaw.forge";
const MAX_NOTES: usize = 4096;

/// Sample-space placement for inspecting archived notes, including partial
/// ticks at either edge. Build once per clip, not once per note.
pub struct MidiPlacement<'a> {
    clock: crate::synth::PatternClock<'a>,
    map: &'a ConstantTempoMap,
    src: i64,
    start: i64,
    end: i64,
}

impl<'a> MidiPlacement<'a> {
    /// A whole-tick translation exists only when the source begins exactly
    /// on the recovered clock. Do not move a pasted attack by rounding a slip.
    pub fn aligned_offset(&self) -> Option<i64> {
        let tick = self.map.samples_to_ticks(Samples(self.src)).get();
        (self.clock.frame(tick)? == self.src).then_some(tick)
    }

    pub fn new(clip: &Clip, map: &'a ConstantTempoMap, native_rate: u32) -> Option<Self> {
        if native_rate == 0 {
            return None;
        }
        let src = rescale(clip.source_offset().get(), map.sample_rate(), native_rate);
        Some(Self {
            clock: crate::synth::PatternClock::new(clip, map, src)?,
            map,
            src,
            start: map.ticks_to_samples(clip.start()).get(),
            end: map.ticks_to_samples(clip.end()).get(),
        })
    }

    fn span(&self, tick: i64, duration: i64) -> Option<(i64, i64, bool)> {
        let frame = |t| {
            self.start
                .checked_add(self.clock.frame(t)?.checked_sub(self.src)?)
        };
        let on = frame(tick)?;
        let off = frame(tick.checked_add(duration)?)?;
        let first = on.max(self.start);
        let last = off.min(self.end);
        (first < last).then_some((first, last, on < self.start || off > self.end))
    }

    /// Half-open project frames before mixer latency. Preserve partial
    /// ticks at both cuts; a whole-tick editing window cannot represent them.
    pub fn scheduled_frames(&self, tick: i64, duration: i64) -> Option<std::ops::Range<i64>> {
        let (first, end, _) = self.span(tick, duration)?;
        Some(first..end)
    }

    /// The written attack survives the placement. A sustain that starts
    /// before the source trim can sound without contributing an attack.
    pub fn scheduled_attack(&self, tick: i64, duration: i64) -> Option<Samples> {
        let (first, _, _) = self.span(tick, duration)?;
        (self.clock.frame(tick)? >= self.src).then_some(Samples(first))
    }

    /// Source ticks for drawing the part of a viewport reached by playback.
    /// Interpolate only inside the two edge ticks, using the actual rounded
    /// sample clock. Never use the display coordinates for scheduling.
    pub fn visible_source_ticks(&self, view: std::ops::Range<i64>) -> Option<std::ops::Range<f64>> {
        if view.start < 0 || view.is_empty() {
            return None;
        }
        let first = self.clock.frame(view.start)?;
        let last = self.clock.frame(view.end)?;
        let edge = |frame: i64| -> Option<f64> {
            if frame <= first {
                return Some(view.start as f64);
            }
            if frame >= last {
                return Some(view.end as f64);
            }
            let (mut a, mut b) = (view.start, view.end);
            while b - a > 1 {
                let mid = a + (b - a) / 2;
                if self.clock.frame(mid)? <= frame {
                    a = mid;
                } else {
                    b = mid;
                }
            }
            let lower = self.clock.frame(a)?;
            let upper = self.clock.frame(b)?;
            (upper > lower).then(|| a as f64 + (frame - lower) as f64 / (upper - lower) as f64)
        };
        let end = self.src.checked_add(self.end.checked_sub(self.start)?)?;
        Some(edge(self.src)?..edge(end)?)
    }

    /// None means no scheduled frames. A clipped sustain still counts as
    /// played, unlike a placement edit which requires the entire duration.
    pub fn played(&self, tick: i64, duration: i64) -> Option<(Samples, bool)> {
        let (first, _, shortened) = self.span(tick, duration)?;
        Some((Samples(first), shortened))
    }

    /// First project tick at or after the exclusive end of a sounding note.
    /// A clip starting on this tick cannot overlap the note, including slips.
    pub fn release_tick(&self, tick: i64, duration: i64) -> Option<i64> {
        let (_, end, _) = self.span(tick, duration)?;
        let near = self.map.samples_to_ticks(Samples(end));
        near.get()
            .checked_add(i64::from(self.map.ticks_to_samples(near).get() < end))
    }

    /// The transport accepts whole ticks. Never round past the first frame
    /// of a short attack when the source offset is between ticks.
    pub fn seek_tick(&self, tick: i64, duration: i64) -> Option<i64> {
        let (first, _) = self.played(tick, duration)?;
        let near = self.map.samples_to_ticks(first);
        Some(near.get() - i64::from(self.map.ticks_to_samples(near).get() > first.get()))
    }
}

/// Fully playable source ticks for a pattern placement. An onset may be at
/// `start`; a release may equal `end`. Do not round a partial edge outward.
/// This is an editing bound, not a reason to discard archived notes.
#[must_use]
pub fn midi_tick_window(
    clip: &Clip,
    map: &ConstantTempoMap,
    native_rate: u32,
    ticks: i64,
) -> Option<std::ops::Range<i64>> {
    if native_rate == 0 || ticks <= 0 {
        return None;
    }
    let src = rescale(clip.source_offset().get(), map.sample_rate(), native_rate);
    let duration = map
        .ticks_to_samples(clip.end())
        .get()
        .checked_sub(map.ticks_to_samples(clip.start()).get())?;
    let end = src.checked_add(duration)?;
    if duration <= 0 {
        return None;
    }
    if src == 0 {
        return Some(0..ticks.min(clip.length().get()));
    }
    let clock = crate::synth::PatternClock::new(clip, map, src)?;
    // Monotonic endpoint searches, including offsets between tick edges.
    let lower = |frame: i64| -> Option<i64> {
        let (mut lo, mut hi) = (0, ticks);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if clock.frame(mid)? < frame {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        Some(lo)
    };
    let first = lower(src)?;
    let mut last = lower(end)?;
    if clock.frame(last)? > end {
        last = last.checked_sub(1)?;
    }
    (first < last).then_some(first..last)
}

#[test]
fn midi_tick_window_preserves_sub_tick_slips_across_rates() {
    let map = ConstantTempoMap::new(rizz_core::TempoBpm::new(120.).unwrap(), 48_000).unwrap();
    // 44,100 native frames are 1,920 ticks. The adjacent native frames
    // become +/- one playback sample, insufficient for one more whole tick.
    let clip = Clip::new(ClipId::new(), MediaId::new(), Ticks(3000), Ticks(960)).unwrap();
    for (src, expected) in [
        (44_099, 1920..2879),
        (44_100, 1920..2880),
        (44_101, 1921..2880),
    ] {
        let slipped = clip.clone().with_source_offset(Samples(src)).unwrap();
        let placement = MidiPlacement::new(&slipped, &map, 44_100).unwrap();
        let shift = (src - 44_100) as f64 / 25.;
        let visible = placement.visible_source_ticks(0..3840).unwrap();
        assert!((visible.start - (1920. + shift)).abs() < 1e-9);
        assert!((visible.end - (2880. + shift)).abs() < 1e-9);
        assert_eq!(placement.visible_source_ticks(0..960), Some(960.0..960.0));
        assert_eq!(
            placement.visible_source_ticks(2100..2200),
            Some(2100.0..2200.0)
        );
        assert_eq!(
            placement.visible_source_ticks(3100..3840),
            Some(3100.0..3100.0)
        );
        assert_eq!(placement.aligned_offset(), (src == 44_100).then_some(1920));
        assert_eq!(
            placement.release_tick(1921, 10),
            Some(if src < 44_100 { 3012 } else { 3011 })
        );
        assert_eq!(placement.release_tick(2870, 24), Some(3960));
        let start = 98_975 + (44_100 - src);
        assert_eq!(placement.scheduled_frames(2879, 10), Some(start..99_000));
        assert_eq!(
            placement.scheduled_frames(1920, 1),
            Some(75_000.max(75_000 + (44_100 - src))..75_025 + (44_100 - src))
        );
        assert_eq!(placement.release_tick(0, 120), None);
        assert_eq!(
            midi_tick_window(&slipped, &map, 44_100, 3840),
            Some(expected)
        );
        assert_eq!(midi_tick_window(&slipped, &map, 44_100, 960), None);
    }
}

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
}

const INVALID: &str = "Invalid Forge source clip";
const BACKING: &str = "Edited or unavailable Forge compatibility print";
const LIMIT: &str = "Forge score exceeds its size or note budget";

/// Opt in only for the exact, unique v1 integer token. A boolean, string,
/// floating point value or unknown version must never bypass print checks.
pub fn live_midi(track: &Track) -> bool {
    checked_live_midi(track) == Ok(true)
}

/// Loading for playback or export must distinguish an absent marker (legacy
/// track) from a malformed one (no safe choice of instrument).
///
/// # Errors
/// Reject an ambiguous extension object or any marker other than integer v1.
pub fn checked_live_midi(track: &Track) -> Result<bool, &'static str> {
    let Some(raw) = track.passthrough().as_json() else {
        return Ok(false);
    };
    match field(raw, LIVE_MIDI_KEY) {
        Ok(None) => Ok(false),
        Ok(Some("1")) => Ok(true),
        _ => Err("Unsupported live MIDI version"),
    }
}

// During persistence admission the slot is still in passthrough. After
// promotion (including in-memory edits) the typed patch is authoritative.
fn live_patch(track: &Track) -> Option<Value> {
    let raw = if let Some(slot) = track.native_instrument() {
        slot.patch_json.as_str()
    } else {
        let slot = field(track.passthrough().as_json()?, FORGE).ok()??;
        field(slot, "patch").ok()??
    };
    if raw.len() > rizz_core::NativeInstrumentSlot::MAX_PATCH_BYTES {
        return None;
    }
    serde_json::from_str(raw).ok()
}

/// After codec admission, a direct instrument must be typed. Legacy prints
/// may remain opaque; only marked MIDI would otherwise play the clip synth.
///
/// # Errors
/// Report a malformed marker or an unverified direct slot, including a
/// bounded label for recovery. Never use the label to substitute a sound.
pub fn checked_live_slot(track: &Track) -> Result<bool, String> {
    let marker = checked_live_midi(track);
    match marker {
        Ok(false) => return Ok(false),
        Ok(true) if track.native_instrument().is_some() => return Ok(true),
        _ => {}
    }
    let patch = live_patch(track).unwrap_or_default();
    let label = patch["preset"]
        .as_str()
        .map(|name| format!(" preset {:?}", name.chars().take(64).collect::<String>()))
        .unwrap_or_default();
    let reason = match marker {
        Err(reason) => reason,
        Ok(_)
            if crate::forge_patch::unresolved_preset(
                patch["preset"].as_str(),
                patch["set"].as_object().is_some_and(Map::is_empty),
            ) =>
        {
            crate::forge_patch::EMPTY_PRESET
        }
        Ok(_) => "Missing or unsupported Forge instrument or MIDI data",
    };
    Err(format!(
        "cannot verify live MIDI instrument on track {:?} (Forge{label}): {reason}. Restore the complete instrument and MIDI from a backup or reopen in a compatible version. Original preserved.",
        track.name()
    ))
}

/// Ordinary editable clips keep their own identities and may be empty. No
/// synthetic wrapper, temporary backing media or invented print key is needed.
pub(crate) fn compile_live_midi(
    doc: &Document,
    track: &Track,
    map: &ConstantTempoMap,
) -> Result<Vec<CompiledNote>, &'static str> {
    if !live_midi(track) || track.clips().len() > MAX_CLIPS {
        return Err(INVALID);
    }
    let mut score = Schedule::default();
    for clip in track.clips() {
        let raw = clip.passthrough().as_json().ok_or(INVALID)?;
        if raw.len() > MAX_BYTES
            || field(raw, KEY) != Ok(None)
            || field(raw, PATTERN).map_err(|_| INVALID)?.is_none()
        {
            return Err(INVALID);
        }
        score.add(doc, clip, map)?;
    }
    score.finish()
}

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
    ) -> Result<Prepared, &'static str> {
        if self.version != 1 || self.clips.is_empty() || self.clips.len() > MAX_CLIPS {
            return Err(INVALID);
        }
        let mut ids = BTreeSet::new();
        let mut clips = Vec::with_capacity(self.clips.len());
        let mut score = Schedule::default();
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
            score.add(doc, &clip, map)?;
            clips.push(clip);
        }
        Ok(Prepared {
            clips,
            notes: score.finish()?,
            render_key: self.render_key.clone(),
        })
    }
}

#[derive(Default)]
struct Schedule {
    encoded: usize,
    notes: Vec<crate::synth::Note>,
}

impl Schedule {
    fn add(
        &mut self,
        doc: &Document,
        clip: &Clip,
        map: &ConstantTempoMap,
    ) -> Result<(), &'static str> {
        let media = doc.media().get(&clip.media()).ok_or(INVALID)?;
        if media.native_rate() == 0
            || clip
                .start()
                .get()
                .checked_add(clip.length().get())
                .is_none()
            || map.ticks_to_samples(clip.end()).get() > i64::from(map.sample_rate()) * 3600
            || clip.source_offset().get() as u64 > media.length_frames()
        {
            return Err(INVALID);
        }
        let src = rescale(
            clip.source_offset().get(),
            map.sample_rate(),
            media.native_rate(),
        );
        let (_, mut pattern, _) = SynthBudget::parse(clip, map, src).ok_or(INVALID)?;
        // Count encoded notes, even if a later trim hides them all.
        self.encoded += pattern.len();
        if self.encoded > MAX_NOTES {
            return Err(LIMIT);
        }
        Score::place(&mut pattern, clip, map, src);
        self.notes.extend(pattern);
        Ok(())
    }

    fn finish(mut self) -> Result<Vec<CompiledNote>, &'static str> {
        // An earlier clip can contain a note later than the next clip's
        // first note. Allocate lanes only after the global stable sort.
        self.notes.sort_by_key(|n| n.start);
        let mut score = Score::default();
        score.allocate(self.notes)?;
        score.finish();
        let notes = score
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
        Ok(notes)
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
    let result = read_indexed(doc, track, device, map, &blocked)?;
    occupied.extend(result.clips.iter().map(Clip::id));
    Ok(result)
}

pub(crate) fn read_indexed(
    doc: &Document,
    track: &Track,
    device: DeviceId,
    map: &ConstantTempoMap,
    blocked: &BTreeSet<ClipId>,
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
    wire.compile(doc, map, wrapper.media(), blocked)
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
