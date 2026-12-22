use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::processor::ParamBlock;
use rizz_core::{DeviceId, TrackId};
use rizz_forge_visual_model::{
    COMPARISON_PROJECTION_MAX_ROWS, ComparisonModulationRoute, ComparisonProjectionInput,
    ComparisonReadoutUnit, ComparisonSectionOrder, ExternalLevelModulation,
    PatchComparisonChangedParameter, build_comparison_projection, compare_modulation_route,
    continuous_comparison_readout, filter_control_activity, oscillator_control_activity,
    user_preset_load_provenance,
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
        track: TrackId::from_u128(62),
        slot: DeviceId::from_u128(620),
        revision: 1,
    }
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

fn activity_json(row: &rizz_forge_visual_model::ComparisonProjectionRow) -> Value {
    json!({
        "key":row.key,
        "before":row.before,
        "after":row.after,
        "sectionId":row.section_id,
        "sectionVisualTitle":row.section_visual_title,
        "sectionChangeIndex":row.section_change_index,
        "flattenedChangeIndex":row.flattened_change_index,
        "activity":row.activity.map(|activity| activity.label()),
        "activityReason":row.activity_reason,
        "enableControl":row.enable_control,
        "readoutKey":row.readout_key,
        "compactText":row.compact_text,
        "accessibleText":row.accessible_text
    })
}

fn main() -> Result<(), String> {
    let gold = rizz_dsp::forge::presets::find("Gold Finch").ok_or("missing factory Gold Finch")?;
    let factory = Preset::from_factory(gold)?;
    let before = Draft::new(target(), factory.patch.clone())?;
    let mut after = Draft::new(target(), factory.patch)?;
    after.set_plain("filter1.cutoff", 8000.0)?;
    after.set_plain("osc1.pos", 0.72)?;
    after.set_plain("osc2.pos", 0.75)?;
    after.set_route_field(1, RouteField::Destination, Some("osc1.pos"))?;

    // ParamBlock-compatible physical slots in the same node-local order used
    // by Forge fast controls. The comparison itself remains control-thread
    // presentation; these atomics only prove host values can feed it directly.
    const DESCS: &[ParamDesc] = &[
        ParamDesc {
            key: "forge.filter1.cutoff",
            name: "Filter 1 cutoff",
            unit: ParamUnit::Hz,
            min: 20.0,
            max: 20_000.0,
            default: 1000.0,
            scale: ParamScale::Log,
            smoothing_ms: 0.0,
            choices: &[],
        },
        ParamDesc {
            key: "forge.osc1.pos",
            name: "Oscillator 1 position",
            unit: ParamUnit::None,
            min: 0.0,
            max: 1.0,
            default: 0.0,
            scale: ParamScale::Linear,
            smoothing_ms: 0.0,
            choices: &[],
        },
        ParamDesc {
            key: "forge.osc2.pos",
            name: "Oscillator 2 position",
            unit: ParamUnit::None,
            min: 0.0,
            max: 1.0,
            default: 0.0,
            scale: ParamScale::Linear,
            smoothing_ms: 0.0,
            choices: &[],
        },
    ];
    let before_params = ParamBlock::from_descs(DESCS);
    let after_params = ParamBlock::from_descs(DESCS);
    for (index, key) in ["filter1.cutoff", "osc1.pos", "osc2.pos"]
        .iter()
        .enumerate()
    {
        before_params.set(
            index,
            before.plain(key).ok_or("missing before plain")? as f32,
        );
        after_params.set(index, after.plain(key).ok_or("missing after plain")? as f32);
    }
    let cutoff_pair = continuous_comparison_readout(
        "Filter 1 cutoff",
        f64::from(before_params.get(0)),
        f64::from(after_params.get(0)),
        ComparisonReadoutUnit::FrequencyHz,
    )?;

    let mut changes = compare_changes(&after)?;
    for change in &mut changes {
        if change.key == "filter1.cutoff" {
            change.before = cutoff_pair.exact_before_text.clone();
            change.after = cutoff_pair.exact_after_text.clone();
        }
    }
    let orders = [
        ComparisonSectionOrder {
            section_id: "oscillator1",
            visual_title: "Oscillator 1",
            accessibility_caption: "Oscillator 1",
            ordered_keys: &["osc1.pos", "osc1.level"],
        },
        ComparisonSectionOrder {
            section_id: "oscillator2",
            visual_title: "Oscillator 2",
            accessibility_caption: "Oscillator 2",
            ordered_keys: &["osc2.pos", "osc2.level"],
        },
        ComparisonSectionOrder {
            section_id: "filter1",
            visual_title: "Filter 1",
            accessibility_caption: "Filter 1",
            ordered_keys: &["filter1.cutoff", "filter1.resonance"],
        },
    ];
    let filter1_mode = before.patch()["set"]["filter1.mode"]
        .as_str()
        .unwrap_or("low");
    let osc1_level = before.plain("osc1.level").ok_or("missing osc1 level")?;
    let osc2_level = before.plain("osc2.level").ok_or("missing osc2 level")?;
    let activities = [
        oscillator_control_activity("osc1.pos", osc1_level, ExternalLevelModulation::Absent)?,
        oscillator_control_activity("osc2.pos", osc2_level, ExternalLevelModulation::Absent)?,
        filter_control_activity("filter1.cutoff", filter1_mode)?,
    ];
    let route_before = route_at(&before, 1).ok_or("missing before route")?;
    let route_after = route_at(&after, 1).ok_or("missing after route")?;
    let routes = [compare_modulation_route(
        Some(&route_before),
        Some(&route_after),
    )?];
    let provenance = user_preset_load_provenance(None, None, None, &["Gold Finch"])?;
    let projection = build_comparison_projection(ComparisonProjectionInput {
        changes: &changes,
        section_orders: &orders,
        activities: &activities,
        routes: &routes,
        provenance: Some(&provenance),
        selected_key: Some("osc2.pos"),
        max_rows: 3,
    })?;

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw62-end-to-end-comparison-projection",
            "schema":1,
            "studioConsumerPin":"9b31016a7ff912852fe770da1f05fde25b2a50dd",
            "joinSite":{
                "path":projection.join_site.path,
                "function":projection.join_site.function,
                "lineAtLocalRuneSource":line("../rune/src/studio/forge/editor.rs","fn compare_surface("),
                "lineAtStudioPin9b31016":544,
                "readoutKeyPattern":projection.join_site.readout_key_pattern
            },
            "realInputs":{
                "factory":"Gold Finch",
                "draftMutations":["filter1.cutoff physical 8000 Hz","osc1.pos 0.72","osc2.pos 0.75","route 1 destination osc1.pos"],
                "paramBlockKeys":DESCS.iter().map(|desc| desc.key).collect::<Vec<_>>(),
                "paramBlockBefore":[before_params.get(0),before_params.get(1),before_params.get(2)],
                "paramBlockAfter":[after_params.get(0),after_params.get(1),after_params.get(2)],
                "canonicalChangedKeys":changes.iter().map(|change| change.key.clone()).collect::<Vec<_>>()
            },
            "cutoffReadout":{
                "compactText":cutoff_pair.compact_text,
                "accessibleText":cutoff_pair.accessible_text,
                "sharedUnit":cutoff_pair.shared_unit,
                "exactBeforeText":cutoff_pair.exact_before_text,
                "exactAfterText":cutoff_pair.exact_after_text,
                "exactDeltaText":cutoff_pair.exact_delta_text
            },
            "projection":{
                "boundedOutput":projection.bounded_output,
                "totalChangeCount":projection.total_change_count,
                "emittedRowCount":projection.emitted_row_count,
                "omittedRowCount":projection.omitted_row_count,
                "compactStatus":projection.compact_status,
                "accessibleStatus":projection.accessible_status,
                "sections":projection.sections.iter().map(|section| json!({
                    "sectionId":section.section_id,
                    "visualTitle":section.visual_title,
                    "accessibilityCaption":section.accessibility_caption,
                    "changeCount":section.change_count,
                    "firstFlattenedChangeIndex":section.first_flattened_change_index,
                    "lastFlattenedChangeIndex":section.last_flattened_change_index
                })).collect::<Vec<_>>(),
                "rows":projection.rows.iter().map(activity_json).collect::<Vec<_>>(),
                "selected":projection.selected.map(|selected| json!({
                    "selectedKey":selected.selected_key,
                    "presentInCurrentDiff":selected.present_in_current_diff,
                    "flattenedChangeIndex":selected.flattened_change_index,
                    "compactText":selected.compact_text,
                    "accessibleText":selected.accessible_text
                })),
                "routes":projection.routes.iter().map(|route| json!({
                    "slot":route.slot,
                    "connectionChanged":route.connection_changed,
                    "muteStateChanged":route.mute_state_changed,
                    "depthChanged":route.depth_changed,
                    "polarityChanged":route.polarity_changed,
                    "compactText":route.compact_text,
                    "accessibleText":route.accessible_text
                })).collect::<Vec<_>>(),
                "provenance":projection.provenance.map(|row| json!({
                    "kind":row.kind.label(),
                    "displayName":row.display_name,
                    "factoryAssociation":row.factory_association.label(),
                    "factoryProvenance":row.factory_provenance,
                    "compactText":row.compact_text
                }))
            },
            "bounds":{
                "hardMaxRows":COMPARISON_PROJECTION_MAX_ROWS,
                "requestedMaxRows":3,
                "ordering":"visible section order, then explicit key order, independent of input diff order",
                "textLimitUnicodeScalars":rizz_forge_visual_model::COMPARISON_PROJECTION_MAX_TEXT_SCALARS
            },
            "negativeExamples":{
                "zeroMaxRows":build_comparison_projection(ComparisonProjectionInput{changes:&changes,section_orders:&orders,activities:&activities,routes:&routes,provenance:Some(&provenance),selected_key:None,max_rows:0}).unwrap_err(),
                "unmatchedActivity":({
                    let bad=[oscillator_control_activity("osc1.level",osc1_level,ExternalLevelModulation::Absent)?];
                    build_comparison_projection(ComparisonProjectionInput{changes:&changes,section_orders:&orders,activities:&bad,routes:&routes,provenance:Some(&provenance),selected_key:None,max_rows:2}).unwrap_err()
                })
            },
            "boundaries":[
                "projection consumes control-thread Draft/ParamBlock-compatible state; it does not mutate drafts or inspect live audio",
                "rows omitted by max_rows are counted but not rendered; callers can raise the cap up to the hard bound",
                "activity and provenance are presentation metadata, not audio or audition evidence",
                "no fixture bundle, Studio/Rune mutation or protected contract edit"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
