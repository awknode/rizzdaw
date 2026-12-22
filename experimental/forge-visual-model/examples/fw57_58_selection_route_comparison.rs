use rizz_core::{DeviceId, TrackId};
use rizz_forge_visual_model::{
    ComparisonModulationRoute, ComparisonSectionOrder, PatchComparisonChangedParameter,
    compare_modulation_route, comparison_selection_state, group_changed_parameters_by_section,
};
use rizz_vm::forge::compare::DraftCompare;
use rizz_vm::forge::modulation::RouteField;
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
        track: TrackId::from_u128(57),
        slot: DeviceId::from_u128(570),
        revision: 1,
    }
}

fn factory(name: &str) -> Result<Preset, String> {
    Preset::from_factory(
        rizz_dsp::forge::presets::find(name).ok_or_else(|| format!("missing factory {name}"))?,
    )
}

fn compare_changes(draft: &Draft) -> Result<Vec<PatchComparisonChangedParameter>, String> {
    let mut compare = DraftCompare::new();
    compare.begin(draft)?;
    let view = compare.view(draft)?;
    Ok(view
        .changes
        .iter()
        .map(|row| PatchComparisonChangedParameter {
            key: row.key.to_owned(),
            before: row.loaded.clone(),
            after: row.draft.clone(),
        })
        .collect())
}

fn grouping_for(
    draft: &Draft,
) -> Result<rizz_forge_visual_model::ComparisonChangeGrouping, String> {
    let sections = [
        ComparisonSectionOrder {
            section_id: "filter1",
            visual_title: "Filter 1",
            accessibility_caption: "Filter 1",
            ordered_keys: &["filter1.cutoff", "filter1.resonance"],
        },
        ComparisonSectionOrder {
            section_id: "matrix",
            visual_title: "Matrix",
            accessibility_caption: "Modulation matrix",
            ordered_keys: &["matrix.1.depth"],
        },
    ];
    group_changed_parameters_by_section(&sections, &compare_changes(draft)?)
}

fn route_at(draft: &Draft, slot: u64) -> Option<ComparisonModulationRoute> {
    draft
        .routes()
        .iter()
        .find(|row| row["slot"].as_u64() == Some(slot))
        .map(|row| ComparisonModulationRoute {
            slot,
            source: row["source"].as_str().unwrap_or("unknown").to_owned(),
            via: row["via"].as_str().map(str::to_owned),
            destination: row["dest"].as_str().unwrap_or("unknown").to_owned(),
            depth: row["depth"].as_f64().unwrap_or_default(),
            depth_overridden: draft.patch()["set"]
                .get(format!("matrix.{slot}.depth"))
                .is_some(),
        })
}

fn selection_json(row: &rizz_forge_visual_model::ComparisonSelectionState) -> Value {
    json!({
        "selectedKey":row.selected_key,
        "presentInCurrentDiff":row.present_in_current_diff,
        "currentDiffEmpty":row.current_diff_empty,
        "flattenedChangeIndex":row.flattened_change_index,
        "sectionId":row.section_id,
        "retainedLatentSelection":row.retained_latent_selection,
        "compactText":row.compact_text,
        "accessibleText":row.accessible_text
    })
}

fn route_json(row: rizz_forge_visual_model::ModulationRouteComparison) -> Value {
    json!({
        "slot":row.slot,
        "beforePresent":row.before_present,
        "afterPresent":row.after_present,
        "connectionChanged":row.connection_changed,
        "muteStateChanged":row.mute_state_changed,
        "depthChanged":row.depth_changed,
        "polarityChanged":row.polarity_changed,
        "depthOverrideChanged":row.depth_override_changed,
        "compactText":row.compact_text,
        "accessibleText":row.accessible_text
    })
}

fn main() -> Result<(), String> {
    let gold = factory("Gold Finch")?;
    let wobble = factory("Wobble 1/8T")?;

    let original = Draft::new(target(), gold.patch.clone())?;
    let original_cutoff = original
        .plain("filter1.cutoff")
        .ok_or("missing original cutoff")?;
    let mut edited = Draft::new(target(), gold.patch.clone())?;
    edited.set_plain("filter1.cutoff", 8000.0)?;
    let edited_grouping = grouping_for(&edited)?;
    let selected_active = comparison_selection_state("filter1.cutoff", &edited_grouping)?;

    let mut undone = Draft::new(target(), gold.patch.clone())?;
    undone.set_plain("filter1.cutoff", original_cutoff)?;
    let empty_grouping = grouping_for(&undone)?;
    let selected_zero_diff = comparison_selection_state("filter1.cutoff", &empty_grouping)?;

    let mut redone = Draft::new(target(), gold.patch.clone())?;
    redone.set_plain("filter1.cutoff", 8000.0)?;
    let redone_grouping = grouping_for(&redone)?;
    let selected_reappeared = comparison_selection_state("filter1.cutoff", &redone_grouping)?;

    let before_route = route_at(&original, 1).ok_or("missing Gold Finch route 1")?;
    let wobble_draft = Draft::new(target(), wobble.patch.clone())?;
    let wobble_route = route_at(&wobble_draft, 1).ok_or("missing Wobble route 1")?;
    let depth_row = compare_modulation_route(Some(&before_route), Some(&wobble_route))?;

    let mut polarity_patch = gold.patch.clone();
    polarity_patch["route"][0]["depth"] = json!(-0.06);
    let polarity_draft = Draft::new(target(), polarity_patch)?;
    let polarity_route = route_at(&polarity_draft, 1).ok_or("missing polarity route")?;
    let polarity_row = compare_modulation_route(Some(&before_route), Some(&polarity_route))?;

    let mut mute_patch = gold.patch.clone();
    mute_patch["route"][0]["depth"] = json!(0.0);
    let mute_draft = Draft::new(target(), mute_patch)?;
    let mute_route = route_at(&mute_draft, 1).ok_or("missing mute route")?;
    let mute_row = compare_modulation_route(Some(&before_route), Some(&mute_route))?;

    let mut connection_draft = Draft::new(target(), gold.patch.clone())?;
    connection_draft.set_route_field(1, RouteField::Destination, Some("osc1.pos"))?;
    let connection_route = route_at(&connection_draft, 1).ok_or("missing connection route")?;
    let connection_row = compare_modulation_route(Some(&before_route), Some(&connection_route))?;
    let removed_row = compare_modulation_route(Some(&before_route), None)?;

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw57-58-selection-route-comparison",
            "schema":1,
            "studioConsumerPin":"9b31016a7ff912852fe770da1f05fde25b2a50dd",
            "runeCallSite":{
                "path":"experimental/rune/src/studio/forge/editor.rs",
                "function":"compare_surface",
                "lineAtLocalRuneSource":line("../rune/src/studio/forge/editor.rs","fn compare_surface("),
                "lineAtStudioPin9b31016":544,
                "readoutKeyPattern":"forge-compare-row-{key}",
                "integrationPoint":"store stable parameter selection beside compare rows and project route-dimension rows in the existing compare surface; no Rune edit made here"
            },
            "selection":{
                "activeBeforeUndo":selection_json(&selected_active),
                "latentAfterUndoToZeroDiff":selection_json(&selected_zero_diff),
                "activeAfterRedo":selection_json(&selected_reappeared),
                "selectionIdentityStable":selected_active.selected_key==selected_zero_diff.selected_key && selected_zero_diff.selected_key==selected_reappeared.selected_key
            },
            "routeRows":[
                {"case":"real-factory-depth-difference","row":route_json(depth_row)},
                {"case":"real-route-negative-depth-polarity","row":route_json(polarity_row)},
                {"case":"real-route-zero-depth-effective-mute","row":route_json(mute_row)},
                {"case":"real-route-destination-connection-change","row":route_json(connection_row)},
                {"case":"real-route-removed-connection","row":route_json(removed_row)}
            ],
            "negativeExamples":{
                "emptySelection":comparison_selection_state("",&edited_grouping).unwrap_err(),
                "missingBothRoutes":compare_modulation_route(None,None).unwrap_err(),
                "outOfRangeDepth":compare_modulation_route(Some(&ComparisonModulationRoute{slot:1,source:"lfo1".into(),via:None,destination:"filter1.cutoff".into(),depth:1.1,depth_overridden:false}),None).unwrap_err()
            },
            "boundaries":[
                "undo/redo are represented as real Draft snapshots; the helper does not execute host undo or mutate drafts",
                "zero depth is reported as effective mute because canonical Forge route input has no separate mute wire",
                "route comparison consumes static patch topology only and is not live modulation, automation or audio evidence",
                "no fixture bundle, Studio/Rune mutation or audition claim"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
