use rizz_core::{DeviceId, TrackId};
use rizz_forge_visual_model::{
    PresetDisplayNameSource, PresetNameProvenance, preset_display_name_provenance,
};
use rizz_vm::forge::{Draft, Preset, Target};
use serde_json::{Value, json};

fn line(path: &str, needle: &str) -> usize {
    std::fs::read_to_string(path)
        .expect("read Rune source")
        .lines()
        .position(|line| line.contains(needle))
        .expect("find Rune call-site line")
        + 1
}

fn target() -> Target {
    Target {
        track: TrackId::from_u128(51),
        slot: DeviceId::from_u128(510),
        revision: 1,
    }
}

fn factory(name: &str) -> Result<Preset, String> {
    Preset::from_factory(
        rizz_dsp::forge::presets::find(name).ok_or_else(|| format!("missing factory {name}"))?,
    )
}

fn patch_token(patch: &Value) -> Option<&str> {
    patch.get("preset").and_then(Value::as_str)
}

fn row(
    case: &str,
    display_name: &str,
    patch_token: Option<&str>,
    selected_library_name: Option<&str>,
    factory_names: &[&str],
) -> Result<Value, String> {
    let provenance = preset_display_name_provenance(
        display_name,
        patch_token,
        selected_library_name,
        factory_names,
    )?;
    Ok(json!({
        "case": case,
        "displayName": provenance.display_name,
        "patchPresetToken": provenance.patch_preset_token,
        "selectedLibraryName": provenance.selected_library_name,
        "source": format!("{:?}", provenance.source),
        "provenance": format!("{:?}", provenance.provenance),
        "exactFactoryMatch": provenance.exact_factory_match,
        "caseInsensitiveFactoryMatch": provenance.case_insensitive_factory_match,
        "displayDiffersFromPatchToken": provenance.display_differs_from_patch_token,
        "displayDiffersFromSelectedLibrary": provenance.display_differs_from_selected_library,
        "compactText": provenance.compact_text,
        "accessibleText": provenance.accessible_text,
    }))
}

fn main() -> Result<(), String> {
    let factory_names = rizz_dsp::forge::presets::ALL
        .iter()
        .map(|preset| preset.name)
        .collect::<Vec<_>>();
    let gold = factory("Gold Finch")?;
    let gold_token = patch_token(&gold.patch).map(str::to_owned);

    let mut modified = Draft::new(target(), gold.patch.clone())?;
    modified.set_plain("osc1.pos", 0.75)?;

    let mut selected = Draft::new(target(), json!({"version":1,"set":{}}))?;
    selected.select(&gold)?;

    let rows = vec![
        row(
            "factory-patch-token",
            gold.patch["preset"].as_str().ok_or("factory patch token")?,
            gold_token.as_deref(),
            None,
            &factory_names,
        )?,
        row(
            "modified-factory-alias-remains-metadata",
            modified.name(),
            patch_token(modified.patch()),
            None,
            &factory_names,
        )?,
        row(
            "selected-factory-library-object",
            selected.name(),
            patch_token(selected.patch()),
            Some(gold.name.as_str()),
            &factory_names,
        )?,
        row(
            "custom-user-display-token",
            "User bank name",
            Some("User bank name"),
            None,
            &factory_names,
        )?,
        row(
            "case-variant-is-not-factory-alias",
            "gold finch",
            Some("gold finch"),
            None,
            &factory_names,
        )?,
        row(
            "fallback-no-token",
            "Custom patch",
            None,
            None,
            &factory_names,
        )?,
        row(
            "host-label-differs-from-token",
            "Host clip label",
            Some("User bank name"),
            None,
            &factory_names,
        )?,
    ];

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "fixture": "fw51-preset-display-name-provenance",
            "schema":1,
            "studioConsumerPin":"875754ee96447c7c7c05dc4c56e8f983c33d70ea",
            "runeCallSite": {
                "path": "experimental/rune/src/studio/forge/playable.rs",
                "symbol": "playable surface title",
                "expression": "text(identity.clone())",
                "lineAtLocalRuneSource": line("../rune/src/studio/forge/playable.rs", "text(identity.clone())"),
                "lineAtStudioPin875754": 433,
                "readoutKeyPattern": "forge-play-title"
            },
            "canonicalConstants": {
                "factoryLookup": "rizz_dsp::forge::presets::find is exact/case-sensitive",
                "customCollisionValidation": "rizz_vm::forge::browser::new_custom_preset_name rejects ASCII-case factory collisions for newly created custom presets",
                "modificationBoundary": "FactoryModification remains the sound-identity comparison; this helper classifies display-name provenance only"
            },
            "rows": rows,
            "negativeExamples": {
                "emptyDisplay": preset_display_name_provenance("", Some("x"), None, &factory_names).unwrap_err(),
                "lineBreakDisplay": preset_display_name_provenance("bad\nname", Some("bad\nname"), None, &factory_names).unwrap_err()
            },
            "boundaries": [
                "control/UI-thread provenance presentation only; no patch parsing, persistence, audio rendering or Studio/Rune mutation",
                "exact factory alias does not prove unmodified sound identity",
                "host-provided mismatched labels are exposed rather than silently conflated"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    assert_eq!(
        preset_display_name_provenance("Gold Finch", Some("Gold Finch"), None, &factory_names)?
            .source,
        PresetDisplayNameSource::PatchPresetToken
    );
    assert_eq!(
        preset_display_name_provenance(
            "User bank name",
            Some("User bank name"),
            None,
            &factory_names
        )?
        .provenance,
        PresetNameProvenance::UserDisplayName
    );
    Ok(())
}
