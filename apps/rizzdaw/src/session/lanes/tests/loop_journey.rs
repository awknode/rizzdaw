//! T-202: exercise the optional-key effect on Night Market's Glass canopy.
use super::*;
use rizz_core::{Db, MasterBus, Ticks, Track};
use rizz_engine::freeze::is_frozen;
use rizz_engine::mix::Patch;
use rizz_engine::plugin_node::ClapPluginProvider;
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, OfflineRenderer, compile,
};
use rizz_plugin::{CacheEntry, ChildScanner, FileKey, ScanCache};
use rizz_plugin_clap::host_service::{PluginHostService, RestoreOutcome};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{env, fs};

const KEY: &str = "org.rizzdaw.layout.key";
const SONG: &str = "Night Market.rizz.json";
const CLIP_FRAMES: usize = 384_000; // four bars at 120 BPM, 48 kHz
const LATENCY: usize = 7;

fn open_copy(dir: &Path) -> Session {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/night-market");
    fs::copy(source.join(SONG), dir.join(SONG)).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        if entry.path().extension().is_some_and(|ext| ext == "wav") {
            fs::copy(entry.path(), dir.join(entry.file_name())).unwrap();
        }
    }

    // Seed the isolated cache for restore before the startup worker finishes.
    let cli = PathBuf::from(env::var_os("RIZZ_FLOW_BIN").unwrap())
        .join(format!("rizzdaw-cli{}", env::consts::EXE_SUFFIX));
    let matrix = PathBuf::from(env::var_os("RIZZ_CLAP_MATRIX").unwrap());
    let module = dir.join("key.clap");
    fs::copy(matrix.join("key.clap"), &module).unwrap();
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(&module).unwrap(),
        status: ChildScanner::new(&cli).probe(&module).into_status(),
    });
    let plugins: Vec<_> = cache.plugins().collect();
    assert_eq!(plugins.len(), 1, "{cache:?}");
    assert_eq!(plugins[0].id, KEY);
    assert!(plugins[0].features.iter().any(|f| f == "rizz:main-only"));
    cache
        .save(&dir.join("plugins/isolated-clap-cache.json"))
        .unwrap();
    let mut session = Session::new(&AppOptions {
        null_audio: true,
        scanner: Some(cli),
        isolated_clap_files: Some(vec![module.clone()]),
        paths: Some(AppPaths::under(dir)),
        project: Some(dir.join(SONG)),
        ..Default::default()
    })
    .unwrap();
    // The project may need to restore before the first scan is collected.
    let restored = session.host().registry().plugins();
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].id, KEY);
    assert_eq!(restored[0].path, module);
    settle(&mut session);
    assert_eq!(session.audio.rate(), 48_000);
    assert_eq!(session.document().media().len(), 38);
    session
}

fn insert_automated_key(s: &mut Session, id: TrackId) -> Lane {
    s.apply(ModelAction::Select(Selection {
        track: Some(id),
        ..Default::default()
    }))
    .unwrap();
    s.apply(ModelAction::InsertDevice("RizzDAW Test Plugin".into()))
        .unwrap();
    settle(s);
    let target = s
        .lane_targets()
        .into_iter()
        .find(|t| t.owner == Some(id) && t.id == 1)
        .unwrap_or_else(|| panic!("Key gain unavailable: {:?}", s.notices));
    assert_eq!(
        target.parameter,
        Parameter::Plugin {
            plugin_id: KEY.into(),
            id: 1
        }
    );
    let lane = Lane {
        device: target.device,
        parameter: target.parameter.clone(),
        points: vec![
            Point {
                tick: 0,
                value: 0.5,
                shape: Shape::Step,
            },
            Point {
                tick: 961,
                value: 0.25,
                shape: Shape::Step,
            },
        ],
    };
    s.commit_lane(&target, lane.clone()).unwrap();
    settle(s);
    lane
}

// Both paths start with a fresh delay line. Gain is applied on input, so
// the seven samples in flight at a loop wrap still belong to the prior lap.
fn compare(channel: usize, actual: &[f32], source: impl Fn(usize) -> f32) {
    for (i, &sample) in actual.iter().enumerate() {
        let expected = i.checked_sub(LATENCY).map_or(0., &source);
        assert!(
            (sample - expected).abs() <= 1e-6,
            "channel {channel}, frame {i}: got {sample}, expected {expected}"
        );
    }
}

fn check_loop(s: &Session, id: TrackId, device: DeviceId) {
    // Keep the null driver running on its own host. Restore the same captured
    // device and lane on a private plan with no sends, ducking or filtering.
    let snapshot = s.export_snapshot().unwrap();
    let track = Patch::default()
        .apply(snapshot.doc.track(id).unwrap())
        .unwrap()
        .with_volume_db(Db::new(0.).unwrap())
        .unwrap()
        .with_pan(0.)
        .unwrap();
    let dry = s.audio.cache.native(track.clips()[0].media()).unwrap();
    let doc = (*snapshot.doc)
        .clone()
        .with_tracks(vec![Arc::new(track)])
        .with_master(Arc::new(MasterBus::new()))
        .with_loop(Some((Ticks(959), Ticks(963))), true)
        .unwrap();
    let mut host = PluginHostService::new_with_clap(s.host().cache().clone());
    let reports = host.restore_instances_from_document(&doc);
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].outcome, RestoreOutcome::Restored);
    let plan = compile(
        &doc,
        &MediaCacheProvider::new(s.audio.cache.clone()),
        &DspProcessorFactory,
        &ClapPluginProvider::new(&host),
        EngineConfig::new(48_000, 256),
    )
    .unwrap();
    assert_eq!(plan.device_latency(device), Some(7));
    let mut renderer = OfflineRenderer::new(Arc::new(plan), 256).unwrap();
    renderer.start_at(23_975); // 25 frames/tick; step after 50 frames, wrap after 100
    let (mut left, mut right) = ([0.; 256], [0.; 256]);
    renderer.render_into(&mut left, &mut right);
    assert!(!renderer.engine_mut().is_faulted());
    assert_eq!(renderer.engine_mut().position_samples(), 24_031);
    let level = 10f32.powf(-2. / 20.) * std::f32::consts::FRAC_1_SQRT_2;
    for (ch, output) in [left, right].iter().enumerate() {
        let input = &dry.channels()[ch];
        assert!(input[24_024..=24_025].iter().all(|x| x.abs() > 0.01));
        compare(ch, output, |i| {
            let pos = i % 100;
            input[23_975 + pos] * level * if pos < 50 { 0.5 } else { 0.25 }
        });
    }
}

fn check_print(s: &Session, source: &Track) {
    let frozen = s.document().track(source.id()).unwrap();
    assert!(is_frozen(frozen), "{:?}", s.notices);
    assert!(frozen.devices().is_empty());
    assert_eq!(frozen.clips().len(), 1);
    assert_eq!(Patch::read(frozen).unwrap(), Patch::read(source).unwrap());
    let media = frozen.clips()[0].media();
    let file = Path::new(s.document().media()[&media].path_absolute());
    assert!(
        file.is_file() && file.starts_with(s.paths.local.join("Prints")),
        "{file:?}"
    );
    let printed = s.audio.cache.native(media).unwrap();
    assert_eq!(printed.sample_rate(), 48_000);
    assert_eq!(printed.frames(), 2_688_000);
    assert_eq!(printed.channels().len(), 2);

    // The print is pre-fader. Use the original stereo media, not a second
    // engine render. Glass canopy has seven contiguous, unfaded four-bar clips.
    let dry: Vec<_> = source
        .clips()
        .iter()
        .map(|clip| {
            let audio = s.audio.cache.native(clip.media()).unwrap();
            assert_eq!(audio.frames(), CLIP_FRAMES);
            assert_eq!(audio.channels().len(), 2);
            (audio, 10f32.powf(clip.gain_db().get() / 20.))
        })
        .collect();
    assert_eq!(dry.len(), 7);
    for (ch, samples) in printed.channels().iter().enumerate() {
        compare(ch, samples, |i| {
            let (clip, gain) = &dry[i / CLIP_FRAMES];
            let step = if i < 24_025 { 0.5 } else { 0.25 };
            clip.channels()[ch][i % CLIP_FRAMES] * gain * step
        });
    }
}

#[test]
#[ignore = "requires RIZZ_MAIN_ONLY=1, RIZZ_CLAP_MATRIX/key.clap and RIZZ_FLOW_BIN/rizzdaw-cli"]
fn night_market_key_loops_freezes_and_thaws() {
    assert_eq!(env::var("RIZZ_MAIN_ONLY").unwrap(), "1");
    let root = rizzdaw_cli::Staging::new(&env::temp_dir().canonicalize().unwrap()).unwrap();
    let mut s = open_copy(root.path());
    let id: TrackId = "5b23d5cd-5ee4-5a18-81be-a8968a04c103".parse().unwrap();
    assert_eq!(s.document().track(id).unwrap().name(), "Glass canopy");
    let lane = insert_automated_key(&mut s, id);
    let source = s.document().track(id).unwrap().clone();
    let DeviceKind::Clap { instance, .. } = source.devices()[0].kind() else {
        panic!("missing Key insert");
    };
    check_loop(&s, id, lane.device);

    let count = s.undo_len();
    s.set_frozen(id, true).unwrap();
    settle(&mut s);
    check_print(&s, &source);
    assert_eq!(s.undo_len(), count + 1);

    let path = root.path().join("Frozen.rizz");
    s.save_as(&path).unwrap();
    settle(&mut s);
    s.open(&path).unwrap();
    settle(&mut s);
    assert!(is_frozen(s.document().track(id).unwrap()));
    s.set_frozen(id, false).unwrap();
    settle(&mut s);
    let restored = s.document().track(id).unwrap();
    assert!(!is_frozen(restored));
    assert_eq!(restored.clips(), source.clips());
    assert_eq!(restored.devices().len(), 1);
    let slot = &restored.devices()[0];
    assert_eq!(slot.id(), lane.device);
    assert!(
        matches!(slot.kind(), DeviceKind::Clap { instance: got, plugin_id, state: Some(blob), .. }
        if got == instance && plugin_id == KEY && !blob.as_bytes().is_empty())
    );
    assert!(!s.host().is_missing(*instance));
    assert!(
        s.lane_targets()
            .iter()
            .any(|t| t.owner == Some(id) && t.matches(&lane))
    );
    assert_eq!(Lanes::read(restored).unwrap().lanes, [lane]);
    check_loop(&s, id, slot.id());
}
