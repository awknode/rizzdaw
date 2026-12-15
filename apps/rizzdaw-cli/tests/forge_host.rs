//! CR-014 from real synth clips through a moved project and a verified plan.
use rizz_core::{DeviceId, NativeInstrumentSlot, Passthrough};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer, compile,
};
use rizz_persist::{NoCodec, SaveOptions, open_project, save_atomic};
use rizzdaw_cli::{Staging, forge::ProjectForge};
use serde_json::json;
use std::{fs, process::Command, sync::Arc};

#[test]
fn moved_print_plays_live_and_modified_backing_cannot_replace_the_project() {
    let temp = Staging::new(&std::env::temp_dir()).unwrap();
    let root = temp.path();
    let creation = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .current_dir(root)
        .args(["new-song", "Source", "--bars", "1"])
        .output()
        .unwrap();
    assert!(
        creation.status.success(),
        "{}",
        String::from_utf8_lossy(&creation.stdout)
    );
    let source = root.join("Source/Song.rizz");
    let original = open_project(&source, &NoCodec).unwrap();
    let track = original
        .document
        .tracks()
        .iter()
        .find(|t| t.name() == "Bass")
        .unwrap();
    let id = track.id();
    let doc = (*original.document)
        .clone()
        .with_tracks(vec![track.clone()]);
    let factory = DspProcessorFactory::new();
    let host = ProjectForge::new(&source, &NoCodec, &factory);
    let slot = NativeInstrumentSlot {
        id: DeviceId::new(),
        enabled: true,
        patch_json: json!({"version":1,"set":{"osc1.table":"Coil Jaw","filter1.mode":"off"}})
            .to_string(),
    };
    let modified = (**track).clone().with_passthrough(Passthrough::from_json(
        json!({(rizz_engine::modulators::KEY):{"version":1,"modulators":[]}}).to_string(),
    ));
    assert!(host.bind(&modified, &slot).is_err());
    let converted = host.convert(&doc, id, slot.clone(), 48000).unwrap();
    assert!(doc.track(id).unwrap().native_instrument().is_none());
    assert!(host.convert(&converted, id, slot.clone(), 48000).is_err());
    let saved = root.join("Source/Live.rizz");
    let opts = SaveOptions::default();
    save_atomic(&saved, &converted, &Default::default(), &host, &opts).unwrap();
    fs::rename(root.join("Source"), root.join("Moved")).unwrap();
    let path = root.join("Moved/Live.rizz");
    let old = open_project(&path, &NoCodec).unwrap();
    let old_track = old.document.track(id).unwrap();
    assert!(old_track.native_instrument().is_none());
    assert_eq!(old_track.clips().len(), 1);
    let media = &old.document.media()[&old_track.clips()[0].media()];
    let wav = root.join("Moved").join(media.path_relative().unwrap());
    assert!(wav.is_file());
    let moved = ProjectForge::new(&path, &NoCodec, &factory);
    let loaded = open_project(&path, &moved).unwrap();
    assert_eq!(
        loaded.document.track(id).unwrap().native_instrument(),
        Some(&slot)
    );
    let empty = MediaCacheProvider::from(rizz_media::MediaCache::new());
    let cfg = EngineConfig {
        sample_rate: 48000,
        max_block: 512,
        ..Default::default()
    };
    let plan = compile(&loaded.document, &empty, &moved, &NoPlugins, cfg).unwrap();
    assert_eq!(plan.device_available(slot.id), Some(true));
    let mut player = OfflineRenderer::new(Arc::new(plan), 512).unwrap();
    let (mut l, mut r) = (vec![0.; 48000], vec![0.; 48000]);
    player.render_into(&mut l, &mut r);
    assert!(l.iter().chain(&r).any(|v| v.abs() > 0.001));

    // A valid cache entry cannot vouch for a file changed after loading.
    let before = fs::read(&path).unwrap();
    let mut bytes = fs::read(&wav).unwrap();
    bytes[128] ^= 1;
    fs::write(&wav, bytes).unwrap();
    let fallback = compile(&loaded.document, &empty, &moved, &NoPlugins, cfg).unwrap();
    assert_eq!(fallback.device_available(slot.id), None);
    assert!(!fallback.report().warnings.is_empty());
    assert!(save_atomic(&path, &loaded.document, &loaded.extensions, &moved, &opts).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    let inactive = open_project(&path, &moved).unwrap();
    assert!(
        inactive
            .document
            .track(id)
            .unwrap()
            .native_instrument()
            .is_none()
    );
}
