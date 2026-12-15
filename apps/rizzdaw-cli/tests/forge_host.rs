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
    let preserved = json!({"vendor.extra":{"items":[1,"two",false]}});
    let track = Arc::new(
        (**track)
            .clone()
            .with_passthrough(Passthrough::from_json(preserved.to_string())),
    );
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
    let modified = (*track).clone().with_passthrough(Passthrough::from_json(
        json!({(rizz_engine::modulators::KEY):{"version":1,"modulators":[]}}).to_string(),
    ));
    assert!(host.bind(&modified, &slot).is_err());
    let clip = &track.clips()[0];
    let mut fields: serde_json::Value =
        serde_json::from_str(clip.passthrough().as_json().unwrap()).unwrap();
    fields["org.rizzdaw.freeze"] = json!({"version":1});
    let frozen = (**clip)
        .clone()
        .with_passthrough(Passthrough::from_json(fields.to_string()));
    let audio = rizz_core::Clip::new(
        rizz_core::ClipId::new(),
        clip.media(),
        clip.end(),
        clip.length(),
    )
    .unwrap();
    for clips in [vec![Arc::new(frozen)], vec![clip.clone(), Arc::new(audio)]] {
        let mixed = doc
            .clone()
            .with_tracks(vec![Arc::new((*track).clone().with_clips(clips))]);
        assert!(host.convert(&mixed, id, slot.clone(), 48000).is_err());
    }
    assert!(!fs::read_dir(source.parent().unwrap()).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("forge-")
    }));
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
    let owner = loaded.document.track(id).unwrap();
    let fields: serde_json::Value =
        serde_json::from_str(owner.passthrough().as_json().unwrap()).unwrap();
    assert_eq!(fields["vendor.extra"], preserved["vendor.extra"]);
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

    let cache = Arc::new(rizz_media::MediaCache::new());
    rizz_media::import_blocking(
        &wav,
        &rizz_media::ImportOptions {
            media_id: Some(media.id()),
            engine_rate: Some(48000),
            peaks: None,
            cache: Some(cache.clone()),
        },
    )
    .unwrap();
    let decoded = MediaCacheProvider::new(cache);
    let check_print = |doc: &rizz_core::Document| {
        let plan = compile(doc, &decoded, &moved, &NoPlugins, cfg).unwrap();
        assert_eq!(plan.device_available(slot.id), None);
        let mut player = OfflineRenderer::new(Arc::new(plan), 512).unwrap();
        let (mut a, mut b) = (vec![0.; 48000], vec![0.; 48000]);
        player.render_into(&mut a, &mut b);
        for (actual, expected) in [(&a, &l), (&b, &r)] {
            assert_eq!(
                actual
                    .iter()
                    .zip(expected)
                    .position(|(x, y)| x.to_bits() != y.to_bits()),
                None
            );
        }
    };
    check_print(&old.document);
    let replace = |s| {
        (*loaded.document).clone().with_tracks(vec![Arc::new(
            (**owner).clone().with_native_instrument(Some(s)),
        )])
    };
    let disabled = replace(NativeInstrumentSlot {
        enabled: false,
        ..slot.clone()
    });
    let copy = path.with_file_name("Disabled.rizz");
    save_atomic(&copy, &disabled, &loaded.extensions, &moved, &opts).unwrap();
    let reopened = open_project(&copy, &moved).unwrap();
    assert!(
        !reopened
            .document
            .track(id)
            .unwrap()
            .native_instrument()
            .unwrap()
            .enabled
    );
    check_print(&reopened.document);
    let before = fs::read(&path).unwrap();
    let stale = replace(NativeInstrumentSlot {
        patch_json: json!({"version":1,"set":{"osc1.level":0.1}}).to_string(),
        ..slot.clone()
    });
    check_print(&stale);
    assert!(save_atomic(&path, &stale, &loaded.extensions, &moved, &opts).is_err());
    let offline = wav.with_extension("offline");
    fs::rename(&wav, &offline).unwrap();
    assert!(save_atomic(&path, &loaded.document, &loaded.extensions, &moved, &opts).is_err());
    assert!(
        open_project(&path, &moved)
            .unwrap()
            .document
            .track(id)
            .unwrap()
            .native_instrument()
            .is_none()
    );
    assert_eq!(fs::read(&path).unwrap(), before);
    fs::rename(offline, &wav).unwrap();

    // A valid cache entry cannot vouch for a file changed after loading.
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
