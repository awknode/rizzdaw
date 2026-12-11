//! Shared helpers for rizz-persist integration tests.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rizz_core::document::{Blake3Hex, Blob, FadeShape, MediaRef, Rgb};
use rizz_core::{
    BuiltinKind, Clip, ClipId, Db, DeviceId, DeviceKind, DeviceSlot, Document, MasterBus, MediaId,
    ParamValues, PluginInstanceId, ProjectId, ProjectMeta, Samples, TempoBpm, Ticks, Track,
    TrackId,
};
use rizz_persist::ParamCodec;

/// Test codec: `builtin.filter` `mode` is enumerated.
pub struct TestCodec;

pub const FILTER_MODES: &[&str] = &["low_pass", "high_pass", "band_pass", "notch"];

impl ParamCodec for TestCodec {
    fn choices(&self, device_type: &str, key: &str) -> Option<&'static [&'static str]> {
        (device_type == "builtin.filter" && key == "mode").then_some(FILTER_MODES)
    }
}

/// A unique temporary directory removed on drop.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> Self {
        let p = std::env::temp_dir()
            .join("rizz-persist-tests")
            .join(format!("{tag}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
    pub fn join(&self, p: impl AsRef<Path>) -> PathBuf {
        self.0.join(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Names of entries in `dir` (sorted).
pub fn dir_entries(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

pub fn hash_hex(bytes: &[u8]) -> Blake3Hex {
    Blake3Hex::new(blake3::hash(bytes).to_hex().to_string()).unwrap()
}

pub fn id(n: u128) -> u128 {
    0x5a5a_0000_0000_4000_8000_0000_0000_0000 | n
}

/// A deterministic, fully featured sample project.
pub fn sample_document() -> Document {
    let media_a = MediaRef::new(
        MediaId::from_u128(id(1)),
        "C:\\audio\\kick.wav",
        hash_hex(b"kick"),
        2,
        48_000,
        96_000,
    )
    .unwrap()
    .with_path_relative(Some("kick.wav".into()));
    let media_b = MediaRef::new(
        MediaId::from_u128(id(2)),
        "C:\\audio\\pad.flac",
        hash_hex(b"pad"),
        1,
        44_100,
        441_000,
    )
    .unwrap();

    let clip1 = Clip::new(
        ClipId::from_u128(id(10)),
        media_a.id(),
        Ticks(0),
        Ticks(3840),
    )
    .unwrap()
    .with_gain_db(Db::new(-3.5).unwrap())
    .unwrap()
    .with_fades(Ticks(120), Ticks(240), FadeShape::Linear)
    .unwrap()
    .with_source_offset(Samples(100))
    .unwrap()
    .with_name("Kick 1")
    .with_color(Some(Rgb::new(1, 2, 3)));
    let clip2 = Clip::new(
        ClipId::from_u128(id(11)),
        media_b.id(),
        Ticks(1920),
        Ticks(7680),
    )
    .unwrap()
    .with_gain_db(Db::NEG_INF)
    .unwrap();

    let filter = DeviceSlot::new(
        DeviceId::from_u128(id(20)),
        DeviceKind::Builtin(BuiltinKind::Filter),
    )
    .with_params(
        ParamValues::new()
            .with("mode", 2.0)
            .with("freq_hz", 1000.0)
            .with("q", 0.75),
    );
    let clap = DeviceSlot::new(
        DeviceId::from_u128(id(21)),
        DeviceKind::Clap {
            plugin_id: "com.example.gain".into(),
            plugin_name: "Example Gain".into(),
            instance: PluginInstanceId::from_u128(id(22)),
            state: Some(Blob::new(vec![0u8, 1, 2, 255, 254, 42])),
        },
    )
    .with_enabled(false);
    let comp = DeviceSlot::new(
        DeviceId::from_u128(id(23)),
        DeviceKind::Builtin(BuiltinKind::Compressor),
    )
    .with_params(
        ParamValues::new()
            .with("threshold_db", -18.0)
            .with("ratio", 4.0),
    );

    let drums = Track::new(
        TrackId::from_u128(id(30)),
        "Drums",
        Rgb::new(0xFF, 0x4D, 0x8D),
    )
    .with_volume_db(Db::new(-1.25).unwrap())
    .unwrap()
    .with_pan(-0.5)
    .unwrap()
    .with_solo(true)
    .with_clips(vec![Arc::new(clip1)])
    .with_devices(vec![Arc::new(filter), Arc::new(clap)]);
    let pads = Track::new(TrackId::from_u128(id(31)), "Pads ✨", Rgb::new(0, 128, 255))
        .with_volume_db(Db::NEG_INF)
        .unwrap()
        .with_mute(true)
        .with_clips(vec![Arc::new(clip2)]);

    let mut meta = ProjectMeta::new(
        ProjectId::from_u128(id(40)),
        "My Song",
        "2026-12-11T10:00:00Z",
        "0.1.0",
    );
    meta.modified_utc = "2026-12-11T11:30:00Z".into();
    Document::new(meta)
        .with_tempo(TempoBpm::new(128.5).unwrap())
        .with_sample_rate_hint(44_100)
        .with_loop(Some((Ticks(0), Ticks(15_360))), true)
        .unwrap()
        .with_media(Arc::new(media_a))
        .with_media(Arc::new(media_b))
        .with_track(Arc::new(drums))
        .with_track(Arc::new(pads))
        .with_master(Arc::new(
            MasterBus::new()
                .with_volume_db(Db::new(2.0).unwrap())
                .unwrap()
                .with_devices(vec![Arc::new(comp)]),
        ))
}
