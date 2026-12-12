//! A one-bar take at 120 BPM. All IDs are fresh; musical positions and
//! signals are fixed. The two source files are also the manual drop fixture.

use std::path::Path;
use std::sync::Arc;

use rizz_core::edit::{DeviceTarget, EditCommand, TrackMix, TrimEdge, apply};
use rizz_core::{
    BuiltinKind, Clip, ClipId, Db, DeviceId, DeviceKind, Document, FadeShape, ProjectId,
    ProjectMeta, Rgb, Ticks, TrackId,
};
use rizz_engine::MediaCacheProvider;
use rizz_media::{ImportOptions, MediaCache, PeakCache, import};
use rizz_persist::project::{decode_json_value, to_json_value};
use rizz_persist::{Extensions, ParamCodec, SaveOptions, save_atomic};
use serde_json::json;

pub const BAR: usize = 96_000;

pub struct Codec;

impl ParamCodec for Codec {
    fn choices(&self, ty: &str, key: &str) -> Option<&'static [&'static str]> {
        rizz_dsp::builtin_params(BuiltinKind::from_type_str(ty)?)
            .iter()
            .find(|desc| desc.key == key && desc.is_discrete())
            .map(|desc| desc.choices)
    }
}

pub fn save(path: &Path, doc: &Document, ext: &Extensions) {
    save_atomic(path, doc, ext, &Codec, &SaveOptions::default()).unwrap();
}

pub struct Take {
    pub doc: Arc<Document>,
    pub media: MediaCacheProvider,
    pub ext: Extensions,
}

impl Take {
    pub fn edit(&mut self, cmd: EditCommand) {
        self.doc = apply(&self.doc, &cmd).unwrap();
    }

    pub fn arrange(dir: &Path) -> Self {
        let cache = Arc::new(MediaCache::new());
        let peaks = Arc::new(PeakCache::new(dir.join("peaks")));
        let mut take = Self {
            doc: Arc::new(Document::new(ProjectMeta::new(
                ProjectId::new(),
                "MySong",
                "2026-01-01T00:00:00Z",
                "0.1.0",
            ))),
            media: MediaCacheProvider::new(cache.clone()),
            ext: Extensions::default(),
        };
        for (name, hz, dx, edge, delta) in [
            ("Low", 220., 960, TrimEdge::End, -480),
            ("High", 660., 1920, TrimEdge::Start, 240),
        ] {
            let file = format!("{name} tone.wav");
            let path = dir.join(&file);
            rizz_fixtures::write_wav(
                &path,
                &[source(hz)],
                48_000,
                rizz_fixtures::WavFormat::Float32,
            )
            .unwrap();
            let imported = import(
                path,
                ImportOptions {
                    cache: Some(cache.clone()),
                    peaks: Some(peaks.clone()),
                    engine_rate: Some(48_000),
                    media_id: None,
                },
            )
            .wait()
            .unwrap();
            assert!(imported.warnings.is_empty() && imported.peaks.is_some());
            assert_eq!(imported.length_frames(), 48_000);

            let track = TrackId::new();
            let clip = ClipId::new();
            take.edit(EditCommand::AddMedia {
                media: imported.media_ref().unwrap().with_path_relative(Some(file)),
            });
            take.edit(EditCommand::AddTrack {
                id: track,
                name: name.into(),
                color: Rgb::new(84, 92, 200),
                index: None,
            });
            take.edit(EditCommand::AddClip {
                track,
                clip: Clip::new(clip, imported.media_id, Ticks(0), Ticks(1920))
                    .unwrap()
                    .with_name(name),
            });
            take.edit(EditCommand::MoveClip {
                clip,
                dx: Ticks(dx),
                to_track: None,
            });
            take.edit(EditCommand::TrimClip {
                clip,
                edge,
                delta: Ticks(delta),
            });
        }
        // Seed unknown fields via the actual loader. This works with both
        // the Extensions map and CR-002's per-entity passthrough fields.
        let mut seed = to_json_value(&take.doc, &take.ext, &Codec).unwrap();
        seed["take_notes"] = json!(["one", 2]);
        for (i, hz) in [220, 660].into_iter().enumerate() {
            seed["project"]["tracks"][i]["clips"][0]["source_note"] = json!({"hz": hz});
        }
        let loaded = decode_json_value(seed.clone(), &Codec).unwrap();
        take.doc = loaded.document;
        take.ext = loaded.extensions;
        assert_eq!(to_json_value(&take.doc, &take.ext, &Codec).unwrap(), seed);
        take
    }

    pub fn mixed(dir: &Path) -> Self {
        let mut take = Self::arrange(dir);
        let track = take.doc.tracks()[0].id();
        take.edit(EditCommand::SetFade {
            clip: take.doc.tracks()[0].clips()[0].id(),
            fade_in: Ticks(120),
            fade_out: Ticks(120),
            shape: FadeShape::EqualPower,
        });
        for mix in [TrackMix::Volume(Db::new(-6.).unwrap()), TrackMix::Pan(-0.5)] {
            take.edit(EditCommand::SetTrackMix { track, mix });
        }
        for (index, kind, params) in [
            (0, BuiltinKind::Filter, [("mode", 0.), ("freq_hz", 1_500.)]),
            (
                1,
                BuiltinKind::Compressor,
                [("threshold_db", -24.), ("ratio", 6.)],
            ),
        ] {
            let id = DeviceId::new();
            take.edit(EditCommand::AddDevice {
                target: DeviceTarget::Track(track),
                index,
                id,
                kind: DeviceKind::Builtin(kind),
            });
            for (key, value) in params {
                take.edit(EditCommand::SetParam {
                    device: id,
                    key: key.into(),
                    value,
                });
            }
        }
        take
    }
}

pub fn source(hz: f64) -> Vec<f32> {
    let mut signal = rizz_fixtures::sine(hz, 0.4, 48_000, 48_000);
    // Different, non-zero onsets let the test detect a missing source trim
    // even though the steady component is periodic.
    signal[0] = 0.3;
    signal[6_000] = -0.2;
    signal
}
