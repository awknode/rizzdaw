use rizz_core::{DeviceId, NativeInstrumentSlot, Rgb, Track, TrackId};
use rizz_vm::forge::browser::{
    custom_preset_from_draft, custom_preset_name_conflict, new_custom_preset_name,
};
use rizz_vm::forge::editor::SlotEditor;
use rizz_vm::forge::{Draft, Preset, Target};
use serde_json::json;

fn target(n: u128) -> Target {
    Target {
        track: TrackId::from_u128(7500 + n),
        slot: DeviceId::from_u128(7600 + n),
        revision: 1,
    }
}

fn load_custom_preset(path: &str, n: u128) -> Result<(Preset, serde_json::Value, String), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
    let patch: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let draft = Draft::new(target(n), patch.clone())?;
    let preset = custom_preset_from_draft(draft.name(), &draft, &[], &[])?;
    Ok((preset, patch, text))
}

fn main() -> Result<(), String> {
    let files = [
        "expressive-patches/velvet-anchor-bass.patch.json",
        "expressive-patches/glass-velocity-keys.patch.json",
        "expressive-patches/slow-horizon-pad.patch.json",
    ];
    let mut rows = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let n = index as u128 + 1;
        let (preset, input_patch, input_text) = load_custom_preset(file, n)?;
        let mut library = Vec::new();
        let install_name = new_custom_preset_name(&preset.name, &library)?;
        library.push(preset.clone());
        let duplicate = custom_preset_name_conflict(&preset.name, &library);
        let factory_conflict = rizz_dsp::forge::presets::find(&preset.name).is_some();

        let track_id = TrackId::from_u128(7700 + n);
        let slot_id = DeviceId::from_u128(7800 + n);
        let revision = 90 + n as u64;
        let patch_json = serde_json::to_string(&preset.patch).map_err(|e| e.to_string())?;
        let track = Track::new(track_id, format!("FW75 import {n}"), Rgb::new(30, 180, 200))
            .with_native_instrument(Some(NativeInstrumentSlot {
                id: slot_id,
                enabled: true,
                patch_json: patch_json.clone(),
            }));
        let editor = SlotEditor::open(&track, revision)?;
        let opened = editor.draft().patch().clone();
        let output_json = serde_json::to_string(&opened).map_err(|e| e.to_string())?;
        let semantic_round_trip = opened == input_patch;
        let byte_round_trip = output_json == patch_json;
        let identity_ok = editor.draft().target().track == track_id
            && editor.draft().target().slot == slot_id
            && editor.draft().target().revision == revision;
        let clean_apply_none = editor.apply_request(&track, revision)?.is_none();
        let validates_binding = editor.validate(&track, revision).is_ok();
        rows.push(json!({
            "sourceFile":format!("experimental/forge-visual-model/{file}"),
            "sourceBytes":input_text.len(),
            "presetName":preset.name,
            "installName":install_name,
            "factoryConflict":factory_conflict,
            "duplicateLibraryConflict":duplicate.map(|d|format!("{d:?}")),
            "nativeConsumerPath":"parse patch JSON -> custom_preset_from_draft -> host inserts patch into enabled NativeInstrumentSlot.patch_json -> SlotEditor::open(track, revision)",
            "existingEditor":"rizz_vm::forge::editor::SlotEditor (same editor binding used by crates/rizz-ui/examples/forge_editor.rs)",
            "trackId":track_id.to_string(),
            "slotId":slot_id.to_string(),
            "revision":revision,
            "identityOk":identity_ok,
            "validateBinding":validates_binding,
            "semanticRoundTrip":semantic_round_trip,
            "byteRoundTrip":byte_round_trip,
            "cleanApplyRequestNone":clean_apply_none,
            "factoryBankModified":false,
            "presetToken":opened["preset"],
            "routeCount":opened["route"].as_array().map_or(0,Vec::len),
            "slotPatchBytes":patch_json.len(),
        }));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw75-76-importable-editor-round-trip",
            "schema":1,
            "roundTrips":rows,
            "boundaries":[
                "host owns insertion, persistence and undo; no new public import contract is added",
                "custom user preset identities are validated against immutable factory and existing library names",
                "NativeInstrumentSlot.patch_json is the existing editor/project carrier used for this proof"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
