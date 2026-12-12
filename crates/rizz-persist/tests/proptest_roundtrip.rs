//! Property test: random valid documents → save → load → equal (T-12 acceptance).

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use common::{TempDir, TestCodec};
use proptest::prelude::*;
use rizz_core::document::{Blake3Hex, Blob, FadeShape, MediaRef, Rgb};
use rizz_core::{
    BuiltinKind, Clip, ClipId, Db, DeviceId, DeviceKind, DeviceSlot, Document, MasterBus, MediaId,
    ParamValues, PluginInstanceId, ProjectId, ProjectMeta, Samples, TempoBpm, Ticks, Track,
    TrackId,
};
use rizz_persist::{
    Extensions, SaveOptions, decode_json, decode_rizz, encode_rizz, open_project, save_atomic,
    to_json_bytes,
};

#[derive(Debug, Clone)]
struct MediaPlan {
    abs: String,
    rel: Option<String>,
    hash: [u8; 32],
    channels: u16,
    rate: u32,
    frames: u64,
}

#[derive(Debug, Clone)]
struct ClipPlan {
    media_pick: usize,
    start: i64,
    length: i64,
    fade_in_frac: f64,
    fade_out_frac: f64,
    linear: bool,
    offset: i64,
    gain: Option<f32>,
    name: String,
    color: Option<(u8, u8, u8)>,
}

#[derive(Debug, Clone)]
enum KindPlan {
    Builtin(u8),
    Clap {
        id: String,
        name: String,
        state: Option<Vec<u8>>,
    },
}

#[derive(Debug, Clone)]
struct DevicePlan {
    enabled: bool,
    kind: KindPlan,
    params: Vec<(String, f32)>,
}

#[derive(Debug, Clone)]
struct TrackPlan {
    name: String,
    color: (u8, u8, u8),
    volume: Option<f32>,
    pan: f32,
    mute: bool,
    solo: bool,
    clips: Vec<ClipPlan>,
    devices: Vec<DevicePlan>,
}

#[derive(Debug, Clone)]
struct DocPlan {
    title: String,
    created: String,
    tempo: f64,
    rate_hint: u32,
    loop_range: Option<(i64, i64)>,
    loop_enabled: bool,
    media: Vec<MediaPlan>,
    tracks: Vec<TrackPlan>,
    master_volume: Option<f32>,
    master_devices: Vec<DevicePlan>,
}

fn finite_f32() -> impl Strategy<Value = f32> {
    prop_oneof![
        any::<f32>().prop_filter("finite", |v| v.is_finite()),
        -1000f32..1000f32,
        Just(0.0f32),
        Just(-0.0f32),
    ]
}

fn db_opt(max: f32) -> impl Strategy<Value = Option<f32>> {
    prop_oneof![Just(None), (-200f32..=max).prop_map(Some), Just(Some(max))]
}

fn media_plan() -> impl Strategy<Value = MediaPlan> {
    (
        "\\PC{1,30}",
        proptest::option::of("[a-zA-Z0-9 _./-]{1,20}"),
        any::<[u8; 32]>(),
        1u16..=32,
        1u32..=384_000,
        any::<u64>(),
    )
        .prop_map(|(abs, rel, hash, channels, rate, frames)| MediaPlan {
            abs,
            rel,
            hash,
            channels,
            rate,
            frames,
        })
}

fn clip_plan() -> impl Strategy<Value = ClipPlan> {
    (
        any::<usize>(),
        0i64..10_000_000,
        1i64..10_000_000,
        0f64..=0.5,
        0f64..=0.5,
        any::<bool>(),
        0i64..1_000_000_000,
        db_opt(24.0),
        "\\PC{0,12}",
        proptest::option::of(any::<(u8, u8, u8)>()),
    )
        .prop_map(
            |(media_pick, start, length, fi, fo, linear, offset, gain, name, color)| ClipPlan {
                media_pick,
                start,
                length,
                fade_in_frac: fi,
                fade_out_frac: fo,
                linear,
                offset,
                gain,
                name,
                color,
            },
        )
}

fn device_plan() -> impl Strategy<Value = DevicePlan> {
    let kind = prop_oneof![
        (0u8..3).prop_map(KindPlan::Builtin),
        (
            "[a-z]{1,8}\\.[a-z]{1,8}",
            "\\PC{0,16}",
            proptest::option::of(proptest::collection::vec(any::<u8>(), 0..64))
        )
            .prop_map(|(id, name, state)| KindPlan::Clap { id, name, state }),
    ];
    let key = prop_oneof![
        Just("mode".to_owned()),
        Just("freq_hz".to_owned()),
        "[a-z][a-z0-9_]{0,10}",
    ];
    let value = prop_oneof![finite_f32(), (0u8..6).prop_map(f32::from)];
    (
        any::<bool>(),
        kind,
        proptest::collection::vec((key, value), 0..5),
    )
        .prop_map(|(enabled, kind, params)| DevicePlan {
            enabled,
            kind,
            params,
        })
}

fn track_plan() -> impl Strategy<Value = TrackPlan> {
    (
        "\\PC{0,16}",
        any::<(u8, u8, u8)>(),
        db_opt(6.0),
        -1f32..=1f32,
        any::<bool>(),
        any::<bool>(),
        proptest::collection::vec(clip_plan(), 0..5),
        proptest::collection::vec(device_plan(), 0..4),
    )
        .prop_map(
            |(name, color, volume, pan, mute, solo, clips, devices)| TrackPlan {
                name,
                color,
                volume,
                pan,
                mute,
                solo,
                clips,
                devices,
            },
        )
}

fn doc_plan() -> impl Strategy<Value = DocPlan> {
    (
        "\\PC{0,24}",
        "[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z",
        prop_oneof![20f64..=999f64, Just(20.0), Just(999.0), Just(120.0)],
        any::<u32>(),
        proptest::option::of((0i64..1_000_000, 1i64..1_000_000)),
        any::<bool>(),
        proptest::collection::vec(media_plan(), 1..4),
        proptest::collection::vec(track_plan(), 0..4),
        db_opt(6.0),
        proptest::collection::vec(device_plan(), 0..3),
    )
        .prop_map(
            |(title, created, tempo, rate_hint, lp, loop_enabled, media, tracks, mv, md)| DocPlan {
                title,
                created,
                tempo,
                rate_hint,
                loop_range: lp.map(|(s, len)| (s, s + len)),
                loop_enabled,
                media,
                tracks,
                master_volume: mv,
                master_devices: md,
            },
        )
}

/// Sequential ids so shrinking can never create duplicates.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
fn next() -> u128 {
    0x7e57_0000_0000_4000_8000_0000_0000_0000 | u128::from(NEXT_ID.fetch_add(1, Ordering::Relaxed))
}

fn db(v: Option<f32>) -> Db {
    v.map_or(Db::NEG_INF, |v| Db::new(v).unwrap())
}

fn build_devices(plans: &[DevicePlan]) -> Vec<Arc<DeviceSlot>> {
    plans
        .iter()
        .map(|p| {
            let kind = match &p.kind {
                KindPlan::Builtin(0) => DeviceKind::Builtin(BuiltinKind::GainPan),
                KindPlan::Builtin(1) => DeviceKind::Builtin(BuiltinKind::Filter),
                KindPlan::Builtin(_) => DeviceKind::Builtin(BuiltinKind::Compressor),
                KindPlan::Clap { id, name, state } => DeviceKind::Clap {
                    plugin_id: id.clone(),
                    plugin_name: name.clone(),
                    instance: PluginInstanceId::from_u128(next()),
                    state: state.clone().map(Blob::new),
                },
            };
            let params: ParamValues = p.params.iter().cloned().collect();
            Arc::new(
                DeviceSlot::new(DeviceId::from_u128(next()), kind)
                    .with_enabled(p.enabled)
                    .with_params(params),
            )
        })
        .collect()
}

fn build(plan: &DocPlan) -> Document {
    let meta = ProjectMeta::new(
        ProjectId::from_u128(next()),
        plan.title.clone(),
        plan.created.clone(),
        "0.1.0",
    );
    let mut doc = Document::new(meta)
        .with_tempo(TempoBpm::new(plan.tempo).unwrap())
        .with_sample_rate_hint(plan.rate_hint)
        .with_loop(
            plan.loop_range.map(|(s, e)| (Ticks(s), Ticks(e))),
            plan.loop_enabled,
        )
        .unwrap();
    let mut media_ids = Vec::new();
    for m in &plan.media {
        let id = MediaId::from_u128(next());
        media_ids.push(id);
        let hex: String = m.hash.iter().map(|b| format!("{b:02x}")).collect();
        let r = MediaRef::new(
            id,
            m.abs.clone(),
            Blake3Hex::new(hex).unwrap(),
            m.channels,
            m.rate,
            m.frames,
        )
        .unwrap()
        .with_path_relative(m.rel.clone());
        doc = doc.with_media(Arc::new(r));
    }
    let mut tracks = Vec::new();
    for t in &plan.tracks {
        let clips = t
            .clips
            .iter()
            .map(|c| {
                let fi = (c.length as f64 * c.fade_in_frac) as i64;
                let fo = (c.length as f64 * c.fade_out_frac) as i64;
                let shape = if c.linear {
                    FadeShape::Linear
                } else {
                    FadeShape::EqualPower
                };
                Arc::new(
                    Clip::new(
                        ClipId::from_u128(next()),
                        media_ids[c.media_pick % media_ids.len()],
                        Ticks(c.start),
                        Ticks(c.length),
                    )
                    .unwrap()
                    .with_fades(Ticks(fi), Ticks(fo), shape)
                    .unwrap()
                    .with_source_offset(Samples(c.offset))
                    .unwrap()
                    .with_gain_db(db(c.gain))
                    .unwrap()
                    .with_name(c.name.clone())
                    .with_color(c.color.map(|(r, g, b)| Rgb::new(r, g, b))),
                )
            })
            .collect();
        let (r, g, b) = t.color;
        let track = Track::new(
            TrackId::from_u128(next()),
            t.name.clone(),
            Rgb::new(r, g, b),
        )
        .with_volume_db(db(t.volume))
        .unwrap()
        .with_pan(t.pan)
        .unwrap()
        .with_mute(t.mute)
        .with_solo(t.solo)
        .with_clips(clips)
        .with_devices(build_devices(&t.devices));
        tracks.push(Arc::new(track));
    }
    doc.with_tracks(tracks).with_master(Arc::new(
        MasterBus::new()
            .with_volume_db(db(plan.master_volume))
            .unwrap()
            .with_devices(build_devices(&plan.master_devices)),
    ))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// In-memory encode → decode for both formats.
    #[test]
    fn encode_decode_round_trip(plan in doc_plan()) {
        let doc = build(&plan);
        prop_assert!(!rizz_core::validate::has_errors(&rizz_core::validate(&doc)));
        let ext = Extensions::default();
        let rizz = encode_rizz(&doc, &ext, &TestCodec).unwrap();
        let loaded = decode_rizz(&rizz, &TestCodec).unwrap();
        prop_assert_eq!(&*loaded.document, &doc);
        prop_assert!(loaded.extensions.is_empty());
        let json = to_json_bytes(&doc, &ext, &TestCodec, true).unwrap();
        prop_assert_eq!(&*decode_json(&json, &TestCodec).unwrap().document, &doc);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

    /// Full atomic save to disk → open → equal.
    #[test]
    fn save_load_round_trip(plan in doc_plan()) {
        let dir = TempDir::new("prop");
        let doc = build(&plan);
        let path = dir.join("p.rizz");
        save_atomic(&path, &doc, &Extensions::default(), &TestCodec, &SaveOptions::default()).unwrap();
        let loaded = open_project(&path, &TestCodec).unwrap();
        prop_assert_eq!(&*loaded.document, &doc);
        prop_assert_eq!(common::dir_entries(dir.path()), vec!["p.rizz".to_owned()]);
    }
}

/// f32 values travel as shortest decimal text and are parsed via f64; check
/// that this never double-rounds, across a large deterministic sample of bit
/// patterns (params, pan, dB are f32).
#[test]
fn f32_text_round_trip_is_exact() {
    use rizz_persist::dto::ParamValueV1;
    let mut x: u32 = 0x1234_5678;
    for _ in 0..300_000 {
        // xorshift32
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        let v = f32::from_bits(x);
        if !v.is_finite() {
            continue;
        }
        let text = serde_json::to_string(&ParamValueV1::Num(v)).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        let back: ParamValueV1 = serde_json::from_value(value).unwrap();
        assert_eq!(back, ParamValueV1::Num(v), "{text}");
        let back_db: rizz_core::Db = serde_json::from_str(&text).unwrap();
        assert_eq!(back_db.get().to_bits(), v.to_bits(), "{text}");
    }
}
