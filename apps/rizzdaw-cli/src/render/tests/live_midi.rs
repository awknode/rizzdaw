//! Exercise the production render-worker entry point, including project open.
use super::*;
use crate::project::{BuiltinParamCodec, render_command};
use rizz_core::{
    Clip, ClipId, DeviceId, MediaId, NativeInstrumentSlot, Passthrough, Ticks, document::Blake3Hex,
};
use rizz_engine::{DspProcessorFactory, NoPlugins};
use rizzdaw_cli::forge::ProjectForge;
use serde_json::json;
use std::fs;

fn fixture(dir: &Staging) -> Document {
    // Keep an actual backing so the old worker could succeed with the wrong
    // sound: the neutral Studio macro rack would expand into a Silk synth.
    let path = dir.path().join("Pattern.wav");
    let mut file = File::create_new(&path).unwrap();
    let mut wav = Wav::new(&mut file, 48_000, false).unwrap();
    let silence = vec![0.; 96_000];
    wav.write(&silence, &silence).unwrap();
    wav.finish().unwrap();
    drop(file);
    let id = MediaId::new();
    let hash = blake3::hash(&fs::read(&path).unwrap());
    let media = MediaRef::new(
        id,
        path.to_str().unwrap(),
        Blake3Hex::new(hash.to_string()).unwrap(),
        2,
        48_000,
        96_000,
    )
    .unwrap();
    let pattern = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
        "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic",
        "notes":[{"start":0,"duration":960,"key":48,"velocity":100}]
    }}});
    let clip = Clip::new(ClipId::new(), id, Ticks::ZERO, Ticks(3840))
        .unwrap()
        .with_passthrough(Passthrough::from_json(pattern.to_string()));
    let fields = json!({
        "org.rizzdaw.live-midi":1,
        "org.rizzdaw.music-rack":{"version":1,"name":"Forge","bypass":false,"instrument":true,
            "labels":["Table 1","","","","","","",""],"macros":[0.25,0,0,0,0,0,0,0],
            "chains":[{"name":"Forge","mute":false,"gain_db":0,"pan":0,"tone":"Silk",
                "keys":[0,127],"velocities":[1,127],"transpose":0,"swing":0,"beats":1,"stages":[]}]},
        "org.rizzdaw.forge-rack":{"version":1,"mappings":[{"macro":1,"target":"forge.osc1.pos","start":0,"end":1}]}
    });
    let track = Track::new(TrackId::new(), "Live", Rgb::new(1, 2, 3))
        .with_passthrough(Passthrough::from_json(fields.to_string()))
        .with_clip(Arc::new(clip));
    document()
        .with_media(Arc::new(media))
        .with_track(Arc::new(track))
}

fn args(dir: &Staging, name: &str) -> RenderArgs {
    RenderArgs {
        project: dir.path().join(format!("{name}.rizz")),
        output: dir.path().join(format!("{name}.wav")),
        block: 480,
        rate: Some(44_100),
        range_bars: Some(0.125),
        pcm24: false,
        plugin_cache: None,
        trust_instruments: false,
    }
}

#[test]
fn worker_matches_studio_for_four_patches_on_the_same_midi() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let base = fixture(&dir);
    let device = DeviceId::new();
    let dsp = DspProcessorFactory::new();
    let mut sounds = BTreeSet::new();
    for preset in ["Gold Finch", "Balsa Hammer", "Ballast", "Soft Focus"] {
        let args = args(&dir, preset);
        let host = ProjectForge::new(&args.project, &BuiltinParamCodec, &dsp);
        let slot = NativeInstrumentSlot {
            id: device,
            enabled: true,
            patch_json: rizzdaw_cli::forge_edit::patch(None, &json!({"preset":preset})).unwrap(),
        };
        let track = (*base.tracks()[0])
            .clone()
            .with_native_instrument(Some(slot));
        let doc = base.clone().with_tracks(vec![Arc::new(track)]);
        let original = rizz_persist::encode_rizz(&doc, &Default::default(), &host).unwrap();
        fs::write(&args.project, &original).unwrap();
        assert_eq!(render_command(&args), crate::EXIT_OK, "{preset}");
        assert_eq!(fs::read(&args.project).unwrap(), original);

        // Independently compile Studio's typed document with no decoded audio.
        let plan = compile(
            &doc,
            &MediaCacheProvider::from(MediaCache::new()),
            &dsp,
            &NoPlugins,
            EngineConfig::new(44_100, 256),
        )
        .unwrap();
        assert_eq!(plan.device_available(device), Some(true));
        let mut driver = OfflineRenderer::new(Arc::new(plan), 256).unwrap();
        let (mut l, mut r) = (vec![0.; 11_025], vec![0.; 11_025]);
        driver.render_into(&mut l, &mut r);
        let mut wav = hound::WavReader::open(&args.output).unwrap();
        let samples = wav
            .samples::<f32>()
            .collect::<hound::Result<Vec<_>>>()
            .unwrap();
        assert!(samples.iter().all(|x| x.is_finite()) && samples.iter().any(|x| x.abs() > 0.0001));
        let pcm: Vec<_> = samples.into_iter().map(f32::to_bits).collect();
        let expected = l
            .into_iter()
            .zip(r)
            .flat_map(|(a, b)| [a.to_bits(), b.to_bits()]);
        assert!(
            pcm.iter().copied().eq(expected),
            "{preset}: worker ignored or layered the native instrument"
        );
        assert!(sounds.insert(pcm), "{preset}: duplicate audio");
    }
}

#[test]
fn worker_rejects_opaque_live_slots_and_only_skips_exclusive_midi_media() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let base = fixture(&dir);
    fs::remove_file(dir.path().join("Pattern.wav")).unwrap();
    let track = (*base.tracks()[0])
        .clone()
        .with_native_instrument(Some(NativeInstrumentSlot {
            id: DeviceId::new(),
            enabled: false,
            patch_json: json!({"version":1,"set":{}}).to_string(),
        }));
    let doc = base.with_tracks(vec![Arc::new(track)]);
    let disabled = args(&dir, "disabled");
    let dsp = DspProcessorFactory::new();
    let host = ProjectForge::new(&disabled.project, &BuiltinParamCodec, &dsp);
    let save = |doc: &Document| rizz_persist::encode_rizz(doc, &Default::default(), &host).unwrap();
    fs::write(&disabled.project, save(&doc)).unwrap();
    assert_eq!(render_command(&disabled), crate::EXIT_OK);
    let mut reader = hound::WavReader::open(&disabled.output).unwrap();
    assert_eq!(reader.duration(), 11_025);
    assert!(reader.samples::<f32>().all(|s| s.unwrap() == 0.));

    let shared = args(&dir, "shared");
    let clip = Clip::new(
        ClipId::new(),
        doc.tracks()[0].clips()[0].media(),
        Ticks::ZERO,
        Ticks(3840),
    )
    .unwrap();
    let audio = Track::new(TrackId::new(), "Audio", Rgb::new(1, 2, 3)).with_clip(Arc::new(clip));
    fs::write(
        &shared.project,
        save(&doc.clone().with_track(Arc::new(audio))),
    )
    .unwrap();
    assert_eq!(render_command(&shared), crate::EXIT_MISSING_MEDIA);
    assert!(!shared.output.exists());

    let opaque = args(&dir, "opaque");
    let mut value = rizz_persist::project::to_json_value(&doc, &Default::default(), &host).unwrap();
    let slot = &mut value["project"]["tracks"][0]["org.rizzdaw.forge"];
    slot["enabled"] = json!(true);
    slot["patch"]["version"] = json!(2);
    let original = serde_json::to_vec(&value).unwrap();
    fs::write(&opaque.project, &original).unwrap();
    assert_eq!(render_command(&opaque), crate::EXIT_INVALID_PROJECT);
    assert!(!opaque.output.exists());
    assert_eq!(fs::read(&opaque.project).unwrap(), original);
}
