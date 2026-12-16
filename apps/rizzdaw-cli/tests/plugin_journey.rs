//! T-202: Night Market with the original optional-key CLAP effect. See
//! docs/evidence/T-202-plugin-journey-linux.md for the opt-in fixture setup.
#![cfg(all(target_os = "linux", target_env = "gnu"))]

use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::{env, fs};

use rizz_core::document::Blob;
use rizz_core::edit::{DeviceTarget, EditCommand, apply};
use rizz_core::{DeviceId, DeviceKind, PluginInstanceId, ProjectId};
use rizz_persist::{NoCodec, open_project, save_atomic};
use rizz_plugin::{CacheEntry, ChildScanner, FileKey, ScanCache};
use rizz_plugin_clap::host_service::{PluginHostService, RestoreOutcome};
use rizz_test_plugin::{PARAM_GAIN, PLUGIN_NAME};

const CLI: &str = env!("CARGO_BIN_EXE_rizzdaw-cli");
const SONG: &str = "Night Market.rizz.json";
const KEY: &str = "org.rizzdaw.layout.key";

fn copy_song() -> PathBuf {
    let root = env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("night-market-{}", ProjectId::new()));
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
    eprintln!("journey artifacts: {}", root.display());
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/night-market");
    fs::copy(source.join(SONG), root.join(SONG)).unwrap();
    let mut count = 0;
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        if entry.path().extension().is_some_and(|ext| ext == "wav") {
            fs::copy(entry.path(), root.join(entry.file_name())).unwrap();
            count += 1;
        }
    }
    assert_eq!(count, 38);
    root
}

// glibc writes one file per process, including the actual render worker.
// A missing trace must never count as evidence that review avoided dlopen.
fn traced(root: &Path, label: &str, args: &[&str]) -> (Output, String) {
    let logs = root.join(label);
    fs::create_dir(&logs).unwrap();
    let out = Command::new(CLI)
        .current_dir(root)
        .env("LOCALAPPDATA", root)
        .env("HOME", root)
        .env("XDG_DATA_HOME", root)
        .env("RIZZ_PAGED_EXPORT", "0")
        .env("LD_DEBUG", "files")
        .env("LD_DEBUG_OUTPUT", logs.join("loader"))
        .args(args)
        .output()
        .unwrap();
    let mut trace = String::new();
    for file in fs::read_dir(logs).unwrap() {
        trace.push_str(&fs::read_to_string(file.unwrap().path()).unwrap());
    }
    assert!(trace.contains("libc.so.6"), "{label}: {out:?}\n{trace}");
    (out, trace)
}

fn refuses_review(root: &Path, label: &str, revision: &str) {
    let (out, trace) = traced(
        root,
        label,
        &[
            "review",
            "Key.rizz",
            "--revision",
            revision,
            "--start",
            "0",
            "--end",
            "3840",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    let error: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(error["error"]["code"], "external_plugin", "{error}");
    assert!(!trace.contains(".clap"), "{trace}");
    assert_eq!(revision, digest(&root.join("Key.rizz")));
}

fn digest(path: &Path) -> String {
    blake3::hash(&fs::read(path).unwrap()).to_string()
}

fn samples(path: &Path) -> Vec<f32> {
    let mut wav = hound::WavReader::open(path).unwrap();
    let spec = wav.spec();
    assert_eq!((spec.channels, spec.sample_rate), (2, 48_000));
    assert_eq!(
        (spec.sample_format, spec.bits_per_sample),
        (hound::SampleFormat::Float, 32)
    );
    assert_eq!(wav.duration(), 96_000);
    let data: Vec<_> = wav.samples::<f32>().collect::<Result<_, _>>().unwrap();
    assert_eq!(data.len(), 192_000);
    assert!(data.iter().all(|x| x.is_finite()));
    data
}

fn check_audio(root: &Path) {
    let dry = samples(&root.join("dry.wav"));
    let wet = samples(&root.join("wet.wav"));
    // Master latency is audible, not compensated. No alignment search.
    for channel in 0..2 {
        assert!(dry[channel..].iter().step_by(2).any(|x| x.abs() > 0.01));
    }
    for (i, &actual) in wet.iter().enumerate() {
        let expected = i.checked_sub(7 * 2).map_or(0., |j| dry[j] * 0.5);
        assert!(
            (actual - expected).abs() <= 1e-6,
            "frame {} channel {}: {actual} vs {expected}",
            i / 2,
            i % 2
        );
    }
}

fn capture_key(plugin: &Path, cache_path: &Path) -> (PluginInstanceId, Vec<u8>) {
    // Probe just this copy, never the user's search roots.
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(plugin).unwrap(),
        status: ChildScanner::new(CLI).probe(plugin).into_status(),
    });
    let descriptors: Vec<_> = cache.plugins().collect();
    assert_eq!(descriptors.len(), 1, "{cache:?}");
    assert_eq!(descriptors[0].id, KEY);
    assert_eq!(descriptors[0].name, PLUGIN_NAME);
    assert_eq!(descriptors[0].path, plugin);
    assert!(
        descriptors[0]
            .features
            .iter()
            .any(|f| f == "rizz:main-only")
    );
    cache.save(cache_path).unwrap();
    let mut host = PluginHostService::new_with_clap(cache);
    let instance = host.instantiate(KEY).unwrap();
    host.set_param(instance, PARAM_GAIN, 0.5).unwrap();
    let state = host.capture_state(instance).unwrap().unwrap();
    assert!(!state.is_empty());
    (instance, state)
}

#[test]
#[ignore = "requires RIZZ_MAIN_ONLY=1 and the original RIZZ_CLAP_MATRIX/key.clap"]
fn night_market_optional_key_review_export_and_missing_state() {
    assert_eq!(env::var("RIZZ_MAIN_ONLY").unwrap(), "1");
    let matrix = PathBuf::from(env::var_os("RIZZ_CLAP_MATRIX").unwrap());
    let root = copy_song();
    let plugin = root.join("key.clap");
    fs::copy(matrix.join("key.clap"), &plugin).unwrap();
    eprintln!("key.clap BLAKE3 {}", digest(&plugin));

    // Use the disposable profile's default location so review could find it too.
    let cache_path = root.join("RizzDAW/plugins/clap-cache.json");
    let (instance, state) = capture_key(&plugin, &cache_path);
    let original = open_project(&root.join(SONG), &NoCodec).unwrap();
    let device = DeviceId::new();
    let kind = DeviceKind::Clap {
        plugin_id: KEY.into(),
        plugin_name: PLUGIN_NAME.into(),
        instance,
        state: Some(Blob::new(state.clone())),
    };
    let doc = apply(
        &original.document,
        &EditCommand::AddDevice {
            target: DeviceTarget::Master,
            index: 0,
            id: device,
            kind: kind.clone(),
        },
    )
    .unwrap();
    let project = root.join("Key.rizz");
    save_atomic(
        &project,
        &doc,
        &original.extensions,
        &NoCodec,
        &Default::default(),
    )
    .unwrap();
    let revision = digest(&project);
    eprintln!("Key.rizz revision {revision}");
    refuses_review(&root, "review-installed", &revision);

    let render = |label, song, wav| {
        traced(
            &root,
            label,
            &[
                "render",
                song,
                wav,
                "--range",
                "1",
                "--block",
                "512",
                "--rate",
                "48000",
                "--plugin-cache",
                cache_path.to_str().unwrap(),
            ],
        )
    };
    let (dry, trace) = render("native", SONG, "dry.wav");
    assert!(dry.status.success(), "{dry:?}");
    assert!(!trace.contains(".clap"), "{trace}");
    let (wet, trace) = render("authorized", "Key.rizz", "wet.wav");
    assert!(wet.status.success(), "{wet:?}");
    assert!(trace.contains(plugin.to_str().unwrap()), "{trace}");
    check_audio(&root);

    fs::remove_file(&plugin).unwrap();
    refuses_review(&root, "review-missing", &revision);
    let (missing, trace) = render("missing", "Key.rizz", "missing.wav");
    assert_eq!(missing.status.code(), Some(4), "{missing:?}");
    assert!(!trace.contains(".clap"), "{trace}");
    assert!(
        String::from_utf8_lossy(&missing.stderr)
            .contains(&format!("Unavailable CLAP plugin {KEY}")),
        "{missing:?}"
    );
    assert!(!root.join("missing.wav").try_exists().unwrap());
    assert_eq!(digest(&project), revision);

    // Export refuses missing effects, but opening and saving must still work.
    let loaded = open_project(&project, &NoCodec).unwrap();
    let mut host = PluginHostService::new_with_clap(ScanCache::load(&cache_path).unwrap());
    let reports = host.restore_instances_from_document(&loaded.document);
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!((reports[0].device, reports[0].instance), (device, instance));
    assert!(
        matches!(reports[0].outcome, RestoreOutcome::Missing(_)),
        "{reports:?}"
    );
    assert!(host.is_missing(instance));
    assert_eq!(host.capture_state(instance).unwrap(), Some(state));
    let captured = host.capture_states_into_document(&loaded.document);
    assert!(captured.failures.is_empty(), "{:?}", captured.failures);
    assert_eq!((captured.captured, captured.missing_preserved), (0, 1));
    let saved = root.join("Resaved.rizz");
    save_atomic(
        &saved,
        &captured.document,
        &loaded.extensions,
        &NoCodec,
        &Default::default(),
    )
    .unwrap();
    let reopened = open_project(&saved, &NoCodec).unwrap();
    let slot = &reopened.document.master().devices()[0];
    assert_eq!(slot.id(), device);
    assert_eq!(slot.kind(), &kind);

    if env::var_os("RIZZ_JOURNEYS_KEEP").is_none() {
        fs::remove_dir_all(root).unwrap();
    }
}
