use rizz_core::{DeviceId, TrackId};
use rizz_forge_visual_model::compare_factory_patch_to_draft;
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

fn main() -> Result<(), String> {
    let target = Target {
        track: TrackId::from_u128(64),
        slot: DeviceId::from_u128(640),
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

    let full = compare_factory_patch_to_draft("Gold Finch", &draft, 64)
        .map_err(|error| error.to_string())?;
    let capped = compare_factory_patch_to_draft("Gold Finch", &draft, 2)
        .map_err(|error| error.to_string())?;
    let wrong_reference = compare_factory_patch_to_draft("Wobble 1/8T", &draft, 8)
        .expect_err("different factory reference must reject without touching draft");

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw63-64-factory-draft-comparison",
            "schema":1,
            "studioConsumerPin":"debfe99ba9591aed14dbd84bd218b80e4f99baa6",
            "runeCallSite":{
                "path":"experimental/rune/src/studio/forge/editor.rs",
                "function":"compare_surface",
                "lineAtLocalRuneSource":line("../rune/src/studio/forge/editor.rs","fn compare_surface("),
                "lineAtStudioPinDebfe99":544,
                "readoutKeyPattern":"forge-compare-row-{key}",
                "integrationPoint":"Studio calls compare_factory_patch_to_draft and renders bounded rows in the existing compare surface; no Rune edit made here"
            },
            "callableAdapter":{
                "crate":"rizz-forge-visual-model",
                "function":"compare_factory_patch_to_draft(factory_name, draft, max_rows)",
                "dependencyEdits":"crate-local existing rizz-dsp/rizz-vm path dependencies moved from dev-only to normal dependencies; no workspace-root dependency edit",
                "descriptorUse":"iterates rizz_dsp::forge::params::DESCRIPTORS and canonical ScalarControl readouts; no duplicated descriptors"
            },
            "realInputs":{
                "factory":"Gold Finch",
                "draftEdits":["filter1.cutoff 8000 Hz","osc1.pos 0.72","osc2.pos 0.75","route 1 destination osc1.pos"]
            },
            "comparison":{
                "factoryName":full.factory_name,
                "totalChangeCount":full.total_change_count,
                "emittedRowCount":full.emitted_row_count,
                "omittedRowCount":full.omitted_row_count,
                "scalarChangeCount":full.scalar_change_count,
                "routeChangeCount":full.route_change_count,
                "ratePatternChangeCount":full.rate_pattern_change_count,
                "presetIdentityChanged":full.preset_identity_changed,
                "draftModified":full.draft_modified,
                "boundedOutput":full.bounded_output,
                "compactStatus":full.compact_status,
                "accessibleStatus":full.accessible_status,
                "rows":full.rows.iter().map(|row| json!({
                    "kind":row.kind.label(),
                    "key":row.key,
                    "originalValue":row.original_value,
                    "draftValue":row.draft_value,
                    "stableOrder":row.stable_order,
                    "compactText":row.compact_text,
                    "accessibleText":row.accessible_text
                })).collect::<Vec<_>>()
            },
            "boundedCapExample":{
                "requestedMaxRows":2,
                "totalChangeCount":capped.total_change_count,
                "emittedRowCount":capped.emitted_row_count,
                "omittedRowCount":capped.omitted_row_count,
                "emittedKeys":capped.rows.iter().map(|row| row.key.clone()).collect::<Vec<_>>(),
                "compactStatus":capped.compact_status
            },
            "negativeExamples":{
                "wrongFactoryReference":wrong_reference.to_string(),
                "missingFactory":compare_factory_patch_to_draft("Missing Factory",&draft,8).expect_err("missing factory must reject").to_string(),
                "zeroCap":compare_factory_patch_to_draft("Gold Finch",&draft,0).expect_err("zero cap must reject").to_string()
            },
            "boundaries":[
                "comparison is control/UI-thread reference inspection only; it does not apply, cancel or audition the draft",
                "factory reference must match the draft's loaded original exactly; mismatch is typed and leaves the live draft untouched",
                "route values are compact exact topology summaries; scalar values are canonical descriptor readouts",
                "no fixture bundle, Studio/Rune mutation or DSP change"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
