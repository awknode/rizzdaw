//! Edit command tests (T-17 acceptance: one test per command with valid and
//! invalid input, split math, structural sharing, property test).

use std::sync::Arc;

use proptest::prelude::*;

use super::*;
use crate::document::{Blake3Hex, BuiltinKind, Passthrough, ProjectMeta};
use crate::ids::{PluginInstanceId, ProjectId};
use crate::undo::UndoStack;
use crate::validate::{has_errors, validate};

const RATE: u32 = 44_100;
const MEDIA_FRAMES: u64 = 10 * RATE as u64;

#[test]
fn native_slot_preserves_identity_and_undo_is_atomic() {
    use crate::NativeInstrumentSlot;
    let f = fx();
    let id = DeviceId::new();
    let patch = r#"{"version":1,"set":{}}"#;
    let set = |track, id, enabled, text: &str| EditCommand::SetNativeInstrument {
        track,
        slot: Some(NativeInstrumentSlot {
            id,
            enabled,
            patch_json: text.to_owned(),
        }),
    };
    let mut history = UndoStack::new(f.doc.clone());
    for cmd in [
        set(f.t1, id, true, patch),
        set(f.t1, id, false, patch),
        EditCommand::SetNativeInstrument {
            track: f.t1,
            slot: None,
        },
    ] {
        history.push(cmd.label(), apply(history.current(), &cmd).unwrap());
    }
    let slot = |d: &Document| d.track(f.t1).unwrap().native_instrument().cloned();
    assert!(slot(history.current()).is_none());
    let disabled = slot(&history.undo().unwrap()).unwrap();
    assert_eq!(disabled.id, id);
    assert!(!disabled.enabled);
    let live = history.undo().unwrap();
    assert!(slot(&live).unwrap().enabled);
    assert_eq!(slot(&history.redo().unwrap()), Some(disabled));
    assert!(slot(&history.redo().unwrap()).is_none());
    assert_eq!(
        serde_json::from_str::<Document>(&serde_json::to_string(&live).unwrap()).unwrap(),
        *live
    );
    assert!(apply(&live, &set(f.t1, DeviceId::new(), true, patch)).is_err());
    assert!(apply(&live, &set(f.t2, id, true, patch)).is_err());
    assert!(apply(&f.doc, &set(f.t2, f.dev, true, patch)).is_err());
    assert!(
        apply(
            &live,
            &EditCommand::AddDevice {
                target: DeviceTarget::Master,
                index: 0,
                id,
                kind: DeviceKind::Builtin(BuiltinKind::Gate),
            }
        )
        .is_err()
    );
    assert!(apply(&live, &set(f.t1, id, true, &"é".repeat(65537))).is_err());
    let duplicate = (**live.track(f.t2).unwrap())
        .clone()
        .with_native_instrument(slot(&live));
    let broken = (*live)
        .clone()
        .with_tracks(vec![live.tracks()[0].clone(), Arc::new(duplicate)]);
    assert!(has_errors(&validate(&broken)));
    assert!(!has_errors(&validate(&live)));
}

struct Fx {
    doc: Arc<Document>,
    media: MediaId,
    t1: TrackId,
    t2: TrackId,
    /// t1, start 0, length 3840.
    c1: ClipId,
    /// t1, start 3840, length 1920.
    c2: ClipId,
    /// t2, start 960, length 960.
    c3: ClipId,
    /// t1 chain index 0, built-in gain/pan.
    dev: DeviceId,
    /// t1 chain index 1, built-in filter.
    dev2: DeviceId,
    /// master chain index 0, plugin.
    plug: DeviceId,
}

fn media_ref(id: MediaId, rate: u32) -> MediaRef {
    MediaRef::new(
        id,
        "C:/audio/a.wav",
        Blake3Hex::new("ab".repeat(32)).unwrap(),
        2,
        rate,
        MEDIA_FRAMES,
    )
    .unwrap()
}

fn clip(id: ClipId, media: MediaId, start: i64, len: i64) -> Arc<Clip> {
    Arc::new(Clip::new(id, media, Ticks(start), Ticks(len)).unwrap())
}

fn fx() -> Fx {
    let media = MediaId::new();
    let (t1, t2) = (TrackId::new(), TrackId::new());
    let (c1, c2, c3) = (ClipId::new(), ClipId::new(), ClipId::new());
    let (dev, dev2, plug) = (DeviceId::new(), DeviceId::new(), DeviceId::new());
    let track1 = Track::new(t1, "One", Rgb::new(10, 20, 30))
        .with_clip(clip(c1, media, 0, 3840))
        .with_clip(clip(c2, media, 3840, 1920))
        .with_devices(vec![
            Arc::new(DeviceSlot::new(
                dev,
                DeviceKind::Builtin(BuiltinKind::GainPan),
            )),
            Arc::new(DeviceSlot::new(
                dev2,
                DeviceKind::Builtin(BuiltinKind::Filter),
            )),
        ]);
    let track2 = Track::new(t2, "Two", Rgb::new(1, 2, 3)).with_clip(clip(c3, media, 960, 960));
    let master = crate::document::MasterBus::new().with_devices(vec![Arc::new(DeviceSlot::new(
        plug,
        DeviceKind::Clap {
            plugin_id: "org.example.gain".into(),
            plugin_name: "Gain".into(),
            instance: PluginInstanceId::new(),
            state: None,
        },
    ))]);
    let doc = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "fx",
        "2026-01-01T00:00:00Z",
        "0.1.0",
    ))
    .with_media(Arc::new(media_ref(media, RATE)))
    .with_track(Arc::new(track1))
    .with_track(Arc::new(track2))
    .with_master(Arc::new(master));
    let doc = Arc::new(doc);
    assert!(!has_errors(&validate(&doc)));
    Fx {
        doc,
        media,
        t1,
        t2,
        c1,
        c2,
        c3,
        dev,
        dev2,
        plug,
    }
}

fn ok(doc: &Arc<Document>, cmd: EditCommand) -> Arc<Document> {
    let out = apply(doc, &cmd).unwrap_or_else(|e| panic!("{cmd:?} failed: {e}"));
    let issues = validate(&out);
    assert!(!has_errors(&issues), "{cmd:?} broke invariants: {issues:?}");
    out
}

/// Asserts the error and that the input is unchanged.
fn err(doc: &Arc<Document>, cmd: EditCommand, expected: EditError) {
    let before = (**doc).clone();
    assert_eq!(apply(doc, &cmd), Err(expected), "{cmd:?}");
    assert_eq!(**doc, before);
}

fn find(doc: &Document, id: ClipId) -> (TrackId, Arc<Clip>) {
    let (ti, ci) = clip_index(doc, id).unwrap();
    (doc.tracks[ti].id, Arc::clone(&doc.tracks[ti].clips[ci]))
}

fn starts(doc: &Document, t: TrackId) -> Vec<i64> {
    doc.track(t)
        .unwrap()
        .clips()
        .iter()
        .map(|c| c.start().get())
        .collect()
}

fn chain_ids(doc: &Document, t: Option<TrackId>) -> Vec<DeviceId> {
    let chain = match t {
        Some(t) => doc.track(t).unwrap().devices(),
        None => doc.master().devices(),
    };
    chain.iter().map(|s| s.id()).collect()
}

// ---------------------------------------------------------------------------
// Tracks
// ---------------------------------------------------------------------------

#[test]
fn add_track() {
    let f = fx();
    let id = TrackId::new();
    let cmd = |index| EditCommand::AddTrack {
        id,
        name: "New".into(),
        color: Rgb::new(9, 9, 9),
        index,
    };
    let d = ok(&f.doc, cmd(Some(0)));
    assert_eq!(d.tracks()[0].id(), id);
    assert!(d.tracks()[0].clips().is_empty());
    assert_eq!(ok(&f.doc, cmd(None)).tracks()[2].id(), id);
    err(
        &f.doc,
        cmd(Some(3)),
        EditError::IndexOutOfRange { index: 3, len: 2 },
    );
    let dup = EditCommand::AddTrack {
        id: f.t1,
        name: "x".into(),
        color: Rgb::new(0, 0, 0),
        index: None,
    };
    err(&f.doc, dup, EditError::DuplicateId(f.t1.as_uuid()));
    // Clip ids share the namespace.
    let dup_clip = EditCommand::AddTrack {
        id: TrackId::from_uuid(f.c1.as_uuid()),
        name: "x".into(),
        color: Rgb::new(0, 0, 0),
        index: None,
    };
    err(&f.doc, dup_clip, EditError::DuplicateId(f.c1.as_uuid()));
}

#[test]
fn remove_track() {
    let f = fx();
    let d = ok(&f.doc, EditCommand::RemoveTrack { track: f.t1 });
    assert_eq!(d.tracks().len(), 1);
    assert!(Arc::ptr_eq(&d.tracks()[0], &f.doc.tracks()[1]));
    let missing = TrackId::new();
    err(
        &f.doc,
        EditCommand::RemoveTrack { track: missing },
        EditError::TrackNotFound(missing),
    );
}

#[test]
fn move_track() {
    let f = fx();
    let d = ok(
        &f.doc,
        EditCommand::MoveTrack {
            track: f.t1,
            to_index: 1,
        },
    );
    assert_eq!(d.tracks()[0].id(), f.t2);
    assert_eq!(d.tracks()[1].id(), f.t1);
    assert!(Arc::ptr_eq(&d.tracks()[1], &f.doc.tracks()[0]));
    err(
        &f.doc,
        EditCommand::MoveTrack {
            track: f.t1,
            to_index: 2,
        },
        EditError::IndexOutOfRange { index: 2, len: 2 },
    );
    let missing = TrackId::new();
    err(
        &f.doc,
        EditCommand::MoveTrack {
            track: missing,
            to_index: 0,
        },
        EditError::TrackNotFound(missing),
    );
}

// ---------------------------------------------------------------------------
// Media and clips
// ---------------------------------------------------------------------------

#[test]
fn add_media() {
    let f = fx();
    let id = MediaId::new();
    let d = ok(
        &f.doc,
        EditCommand::AddMedia {
            media: media_ref(id, 48_000),
        },
    );
    assert_eq!(d.media().len(), 2);
    assert!(Arc::ptr_eq(&d.media()[&f.media], &f.doc.media()[&f.media]));
    err(
        &f.doc,
        EditCommand::AddMedia {
            media: media_ref(f.media, 48_000),
        },
        EditError::DuplicateId(f.media.as_uuid()),
    );
}

#[test]
fn add_clip() {
    let f = fx();
    let id = ClipId::new();
    let c = Clip::new(id, f.media, Ticks(1920), Ticks(960)).unwrap();
    let d = ok(
        &f.doc,
        EditCommand::AddClip {
            track: f.t1,
            clip: c.clone(),
        },
    );
    assert_eq!(starts(&d, f.t1), vec![0, 1920, 3840], "kept sorted");
    let other_media = Clip::new(ClipId::new(), MediaId::new(), Ticks(0), Ticks(1)).unwrap();
    err(
        &f.doc,
        EditCommand::AddClip {
            track: f.t1,
            clip: other_media.clone(),
        },
        EditError::MediaNotFound(other_media.media()),
    );
    let missing = TrackId::new();
    err(
        &f.doc,
        EditCommand::AddClip {
            track: missing,
            clip: c,
        },
        EditError::TrackNotFound(missing),
    );
    let dup = Clip::new(f.c3, f.media, Ticks(0), Ticks(10)).unwrap();
    err(
        &f.doc,
        EditCommand::AddClip {
            track: f.t1,
            clip: dup,
        },
        EditError::DuplicateId(f.c3.as_uuid()),
    );
}

#[test]
fn move_clip() {
    let f = fx();
    // Within the track: c1 (0) moves past c2 (3840); order is restored.
    let d = ok(
        &f.doc,
        EditCommand::MoveClip {
            clip: f.c1,
            dx: Ticks(7680),
            to_track: None,
        },
    );
    assert_eq!(starts(&d, f.t1), vec![3840, 7680]);
    assert_eq!(d.track(f.t1).unwrap().clips()[1].id(), f.c1);
    // To another track.
    let d = ok(
        &f.doc,
        EditCommand::MoveClip {
            clip: f.c2,
            dx: Ticks(-3840),
            to_track: Some(f.t2),
        },
    );
    assert_eq!(starts(&d, f.t1), vec![0]);
    assert_eq!(starts(&d, f.t2), vec![0, 960]);
    assert_eq!(find(&d, f.c2).0, f.t2);
    assert_eq!(find(&d, f.c2).1.source_offset(), Samples(0));
    err(
        &f.doc,
        EditCommand::MoveClip {
            clip: f.c3,
            dx: Ticks(-961),
            to_track: None,
        },
        EditError::NegativeStart(-1),
    );
    let missing = TrackId::new();
    err(
        &f.doc,
        EditCommand::MoveClip {
            clip: f.c3,
            dx: Ticks(1),
            to_track: Some(missing),
        },
        EditError::TrackNotFound(missing),
    );
    let mc = ClipId::new();
    err(
        &f.doc,
        EditCommand::MoveClip {
            clip: mc,
            dx: Ticks(1),
            to_track: None,
        },
        EditError::ClipNotFound(mc),
    );
}

#[test]
fn trim_clip_end() {
    let f = fx();
    let trim = |delta| EditCommand::TrimClip {
        clip: f.c1,
        edge: TrimEdge::End,
        delta: Ticks(delta),
    };
    let d = ok(&f.doc, trim(-1840));
    let (_, c) = find(&d, f.c1);
    assert_eq!(
        (c.start(), c.length(), c.source_offset()),
        (Ticks(0), Ticks(2000), Samples(0))
    );
    // R-DOC-01 example: trimming to zero length.
    err(&f.doc, trim(-3840), EditError::InvalidLength(0));
    err(&f.doc, trim(-5000), EditError::InvalidLength(-1160));
}

#[test]
fn trim_clip_start_adjusts_source_offset() {
    let f = fx();
    let trim = |clip, delta| EditCommand::TrimClip {
        clip,
        edge: TrimEdge::Start,
        delta: Ticks(delta),
    };
    // 960 ticks = 1 beat = 0.5 s at 120 BPM = 22050 frames at 44.1 kHz.
    let d = ok(&f.doc, trim(f.c1, 960));
    let (_, c) = find(&d, f.c1);
    assert_eq!(
        (c.start(), c.length(), c.source_offset()),
        (Ticks(960), Ticks(2880), Samples(22_050))
    );
    // Extend left again by 480 ticks (11025 frames).
    let d2 = ok(&d, trim(f.c1, -480));
    let (_, c) = find(&d2, f.c1);
    assert_eq!(
        (c.start(), c.length(), c.source_offset()),
        (Ticks(480), Ticks(3360), Samples(11_025))
    );
    // c2 has source_offset 0: extending left would need audio before the file start.
    err(&f.doc, trim(f.c2, -1), EditError::NegativeSourceOffset(-23));
    err(&f.doc, trim(f.c1, 3840), EditError::InvalidLength(0));
    // c3 starts at 960 with offset 0; after a right trim of 960 an extension past 0 fails.
    let d3 = ok(&f.doc, trim(f.c3, 480));
    err(&d3, trim(f.c3, -1500), EditError::NegativeStart(-60));
}

#[test]
fn trim_shrinks_fades_from_trimmed_edge_first() {
    let f = fx();
    let d = ok(
        &f.doc,
        EditCommand::SetFade {
            clip: f.c1,
            fade_in: Ticks(1000),
            fade_out: Ticks(2000),
            shape: FadeShape::Linear,
        },
    );
    let d2 = ok(
        &d,
        EditCommand::TrimClip {
            clip: f.c1,
            edge: TrimEdge::End,
            delta: Ticks(-1340),
        },
    );
    let (_, c) = find(&d2, f.c1);
    assert_eq!(
        (c.fade_in(), c.fade_out(), c.length()),
        (Ticks(1000), Ticks(1500), Ticks(2500))
    );
    let d3 = ok(
        &d,
        EditCommand::TrimClip {
            clip: f.c1,
            edge: TrimEdge::Start,
            delta: Ticks(2340),
        },
    );
    let (_, c) = find(&d3, f.c1);
    assert_eq!(
        (c.fade_in(), c.fade_out(), c.length()),
        (Ticks(0), Ticks(1500), Ticks(1500))
    );
}

/// Split math (T-17 acceptance). A clip with source_offset 1000 frames is
/// split at its midpoint. The second half's offset is 1000 plus the first
/// half's length in frames at the media's native rate, via
/// `ConstantTempoMap::new(doc.tempo, media.native_rate).ticks_to_samples`.
#[test]
fn split_math_at_midpoint() {
    for (bpm, native_rate, expected_frames) in [
        // 1920 ticks = 2 beats = 1.0 s at 120 BPM → 44100 frames at 44.1 kHz.
        (120.0, 44_100, 44_100),
        // 2 beats at 90 BPM = 4/3 s → 64000 frames at 48 kHz.
        (90.0, 48_000, 64_000),
    ] {
        let media = MediaId::new();
        let t = TrackId::new();
        let id = ClipId::new();
        let c = Clip::new(id, media, Ticks(3840), Ticks(3840))
            .unwrap()
            .with_source_offset(Samples(1000))
            .unwrap()
            .with_fades(Ticks(500), Ticks(700), FadeShape::Linear)
            .unwrap()
            .with_gain_db(Db::new(-3.0).unwrap())
            .unwrap();
        let doc = Arc::new(
            Document::new(ProjectMeta::new(ProjectId::new(), "s", "t", "0"))
                .with_tempo(TempoBpm::new(bpm).unwrap())
                // Engine-rate hint differs on purpose: the media rate must be used.
                .with_sample_rate_hint(96_000)
                .with_media(Arc::new(media_ref(media, native_rate)))
                .with_track(Arc::new(
                    Track::new(t, "T", Rgb::new(0, 0, 0)).with_clip(Arc::new(c)),
                )),
        );
        let new_id = ClipId::new();
        let d = ok(
            &doc,
            EditCommand::SplitClip {
                clip: id,
                at: Ticks(5760),
                new_id,
            },
        );
        let clips = d.track(t).unwrap().clips();
        assert_eq!(clips.len(), 2);
        let (a, b) = (&clips[0], &clips[1]);
        assert_eq!(
            (a.id(), a.start(), a.length()),
            (id, Ticks(3840), Ticks(1920))
        );
        assert_eq!(
            (b.id(), b.start(), b.length()),
            (new_id, Ticks(5760), Ticks(1920))
        );
        assert_eq!(a.source_offset(), Samples(1000));
        assert_eq!(b.source_offset(), Samples(1000 + expected_frames));
        assert_eq!((a.fade_in(), a.fade_out()), (Ticks(500), Ticks(0)));
        assert_eq!((b.fade_in(), b.fade_out()), (Ticks(0), Ticks(700)));
        assert_eq!(b.gain_db(), a.gain_db());
        assert_eq!(b.fade_shape(), FadeShape::Linear);
    }
}

#[test]
fn split_clamps_fades_and_rejects_bad_positions() {
    let f = fx();
    let d = ok(
        &f.doc,
        EditCommand::SetFade {
            clip: f.c1,
            fade_in: Ticks(2000),
            fade_out: Ticks(1800),
            shape: FadeShape::EqualPower,
        },
    );
    let new_id = ClipId::new();
    let d2 = ok(
        &d,
        EditCommand::SplitClip {
            clip: f.c1,
            at: Ticks(1000),
            new_id,
        },
    );
    let (_, a) = find(&d2, f.c1);
    let (_, b) = find(&d2, new_id);
    assert_eq!((a.fade_in(), a.fade_out()), (Ticks(1000), Ticks(0)));
    assert_eq!((b.fade_in(), b.fade_out()), (Ticks(0), Ticks(1800)));
    assert_eq!(starts(&d2, f.t1), vec![0, 1000, 3840]);
    for at in [0, 3840, 5000, -1] {
        err(
            &f.doc,
            EditCommand::SplitClip {
                clip: f.c1,
                at: Ticks(at),
                new_id,
            },
            EditError::SplitOutOfRange {
                at,
                start: 0,
                end: 3840,
            },
        );
    }
    err(
        &f.doc,
        EditCommand::SplitClip {
            clip: f.c1,
            at: Ticks(10),
            new_id: f.c2,
        },
        EditError::DuplicateId(f.c2.as_uuid()),
    );
    let s = EditCommand::split(f.c1, Ticks(10));
    assert!(matches!(s, EditCommand::SplitClip { new_id, .. } if new_id != f.c1));
}

#[test]
fn delete_clips() {
    let f = fx();
    let d = ok(
        &f.doc,
        EditCommand::DeleteClips {
            clips: vec![f.c1, f.c3],
        },
    );
    assert_eq!(starts(&d, f.t1), vec![3840]);
    assert!(d.track(f.t2).unwrap().clips().is_empty());
    err(
        &f.doc,
        EditCommand::DeleteClips { clips: vec![] },
        EditError::EmptySelection,
    );
    let mc = ClipId::new();
    // Atomic: c1 exists but nothing is deleted.
    err(
        &f.doc,
        EditCommand::DeleteClips {
            clips: vec![f.c1, mc],
        },
        EditError::ClipNotFound(mc),
    );
}

#[test]
fn set_clip_gain() {
    let f = fx();
    let d = ok(
        &f.doc,
        EditCommand::SetClipGain {
            clip: f.c2,
            gain_db: Db::new(24.0).unwrap(),
        },
    );
    assert_eq!(find(&d, f.c2).1.gain_db().get(), 24.0);
    let d = ok(
        &f.doc,
        EditCommand::SetClipGain {
            clip: f.c2,
            gain_db: Db::NEG_INF,
        },
    );
    assert_eq!(find(&d, f.c2).1.gain_db(), Db::NEG_INF);
    assert!(matches!(
        apply(
            &f.doc,
            &EditCommand::SetClipGain {
                clip: f.c2,
                gain_db: Db::new(24.5).unwrap()
            }
        ),
        Err(EditError::Doc(DocError::GainOutOfRange { .. }))
    ));
    let mc = ClipId::new();
    err(
        &f.doc,
        EditCommand::SetClipGain {
            clip: mc,
            gain_db: Db::UNITY,
        },
        EditError::ClipNotFound(mc),
    );
}

#[test]
fn set_fade() {
    let f = fx();
    let cmd = |i, o| EditCommand::SetFade {
        clip: f.c2,
        fade_in: Ticks(i),
        fade_out: Ticks(o),
        shape: FadeShape::Linear,
    };
    let d = ok(&f.doc, cmd(960, 960));
    let (_, c) = find(&d, f.c2);
    assert_eq!(
        (c.fade_in(), c.fade_out(), c.fade_shape()),
        (Ticks(960), Ticks(960), FadeShape::Linear)
    );
    err(
        &f.doc,
        cmd(961, 960),
        EditError::InvalidFades {
            fade_in: 961,
            fade_out: 960,
            length: 1920,
        },
    );
    err(
        &f.doc,
        cmd(-1, 0),
        EditError::InvalidFades {
            fade_in: -1,
            fade_out: 0,
            length: 1920,
        },
    );
}

// ---------------------------------------------------------------------------
// Devices
// ---------------------------------------------------------------------------

#[test]
fn add_device() {
    let f = fx();
    let id = DeviceId::new();
    let kind = DeviceKind::Builtin(BuiltinKind::Compressor);
    let cmd = |target, index| EditCommand::AddDevice {
        target,
        index,
        id,
        kind: kind.clone(),
    };
    let d = ok(&f.doc, cmd(DeviceTarget::Track(f.t1), 1));
    assert_eq!(chain_ids(&d, Some(f.t1)), vec![f.dev, id, f.dev2]);
    assert!(d.track(f.t1).unwrap().devices()[1].enabled());
    assert!(Arc::ptr_eq(d.master(), f.doc.master()));
    let d = ok(&f.doc, cmd(DeviceTarget::Master, 1));
    assert_eq!(chain_ids(&d, None), vec![f.plug, id]);
    err(
        &f.doc,
        cmd(DeviceTarget::Master, 2),
        EditError::IndexOutOfRange { index: 2, len: 1 },
    );
    let mt = TrackId::new();
    err(
        &f.doc,
        cmd(DeviceTarget::Track(mt), 0),
        EditError::TrackNotFound(mt),
    );
    err(
        &f.doc,
        EditCommand::AddDevice {
            target: DeviceTarget::Master,
            index: 0,
            id: f.dev,
            kind: kind.clone(),
        },
        EditError::DuplicateId(f.dev.as_uuid()),
    );
    let DeviceKind::Clap { instance, .. } = f.doc.master().devices()[0].kind().clone() else {
        unreachable!()
    };
    let clap = DeviceKind::Clap {
        plugin_id: "x".into(),
        plugin_name: "x".into(),
        instance,
        state: None,
    };
    err(
        &f.doc,
        EditCommand::AddDevice {
            target: DeviceTarget::Master,
            index: 0,
            id,
            kind: clap,
        },
        EditError::DuplicateId(instance.as_uuid()),
    );
}

#[test]
fn remove_device() {
    let f = fx();
    let d = ok(&f.doc, EditCommand::RemoveDevice { device: f.dev });
    assert_eq!(chain_ids(&d, Some(f.t1)), vec![f.dev2]);
    let d = ok(&f.doc, EditCommand::RemoveDevice { device: f.plug });
    assert!(d.master().devices().is_empty());
    let md = DeviceId::new();
    err(
        &f.doc,
        EditCommand::RemoveDevice { device: md },
        EditError::DeviceNotFound(md),
    );
}

#[test]
fn move_device() {
    let f = fx();
    let d = ok(
        &f.doc,
        EditCommand::MoveDevice {
            device: f.dev,
            target: DeviceTarget::Track(f.t1),
            index: 1,
        },
    );
    assert_eq!(chain_ids(&d, Some(f.t1)), vec![f.dev2, f.dev]);
    let d = ok(
        &f.doc,
        EditCommand::MoveDevice {
            device: f.dev2,
            target: DeviceTarget::Master,
            index: 0,
        },
    );
    assert_eq!(chain_ids(&d, None), vec![f.dev2, f.plug]);
    assert_eq!(chain_ids(&d, Some(f.t1)), vec![f.dev]);
    assert!(
        Arc::ptr_eq(
            &d.master().devices()[0],
            &f.doc.track(f.t1).unwrap().devices()[1]
        ),
        "instance identity kept"
    );
    let d = ok(
        &f.doc,
        EditCommand::MoveDevice {
            device: f.plug,
            target: DeviceTarget::Track(f.t2),
            index: 0,
        },
    );
    assert_eq!(chain_ids(&d, Some(f.t2)), vec![f.plug]);
    err(
        &f.doc,
        EditCommand::MoveDevice {
            device: f.dev,
            target: DeviceTarget::Track(f.t1),
            index: 2,
        },
        EditError::IndexOutOfRange { index: 2, len: 1 },
    );
    let md = DeviceId::new();
    err(
        &f.doc,
        EditCommand::MoveDevice {
            device: md,
            target: DeviceTarget::Master,
            index: 0,
        },
        EditError::DeviceNotFound(md),
    );
}

#[test]
fn set_device_enabled() {
    let f = fx();
    let d = ok(
        &f.doc,
        EditCommand::SetDeviceEnabled {
            device: f.plug,
            enabled: false,
        },
    );
    assert!(!d.master().devices()[0].enabled());
    let md = DeviceId::new();
    err(
        &f.doc,
        EditCommand::SetDeviceEnabled {
            device: md,
            enabled: false,
        },
        EditError::DeviceNotFound(md),
    );
}

#[test]
fn set_param() {
    let f = fx();
    let cmd = |key: &str, value| EditCommand::SetParam {
        device: f.dev2,
        key: key.into(),
        value,
    };
    let d = ok(&f.doc, cmd("cutoff_hz", 1000.0));
    let d = ok(&d, cmd("q", 0.7));
    let p = d.track(f.t1).unwrap().devices()[1].params().clone();
    assert_eq!((p.get("cutoff_hz"), p.get("q")), (Some(1000.0), Some(0.7)));
    assert!(Arc::ptr_eq(
        &d.track(f.t1).unwrap().devices()[0],
        &f.doc.track(f.t1).unwrap().devices()[0]
    ));
    err(
        &f.doc,
        cmd("CutOff", 1.0),
        EditError::InvalidParamKey("CutOff".into()),
    );
    err(
        &f.doc,
        cmd("", 1.0),
        EditError::InvalidParamKey(String::new()),
    );
    assert!(matches!(
        apply(&f.doc, &cmd("q", f32::NAN)),
        Err(EditError::InvalidParamValue { .. })
    ));
    err(
        &f.doc,
        cmd("q", f32::INFINITY),
        EditError::InvalidParamValue {
            key: "q".into(),
            value: f32::INFINITY,
        },
    );
    let md = DeviceId::new();
    err(
        &f.doc,
        EditCommand::SetParam {
            device: md,
            key: "q".into(),
            value: 1.0,
        },
        EditError::DeviceNotFound(md),
    );
}

#[test]
fn set_plugin_state() {
    let f = fx();
    let blob = Blob::new(vec![1u8, 2, 3]);
    let d = ok(
        &f.doc,
        EditCommand::SetPluginState {
            device: f.plug,
            state: Some(blob.clone()),
        },
    );
    let DeviceKind::Clap { state, .. } = d.master().devices()[0].kind() else {
        unreachable!()
    };
    assert_eq!(state.as_ref(), Some(&blob));
    err(
        &f.doc,
        EditCommand::SetPluginState {
            device: f.dev,
            state: None,
        },
        EditError::NotAPlugin(f.dev),
    );
    let md = DeviceId::new();
    err(
        &f.doc,
        EditCommand::SetPluginState {
            device: md,
            state: None,
        },
        EditError::DeviceNotFound(md),
    );
}

// ---------------------------------------------------------------------------
// Mixer, tempo, loop
// ---------------------------------------------------------------------------

#[test]
fn set_track_mix() {
    let f = fx();
    let cmd = |mix| EditCommand::SetTrackMix { track: f.t2, mix };
    let d = ok(&f.doc, cmd(TrackMix::Volume(Db::new(-6.0).unwrap())));
    assert_eq!(d.track(f.t2).unwrap().volume_db().get(), -6.0);
    assert!(Arc::ptr_eq(
        &d.track(f.t2).unwrap().clips()[0],
        &f.doc.track(f.t2).unwrap().clips()[0]
    ));
    assert_eq!(
        ok(&f.doc, cmd(TrackMix::Pan(-1.0)))
            .track(f.t2)
            .unwrap()
            .pan(),
        -1.0
    );
    assert!(
        ok(&f.doc, cmd(TrackMix::Mute(true)))
            .track(f.t2)
            .unwrap()
            .mute()
    );
    assert!(
        ok(&f.doc, cmd(TrackMix::Solo(true)))
            .track(f.t2)
            .unwrap()
            .solo()
    );
    err(
        &f.doc,
        cmd(TrackMix::Pan(1.5)),
        EditError::Doc(DocError::PanOutOfRange(1.5)),
    );
    assert!(matches!(
        apply(&f.doc, &cmd(TrackMix::Volume(Db::new(6.5).unwrap()))),
        Err(EditError::Doc(DocError::GainOutOfRange { .. }))
    ));
    let mt = TrackId::new();
    err(
        &f.doc,
        EditCommand::SetTrackMix {
            track: mt,
            mix: TrackMix::Mute(true),
        },
        EditError::TrackNotFound(mt),
    );
}

#[test]
fn set_master_volume() {
    let f = fx();
    let d = ok(
        &f.doc,
        EditCommand::SetMasterVolume {
            volume_db: Db::new(6.0).unwrap(),
        },
    );
    assert_eq!(d.master().volume_db().get(), 6.0);
    assert!(Arc::ptr_eq(
        &d.master().devices()[0],
        &f.doc.master().devices()[0]
    ));
    assert!(
        apply(
            &f.doc,
            &EditCommand::SetMasterVolume {
                volume_db: Db::new(7.0).unwrap()
            }
        )
        .is_err()
    );
}

#[test]
fn set_tempo() {
    let f = fx();
    assert_eq!(
        ok(&f.doc, EditCommand::SetTempo { bpm: 140.0 })
            .tempo()
            .get(),
        140.0
    );
    err(
        &f.doc,
        EditCommand::SetTempo { bpm: 19.0 },
        EditError::InvalidTempo(19.0),
    );
    err(
        &f.doc,
        EditCommand::SetTempo { bpm: 1000.0 },
        EditError::InvalidTempo(1000.0),
    );
    assert!(apply(&f.doc, &EditCommand::SetTempo { bpm: f64::NAN }).is_err());
}

#[test]
fn set_loop() {
    let f = fx();
    let d = ok(
        &f.doc,
        EditCommand::SetLoop {
            range: Some((Ticks(0), Ticks(3840))),
            enabled: true,
        },
    );
    assert_eq!(
        (d.loop_range(), d.loop_enabled()),
        (Some((Ticks(0), Ticks(3840))), true)
    );
    let d2 = ok(
        &d,
        EditCommand::SetLoop {
            range: None,
            enabled: false,
        },
    );
    assert_eq!(d2.loop_range(), None);
    err(
        &f.doc,
        EditCommand::SetLoop {
            range: Some((Ticks(10), Ticks(10))),
            enabled: false,
        },
        EditError::InvalidLoop,
    );
    err(
        &f.doc,
        EditCommand::SetLoop {
            range: Some((Ticks(-1), Ticks(10))),
            enabled: true,
        },
        EditError::InvalidLoop,
    );
    err(
        &f.doc,
        EditCommand::SetLoop {
            range: None,
            enabled: true,
        },
        EditError::InvalidLoop,
    );
}

// ---------------------------------------------------------------------------
// Clipboard (R-DOC-03)
// ---------------------------------------------------------------------------

#[test]
fn copy_produces_relative_positions() {
    let f = fx();
    let cb = copy(&f.doc, &[f.c3, f.c2, f.c3]).unwrap();
    assert_eq!(cb.len(), 2);
    let rel: Vec<_> = cb
        .clips()
        .iter()
        .map(|c| (c.id(), c.start().get()))
        .collect();
    assert_eq!(rel, vec![(f.c3, 0), (f.c2, 2880)]);
    assert_eq!(cb.span(), Ticks(4800));
    assert_eq!(cb.media().len(), 1);
    assert_eq!(copy(&f.doc, &[]), Err(EditError::EmptySelection));
    let mc = ClipId::new();
    assert_eq!(copy(&f.doc, &[f.c1, mc]), Err(EditError::ClipNotFound(mc)));
}

#[test]
fn passthrough_follows_clip_and_media_across_projects_and_new_ids() {
    let f = fx();
    let media = MediaId::new();
    let clip_id = ClipId::new();
    let media_data = Passthrough::from_json(r#"{"origin":"field"}"#);
    let clip_data = Passthrough::from_json(r#"{"warp":[1,3,5]}"#);
    let source = Document::new(ProjectMeta::new(ProjectId::new(), "src", "t", "0"))
        .with_media(Arc::new(
            media_ref(media, RATE).with_passthrough(media_data.clone()),
        ))
        .with_track(Arc::new(
            Track::new(TrackId::new(), "source", Rgb::new(0, 0, 0)).with_clip(Arc::new(
                Clip::new(clip_id, media, Ticks(120), Ticks(960))
                    .unwrap()
                    .with_passthrough(clip_data.clone()),
            )),
        ));
    let contents = copy(&source, &[clip_id]).unwrap();
    drop(source);
    let pasted = ok(&f.doc, EditCommand::paste(f.t2, Ticks(0), contents));
    let id = pasted.track(f.t2).unwrap().clips()[0].id();
    assert_ne!(id, clip_id);
    assert_eq!(pasted.media()[&media].passthrough(), &media_data);
    let duplicated = ok(&pasted, EditCommand::duplicate(vec![id]));
    let split = ok(&duplicated, EditCommand::split(id, Ticks(480)));
    let copies: Vec<_> = split
        .track(f.t2)
        .unwrap()
        .clips()
        .iter()
        .filter(|c| c.media() == media)
        .collect();
    assert_eq!(copies.len(), 3);
    for c in copies {
        assert!(std::ptr::eq(
            c.passthrough().as_json().unwrap(),
            clip_data.as_json().unwrap()
        ));
    }
}

#[test]
fn paste_at_playhead_on_target_track() {
    let f = fx();
    // Copy from two tracks (starts 0 and 960), paste onto t2 at the playhead 7680.
    let cb = copy(&f.doc, &[f.c1, f.c3]).unwrap();
    let cmd = EditCommand::paste(f.t2, Ticks(7680), cb.clone());
    let EditCommand::PasteClips { new_ids, .. } = &cmd else {
        unreachable!()
    };
    let new_ids = new_ids.clone();
    let d = ok(&f.doc, cmd);
    assert_eq!(starts(&d, f.t2), vec![960, 7680, 8640]);
    let t2 = d.track(f.t2).unwrap();
    assert_eq!(t2.clips()[1].id(), new_ids[0]);
    assert_eq!(t2.clips()[1].length(), Ticks(3840));
    assert_eq!(t2.clips()[2].id(), new_ids[1]);
    assert!(Arc::ptr_eq(&d.tracks()[0], &f.doc.tracks()[0]));

    // Cut = copy + delete, then paste.
    let cut = ok(&f.doc, EditCommand::DeleteClips { clips: vec![f.c1] });
    let d = ok(
        &cut,
        EditCommand::paste(f.t1, Ticks(100), copy(&f.doc, &[f.c1]).unwrap()),
    );
    assert_eq!(starts(&d, f.t1), vec![100, 3840]);

    // Into another project: missing media is added from the clipboard.
    let other = Arc::new(
        Document::new(ProjectMeta::new(ProjectId::new(), "o", "t", "0"))
            .with_track(Arc::new(Track::new(f.t1, "x", Rgb::new(0, 0, 0)))),
    );
    let d = ok(&other, EditCommand::paste(f.t1, Ticks(0), cb.clone()));
    assert!(d.media().contains_key(&f.media));
    assert_eq!(starts(&d, f.t1), vec![0, 960]);

    // Invalid inputs.
    let mt = TrackId::new();
    err(
        &f.doc,
        EditCommand::paste(mt, Ticks(0), cb.clone()),
        EditError::TrackNotFound(mt),
    );
    err(
        &f.doc,
        EditCommand::paste(f.t1, Ticks(-1), cb.clone()),
        EditError::NegativeStart(-1),
    );
    err(
        &f.doc,
        EditCommand::paste(f.t1, Ticks(0), ClipboardContents::default()),
        EditError::EmptySelection,
    );
    err(
        &f.doc,
        EditCommand::PasteClips {
            track: f.t1,
            at: Ticks(0),
            contents: cb.clone(),
            new_ids: vec![ClipId::new()],
        },
        EditError::IdCountMismatch {
            expected: 2,
            got: 1,
        },
    );
    // Pasting with the original ids would duplicate them.
    err(
        &f.doc,
        EditCommand::PasteClips {
            track: f.t1,
            at: Ticks(0),
            contents: cb,
            new_ids: vec![f.c1, ClipId::new()],
        },
        EditError::DuplicateId(f.c1.as_uuid()),
    );
}

#[test]
fn duplicate_places_copies_after_selection() {
    let f = fx();
    // Selection c1 [0, 3840) and c2 [3840, 5760): span 5760.
    let d = ok(&f.doc, EditCommand::duplicate(vec![f.c1, f.c2]));
    assert_eq!(starts(&d, f.t1), vec![0, 3840, 5760, 9600]);
    // Cross-track selection: c2 [3840, 5760) and c3 [960, 1920): span 4800.
    let d = ok(&f.doc, EditCommand::duplicate(vec![f.c2, f.c3]));
    assert_eq!(starts(&d, f.t1), vec![0, 3840, 8640]);
    assert_eq!(starts(&d, f.t2), vec![960, 5760]);
    err(
        &f.doc,
        EditCommand::duplicate(vec![]),
        EditError::EmptySelection,
    );
    err(
        &f.doc,
        EditCommand::duplicate(vec![f.c1, f.c1]),
        EditError::DuplicateId(f.c1.as_uuid()),
    );
    err(
        &f.doc,
        EditCommand::DuplicateClips {
            clips: vec![f.c1],
            new_ids: vec![],
        },
        EditError::IdCountMismatch {
            expected: 1,
            got: 0,
        },
    );
    let n = ClipId::new();
    err(
        &f.doc,
        EditCommand::DuplicateClips {
            clips: vec![f.c1, f.c2],
            new_ids: vec![n, n],
        },
        EditError::DuplicateId(n.as_uuid()),
    );
}

// ---------------------------------------------------------------------------
// Structural sharing, labels
// ---------------------------------------------------------------------------

#[test]
fn structural_sharing_editing_one_clip() {
    let f = fx();
    let d = ok(
        &f.doc,
        EditCommand::SetClipGain {
            clip: f.c2,
            gain_db: Db::new(-6.0).unwrap(),
        },
    );
    let (old1, new1) = (f.doc.track(f.t1).unwrap(), d.track(f.t1).unwrap());
    assert!(!Arc::ptr_eq(old1, new1), "edited track is new");
    assert!(
        Arc::ptr_eq(&old1.clips()[0], &new1.clips()[0]),
        "sibling clip shared"
    );
    assert!(!Arc::ptr_eq(&old1.clips()[1], &new1.clips()[1]));
    for (a, b) in old1.devices().iter().zip(new1.devices()) {
        assert!(Arc::ptr_eq(a, b), "devices on the edited track shared");
    }
    assert!(
        Arc::ptr_eq(f.doc.track(f.t2).unwrap(), d.track(f.t2).unwrap()),
        "other track shared"
    );
    assert!(Arc::ptr_eq(f.doc.master(), d.master()));
    assert!(Arc::ptr_eq(&f.doc.media()[&f.media], &d.media()[&f.media]));
    // The input is untouched.
    assert_eq!(f.doc.track(f.t1).unwrap().clips()[1].gain_db(), Db::UNITY);
}

#[test]
fn labels() {
    let f = fx();
    assert_eq!(
        EditCommand::MoveClip {
            clip: f.c1,
            dx: Ticks(0),
            to_track: None
        }
        .label(),
        "Move Clip"
    );
    assert_eq!(
        EditCommand::SetTrackMix {
            track: f.t1,
            mix: TrackMix::Mute(true)
        }
        .label(),
        "Mute"
    );
}

// ---------------------------------------------------------------------------
// Property test: random command sequences, then undo everything.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Op {
    Gain(usize, f32),
    Move(usize, i64, Option<usize>),
    Trim(usize, bool, i64),
    Split(usize, u8),
    Delete(usize),
    Fade(usize, i64, i64),
    AddClip(usize, i64, i64),
    AddTrack,
    RemoveTrack(usize),
    MoveTrack(usize, usize),
    Tempo(f64),
    Duplicate(usize),
    CopyPaste(usize, usize, i64),
    Param(f32),
    MoveDevice(usize),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (any::<usize>(), -30.0f32..30.0).prop_map(|(i, g)| Op::Gain(i, g)),
        (
            any::<usize>(),
            -8000i64..8000,
            proptest::option::of(any::<usize>())
        )
            .prop_map(|(i, dx, t)| Op::Move(i, dx, t)),
        (any::<usize>(), any::<bool>(), -5000i64..5000).prop_map(|(i, e, d)| Op::Trim(i, e, d)),
        (any::<usize>(), any::<u8>()).prop_map(|(i, p)| Op::Split(i, p)),
        any::<usize>().prop_map(Op::Delete),
        (any::<usize>(), -100i64..3000, -100i64..3000).prop_map(|(i, a, b)| Op::Fade(i, a, b)),
        (any::<usize>(), -100i64..20000, -10i64..5000).prop_map(|(t, s, l)| Op::AddClip(t, s, l)),
        Just(Op::AddTrack),
        any::<usize>().prop_map(Op::RemoveTrack),
        (any::<usize>(), 0usize..4).prop_map(|(a, b)| Op::MoveTrack(a, b)),
        (0.0f64..1200.0).prop_map(Op::Tempo),
        any::<usize>().prop_map(Op::Duplicate),
        (any::<usize>(), any::<usize>(), -10i64..20000)
            .prop_map(|(c, t, a)| Op::CopyPaste(c, t, a)),
        (-10.0f32..10.0).prop_map(Op::Param),
        any::<usize>().prop_map(Op::MoveDevice),
    ]
}

fn all_clips(d: &Document) -> Vec<Arc<Clip>> {
    d.tracks
        .iter()
        .flat_map(|t| t.clips.iter().cloned())
        .collect()
}

/// Turns an abstract op into a concrete command against `d` (None = not applicable).
fn concretize(d: &Document, media: MediaId, dev: DeviceId, op: &Op) -> Option<EditCommand> {
    let clips = all_clips(d);
    let pick = |i: usize| clips.get(i % clips.len().max(1)).cloned();
    let track = |i: usize| d.tracks.get(i % d.tracks.len().max(1)).map(|t| t.id);
    Some(match *op {
        Op::Gain(i, g) => EditCommand::SetClipGain {
            clip: pick(i)?.id,
            gain_db: Db::new(g)?,
        },
        Op::Move(i, dx, t) => EditCommand::MoveClip {
            clip: pick(i)?.id,
            dx: Ticks(dx),
            to_track: match t {
                Some(t) => Some(track(t)?),
                None => None,
            },
        },
        Op::Trim(i, end, delta) => EditCommand::TrimClip {
            clip: pick(i)?.id,
            edge: if end { TrimEdge::End } else { TrimEdge::Start },
            delta: Ticks(delta),
        },
        Op::Split(i, p) => {
            let c = pick(i)?;
            EditCommand::split(c.id, c.start + Ticks(c.length.get() * i64::from(p) / 255))
        }
        Op::Delete(i) => EditCommand::DeleteClips {
            clips: vec![pick(i)?.id],
        },
        Op::Fade(i, a, b) => EditCommand::SetFade {
            clip: pick(i)?.id,
            fade_in: Ticks(a),
            fade_out: Ticks(b),
            shape: FadeShape::Linear,
        },
        Op::AddClip(t, s, l) => EditCommand::AddClip {
            track: track(t)?,
            clip: Clip::new(ClipId::new(), media, Ticks(s), Ticks(l)).ok()?,
        },
        Op::AddTrack => EditCommand::AddTrack {
            id: TrackId::new(),
            name: "P".into(),
            color: Rgb::new(1, 1, 1),
            index: Some(0),
        },
        Op::RemoveTrack(t) => EditCommand::RemoveTrack { track: track(t)? },
        Op::MoveTrack(t, to) => EditCommand::MoveTrack {
            track: track(t)?,
            to_index: to,
        },
        Op::Tempo(bpm) => EditCommand::SetTempo { bpm },
        Op::Duplicate(i) => EditCommand::duplicate(vec![pick(i)?.id]),
        Op::CopyPaste(c, t, at) => {
            EditCommand::paste(track(t)?, Ticks(at), copy(d, &[pick(c)?.id]).ok()?)
        }
        Op::Param(v) => EditCommand::SetParam {
            device: dev,
            key: "gain_db".into(),
            value: v,
        },
        Op::MoveDevice(t) => EditCommand::MoveDevice {
            device: dev,
            target: if t % 3 == 0 {
                DeviceTarget::Master
            } else {
                DeviceTarget::Track(track(t)?)
            },
            index: 0,
        },
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn random_sequences_undo_to_pointer_equal_start(ops in proptest::collection::vec(op(), 1..40)) {
        let f = fx();
        let mut stack = UndoStack::new(Arc::clone(&f.doc));
        let mut pushed = 0usize;
        for o in &ops {
            let cur = Arc::clone(stack.current());
            let Some(cmd) = concretize(&cur, f.media, f.plug, o) else { continue };
            let before = (*cur).clone();
            match apply(&cur, &cmd) {
                Ok(next) => {
                    let issues = validate(&next);
                    prop_assert!(!has_errors(&issues), "{:?} -> {:?}", cmd, issues);
                    for t in &next.tracks {
                        prop_assert!(t.clips.windows(2).all(|w| w[0].start <= w[1].start));
                    }
                    stack.push(cmd.label(), next);
                    pushed += 1;
                }
                Err(_) => prop_assert_eq!(&*cur, &before),
            }
        }
        prop_assert_eq!(stack.undo_len(), pushed);
        while stack.undo().is_some() {}
        prop_assert!(Arc::ptr_eq(stack.current(), &f.doc));
        prop_assert!(!stack.is_dirty());
    }
}
