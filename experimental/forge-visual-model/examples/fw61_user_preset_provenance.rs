use rizz_forge_visual_model::user_preset_load_provenance;
use rizz_vm::forge::Preset;
use serde_json::{Value, json};

fn line(path: &str, needle: &str) -> usize {
    std::fs::read_to_string(path)
        .expect("read Rune source")
        .lines()
        .position(|line| line.contains(needle))
        .expect("find Rune call-site line")
        + 1
}

fn factory_names() -> Vec<&'static str> {
    rizz_dsp::forge::presets::ALL
        .iter()
        .map(|preset| preset.name)
        .collect()
}

fn provenance_json(row: rizz_forge_visual_model::UserPresetLoadProvenance) -> Value {
    json!({
        "kind":row.kind.label(),
        "displayName":row.display_name,
        "selectedLibraryName":row.selected_library_name,
        "patchPresetToken":row.patch_preset_token,
        "hostDisplayName":row.host_display_name,
        "factoryAssociation":row.factory_association.label(),
        "factoryProvenance":row.factory_provenance,
        "compactText":row.compact_text,
        "accessibleText":row.accessible_text
    })
}

fn main() -> Result<(), String> {
    let gold = rizz_dsp::forge::presets::find("Gold Finch").ok_or("missing factory Gold Finch")?;
    let factory = Preset::from_factory(gold)?;
    let original_token = factory.patch["preset"].as_str().map(str::to_owned);
    let mut missing_patch = factory.patch.clone();
    missing_patch
        .as_object_mut()
        .ok_or("patch object")?
        .remove("preset");
    let names = factory_names();

    let user_loaded_exact_factory_token =
        user_preset_load_provenance(None, original_token.as_deref(), None, &names)?;
    let user_library_case_variant =
        user_preset_load_provenance(Some("gold finch"), None, None, &names)?;
    let missing_metadata = user_preset_load_provenance(None, None, None, &names)?;
    let host_only = user_preset_load_provenance(None, None, Some("Recovered lead"), &names)?;

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw61-user-preset-provenance",
            "schema":1,
            "studioConsumerPin":"9b31016a7ff912852fe770da1f05fde25b2a50dd",
            "runeCallSite":{
                "path":"experimental/rune/src/studio/forge/editor.rs",
                "function":"compare_surface",
                "lineAtLocalRuneSource":line("../rune/src/studio/forge/editor.rs","fn compare_surface("),
                "lineAtStudioPin9b31016":544,
                "readoutKeyPattern":"forge-compare-row-{key}",
                "integrationPoint":"surface user-load provenance beside comparison identity in the existing compare surface; no Rune edit made here"
            },
            "realPatchEvidence":{
                "factoryPreset":"Gold Finch",
                "originalEmbeddedToken":original_token,
                "missingPatchHasPresetField":missing_patch.get("preset").is_some(),
                "factoryNameCount":names.len()
            },
            "cases":[
                {"case":"user-loaded patch carrying exact Gold Finch token","row":provenance_json(user_loaded_exact_factory_token)},
                {"case":"selected user library case-only factory similarity","row":provenance_json(user_library_case_variant)},
                {"case":"missing embedded and library metadata","row":provenance_json(missing_metadata)},
                {"case":"host display identity only","row":provenance_json(host_only)}
            ],
            "negativeExamples":{
                "emptySelectedLibrary":user_preset_load_provenance(Some(""),None,None,&names).unwrap_err(),
                "emptyPatchToken":user_preset_load_provenance(None,Some(""),None,&names).unwrap_err(),
                "emptyHostDisplay":user_preset_load_provenance(None,None,Some(""),&names).unwrap_err()
            },
            "boundaries":[
                "this maps user-load metadata provenance only; it does not execute preset selection or audio",
                "exact factory-looking embedded tokens remain user-patch metadata, never factory provenance",
                "case-only similarity is disclosed without treating it as exact factory identity",
                "no fixture bundle, Studio/Rune mutation or audition claim"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
