//! Exercise the real supervisor and isolated worker at a rate different
//! from the backing. A worker that only resamples the WAV cannot pass.
use rizz_core::{DeviceId, NativeInstrumentSlot, TempoBpm};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer, compile,
};
use rizz_persist::{NoCodec, SaveOptions, open_project, save_atomic};
use rizzdaw_cli::{Staging, forge::ProjectForge};
use std::{path::Path, process::Command, sync::Arc};

fn export(project: &Path, name: &str, live: bool) -> Vec<f32> {
    let wav = project.with_file_name(name);
    let mut command = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"));
    command
        .env_remove("RIZZ_FORGE_EXPORT")
        .env_remove("RIZZ_PAGED_EXPORT");
    if live {
        command.env("RIZZ_FORGE_EXPORT", "1");
    }
    let result = command
        .args([
            "render", "--rate", "44100", "--block", "480", "--range", "1",
        ])
        .arg(project)
        .arg(&wav)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let mut reader = hound::WavReader::open(wav).unwrap();
    assert_eq!(
        (reader.spec().sample_rate, reader.spec().channels),
        (44100, 2)
    );
    let samples = reader
        .samples::<f32>()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(samples.iter().all(|v| v.is_finite()) && samples.iter().any(|v| v.abs() > 0.001));
    samples
}

#[test]
fn isolated_worker_replays_only_a_verified_score_and_respects_stale_prints() {
    let scratch = Staging::new(&std::env::temp_dir()).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .current_dir(scratch.path())
        .args(["new-song", "Example", "--bars", "1", "--bpm", "120"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let source = scratch.path().join("Example/Song.rizz");
    let path = source.with_file_name("Export.rizz");
    let starter = open_project(&source, &NoCodec).unwrap().document;
    let track = starter
        .tracks()
        .iter()
        .find(|t| t.name() == "Bass")
        .unwrap();
    let doc = (*starter).clone().with_tracks(vec![track.clone()]);
    let dsp = DspProcessorFactory::new();
    let host = ProjectForge::new(&path, &NoCodec, &dsp);
    let slot = NativeInstrumentSlot {
        id: DeviceId::new(),
        enabled: true,
        patch_json:
            serde_json::json!({"version":1,"set":{"osc1.table":"Coil Jaw", "filter1.mode":"off"}})
                .to_string(),
    };
    let document = host.convert(&doc, track.id(), slot.clone(), 48000).unwrap();
    save_atomic(
        &path,
        &document,
        &Default::default(),
        &host,
        &SaveOptions::default(),
    )
    .unwrap();
    let before = std::fs::read(&path).unwrap();
    let natural = export(&path, "live.wav", true);
    let backing = export(&path, "compat.wav", false);
    assert_eq!(natural.len(), 2 * 88200);
    assert_eq!(backing.len(), natural.len());
    assert!(
        natural
            .iter()
            .zip(&backing)
            .any(|(a, b)| (a - b).abs() > 1e-5)
    );

    // Independent block partition and no decoded media: all expected
    // samples must come from the real instrument, with no duplicate print.
    let plan = compile(
        &document,
        &MediaCacheProvider::from(rizz_media::MediaCache::new()),
        &host,
        &NoPlugins,
        EngineConfig::new(44100, 256),
    )
    .unwrap();
    assert_eq!(plan.device_available(slot.id), Some(true));
    let mut driver = OfflineRenderer::new(Arc::new(plan), 256).unwrap();
    let (mut l, mut r) = (vec![0.; 88200], vec![0.; 88200]);
    driver.render_into(&mut l, &mut r);
    for (i, [a, b]) in natural.as_chunks::<2>().0.iter().enumerate() {
        assert_eq!(
            [a.to_bits(), b.to_bits()],
            [l[i].to_bits(), r[i].to_bits()],
            "frame {i}"
        );
    }

    // An old reader can change tempo without updating the print. Both
    // modes must now play just the backing, even with the resolver enabled.
    let old = open_project(&path, &NoCodec).unwrap();
    let changed = (*old.document)
        .clone()
        .with_tempo(TempoBpm::new(130.).unwrap());
    let stale = path.with_file_name("Legacy.rizz");
    save_atomic(
        &stale,
        &changed,
        &old.extensions,
        &NoCodec,
        &SaveOptions::default(),
    )
    .unwrap();
    let fallback = export(&stale, "fallback.wav", true);
    let legacy = export(&stale, "legacy.wav", false);
    assert_eq!(fallback.len(), legacy.len());
    assert!(
        fallback
            .iter()
            .zip(legacy)
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );
    assert_eq!(std::fs::read(path).unwrap(), before);
}
