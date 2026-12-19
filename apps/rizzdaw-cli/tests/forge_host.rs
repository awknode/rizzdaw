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
fn conversion_preserves_rack_or_refuses_before_printing() {
    use rizz_engine::mix::{MusicRack, RackChain, RackControl, RackStage};
    let temp = Staging::new(&std::env::temp_dir()).unwrap();
    let root = temp.path();
    assert!(
        Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .current_dir(root)
            .args(["new-song", "Rack", "--bars", "1"])
            .status()
            .unwrap()
            .success()
    );
    let source = root.join("Rack/Song.rizz");
    let original = fs::read(&source).unwrap();
    let song = open_project(&source, &NoCodec).unwrap();
    let bass = song
        .document
        .tracks()
        .iter()
        .find(|t| t.name() == "Bass")
        .unwrap();
    let id = bass.id();
    let factory = DspProcessorFactory::new();
    let host = ProjectForge::new(&source, &NoCodec, &factory);
    let slot = NativeInstrumentSlot {
        id: DeviceId::new(),
        enabled: true,
        patch_json: json!({"version":1,"set":{"osc1.table":"Coil Jaw"}}).to_string(),
    };
    let mut rack = MusicRack {
        version: 1,
        name: "Split bass".into(),
        bypass: false,
        instrument: true,
        labels: Default::default(),
        macros: [0.5; 8],
        chains: vec![RackChain {
            name: "Low".into(),
            mute: false,
            gain_db: 0.,
            pan: 0.,
            tone: serde_json::from_value(json!("Silk")).unwrap(),
            keys: [24, 60],
            velocities: [20, 127],
            transpose: 12,
            swing: 0.,
            beats: 1,
            stages: vec![RackStage {
                kind: rizz_core::BuiltinKind::GainPan,
                enabled: true,
                params: [(
                    "gain_db".into(),
                    RackControl {
                        value: -12.,
                        mapping: None,
                    },
                )]
                .into(),
            }],
        }],
    };
    let project = |value: serde_json::Value| {
        let fields = json!({(MusicRack::KEY):value,"vendor.keep":42});
        let track = (**bass)
            .clone()
            .with_passthrough(Passthrough::from_json(fields.to_string()));
        (*song.document).clone().with_tracks(vec![Arc::new(track)])
    };
    rack.validate().unwrap();
    let active = project(json!(rack));
    let malformed = project(json!({"version":1,"bypass":true}));
    for (doc, expected) in [
        (
            &active,
            "Bypass Rizz Rack before converting to Forge. Use WAV export to include the rack.",
        ),
        (&malformed, "Unsupported rack:"),
    ] {
        let plan = host.plan_conversion(doc, id, &slot, 48000).err().unwrap();
        let publish = host.convert(doc, id, slot.clone(), 48000).err().unwrap();
        assert_eq!(plan.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(plan.to_string(), publish.to_string());
        assert!(plan.to_string().starts_with(expected), "{plan}");
        assert!(doc.track(id).unwrap().native_instrument().is_none());
    }
    assert_eq!(fs::read(&source).unwrap(), original);
    assert!(
        !fs::read_dir(source.parent().unwrap())
            .unwrap()
            .any(|entry| entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("forge-"))
    );
    rack.bypass = true;
    let bypass = project(json!(rack));
    host.plan_conversion(&bypass, id, &slot, 48000).unwrap();
    let live = host.convert(&bypass, id, slot.clone(), 48000).unwrap();
    let owner = live.track(id).unwrap();
    assert!(owner.native_instrument().is_some());
    let fields: serde_json::Value =
        serde_json::from_str(owner.passthrough().as_json().unwrap()).unwrap();
    assert_eq!(fields[MusicRack::KEY], json!(rack));
    assert_eq!(fields["vendor.keep"], 42);
    let save = root.join("Rack/Converted.rizz");
    save_atomic(
        &save,
        &live,
        &Default::default(),
        &host,
        &SaveOptions::default(),
    )
    .unwrap();
    let reopened = ProjectForge::new(&save, &NoCodec, &factory);
    let loaded = open_project(&save, &reopened).unwrap();
    let track = loaded.document.track(id).unwrap();
    assert_eq!(track.native_instrument(), Some(&slot));
    assert!(
        reopened
            .verify(&loaded.document, track, &slot)
            .unwrap()
            .is_some()
    );
    let again = reopened
        .regenerate(&loaded.document, id, |_, _| Ok(()))
        .unwrap();
    let printed = again.track(id).unwrap();
    let kept: serde_json::Value =
        serde_json::from_str(printed.passthrough().as_json().unwrap()).unwrap();
    assert_eq!(kept[MusicRack::KEY], json!(rack));
    assert_eq!(kept["vendor.keep"], 42);
    let cache = MediaCacheProvider::from(rizz_media::MediaCache::new());
    let cfg = EngineConfig {
        sample_rate: 48000,
        max_block: 512,
        ..Default::default()
    };
    let plan = compile(&again, &cache, &reopened, &NoPlugins, cfg).unwrap();
    assert_eq!(plan.device_available(slot.id), Some(true));
    let mut player = OfflineRenderer::new(Arc::new(plan), 512).unwrap();
    let (mut left, mut right) = (vec![0.; 48000], vec![0.; 48000]);
    player.render_into(&mut left, &mut right);
    assert!(left.iter().chain(&right).any(|x| x.abs() > 0.001));

    // New-conversion admission must not be the only protection: existing
    // tracks bind without that guard. A malformed mapping must not disappear
    // even when the underlying rack is bypassed.
    let invalid_binding = |metadata: serde_json::Value| {
        let changed = (**printed)
            .clone()
            .with_passthrough(Passthrough::from_json(metadata.to_string()));
        reopened.bind(&changed, &slot).err().unwrap().to_string()
    };
    let mut bad_map = kept.clone();
    bad_map["org.rizzdaw.forge-rack"] = json!({"version":1});
    assert!(invalid_binding(bad_map).contains("mappings"));
    let mut enabled = kept;
    enabled[MusicRack::KEY]["bypass"] = json!(false);
    assert_eq!(
        invalid_binding(enabled),
        "Expected an explicit Forge rack mapping"
    );
    assert_eq!(fs::read(&source).unwrap(), original);
}

#[test]
fn mapped_forge_rack_round_trips_dormant_and_requires_reprint_when_enabled() {
    use rizz_engine::{
        forge_node::lanes::{RACK_KEY, RackInputs},
        mix::MusicRack,
    };
    let temp = Staging::new(&std::env::temp_dir()).unwrap();
    assert!(
        Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .current_dir(temp.path())
            .args(["new-song", "Mapped", "--bars", "1"])
            .status()
            .unwrap()
            .success()
    );
    let source = temp.path().join("Mapped/Song.rizz");
    let song = open_project(&source, &NoCodec).unwrap();
    let bass = song
        .document
        .tracks()
        .iter()
        .find(|t| t.name() == "Bass")
        .unwrap();
    let id = bass.id();
    let slot = NativeInstrumentSlot {
        id: DeviceId::new(),
        enabled: true,
        patch_json: json!({"version":1,"set":{"osc1.level":0.75}}).to_string(),
    };
    let target = "forge.osc1.level";
    let fields = json!({
        (MusicRack::KEY): {"version":1,"name":"Forge","bypass":true,"instrument":true,
            "labels":["Level","","","","","","",""],"macros":[0.25,0,0,0,0,0,0,0],
            "chains":[{"name":"Voice","mute":false,"gain_db":0,"pan":0,"tone":"Silk",
                "keys":[0,127],"velocities":[1,127],"transpose":0,"swing":0,"beats":1,"stages":[]}]},
        (RACK_KEY): {"version":1,"mappings":[{"macro":1,"target":target,"start":0.0,"end":1.0}]}
    });
    let with_fields = |track: &rizz_core::Track, data: &serde_json::Value| {
        track
            .clone()
            .with_passthrough(Passthrough::from_json(data.to_string()))
    };
    let doc = (*song.document)
        .clone()
        .with_tracks(vec![Arc::new(with_fields(bass, &fields))]);
    let factory = DspProcessorFactory::new();
    let host = ProjectForge::new(&source, &NoCodec, &factory);
    host.plan_conversion(&doc, id, &slot, 48000).unwrap();
    let live = host.convert(&doc, id, slot.clone(), 48000).unwrap();
    let path = source.with_file_name("Mapped.rizz");
    save_atomic(
        &path,
        &live,
        &Default::default(),
        &host,
        &SaveOptions::default(),
    )
    .unwrap();
    let reopened = ProjectForge::new(&path, &NoCodec, &factory);
    let loaded = open_project(&path, &reopened).unwrap();
    let owner = loaded.document.track(id).unwrap();
    assert_eq!(owner.native_instrument(), Some(&slot));
    let kept: serde_json::Value =
        serde_json::from_str(owner.passthrough().as_json().unwrap()).unwrap();
    assert_eq!(kept[MusicRack::KEY], fields[MusicRack::KEY]);
    assert_eq!(kept[RACK_KEY], fields[RACK_KEY]);
    let patch = reopened
        .verify(&loaded.document, owner, &slot)
        .unwrap()
        .unwrap();
    assert!(!patch.rack.unwrap().drives(target));

    let mut malformed = kept.clone();
    malformed[RACK_KEY]["mappings"][0]["macro"] = json!(0);
    let error = reopened
        .bind(&with_fields(owner, &malformed), &slot)
        .err()
        .unwrap();
    assert!(error.to_string().contains("mappings[0].macro"), "{error}");

    // Changing a dormant macro invalidates the wrapper, but a fresh print
    // from the original MIDI must have identical audio while bypassed.
    let mut turned = kept.clone();
    turned[MusicRack::KEY]["macros"][0] = json!(0.875);
    let edited_source = (*song.document)
        .clone()
        .with_tracks(vec![Arc::new(with_fields(bass, &turned))]);
    let fresh = host
        .convert(&edited_source, id, slot.clone(), 48000)
        .unwrap();
    host.verify(&fresh, fresh.track(id).unwrap(), &slot)
        .unwrap()
        .unwrap();
    let audio_hash = |doc: &rizz_core::Document| {
        let media = doc.track(id).unwrap().clips()[0].media();
        doc.media().get(&media).unwrap().content_hash().clone()
    };
    assert_eq!(audio_hash(&fresh), audio_hash(&loaded.document));

    // Re-enabling the mapping is legal but must reject stale audio.
    let mut remapped = kept.clone();
    remapped[RACK_KEY]["mappings"][0]["end"] = json!(0.5);
    let mut enabled = kept;
    enabled[MusicRack::KEY]["bypass"] = json!(false);
    for (data, drives) in [(remapped, false), (turned, false), (enabled, true)] {
        let changed = with_fields(owner, &data);
        reopened.bind(&changed, &slot).unwrap();
        assert_eq!(
            RackInputs::read(&changed).unwrap().unwrap().drives(target),
            drives
        );
        let stale = (*loaded.document)
            .clone()
            .with_tracks(vec![Arc::new(changed)]);
        let error = reopened
            .verify(&stale, stale.track(id).unwrap(), &slot)
            .err()
            .unwrap();
        assert_eq!(error.to_string(), "Stale Forge render key");
    }
}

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
    local_print(&host, &doc, &slot, &source);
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
    regeneration(&moved, &loaded.document, id, &path, &wav);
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

fn local_print(
    host: &ProjectForge<'_>,
    doc: &rizz_core::Document,
    slot: &NativeInstrumentSlot,
    path: &std::path::Path,
) {
    use rizz_engine::modulators::KEY;
    let doc = doc
        .clone()
        .with_tempo(rizz_core::TempoBpm::new(140.).unwrap());
    let owner = doc.tracks()[0].id();
    let graph = json!({"version":1,"modulators":[{"slot":2,"source":{"type":"lfo","shape":"sine","sync":"1/4","retrigger":"transport","pattern":{"steps":[{"length":"1/4","rate":"1/8T"},{"length":"1/4","rate":"hold"}]}},"targets":[{"param":"forge.osc1.level","depth":-0.8,"polarity":"unipolar"}]}]});
    let replace = |base: &rizz_core::Document, g: serde_json::Value| {
        let t = base.track(owner).unwrap();
        let mut fields: serde_json::Value =
            serde_json::from_str(t.passthrough().as_json().unwrap()).unwrap();
        fields[KEY] = g;
        base.clone().with_tracks(vec![Arc::new(
            (**t)
                .clone()
                .with_passthrough(Passthrough::from_json(fields.to_string())),
        )])
    };
    let mut follower = graph.clone();
    follower["modulators"][0]["source"] =
        json!({"type":"follower","from":owner,"attack_ms":1,"release_ms":50,"gain_db":0});
    let mut rack = graph.clone();
    rack["modulators"][0]["targets"][0]["param"] = json!("rack.macro.1");
    for bad in [follower, rack] {
        assert!(host.bind(&replace(&doc, bad).tracks()[0], slot).is_err());
    }
    let convert = |g| {
        host.convert(&replace(&doc, g), owner, slot.clone(), 48000)
            .unwrap()
    };
    let live = convert(graph.clone());
    let file = path.with_file_name("Motion.rizz");
    let save = |d: &rizz_core::Document| {
        save_atomic(&file, d, &Default::default(), host, &SaveOptions::default())
    };
    save(&live).unwrap();
    let bytes = fs::read(&file).unwrap();
    let reopened = open_project(&file, host).unwrap();
    let old = open_project(&file, &NoCodec).unwrap();
    let media = &old.document.media()[&old.document.tracks()[0].clips()[0].media()];
    let cache = Arc::new(rizz_media::MediaCache::new());
    rizz_media::import_blocking(
        &file.with_file_name(media.path_relative().unwrap()),
        &rizz_media::ImportOptions {
            media_id: Some(media.id()),
            engine_rate: Some(48000),
            peaks: None,
            cache: Some(cache.clone()),
        },
    )
    .unwrap();
    let decoded = MediaCacheProvider::new(cache);
    let render = |d: &rizz_core::Document, block, active: bool| {
        let plan = compile(
            d,
            &decoded,
            host,
            &NoPlugins,
            EngineConfig::new(48000, block),
        )
        .unwrap();
        assert_eq!(plan.has_modulation(), active);
        assert_eq!(plan.device_available(slot.id), active.then_some(true));
        let mut driver = OfflineRenderer::new(Arc::new(plan), block).unwrap();
        let (mut l, mut r) = (vec![0.; 48000], vec![0.; 48000]);
        driver.render_into(&mut l, &mut r);
        l.extend(r);
        l
    };
    let expected = render(&old.document, 512, false);
    assert!(expected.iter().any(|x| x.abs() > 0.001));
    for block in [64, 71, 480, 4096] {
        let actual = render(&reopened.document, block, true);
        assert_eq!(
            actual
                .iter()
                .zip(&expected)
                .position(|(x, y)| x.to_bits() != y.to_bits()),
            None
        );
    }
    let mut depth = graph.clone();
    depth["modulators"][0]["targets"][0]["depth"] = json!(-0.1);
    let mut pattern = graph;
    pattern["modulators"][0]["source"]["pattern"]["steps"][0]["rate"] = json!("1/4");
    for changed in [depth, pattern] {
        let stale = replace(&live, changed.clone());
        assert!(save(&stale).is_err());
        assert_eq!(fs::read(&file).unwrap(), bytes);
        let fresh = convert(changed);
        let pcm = render(&fresh, 256, true);
        assert!(
            pcm.iter()
                .zip(&expected)
                .any(|(x, y)| (x - y).abs() > 0.001)
        );
        assert_ne!(
            fresh.media()[&fresh.tracks()[0].clips()[0].media()].content_hash(),
            media.content_hash()
        );
    }
}

fn regeneration(
    host: &ProjectForge<'_>,
    doc: &rizz_core::Document,
    id: rizz_core::TrackId,
    path: &std::path::Path,
    wav: &std::path::Path,
) {
    use rizz_engine::forge_score;
    let before = fs::read(path).unwrap();
    let old_audio = fs::read(wav).unwrap();
    let track = doc.track(id).unwrap();
    let old = &track.clips()[0];
    let mut fields: serde_json::Value =
        serde_json::from_str(old.passthrough().as_json().unwrap()).unwrap();
    fields["vendor.wrapper"] = json!({"opaque":[1,2]});
    let clip = (**old)
        .clone()
        .with_name("Take")
        .with_passthrough(Passthrough::from_json(fields.to_string()));
    let base = doc.clone().with_tracks(vec![Arc::new(
        (**track).clone().with_clips(vec![Arc::new(clip)]),
    )]);
    assert!(
        host.regenerate(&base, id, |_, clips| {
            clips.push(clips[0].clone());
            Ok(())
        })
        .is_err()
    );
    assert!(
        host.regenerate(&base, id, |slot, _| {
            slot.patch_json = json!({"version":1,"set":{"unknown":0}}).to_string();
            Ok(())
        })
        .is_err()
    );
    let patch = host
        .regenerate(&base, id, |slot, _| {
            slot.patch_json =
                json!({"version":1,"set":{"osc1.level":0.15,"osc1.table":"Basic"}}).to_string();
            Ok(())
        })
        .unwrap();
    let edited = host
        .regenerate(&patch, id, |_, clips| {
            let mut data: serde_json::Value =
                serde_json::from_str(clips[0].passthrough().as_json().unwrap())?;
            data["org.rizzdaw.pattern"]["midi"]["notes"] =
                json!([{"start":240,"duration":480,"key":48,"velocity":100}]);
            data["vendor.source"] = json!("kept");
            clips[0] = clips[0]
                .clone()
                .with_passthrough(Passthrough::from_json(data.to_string()));
            Ok(())
        })
        .unwrap();
    let copy = path.with_file_name("Edited.rizz");
    save_atomic(
        &copy,
        &edited,
        &Default::default(),
        host,
        &SaveOptions::default(),
    )
    .unwrap();
    let live = open_project(&copy, host).unwrap().document;
    let score = |d: &rizz_core::Document| {
        let t = d.track(id).unwrap();
        let map = rizz_core::ConstantTempoMap::new(d.tempo(), 48000).unwrap();
        forge_score::read(
            d,
            t,
            t.native_instrument().unwrap().id,
            &map,
            &mut Default::default(),
        )
        .unwrap()
    };
    let original = score(&base);
    let changed = score(&patch);
    let reopened = score(&live);
    assert_eq!(original.clips, changed.clips);
    assert_ne!(original.render_key, changed.render_key);
    assert_ne!(changed.render_key, reopened.render_key);
    assert_eq!(original.clips[0].id(), reopened.clips[0].id());
    assert_eq!(reopened.notes[0].key, 48);
    assert!(
        reopened.clips[0]
            .passthrough()
            .as_json()
            .unwrap()
            .contains("vendor.source")
    );
    let new = &live.track(id).unwrap().clips()[0];
    assert_eq!(old.id(), new.id());
    assert_eq!(new.name(), "Take");
    assert!(
        new.passthrough()
            .as_json()
            .unwrap()
            .contains("vendor.wrapper")
    );
    let middle = patch.track(id).unwrap().clips()[0].media();
    assert_ne!(
        live.media()[&old.media()].content_hash(),
        live.media()[&middle].content_hash()
    );
    assert_ne!(
        live.media()[&new.media()].content_hash(),
        live.media()[&middle].content_hash()
    );
    assert_eq!(fs::read(path).unwrap(), before);
    assert_eq!(fs::read(wav).unwrap(), old_audio);
}

#[test]
fn worker_forwards_clocked_slot_identity() {
    use rizz_core::{BuiltinKind, DeviceKind, DeviceSlot, processor::Processor};
    use rizz_engine::ProcessorFactory;
    struct Probe(std::cell::Cell<Option<DeviceId>>);
    impl ProcessorFactory for Probe {
        fn create(&self, _: BuiltinKind, _: &DeviceSlot) -> Result<Box<dyn Processor>, String> {
            Err("unexpected ordinary processor".into())
        }
        fn create_clocked_for(
            &self,
            kind: BuiltinKind,
            slot: &DeviceSlot,
        ) -> Option<rizz_dsp::clocked::Effect> {
            self.0.set(Some(slot.id()));
            DspProcessorFactory.create_clocked(kind)
        }
    }
    let probe = Probe(Default::default());
    let worker = ProjectForge::new(std::path::Path::new("test.rizz"), &NoCodec, &probe);
    let slot = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Pump));
    assert!(
        worker
            .create_clocked_for(BuiltinKind::Pump, &slot)
            .is_some()
    );
    assert_eq!(probe.0.get(), Some(slot.id()));
}
