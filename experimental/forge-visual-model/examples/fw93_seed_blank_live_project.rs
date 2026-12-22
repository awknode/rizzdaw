use rizz_core::{
    Clip, ClipId, DeviceId, Document, MediaId, MediaRef, NativeInstrumentSlot, Passthrough,
    ProjectId, ProjectMeta, Rgb, TempoBpm, Ticks, Track, TrackId,
};
use rizz_engine::forge_patch::RecipeBanks;
use rizz_persist::{Extensions, ParamCodec, SaveOptions, open_project, save_atomic};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct BlankCodec;
impl ParamCodec for BlankCodec {
    fn accepts_forge(&self, _doc: &Document, _track: &Track, slot: &NativeInstrumentSlot) -> bool {
        slot.enabled && RecipeBanks::default().bind(&slot.patch_json).is_ok()
    }
    fn choices(&self, _device_type: &str, _key: &str) -> Option<&'static [&'static str]> {
        None
    }
}

fn silent_wav(path: &Path, frames: usize) -> Result<(), String> {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
    for _ in 0..frames * 2 {
        writer.write_sample(0.0f32).map_err(|e| e.to_string())?;
    }
    writer.finalize().map_err(|e| e.to_string())
}

fn main() -> Result<(), String> {
    let folder = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("usage: fw93_seed_blank_live_project <new-folder>")?;
    if folder.exists() {
        return Err("choose an unused folder".into());
    }
    std::fs::create_dir_all(&folder).map_err(|e| format!("create folder: {e}"))?;
    let tempo = TempoBpm::new(120.0).map_err(|e| e.to_string())?;
    let frames = 768_000usize;
    let length = Ticks(30_720);
    let mut document = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "FW93 blank live Forge sketch",
        "2026-12-22T00:00:00Z",
        "0.9.2",
    ))
    .with_tempo(tempo)
    .with_sample_rate_hint(48_000);
    let mut tracks = Vec::new();
    for (index, (name, color)) in [
        ("Bass", Rgb::new(222, 135, 85)),
        ("Chords", Rgb::new(96, 178, 224)),
        ("Lead", Rgb::new(132, 201, 147)),
    ]
    .into_iter()
    .enumerate()
    {
        let wav_name = format!("{}-silent-backing.wav", name.to_ascii_lowercase());
        let wav_path = folder.join(&wav_name);
        silent_wav(&wav_path, frames)?;
        let hash = rizz_media::to_hex(
            &rizz_media::hash_file(&wav_path).map_err(|e| format!("hash {wav_name}: {e}"))?,
        );
        let media_id = MediaId::new();
        let absolute = wav_path
            .to_str()
            .ok_or("backing path must be UTF-8")?
            .to_owned();
        let media = MediaRef::new(media_id, absolute, hash, 2, 48_000, frames as u64)
            .map_err(|e| format!("media {wav_name}: {e}"))?
            .with_path_relative(Some(wav_name.clone()));
        document = document.with_media(Arc::new(media));
        let pattern = json!({"org.rizzdaw.pattern":{
            "version":1,
            "instrument":"synth",
            "midi":{"version":1,"tone":"Silk","bars":8,"step":240,"root":0,"scale":"Chromatic","notes":[]}
        }});
        let clip = Clip::new(ClipId::new(), media_id, Ticks::ZERO, length)
            .map_err(|e| format!("clip {name}: {e}"))?
            .with_name(name)
            .with_passthrough(Passthrough::from_json(pattern.to_string()));
        let slot = NativeInstrumentSlot {
            id: DeviceId::new(),
            enabled: true,
            patch_json: json!({"version":1,"set":{},"route":[]}).to_string(),
        };
        let track = Track::new(TrackId::new(), name, color)
            .with_clip(Arc::new(clip))
            .with_native_instrument(Some(slot))
            .with_passthrough(Passthrough::from_json(
                json!({"org.rizzdaw.live-midi":1}).to_string(),
            ));
        tracks.push(Arc::new(track));
        let _ = index;
    }
    document = document.with_tracks(tracks);
    let project = folder.join("Blank.rizz");
    let saved = save_atomic(
        &project,
        &document,
        &Extensions::default(),
        &BlankCodec,
        &SaveOptions::default(),
    )
    .map_err(|e| format!("save blank project: {e:?}"))?;
    let loaded = open_project(&project, &BlankCodec).map_err(|e| format!("reopen: {e:?}"))?;
    if *loaded.document != document {
        return Err("blank project did not round-trip exactly".into());
    }
    let revision = rizz_media::to_hex(
        &rizz_media::hash_file(&project).map_err(|e| format!("hash project: {e}"))?,
    );
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw93-seed-blank-live-project",
            "schema":1,
            "project":project,
            "revision":revision,
            "projectBytes":saved.bytes,
            "tracks":["Bass","Chords","Lead"],
            "bars":8,
            "ticks":30_720,
            "tempoBpm":120.0,
            "noteCount":0,
            "liveMidi":true,
            "backing":"three deterministic silent stereo WAV references; generated local media only, never committed",
            "nativePath":"rizz_persist::save_atomic/open_project plus NativeInstrumentSlot.patch_json and org.rizzdaw.live-midi",
            "reason":"CLI recipes can edit existing direct Forge MIDI but cannot create the initial direct live-MIDI track marker from a blank document"
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
