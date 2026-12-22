use rizz_core::{
    ConstantTempoMap, DeviceId, Document, NativeInstrumentSlot, ProjectId, ProjectMeta, Rgb, Track,
    TrackId,
};
use rizz_engine::forge_live::{
    RecipeStateClass, decode_session_state, encode_session_state, patch_parameters,
};
use rizz_engine::forge_node::{CompiledNote, ForgeNode};
use rizz_engine::forge_patch::RecipeBanks;
use rizz_persist::{Extensions, ParamCodec, SaveOptions, open_project, save_atomic};
use rizz_vm::forge::browser::custom_preset_from_draft;
use rizz_vm::forge::editor::SlotEditor;
use rizz_vm::forge::{Draft, Preset, Target};
use serde_json::json;
use std::sync::Arc;

struct OnePatchCodec {
    patch: String,
}
impl ParamCodec for OnePatchCodec {
    fn accepts_forge(&self, _doc: &Document, _track: &Track, slot: &NativeInstrumentSlot) -> bool {
        slot.patch_json == self.patch
    }
    fn choices(&self, _device_type: &str, _key: &str) -> Option<&'static [&'static str]> {
        None
    }
}

fn render_hash(compact: &str) -> Result<(String, f64, f64), String> {
    let patch = RecipeBanks::default()
        .bind(compact)
        .map_err(|e| format!("bind: {e}"))?;
    let notes = [
        CompiledNote {
            start: 0,
            off: 48_000,
            note_tick: 0,
            lane: 0,
            key: 60,
            velocity: 104,
        },
        CompiledNote {
            start: 24_000,
            off: 72_000,
            note_tick: 480,
            lane: 1,
            key: 67,
            velocity: 88,
        },
    ];
    let map = ConstantTempoMap::new(
        rizz_core::TempoBpm::new(120.0).map_err(|e| e.to_string())?,
        48_000,
    )
    .map_err(|e| e.to_string())?;
    let mut node = ForgeNode::prepare(map, patch, &notes).map_err(|e| format!("prepare: {e:?}"))?;
    let frames = 96_000usize;
    let positions: Vec<i64> = (0..frames as i64).collect();
    let mut left = vec![0.0f32; frames];
    let mut right = vec![0.0f32; frames];
    node.render(&positions, &mut left, &mut right);
    let mut hash = 0xcbf29ce484222325u64;
    let mut peak = 0.0f64;
    let mut energy = 0.0f64;
    for sample in left.iter().chain(&right) {
        for byte in sample.to_bits().to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        peak = peak.max(f64::from(sample.abs()));
        energy += f64::from(sample * sample);
    }
    Ok((
        format!("{hash:016x}"),
        peak,
        (energy / (frames * 2) as f64).sqrt(),
    ))
}

fn main() -> Result<(), String> {
    let source_file = "expressive-patches/glass-velocity-keys.patch.json";
    let source_text = std::fs::read_to_string(source_file).map_err(|e| e.to_string())?;
    let source_patch: serde_json::Value =
        serde_json::from_str(&source_text).map_err(|e| e.to_string())?;
    let source_compact = serde_json::to_string(&source_patch).map_err(|e| e.to_string())?;
    let original_library = vec![Preset {
        name: "Glass Velocity Keys".into(),
        patch: source_patch.clone(),
        mappings: Vec::new(),
    }];
    let target = Target {
        track: TrackId::from_u128(8901),
        slot: DeviceId::from_u128(8902),
        revision: 1,
    };
    let mut draft = Draft::new(target, source_patch)?;
    draft.set_plain("filter1.cutoff", 620.0)?;
    draft.set_plain("osc1.pos", 0.18)?;
    draft.set_plain("osc1.level", 0.65)?;
    draft.set_plain("glide.time", 0.03)?;
    let renamed = custom_preset_from_draft(
        "Glass Velocity Keys / Low Bend",
        &draft,
        &[],
        &original_library,
    )?;
    let compact = serde_json::to_string(&renamed.patch).map_err(|e| e.to_string())?;
    let before_render = render_hash(&compact)?;

    let params = patch_parameters(&compact);
    let encoded = encode_session_state(&compact, params, RecipeStateClass::Exact)
        .map_err(|e| format!("encode: {e:?}"))?;
    let decoded = decode_session_state(encoded.as_bytes()).map_err(|e| format!("decode: {e:?}"))?;

    let codec = OnePatchCodec {
        patch: compact.clone(),
    };
    let track_id = target.track;
    let slot_id = target.slot;
    let document = Document::new(ProjectMeta::new(
        ProjectId::from_u128(8900),
        "FW89 renamed expressive variation",
        "2026-12-22T00:00:00Z",
        "0.9.2",
    ))
    .with_tracks(vec![Arc::new(
        Track::new(track_id, "FW89 Low Bend", Rgb::new(30, 180, 200)).with_native_instrument(Some(
            NativeInstrumentSlot {
                id: slot_id,
                enabled: true,
                patch_json: compact.clone(),
            },
        )),
    )]);
    let temp = std::env::temp_dir().join(format!("fw89-90-renamed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp).map_err(|e| format!("create temp: {e}"))?;
    let project_path = temp.join("fw89-renamed.rizz");
    let saved = save_atomic(
        &project_path,
        &document,
        &Extensions::default(),
        &codec,
        &SaveOptions::default(),
    )
    .map_err(|e| format!("save: {e:?}"))?;
    let project_bytes = std::fs::read(&project_path).map_err(|e| format!("read project: {e}"))?;
    let loaded = open_project(&project_path, &codec).map_err(|e| format!("open: {e:?}"))?;
    let track = loaded
        .document
        .tracks()
        .iter()
        .find(|track| track.id() == track_id)
        .ok_or("missing track")?;
    let slot = track.native_instrument().ok_or("missing slot")?;
    let editor = SlotEditor::open(track, 42)?;
    let after_render = render_hash(&slot.patch_json)?;
    let before_value: serde_json::Value =
        serde_json::from_str(&compact).map_err(|e| e.to_string())?;
    let after_value: serde_json::Value =
        serde_json::from_str(&slot.patch_json).map_err(|e| e.to_string())?;
    let playback_before = json!({"set":before_value["set"],"route":before_value["route"],"version":before_value["version"]});
    let playback_after = json!({"set":after_value["set"],"route":after_value["route"],"version":after_value["version"]});
    let mut residue = Vec::new();
    if before_value["preset"] != source_compact_json_title(&source_compact)? {
        residue.push(json!({
            "field":"preset",
            "source":"Glass Velocity Keys",
            "reopened":after_value["preset"],
            "classification":"representation-only origin/display metadata; playback comparison excludes it and render is bit-identical"
        }));
    }
    residue.push(json!({
        "field":"project/session wrapper",
        "classification":"persistence container bytes, stable TrackId/DeviceId and session-state framing are host representation, not additional timbre state"
    }));
    let _ = std::fs::remove_dir_all(&temp);
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw89-90-renamed-origin-roundtrip",
            "schema":1,
            "variation":{
                "sourcePatch":"Glass Velocity Keys",
                "renamedOrigin":renamed.name,
                "expressiveEdits":["filter1.cutoff=620Hz","osc1.pos=0.18","osc1.level=0.65","glide.time=0.03s"],
                "safeNameValidation":"canonical custom_preset_from_draft; no factory/library conflict",
            },
            "saveReopen":{
                "sessionBytes":encoded.len(),
                "sessionPatchExact":decoded.patch_json==compact,
                "sessionParamsExact":decoded.params==params,
                "sessionRecipeExact":decoded.recipe_state==RecipeStateClass::Exact,
                "projectBytes":project_bytes.len(),
                "saveOutcomeBytes":saved.bytes,
                "projectPatchExact":slot.patch_json==compact,
                "slotIdentityExact":slot.id==slot_id,
                "editorPatchExact":editor.draft().patch()==&after_value,
                "editorValid":editor.validate(track,42).is_ok(),
            },
            "unchangedTimbre":{
                "playbackSemanticPatchExact":playback_before==playback_after,
                "renderBeforeFnv1a64":before_render.0,
                "renderAfterFnv1a64":after_render.0,
                "renderBitIdentical":before_render.0==after_render.0,
                "peakBefore":before_render.1,
                "peakAfter":after_render.1,
                "rmsBefore":before_render.2,
                "rmsAfter":after_render.2,
            },
            "representationOnlyResidue":residue,
            "boundaries":[
                "offline numeric render equality evidence only; no audio asset/listening claim",
                "temporary project file deleted after proof; no new persistence/public contract",
                "host still owns library insertion, undo, overwrite policy and adapter byte-stream framing"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}

fn source_compact_json_title(compact: &str) -> Result<serde_json::Value, String> {
    Ok(
        serde_json::from_str::<serde_json::Value>(compact).map_err(|e| e.to_string())?["preset"]
            .clone(),
    )
}
