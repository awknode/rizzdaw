use rizz_core::document::Blake3Hex;
use rizz_core::{
    Clip, ClipId, ConstantTempoMap, DeviceId, Document, MediaId, MediaRef, NativeInstrumentSlot,
    Passthrough, ProjectId, ProjectMeta, Rgb, Samples, Ticks, Track, TrackId,
};
use rizz_engine::forge_node::ForgeNode;
use rizz_engine::forge_patch::RecipeBanks;
use rizz_engine::forge_print::BoundSource;
use serde_json::json;
use std::sync::Arc;

const RATE: u32 = 48_000;
const TICKS: i64 = 15_360;
const ARRANGEMENT_FRAMES: usize = 384_000;
const FRAMES: usize = 480_000;

fn fnv1a64_bytes(bytes: &[u8]) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn fnv1a64_samples(samples: &[f32]) -> String {
    let mut bytes = Vec::with_capacity(samples.len() * 4);
    for sample in samples {
        bytes.extend(sample.to_bits().to_le_bytes());
    }
    fnv1a64_bytes(&bytes)
}

fn peak(left: &[f32], right: &[f32]) -> f64 {
    left.iter()
        .chain(right)
        .fold(0.0f64, |a, b| a.max(f64::from(b.abs())))
}

fn rms(left: &[f32], right: &[f32]) -> f64 {
    let energy = left
        .iter()
        .chain(right)
        .map(|x| f64::from(x * x))
        .sum::<f64>();
    (energy / (left.len() + right.len()) as f64).sqrt()
}

fn render(
    patch: rizz_engine::forge_node::Patch,
    notes: &[rizz_engine::forge_node::CompiledNote],
    map: ConstantTempoMap,
) -> Result<(Vec<f32>, Vec<f32>), String> {
    let mut node = ForgeNode::prepare(map, patch, notes).map_err(|e| format!("prepare: {e:?}"))?;
    let positions: Vec<i64> = (0..FRAMES as i64).collect();
    let mut left = vec![0.0f32; FRAMES];
    let mut right = vec![0.0f32; FRAMES];
    node.render(&positions, &mut left, &mut right);
    Ok((left, right))
}

fn main() -> Result<(), String> {
    let arrangement_path = "expressive-patches/northbound-circuit.midi.json";
    let arrangement_text =
        std::fs::read_to_string(arrangement_path).map_err(|e| format!("read arrangement: {e}"))?;
    let arrangement: serde_json::Value =
        serde_json::from_str(&arrangement_text).map_err(|e| e.to_string())?;
    let patch_files = [
        "expressive-patches/velvet-anchor-bass.patch.json",
        "expressive-patches/glass-velocity-keys.patch.json",
        "expressive-patches/slow-horizon-pad.patch.json",
    ];
    let media_id = MediaId::from_u128(8301);
    let media = MediaRef::new(
        media_id,
        "/tmp/northbound-circuit-pattern.wav",
        Blake3Hex::new("ab".repeat(32)).map_err(|e| e.to_string())?,
        2,
        RATE,
        ARRANGEMENT_FRAMES as u64,
    )
    .map_err(|e| e.to_string())?;
    let mut tracks = Vec::new();
    let mut track_inputs = Vec::new();
    let mut banks = RecipeBanks::default();
    for (index, part) in arrangement["tracks"]
        .as_array()
        .ok_or("missing tracks")?
        .iter()
        .enumerate()
    {
        let patch_text = std::fs::read_to_string(patch_files[index])
            .map_err(|e| format!("read patch {}: {e}", patch_files[index]))?;
        let patch_json_value: serde_json::Value =
            serde_json::from_str(&patch_text).map_err(|e| e.to_string())?;
        let compact_patch = serde_json::to_string(&patch_json_value).map_err(|e| e.to_string())?;
        let pattern = part["pattern"].clone();
        let fields = json!({"org.rizzdaw.pattern":pattern});
        let clip = Clip::new(
            ClipId::from_u128(8400 + index as u128),
            media_id,
            Ticks::ZERO,
            Ticks(TICKS),
        )
        .map_err(|e| e.to_string())?
        .with_source_offset(Samples::ZERO)
        .map_err(|e| e.to_string())?
        .with_name(format!(
            "Northbound {}",
            part["part"].as_str().unwrap_or("part")
        ))
        .with_passthrough(Passthrough::from_json(fields.to_string()));
        let track_fields = json!({"org.rizzdaw.live-midi":1});
        let track_id = TrackId::from_u128(8500 + index as u128);
        let slot_id = DeviceId::from_u128(8600 + index as u128);
        let track = Track::new(
            track_id,
            format!("Northbound {}", part["part"].as_str().unwrap_or("part")),
            Rgb::new(30, 180, 200),
        )
        .with_passthrough(Passthrough::from_json(track_fields.to_string()))
        .with_clip(Arc::new(clip))
        .with_native_instrument(Some(NativeInstrumentSlot {
            id: slot_id,
            enabled: true,
            patch_json: compact_patch,
        }));
        tracks.push(Arc::new(track));
        track_inputs.push(json!({
            "part":part["part"],
            "patch":part["patch"],
            "trackId":track_id.to_string(),
            "slotId":slot_id.to_string(),
            "clipId":(8400+index as u128).to_string(),
            "pattern":part["pattern"],
        }));
    }
    let document = Document::new(ProjectMeta::new(
        ProjectId::from_u128(8300),
        "Northbound Circuit native recipe proof",
        "2026-12-22T00:00:00Z",
        "0.9.2",
    ))
    .with_media(Arc::new(media))
    .with_tracks(tracks);
    let map = ConstantTempoMap::new(document.tempo(), RATE).map_err(|e| e.to_string())?;
    let mut stems = Vec::new();
    let mut rendered = Vec::new();
    for (index, track) in document.tracks().iter().enumerate() {
        let slot = track.native_instrument().ok_or("missing slot")?;
        let (patch, notes) = BoundSource::live_midi(&document, track, slot, &map, &mut banks)
            .map_err(|e| format!("live_midi {}: {e}", track.name()))?;
        let audio = render(patch, &notes, map)?;
        let note_rows = notes
            .iter()
            .map(|note| {
                json!({"start":note.start,"off":note.off,"noteTick":note.note_tick,"lane":note.lane,"key":note.key,"velocity":note.velocity})
            })
            .collect::<Vec<_>>();
        stems.push(json!({
            "part":arrangement["tracks"][index]["part"],
            "nativePath":"editable org.rizzdaw.pattern clip -> BoundSource::live_midi -> compile_live_midi/Score::place/allocate + canonical RecipeBanks patch binding -> ForgeNode render",
            "compiledNoteCount":notes.len(),
            "firstCompiledNote":note_rows.first(),
            "lastCompiledNote":note_rows.last(),
            "compiledNotes":note_rows,
            "peak":peak(&audio.0,&audio.1),
            "rms":rms(&audio.0,&audio.1),
            "allFinite":audio.0.iter().chain(&audio.1).all(|x|x.is_finite()),
        }));
        rendered.push(audio);
    }
    let gains = [0.90f32, 0.80, 0.72];
    let mut mix_left = vec![0.0f32; FRAMES];
    let mut mix_right = vec![0.0f32; FRAMES];
    for ((left, right), gain) in rendered.iter().zip(gains) {
        for i in 0..FRAMES {
            mix_left[i] += left[i] * gain;
            mix_right[i] += right[i] * gain;
        }
    }
    let interleaved: Vec<f32> = mix_left
        .iter()
        .zip(&mix_right)
        .flat_map(|(l, r)| [*l, *r])
        .collect();
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw83-84-native-recipe-arrangement",
            "schema":1,
            "editableMidiInput":{
                "file":"experimental/forge-visual-model/expressive-patches/northbound-circuit.midi.json",
                "bytes":arrangement_text.len(),
                "fnv1a64":fnv1a64_bytes(arrangement_text.as_bytes()),
                "format":"canonical org.rizzdaw.pattern MIDI objects with tick start/duration/key/velocity; exact editable input data",
                "tracks":track_inputs,
            },
            "nativeRecipePathEvidence":{
                "tempoBpm":document.tempo().get(),
                "sampleRate":RATE,
                "arrangementTicks":TICKS,
                "arrangementFrames":ARRANGEMENT_FRAMES,
                "renderFramesIncludingTail":FRAMES,
                "stems":stems,
                "mix":{
                    "gains":{"bass":0.90,"keys":0.80,"pad":0.72},
                    "peak":peak(&mix_left,&mix_right),
                    "rms":rms(&mix_left,&mix_right),
                    "allFinite":interleaved.iter().all(|x|x.is_finite()),
                    "peakWithinUnity":peak(&mix_left,&mix_right)<=1.0,
                    "fnv1a64":fnv1a64_samples(&interleaved),
                }
            },
            "boundaries":[
                "numeric offline render evidence only; no audio asset or listening claim",
                "uses existing live-MIDI/native recipe binding and ForgeNode path; no helper framework or Studio/main/package change",
                "media reference is metadata only for tick/sample placement; no decoded audio participates"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
