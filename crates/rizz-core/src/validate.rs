//! Whole-document validation (SPEC §3.2 invariants; validation part of R-DOC-01).
//!
//! [`validate`] never fails and never mutates; it returns every problem found.
//! Persistence (T-12) refuses to open documents with [`Severity::Error`]
//! issues; warnings are shown and handled at plan compile time (e.g. source
//! ranges are clamped, §3.2).

use std::collections::HashSet;
use std::fmt;

use uuid::Uuid;

use crate::document::{
    Clip, DeviceKind, DeviceSlot, Document, MAX_CLIP_GAIN_DB, MAX_VOLUME_DB, check_fades,
};
use crate::ids::{ClipId, DeviceId, MediaId, TrackId};
use crate::time::{ConstantTempoMap, TimeMap};

/// Issue severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    /// Informational; the document is usable as is.
    Warning,
    /// The document violates a §3.2 invariant.
    Error,
}

/// Where an issue was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Location {
    /// The document itself (tempo, loop, ...).
    Document,
    /// A track.
    Track(TrackId),
    /// A clip on a track.
    Clip(TrackId, ClipId),
    /// A device on a track (`Some`) or on the master bus (`None`).
    Device(Option<TrackId>, DeviceId),
    /// The master bus.
    Master,
    /// A media pool entry.
    Media(MediaId),
}

/// The kind of problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IssueKind {
    /// Clip `length <= 0`.
    ClipLengthNotPositive,
    /// Clip start < 0.
    ClipStartNegative,
    /// Negative fade or `fade_in + fade_out > length`.
    FadesExceedLength,
    /// `source_offset < 0`.
    SourceOffsetNegative,
    /// `source_offset + clip sample length > media length` (warning; clamped
    /// at plan compile time).
    SourceRangeExceedsMedia,
    /// A clip references a `MediaId` that is not in the media pool.
    MissingMedia,
    /// An ID occurs more than once (across all entity kinds).
    DuplicateId,
    /// A native source has no patch or exceeds the encoded byte limit.
    NativePatchSize,
    /// A media pool key differs from the entry's own id.
    MediaKeyMismatch,
    /// Media with zero channels or zero native rate.
    MediaInvalid,
    /// Clips not sorted by start.
    ClipsNotSorted,
    /// Track/master volume above +6 dB.
    VolumeOutOfRange,
    /// Clip gain above +24 dB.
    GainOutOfRange,
    /// Pan outside `[-1, 1]` or NaN.
    PanOutOfRange,
    /// Loop range not `0 <= start < end`.
    LoopRangeInvalid,
    /// Loop enabled without a loop range (warning).
    LoopEnabledWithoutRange,
}

/// One validation finding.
#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    /// Severity.
    pub severity: Severity,
    /// What is wrong.
    pub kind: IssueKind,
    /// Where.
    pub location: Location,
    /// Human-readable description.
    pub message: String,
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sev = match self.severity {
            Severity::Warning => "warning",
            Severity::Error => "error",
        };
        write!(f, "{sev}: {} ({:?})", self.message, self.location)
    }
}

/// Whether any issue is an error.
#[must_use]
pub fn has_errors(issues: &[Issue]) -> bool {
    issues.iter().any(|i| i.severity == Severity::Error)
}

struct Ctx {
    issues: Vec<Issue>,
    seen: HashSet<Uuid>,
}

impl Ctx {
    fn push(&mut self, severity: Severity, kind: IssueKind, location: Location, message: String) {
        self.issues.push(Issue {
            severity,
            kind,
            location,
            message,
        });
    }
    fn err(&mut self, kind: IssueKind, location: Location, message: String) {
        self.push(Severity::Error, kind, location, message);
    }
    fn id(&mut self, id: Uuid, location: Location) {
        if !self.seen.insert(id) {
            self.err(
                IssueKind::DuplicateId,
                location,
                format!("duplicate id {id}"),
            );
        }
    }
}

/// Checks every §3.2 invariant and returns all issues (empty = valid).
///
/// Checked: clip `length > 0`; clip start >= 0; fades >= 0 and
/// `fade_in + fade_out <= length`; `source_offset >= 0`; source range within
/// media length (warning); unique IDs (tracks, clips, devices, media, plugin
/// instances, all in one namespace); every clip's `MediaId` exists; media
/// key/id consistency and sanity; clips sorted by start; volume, gain and pan
/// ranges; loop range sanity.
#[must_use]
pub fn validate(doc: &Document) -> Vec<Issue> {
    let mut cx = Ctx {
        issues: Vec::new(),
        seen: HashSet::new(),
    };

    if let Some((s, e)) = doc.loop_range {
        if s.get() < 0 || s >= e {
            cx.err(
                IssueKind::LoopRangeInvalid,
                Location::Document,
                format!("loop range [{s}, {e}) is invalid"),
            );
        }
    } else if doc.loop_enabled {
        cx.push(
            Severity::Warning,
            IssueKind::LoopEnabledWithoutRange,
            Location::Document,
            "loop is enabled but no loop range is set".into(),
        );
    }

    for (key, m) in &doc.media {
        let loc = Location::Media(*key);
        if *key != m.id {
            cx.err(
                IssueKind::MediaKeyMismatch,
                loc,
                format!("media pool key {key} differs from entry id {}", m.id),
            );
        }
        cx.id(m.id.as_uuid(), loc);
        if m.channels == 0 || m.native_rate == 0 {
            cx.err(
                IssueKind::MediaInvalid,
                loc,
                "media has zero channels or zero sample rate".into(),
            );
        }
    }

    for track in &doc.tracks {
        let tid = track.id;
        cx.id(tid.as_uuid(), Location::Track(tid));
        check_volume(&mut cx, track.volume_db.get(), Location::Track(tid));
        if !(-1.0..=1.0).contains(&track.pan) {
            cx.err(
                IssueKind::PanOutOfRange,
                Location::Track(tid),
                format!("pan {} is outside [-1, 1]", track.pan),
            );
        }
        if track.clips.windows(2).any(|w| w[0].start > w[1].start) {
            cx.err(
                IssueKind::ClipsNotSorted,
                Location::Track(tid),
                "clips are not sorted by start".into(),
            );
        }
        for clip in &track.clips {
            check_clip(&mut cx, doc, tid, clip);
        }
        if let Some(slot) = track.native_instrument() {
            let loc = Location::Device(Some(tid), slot.id);
            cx.id(slot.id.as_uuid(), loc);
            if !slot.bounded() {
                cx.err(
                    IssueKind::NativePatchSize,
                    loc,
                    "Invalid native patch size".into(),
                );
            }
        }
        for dev in &track.devices {
            check_device(&mut cx, Some(tid), dev);
        }
    }

    check_volume(&mut cx, doc.master.volume_db.get(), Location::Master);
    for dev in &doc.master.devices {
        check_device(&mut cx, None, dev);
    }

    cx.issues
}

fn check_volume(cx: &mut Ctx, db: f32, loc: Location) {
    if db.is_nan() || db > MAX_VOLUME_DB {
        cx.err(
            IssueKind::VolumeOutOfRange,
            loc,
            format!("volume {db} dB is outside [-inf, {MAX_VOLUME_DB}]"),
        );
    }
}

fn check_device(cx: &mut Ctx, track: Option<TrackId>, dev: &DeviceSlot) {
    let loc = Location::Device(track, dev.id);
    cx.id(dev.id.as_uuid(), loc);
    if let DeviceKind::Clap { instance, .. } = &dev.kind {
        cx.id(instance.as_uuid(), loc);
    }
}

fn check_clip(cx: &mut Ctx, doc: &Document, tid: TrackId, clip: &Clip) {
    let loc = Location::Clip(tid, clip.id);
    cx.id(clip.id.as_uuid(), loc);
    if clip.length.get() <= 0 {
        cx.err(
            IssueKind::ClipLengthNotPositive,
            loc,
            format!("clip length {} must be > 0", clip.length),
        );
    }
    if clip.start.get() < 0 {
        cx.err(
            IssueKind::ClipStartNegative,
            loc,
            format!("clip start {} must be >= 0", clip.start),
        );
    }
    if check_fades(clip.fade_in, clip.fade_out, clip.length).is_err() {
        cx.err(
            IssueKind::FadesExceedLength,
            loc,
            format!(
                "fades {} + {} do not fit clip length {}",
                clip.fade_in, clip.fade_out, clip.length
            ),
        );
    }
    let g = clip.gain_db.get();
    if g.is_nan() || g > MAX_CLIP_GAIN_DB {
        cx.err(
            IssueKind::GainOutOfRange,
            loc,
            format!("clip gain {g} dB is outside [-inf, {MAX_CLIP_GAIN_DB}]"),
        );
    }
    if clip.source_offset.get() < 0 {
        cx.err(
            IssueKind::SourceOffsetNegative,
            loc,
            format!("source offset {} must be >= 0", clip.source_offset),
        );
    }
    match doc.media.get(&clip.media) {
        None => cx.err(
            IssueKind::MissingMedia,
            loc,
            format!("clip references missing media {}", clip.media),
        ),
        Some(m) => {
            // Clip sample length at the media's native rate (§3.2).
            if let Ok(map) = ConstantTempoMap::new(doc.tempo, m.native_rate) {
                let len = map.ticks_to_samples(clip.length).get();
                let end = i128::from(clip.source_offset.get().max(0)) + i128::from(len.max(0));
                if end > i128::from(m.length_frames) {
                    cx.push(
                        Severity::Warning,
                        IssueKind::SourceRangeExceedsMedia,
                        loc,
                        format!(
                            "source range ends at frame {end} but media has {} frames; it will be clamped",
                            m.length_frames
                        ),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::*;
    use crate::ids::*;
    use crate::time::{Samples, TempoBpm, Ticks};
    use std::sync::Arc;

    /// A valid two-track document with one clip, devices on track and master.
    fn sample() -> (Document, MediaId) {
        let media_id = MediaId::new();
        // 2 s at 48 kHz = 4 beats at 120 BPM = 3840 ticks.
        let media = MediaRef::new(
            media_id,
            "C:/audio/kick.wav",
            Blake3Hex::new("0f".repeat(32)).unwrap(),
            2,
            48_000,
            96_000,
        )
        .unwrap()
        .with_path_relative(Some("kick.wav".into()));
        let clip = Clip::new(ClipId::new(), media_id, Ticks(0), Ticks(3840))
            .unwrap()
            .with_fades(Ticks(480), Ticks(480), FadeShape::EqualPower)
            .unwrap()
            .with_gain_db(Db::new(-3.0).unwrap())
            .unwrap()
            .with_name("Kick")
            .with_color(Some(Rgb::new(0xFF, 0x4D, 0x8D)));
        let filter = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Filter))
            .with_params(
                ParamValues::new()
                    .with("freq_hz", 1000.0)
                    .with("q", std::f32::consts::FRAC_1_SQRT_2),
            );
        let plugin = DeviceSlot::new(
            DeviceId::new(),
            DeviceKind::Clap {
                plugin_id: "com.example.gain".into(),
                plugin_name: "Example Gain".into(),
                instance: PluginInstanceId::new(),
                state: Some(Blob::new(vec![1u8, 2, 3])),
            },
        );
        let t1 = Track::new(TrackId::new(), "Drums", Rgb::new(0xFF, 0x4D, 0x8D))
            .with_clip(Arc::new(clip))
            .with_devices(vec![Arc::new(filter), Arc::new(plugin)])
            .with_volume_db(Db::NEG_INF)
            .unwrap()
            .with_pan(-0.5)
            .unwrap()
            .with_mute(true);
        let t2 = Track::new(TrackId::new(), "Bass", Rgb::new(0, 128, 255)).with_solo(true);
        let master = MasterBus::new().with_devices(vec![Arc::new(DeviceSlot::new(
            DeviceId::new(),
            DeviceKind::Builtin(BuiltinKind::Compressor),
        ))]);
        let doc = Document::new(ProjectMeta::new(
            ProjectId::new(),
            "My Song",
            "2026-12-11T10:00:00Z",
            "0.1.0",
        ))
        .with_tempo(TempoBpm::new(120.0).unwrap())
        .with_loop(Some((Ticks(0), Ticks(15_360))), false)
        .unwrap()
        .with_media(Arc::new(media))
        .with_track(Arc::new(t1))
        .with_track(Arc::new(t2))
        .with_master(Arc::new(master));
        (doc, media_id)
    }

    fn kinds(doc: &Document) -> Vec<IssueKind> {
        validate(doc).into_iter().map(|i| i.kind).collect()
    }

    /// Applies `f` to the first clip of the first track, bypassing
    /// constructors (simulates a deserialized, corrupt document).
    fn mutate_clip(doc: &mut Document, f: impl FnOnce(&mut Clip)) {
        let t = Arc::make_mut(&mut doc.tracks[0]);
        f(Arc::make_mut(&mut t.clips[0]));
    }

    #[test]
    fn sample_document_is_valid() {
        let (doc, _) = sample();
        assert_eq!(validate(&doc), vec![]);
        assert!(!has_errors(&validate(&doc)));
    }

    #[test]
    fn clip_length_must_be_positive() {
        let (mut doc, _) = sample();
        mutate_clip(&mut doc, |c| {
            c.length = Ticks(0);
            c.fade_in = Ticks(0);
            c.fade_out = Ticks(0);
        });
        assert_eq!(kinds(&doc), vec![IssueKind::ClipLengthNotPositive]);
        assert!(has_errors(&validate(&doc)));
    }

    #[test]
    fn clip_start_must_be_non_negative() {
        let (mut doc, _) = sample();
        mutate_clip(&mut doc, |c| c.start = Ticks(-1));
        assert_eq!(kinds(&doc), vec![IssueKind::ClipStartNegative]);
    }

    #[test]
    fn fades_must_fit_length() {
        let (mut doc, _) = sample();
        mutate_clip(&mut doc, |c| c.fade_out = Ticks(3361));
        assert_eq!(kinds(&doc), vec![IssueKind::FadesExceedLength]);
        let (mut doc, _) = sample();
        mutate_clip(&mut doc, |c| c.fade_out = Ticks(3360));
        assert_eq!(kinds(&doc), vec![]);
        let (mut doc, _) = sample();
        mutate_clip(&mut doc, |c| c.fade_in = Ticks(-1));
        assert_eq!(kinds(&doc), vec![IssueKind::FadesExceedLength]);
    }

    #[test]
    fn source_offset_must_be_non_negative() {
        let (mut doc, _) = sample();
        mutate_clip(&mut doc, |c| c.source_offset = Samples(-1));
        assert_eq!(kinds(&doc), vec![IssueKind::SourceOffsetNegative]);
    }

    #[test]
    fn source_range_beyond_media_is_a_warning() {
        // Clip is 3840 ticks = 96000 frames at 48 kHz = exactly the media length.
        let (mut doc, _) = sample();
        mutate_clip(&mut doc, |c| c.source_offset = Samples(1));
        let issues = validate(&doc);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].kind, IssueKind::SourceRangeExceedsMedia);
        assert_eq!(issues[0].severity, Severity::Warning);
        assert!(!has_errors(&issues));
    }

    #[test]
    fn source_range_uses_media_native_rate() {
        // Same media at 44.1 kHz with 88200 frames (2 s): 3840 ticks @120 BPM = 88200 frames.
        let (mut doc, id) = sample();
        let m = Arc::make_mut(doc.media.get_mut(&id).unwrap());
        m.native_rate = 44_100;
        m.length_frames = 88_200;
        assert_eq!(kinds(&doc), vec![]);
        Arc::make_mut(doc.media.get_mut(&id).unwrap()).length_frames = 88_199;
        assert_eq!(kinds(&doc), vec![IssueKind::SourceRangeExceedsMedia]);
    }

    #[test]
    fn referenced_media_must_exist() {
        let (doc, id) = sample();
        let doc = doc.without_media(id);
        assert_eq!(kinds(&doc), vec![IssueKind::MissingMedia]);
    }

    #[test]
    fn ids_must_be_unique() {
        // Duplicate track id.
        let (doc, _) = sample();
        let dup = doc.tracks()[0].clone();
        let doc2 = doc.clone().with_track(dup);
        assert!(kinds(&doc2).contains(&IssueKind::DuplicateId));

        // Duplicate clip id across tracks.
        let (doc, _) = sample();
        let clip = doc.tracks()[0].clips()[0].clone();
        let t2 = Arc::new((*doc.tracks()[1]).clone().with_clip(clip));
        let doc3 = doc.clone().with_tracks(vec![doc.tracks()[0].clone(), t2]);
        assert_eq!(kinds(&doc3), vec![IssueKind::DuplicateId]);

        // Device id shared between a track and the master bus.
        let (doc, _) = sample();
        let dev = doc.tracks()[0].devices()[0].clone();
        let master = Arc::new(MasterBus::new().with_devices(vec![dev]));
        assert_eq!(
            kinds(&doc.with_master(master)),
            vec![IssueKind::DuplicateId]
        );

        // Duplicate plugin instance id.
        let (doc, _) = sample();
        let DeviceKind::Clap { instance, .. } = doc.tracks()[0].devices()[1].kind().clone() else {
            panic!("expected plugin");
        };
        let other = DeviceSlot::new(
            DeviceId::new(),
            DeviceKind::Clap {
                plugin_id: "com.example.gain".into(),
                plugin_name: "Example Gain".into(),
                instance,
                state: None,
            },
        );
        let master = Arc::new(MasterBus::new().with_devices(vec![Arc::new(other)]));
        assert_eq!(
            kinds(&doc.with_master(master)),
            vec![IssueKind::DuplicateId]
        );
    }

    #[test]
    fn media_key_must_match_entry() {
        let (mut doc, id) = sample();
        let entry = doc.media.remove(&id).unwrap();
        let other = MediaId::new();
        doc.media.insert(other, entry);
        let k = kinds(&doc);
        assert!(k.contains(&IssueKind::MediaKeyMismatch));
        assert!(k.contains(&IssueKind::MissingMedia));

        let (mut doc, id) = sample();
        Arc::make_mut(doc.media.get_mut(&id).unwrap()).channels = 0;
        assert_eq!(kinds(&doc), vec![IssueKind::MediaInvalid]);
    }

    #[test]
    fn clips_must_be_sorted() {
        let (mut doc, id) = sample();
        let late = Arc::new(Clip::new(ClipId::new(), id, Ticks(100), Ticks(10)).unwrap());
        let early = Arc::new(Clip::new(ClipId::new(), id, Ticks(50), Ticks(10)).unwrap());
        let t = Arc::make_mut(&mut doc.tracks[1]);
        t.clips = vec![late, early];
        assert_eq!(kinds(&doc), vec![IssueKind::ClipsNotSorted]);
    }

    #[test]
    fn mix_ranges() {
        let (mut doc, _) = sample();
        Arc::make_mut(&mut doc.tracks[0]).pan = 1.5;
        assert_eq!(kinds(&doc), vec![IssueKind::PanOutOfRange]);

        let (mut doc, _) = sample();
        Arc::make_mut(&mut doc.tracks[0]).volume_db = Db::new(7.0).unwrap();
        assert_eq!(kinds(&doc), vec![IssueKind::VolumeOutOfRange]);

        let (mut doc, _) = sample();
        Arc::make_mut(&mut doc.master).volume_db = Db::new(6.5).unwrap();
        assert_eq!(kinds(&doc), vec![IssueKind::VolumeOutOfRange]);

        let (mut doc, _) = sample();
        mutate_clip(&mut doc, |c| c.gain_db = Db::new(25.0).unwrap());
        assert_eq!(kinds(&doc), vec![IssueKind::GainOutOfRange]);
    }

    #[test]
    fn loop_range() {
        let (mut doc, _) = sample();
        doc.loop_range = Some((Ticks(10), Ticks(5)));
        assert_eq!(kinds(&doc), vec![IssueKind::LoopRangeInvalid]);
        let (mut doc, _) = sample();
        doc.loop_range = None;
        doc.loop_enabled = true;
        let issues = validate(&doc);
        assert_eq!(issues[0].kind, IssueKind::LoopEnabledWithoutRange);
        assert!(!has_errors(&issues));
    }

    #[test]
    fn serde_round_trip_of_sample_document() {
        let (doc, _) = sample();
        let json = serde_json::to_string_pretty(&doc).unwrap();
        let back: Document = serde_json::from_str(&json).unwrap();
        assert_eq!(back, doc);
        assert_eq!(validate(&back), vec![]);
        // IDs are hyphenated strings; -inf volume survives; colours are hex.
        assert!(json.contains(&format!("\"{}\"", doc.tracks()[0].id())));
        assert!(json.contains("\"-inf\""));
        assert!(json.contains("\"#FF4D8D\""));
    }

    #[test]
    fn issue_display() {
        let (doc, id) = sample();
        let issues = validate(&doc.without_media(id));
        assert!(
            issues[0]
                .to_string()
                .starts_with("error: clip references missing media")
        );
    }
}
