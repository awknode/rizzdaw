use rizz_core::{DeviceId, TrackId};
use rizz_forge_visual_model::{
    ComparisonSectionOrder, PatchComparisonChangedParameter, compare_factory_patch_to_draft,
    comparison_selection_state, group_changed_parameters_by_section,
    project_changed_control_reveal,
};
use rizz_vm::forge::modulation::RouteField;
use rizz_vm::forge::{Draft, Preset, Target};
use serde_json::json;

fn line(path: &str, needle: &str) -> usize {
    std::fs::read_to_string(path)
        .expect("read Rune source")
        .lines()
        .position(|line| line.contains(needle))
        .expect("find Rune call-site line")
        + 1
}

fn reveal_json(row: &rizz_forge_visual_model::ChangedControlReveal) -> serde_json::Value {
    json!({
        "selectedKey":row.navigation.key,
        "flattenedChangeIndex":row.navigation.flattened_change_index,
        "page":row.page.label(),
        "pageKey":row.page_key,
        "focusKey":row.focus_key,
        "scrollKey":row.scroll_key,
        "matrixSlot":row.matrix_slot,
        "matrixRowKey":row.matrix_row_key,
        "controlSectionTitle":row.control_section_title,
        "baselineSelectionUsable":row.baseline_selection_usable,
        "baselineSelectionText":row.baseline_selection.accessible_text,
        "compactText":row.compact_text,
        "accessibleText":row.accessible_text
    })
}

fn main() -> Result<(), String> {
    let target = Target {
        track: TrackId::from_u128(65),
        slot: DeviceId::from_u128(650),
        revision: 1,
    };
    let factory = Preset::from_factory(
        rizz_dsp::forge::presets::find("Gold Finch").ok_or("missing factory Gold Finch")?,
    )?;
    let mut draft = Draft::new(target, factory.patch)?;
    draft.set_plain("filter1.cutoff", 8000.0)?;
    draft.set_plain("osc1.pos", 0.72)?;
    draft.set_plain("osc2.pos", 0.75)?;
    draft.set_route_field(1, RouteField::Destination, Some("osc1.pos"))?;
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
            ordered_keys: &["osc1.pos"],
        },
        ComparisonSectionOrder {
            section_id: "oscillator2",
            visual_title: "Oscillator 2",
            accessibility_caption: "Oscillator 2",
            ordered_keys: &["osc2.pos"],
        },
        ComparisonSectionOrder {
            section_id: "filter1",
            visual_title: "Filter 1",
            accessibility_caption: "Filter 1",
            ordered_keys: &["filter1.cutoff"],
        },
        ComparisonSectionOrder {
            section_id: "matrix",
            visual_title: "Matrix",
            accessibility_caption: "Modulation matrix",
            ordered_keys: &["matrix.1", "matrix.1.depth"],
        },
    ];
    let grouping = group_changed_parameters_by_section(&orders, &changes)?;
    let sound_reveal =
        project_changed_control_reveal(&grouping, None, 1)?.ok_or("missing first reveal")?;
    let matrix_reveal = project_changed_control_reveal(&grouping, Some("filter1.cutoff"), 1)?
        .ok_or("missing matrix reveal")?;
    let empty_grouping = group_changed_parameters_by_section(&orders, &[])?;
    let restored_zero_diff_selection = comparison_selection_state("matrix.1", &empty_grouping)?;

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw65-66-changed-control-reveal",
            "schema":1,
            "studioConsumerPin":"debfe99ba9591aed14dbd84bd218b80e4f99baa6",
            "runeCallSite":{
                "path":"experimental/rune/src/studio/forge/editor.rs",
                "compareSurfaceFunction":"compare_surface",
                "compareSurfaceLineAtStudioPinDebfe99":544,
                "choosePageFunction":"choose_page",
                "choosePageLineAtStudioPinDebfe99":31,
                "matrixRowKeyPattern":"forge-matrix-row-{slot}",
                "matrixDepthKeyPattern":"forge-matrix-{slot}-depth",
                "matrixDestinationKeyPattern":"forge-matrix-{slot}-dest",
                "soundControlKeyPattern":"forge-deep-{key}",
                "integrationPoint":"Studio consumes ChangedControlReveal by choosing the named page, scrolling scroll_key and focusing focus_key; no Rune edit made here",
                "localCompareSurfaceLine":line("../rune/src/studio/forge/editor.rs","fn compare_surface(")
            },
            "realComparison":{
                "factory":"Gold Finch",
                "orderedKeys":grouping.flattened_keys,
                "changeCount":grouping.change_count
            },
            "reveals":[
                {"case":"first deterministic changed control","row":reveal_json(&sound_reveal)},
                {"case":"next reveal reaches matrix row","row":reveal_json(&matrix_reveal)}
            ],
            "restoredBaselineSelection":{
                "activeMatrixSelection":matrix_reveal.baseline_selection.accessible_text,
                "zeroDiffRestoredSelection":{
                    "selectedKey":restored_zero_diff_selection.selected_key,
                    "currentDiffEmpty":restored_zero_diff_selection.current_diff_empty,
                    "retainedLatentSelection":restored_zero_diff_selection.retained_latent_selection,
                    "accessibleText":restored_zero_diff_selection.accessible_text
                }
            },
            "negativeExamples":{
                "emptyGroupingReturnsNone":project_changed_control_reveal(&empty_grouping,None,1)?.is_none(),
                "unknownMatrixKey":matrix_reveal_slot_error("matrix.17"),
                "unknownDescriptor":matrix_reveal_slot_error("not-a-control")
            },
            "boundaries":[
                "reveal is a host-consumable projection only; Studio retains focus, scroll, input routing and mutation",
                "structural matrix rows focus the destination control because the row container itself is not the authoritative edit control",
                "restored zero-diff selection remains latent by parameter ID and does not jump to another control",
                "no fixture bundle, Studio/Rune mutation or audition claim"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}

fn matrix_reveal_slot_error(key: &str) -> String {
    let orders = [ComparisonSectionOrder {
        section_id: "matrix",
        visual_title: "Matrix",
        accessibility_caption: "Modulation matrix",
        ordered_keys: &["matrix.1"],
    }];
    let changes = [PatchComparisonChangedParameter {
        key: "matrix.1".into(),
        before: "a".into(),
        after: "b".into(),
    }];
    let grouping = group_changed_parameters_by_section(&orders, &changes).unwrap();
    let mut cloned = grouping.clone();
    cloned.flattened_keys[0] = key.to_owned();
    cloned.sections[0].changes[0].key = key.to_owned();
    project_changed_control_reveal(&cloned, None, 1).unwrap_err()
}
