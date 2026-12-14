//! J-5 plus the CLAP part of J-3/J-6. Feed the real CLI scan cache into
//! the host, never a hand-built descriptor. Compare the host's wet output
//! with half a plugin-free CLI render; the CLI suite also tests wet export.

use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
use std::fs;
use std::sync::Arc;

use rizz_core::edit::{DeviceTarget, EditCommand, TrackMix};
use rizz_core::{DeviceId, DeviceKind, Document};
use rizz_engine::alloc_guard::assert_no_alloc;
use rizz_engine::plugin_node::ClapPluginProvider;
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, OfflineRenderer, compile,
};
use rizz_persist::open_project;
use rizz_plugin::ScanCache;
use rizz_plugin_clap::host_service::{PluginHostService, RestoreOutcome};
use rizz_test_plugin::{PARAM_GAIN, PLUGIN_ID, PLUGIN_NAME, decode_state};

use crate::driver::{Case, artifacts, run};
use crate::fixture::{BAR, Codec, Take, save};
use crate::playback::assert_pcm;

pub fn install_fixture(case: &Case) -> std::path::PathBuf {
    let folder = case.dir.join("plugins");
    fs::create_dir(&folder).unwrap();
    let library = artifacts().join(format!("{DLL_PREFIX}rizz_test_plugin{DLL_SUFFIX}"));
    fs::copy(library, folder.join("rizz-test-plugin.clap")).expect("build rizz-test-plugin first");
    folder
}

fn scan(case: &Case) -> ScanCache {
    install_fixture(case);
    // Windows does not allow child-process overrides of COMMONPROGRAMFILES,
    // so real system plugins may appear in scan totals. Verify the fixture
    // is discovered and the cache lifecycle works, not exact counts.
    let first = run(case.cli().arg("scan-plugins"));
    assert!(first.contains("probed="), "{first}");
    assert!(!first.contains("probed=0"), "{first}");
    let again = run(case.cli().arg("scan-plugins"));
    assert!(again.contains("probed=0"), "{again}");
    let cache = ScanCache::load(&case.dir.join("local/RizzDAW/plugins/clap-cache.json")).unwrap();
    assert!(
        cache.plugins().any(|p| p.id == "org.rizzdaw.test-plugin"),
        "fixture plugin not found in scan cache"
    );
    cache
}

fn render(
    doc: &Document,
    media: &MediaCacheProvider,
    host: &mut PluginHostService,
    block: usize,
) -> Vec<f32> {
    let plan = compile(
        doc,
        media,
        &DspProcessorFactory,
        &ClapPluginProvider::new(host),
        EngineConfig::new(48_000, block),
    )
    .unwrap();
    assert!(plan.report().is_clean(), "{}", plan.report());
    assert_eq!(host.checked_out_instances().len(), 1);
    let mut renderer = OfflineRenderer::new(Arc::new(plan), block).unwrap();
    let (mut left, mut right) = (vec![0.; BAR], vec![0.; BAR]);
    assert_no_alloc(|| renderer.render_into(&mut left, &mut right));
    drop(renderer);
    let _ = host.poll();
    assert!(host.checked_out_instances().is_empty());
    left.into_iter()
        .zip(right)
        .flat_map(|(l, r)| [l, r])
        .collect()
}

#[test]
fn j5_scan_insert_change_save_restore() {
    let case = Case::new("J-5");
    let cache = scan(&case);
    let mut take = Take::mixed(&case.dir);
    take.edit(EditCommand::SetTrackMix {
        track: take.doc.tracks()[1].id(),
        mix: TrackMix::Mute(true),
    });
    let dry = case.dir.join("dry.rizz");
    save(&dry, &take.doc, &take.ext);
    let dry = case.render(&dry, "dry.wav", 512, BAR);
    let half: Vec<_> = dry.iter().map(|s| s * 0.5).collect();

    let mut host = PluginHostService::new_with_clap(cache.clone());
    let instance = host.instantiate(PLUGIN_ID).unwrap();
    take.edit(EditCommand::AddDevice {
        target: DeviceTarget::Track(take.doc.tracks()[0].id()),
        index: 2,
        id: DeviceId::new(),
        kind: DeviceKind::Clap {
            plugin_id: PLUGIN_ID.into(),
            plugin_name: PLUGIN_NAME.into(),
            instance,
            state: None,
        },
    });
    host.set_param(instance, PARAM_GAIN, 0.5).unwrap();
    #[cfg(windows)]
    {
        assert!(host.has_editor(instance));
        host.open_editor(instance, "Low", None).unwrap();
        assert!(host.is_editor_open(instance));
        host.close_editor(instance);
        assert!(!host.is_editor_open(instance));
    }
    let wet = render(&take.doc, &take.media, &mut host, 512);
    assert_pcm(&wet, &half);
    let capture = host.capture_states_into_document(&take.doc);
    assert!(capture.failures.is_empty() && capture.captured == 1);
    let blob = host.capture_state(instance).unwrap().unwrap();
    let state = decode_state(&blob).unwrap();
    assert_eq!(state.gain, 0.5);
    assert!(state.counter > 0);
    save(&case.song(), &capture.document, &take.ext);
    drop(host);

    let info = case.info(&case.song());
    let saved = &info["tracks"][0]["devices"][2];
    assert_eq!(saved["plugin_id"], PLUGIN_ID);
    assert_eq!(saved["instance"], instance.to_string());
    assert_eq!(saved["state_bytes"], blob.len());
    let loaded = open_project(&case.song(), &Codec).unwrap();
    assert_eq!(*loaded.document, capture.document);
    assert_eq!(loaded.extensions, take.ext);
    for block in [64, 512, 4096] {
        let mut fresh = PluginHostService::new_with_clap(cache.clone());
        let reports = fresh.restore_instances_from_document(&loaded.document);
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].outcome, RestoreOutcome::Restored);
        assert!(!fresh.is_active(instance));
        assert_eq!(fresh.capture_state(instance).unwrap().unwrap(), blob);
        let gain = fresh
            .generic_params(instance)
            .unwrap()
            .into_iter()
            .find(|p| p.info.id == PARAM_GAIN)
            .unwrap();
        assert_eq!(gain.value, Some(0.5));
        let restored = render(&loaded.document, &take.media, &mut fresh, block);
        assert_pcm(&restored, &wet);
        assert_pcm(&restored, &half);
    }

    // A subsequent installation without this plugin must still be able to
    // save a usable project without replacing the opaque state.
    let mut missing = PluginHostService::new_with_clap(ScanCache::new());
    let reports = missing.restore_instances_from_document(&loaded.document);
    assert!(matches!(reports[0].outcome, RestoreOutcome::Missing(_)));
    let preserved = missing.capture_states_into_document(&loaded.document);
    assert_eq!(preserved.missing_preserved, 1);
    let path = case.dir.join("missing.rizz");
    save(&path, &preserved.document, &loaded.extensions);
    let reopened = open_project(&path, &Codec).unwrap();
    assert_eq!(*reopened.document, capture.document);
    assert_eq!(reopened.extensions, take.ext);
}
