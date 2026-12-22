use rizz_core::{DeviceId, TrackId};
use rizz_forge_visual_model::ExternalLevelModulation;
use rizz_forge_visual_model::{
    ComparisonSectionOrder, PatchComparisonChangedParameter, compare_factory_patch_to_draft,
    filter_control_activity, group_changed_parameters_by_section, hosted_scalar_value_identity,
    oscillator_control_activity, project_changed_control_reveal, restore_original_control,
};
use rizz_vm::forge::compare::DraftCompare;
use rizz_vm::forge::{Draft, Preset, Target};
use serde_json::json;

fn line(path: &str, needle: &str) -> usize {
    std::fs::read_to_string(path)
        .expect("read source")
        .lines()
        .position(|line| line.contains(needle))
        .expect("find source line")
        + 1
}

fn identity_json(row: &rizz_forge_visual_model::HostedScalarValueIdentity) -> serde_json::Value {
    json!({
        "key":row.identity.key,
        "canonicalRotaryHostIndex":row.identity.rotary_host_index,
        "vst3ParamIdHex":format!("0x{:08x}",row.identity.vst3_param_id),
        "studioControlKey":row.identity.studio_control_key,
        "paramBlockKey":row.identity.param_block_key,
        "normalized":row.normalized,
        "physical":row.physical,
        "readout":row.readout,
        "accessibleValue":row.accessibility_label
    })
}

fn main() -> Result<(), String> {
    let target = Target {
        track: TrackId::from_u128(72),
        slot: DeviceId::from_u128(720),
        revision: 1,
    };
    let gold = rizz_dsp::forge::presets::find("Gold Finch").ok_or("missing factory Gold Finch")?;
    let factory = Preset::from_factory(gold)?;
    let mut draft = Draft::new(target, factory.patch.clone())?;
    // Exercise the actual preset-selection API, then edit the selected draft.
    draft.select(&factory)?;
    let original = [
        draft
            .plain("filter1.cutoff")
            .ok_or("missing original cutoff")?,
        draft.plain("osc1.pos").ok_or("missing original osc1 pos")?,
        draft
            .plain("osc1.level")
            .ok_or("missing original osc1 level")?,
    ];

    draft.set_plain("filter1.cutoff", 8000.0)?;
    draft.set_plain("osc1.pos", 0.72)?;
    draft.set_plain("osc1.level", 0.80)?;
    let edited_revision = draft.edit_revision();
    let keys = ["filter1.cutoff", "osc1.pos", "osc1.level"];
    let identities = keys
        .iter()
        .map(|key| hosted_scalar_value_identity(&draft, key))
        .collect::<Result<Vec<_>, _>>()?;
    let activities = json!({
        "filter1.cutoff":filter_control_activity("filter1.cutoff",draft.patch()["set"]["filter1.mode"].as_str().unwrap_or("low"))?.activity.label(),
        "osc1.pos":oscillator_control_activity("osc1.pos",draft.plain("osc1.level").unwrap_or_default(),ExternalLevelModulation::Absent)?.activity.label(),
        "osc1.level":oscillator_control_activity("osc1.level",draft.plain("osc1.level").unwrap_or_default(),ExternalLevelModulation::Absent)?.activity.label()
    });

    let comparison = compare_factory_patch_to_draft("Gold Finch", &draft, 64)
        .map_err(|error| error.to_string())?;
    let changes = comparison
        .rows
        .iter()
        .map(|row| PatchComparisonChangedParameter {
            key: row.key.clone(),
            before: row.original_value.clone(),
            after: row.draft_value.clone(),
        })
        .collect::<Vec<_>>();
    let orders = [
        ComparisonSectionOrder {
            section_id: "oscillator1",
            visual_title: "Oscillator 1",
            accessibility_caption: "Oscillator 1",
            ordered_keys: &["osc1.pos", "osc1.level"],
        },
        ComparisonSectionOrder {
            section_id: "filter1",
            visual_title: "Filter 1",
            accessibility_caption: "Filter 1",
            ordered_keys: &["filter1.cutoff"],
        },
    ];
    let grouping = group_changed_parameters_by_section(&orders, &changes)?;
    let reveal =
        project_changed_control_reveal(&grouping, None, 1)?.ok_or("missing integration reveal")?;

    let restore = restore_original_control(&mut draft, "osc1.pos").map_err(|e| e.to_string())?;
    let after_restore = [
        draft
            .plain("filter1.cutoff")
            .ok_or("missing restored cutoff")?,
        draft.plain("osc1.pos").ok_or("missing restored osc1 pos")?,
        draft
            .plain("osc1.level")
            .ok_or("missing restored osc1 level")?,
    ];
    let restore_revision = draft.edit_revision();
    draft.cancel();
    let cancel_revision = draft.edit_revision();
    let after_cancel = [
        draft
            .plain("filter1.cutoff")
            .ok_or("missing canceled cutoff")?,
        draft.plain("osc1.pos").ok_or("missing canceled osc1 pos")?,
        draft
            .plain("osc1.level")
            .ok_or("missing canceled osc1 level")?,
    ];
    let mut compare = DraftCompare::new();
    let compare_reentered_after_cancel = compare.begin(&draft)?;

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw71-72-parameter-identity-integration",
            "schema":1,
            "studioConsumerPin":"debfe99ba9591aed14dbd84bd218b80e4f99baa6",
            "vst3EvidencePin":"58928671b545c8c96e45cdf6520fa29d80f4881e",
            "identityEvidence":{
                "vst3ConstantsPath":"plugins/forge-vst3/src/lib.rs",
                "vst3FirstConstantLineAt58928671":52,
                "vst3AdapterContractPath":"docs/forge-editor-adapter-contract.md",
                "vst3AdapterContractTableLineAt58928671":66,
                "vst3IntegrationTablePath":"docs/forge-plugin-integration.md",
                "vst3IntegrationTableLineAt58928671":108,
                "sharedEngineKeyTablePath":"crates/rizz-engine/src/forge_node.rs",
                "sharedEngineKeyTableLine":line("../../crates/rizz-engine/src/forge_node.rs","\"forge.filter1.cutoff\""),
                "canonicalRotaryKeysPath":"crates/rizz-vm/src/forge/control/rotary.rs",
                "canonicalRotaryKeysLine":line("../../crates/rizz-vm/src/forge/control/rotary.rs","pub const ROTARY_HOST_BACKED_KEYS"),
                "studioDeepKeyPattern":"forge-deep-{key}",
                "note":"visual helper verifies canonical ROTARY_HOST_BACKED_KEYS index and descriptor presence; numeric VST3 IDs are stable adapter identities mirrored for drift detection, not conversion inputs"
            },
            "integrationSequence":{
                "actualPresetSelection":"Draft::select(Preset::from_factory(Gold Finch))",
                "threeEdits":["filter1.cutoff=8000Hz","osc1.pos=0.72","osc1.level=0.80"],
                "editedRevision":edited_revision,
                "originalPhysicalValues":original,
                "editedIdentityValues":identities.iter().map(identity_json).collect::<Vec<_>>(),
                "audiblePathActivity":activities,
                "comparison":{
                    "orderedKeys":grouping.flattened_keys,
                    "rowCount":comparison.emitted_row_count,
                    "scalarChangeCount":comparison.scalar_change_count,
                    "compactStatus":comparison.compact_status
                },
                "reveal":{
                    "selectedKey":reveal.navigation.key,
                    "pageKey":reveal.page_key,
                    "focusKey":reveal.focus_key,
                    "scrollKey":reveal.scroll_key,
                    "baselineSelectionUsable":reveal.baseline_selection_usable,
                    "accessibleText":reveal.accessible_text
                },
                "draftRestore":{
                    "key":restore.key,
                    "changed":restore.changed,
                    "representationResidue":restore.representation_residue,
                    "revisionBefore":restore.edit_revision_before,
                    "revisionAfter":restore.edit_revision_after,
                    "afterRestorePhysicalValues":after_restore,
                    "otherEditsStillPresent":(after_restore[0]-8000.).abs()<0.01 && (after_restore[2]-0.8).abs()<0.001,
                    "restoreRevision":restore_revision
                },
                "cancel":{
                    "cancelRevision":cancel_revision,
                    "afterCancelPhysicalValues":after_cancel,
                    "matchesOriginal":after_cancel.iter().zip(original).all(|(after,before)|(*after-before).abs()<0.01),
                    "dirtyAfterCancel":draft.dirty(),
                    "compareReenteredAfterCancel":compare_reentered_after_cancel
                }
            },
            "negativeExamples":{
                "matrixDepthHasNoHostedScalarIdentity":rizz_forge_visual_model::hosted_scalar_identity("matrix.1.depth").unwrap_err(),
                "compareDoesNotReenterCleanCanceledDraft":!compare_reentered_after_cancel
            },
            "boundaries":[
                "parameter verification is control-thread identity/conversion evidence only; no live host automation or audio-render claim",
                "VST3 numeric IDs come from the pinned plugin adapter contract; canonical conversion and rotary key membership come from shared rizz-vm",
                "reveal/restore/cancel are real Draft operations in the isolated visual-model crate; Studio retains UI/document publication",
                "no fixture bundle, Studio/Rune mutation, DSP change or unapproved binary use"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
