use rizz_core::{
    DeviceId, Document, NativeInstrumentSlot, ProjectId, ProjectMeta, Rgb, Track, TrackId,
};
use rizz_engine::forge_live::{
    RecipeStateClass, decode_session_state, encode_session_state, patch_parameters,
};
use rizz_persist::{Extensions, ParamCodec, SaveOptions, open_project, save_atomic};
use rizz_vm::forge::editor::SlotEditor;
use serde_json::json;
use std::sync::Arc;

struct ExpressiveCodec {
    patches: Vec<String>,
}

impl ParamCodec for ExpressiveCodec {
    fn accepts_forge(&self, _doc: &Document, _track: &Track, slot: &NativeInstrumentSlot) -> bool {
        self.patches.iter().any(|patch| patch == &slot.patch_json)
    }

    fn choices(&self, _device_type: &str, _key: &str) -> Option<&'static [&'static str]> {
        None
    }
}

fn main() -> Result<(), String> {
    let files = [
        (
            "Velvet Anchor Bass",
            "expressive-patches/velvet-anchor-bass.patch.json",
        ),
        (
            "Glass Velocity Keys",
            "expressive-patches/glass-velocity-keys.patch.json",
        ),
        (
            "Slow Horizon Pad",
            "expressive-patches/slow-horizon-pad.patch.json",
        ),
    ];
    let mut compact_patches = Vec::new();
    let mut session_rows = Vec::new();
    for (index, (name, file)) in files.iter().enumerate() {
        let text = std::fs::read_to_string(file).map_err(|e| format!("read {file}: {e}"))?;
        let parsed: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let compact = serde_json::to_string(&parsed).map_err(|e| e.to_string())?;
        let params = patch_parameters(&compact);
        let encoded = encode_session_state(&compact, params, RecipeStateClass::Exact)
            .map_err(|e| format!("encode session {name}: {e:?}"))?;
        let decoded = decode_session_state(encoded.as_bytes())
            .map_err(|e| format!("decode session {name}: {e:?}"))?;
        session_rows.push(json!({
            "name":name,
            "sourceFile":format!("experimental/forge-visual-model/{file}"),
            "serializedStatePath":"rizz_engine::forge_live::encode_session_state -> decode_session_state",
            "stateBytes":encoded.len(),
            "patchJsonExact":decoded.patch_json==compact,
            "paramsExact":decoded.params==params,
            "paramCount":decoded.params.len(),
            "nonDefaultHostedParamCount":decoded.params.iter().filter(|x|**x!=0.0).count(),
            "recipeState":format!("{:?}",decoded.recipe_state),
            "recipeStateExact":decoded.recipe_state==RecipeStateClass::Exact,
        }));
        compact_patches.push(compact);
        let _ = index;
    }

    let codec = ExpressiveCodec {
        patches: compact_patches.clone(),
    };
    let project_id = ProjectId::from_u128(8100);
    let meta = ProjectMeta::new(
        project_id,
        "FW81 Forge expressive round trip",
        "2026-12-22T00:00:00Z",
        "0.9.2",
    );
    let mut tracks = Vec::new();
    let mut identities = Vec::new();
    for (index, compact) in compact_patches.iter().enumerate() {
        let track_id = TrackId::from_u128(8200 + index as u128);
        let slot_id = DeviceId::from_u128(8300 + index as u128);
        tracks.push(Arc::new(
            Track::new(
                track_id,
                format!("FW81 {}", files[index].0),
                Rgb::new(30, 180, 200),
            )
            .with_native_instrument(Some(NativeInstrumentSlot {
                id: slot_id,
                enabled: true,
                patch_json: compact.clone(),
            })),
        ));
        identities.push((track_id, slot_id));
    }
    let document = Document::new(meta).with_tracks(tracks);
    let temp =
        std::env::temp_dir().join(format!("fw81-82-project-roundtrip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp).map_err(|e| format!("create temp dir: {e}"))?;
    let project_path = temp.join("fw81-82-expressive.rizz");
    let saved = save_atomic(
        &project_path,
        &document,
        &Extensions::default(),
        &codec,
        &SaveOptions::default(),
    )
    .map_err(|e| format!("save project: {e:?}"))?;
    let project_bytes = std::fs::read(&project_path).map_err(|e| format!("read project: {e}"))?;
    let loaded = open_project(&project_path, &codec).map_err(|e| format!("open project: {e:?}"))?;
    let mut project_rows = Vec::new();
    for (index, compact) in compact_patches.iter().enumerate() {
        let (track_id, slot_id) = identities[index];
        let track = loaded
            .document
            .tracks()
            .iter()
            .find(|track| track.id() == track_id)
            .ok_or("round-tripped track missing")?;
        let slot = track
            .native_instrument()
            .ok_or("round-tripped Forge slot missing")?;
        let editor = SlotEditor::open(track, 900 + index as u64)?;
        project_rows.push(json!({
            "name":files[index].0,
            "projectPath":"rizz_persist::save_atomic(.rizz) -> open_project -> NativeInstrumentSlot.patch_json -> SlotEditor::open",
            "trackId":track_id.to_string(),
            "slotId":slot_id.to_string(),
            "slotIdentityExact":slot.id==slot_id,
            "enabled":slot.enabled,
            "patchJsonExact":slot.patch_json==*compact,
            "editorPatchExact":editor.draft().patch()==&serde_json::from_str::<serde_json::Value>(compact).map_err(|e| e.to_string())?,
            "editorTargetExact":editor.draft().target().track==track_id&&editor.draft().target().slot==slot_id,
            "editorValid":editor.validate(track,900+index as u64).is_ok(),
            "restoredParameterMap":slot.patch_json,
        }));
    }
    let _ = std::fs::remove_dir_all(&temp);
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw81-82-serialized-project-round-trip",
            "schema":1,
            "sessionStateRows":session_rows,
            "projectRows":project_rows,
            "projectEvidence":{
                "format":".rizz",
                "bytes":project_bytes.len(),
                "saveOutcomeBytes":saved.bytes,
                "tracks":loaded.document.tracks().len(),
            },
            "consumerPaths":{
                "sessionState":"patch JSON + patch_parameters -> encode_session_state -> adapter byte stream -> decode_session_state -> restore patch_json/params only after validation",
                "project":"host inserts compact patch JSON into enabled NativeInstrumentSlot -> save_atomic(.rizz) -> open_project -> SlotEditor::open",
            },
            "boundaries":[
                "uses existing supported session/project mechanisms only; no new public contract",
                "temporary project file is deleted after the proof; no fixture bundle or asset is added",
                "host still owns insertion, persistence, undo and adapter byte-stream framing"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
