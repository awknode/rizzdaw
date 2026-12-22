use rizz_core::{DeviceId, TrackId};
use rizz_dsp::forge::params::DESCRIPTORS;
use rizz_forge_visual_model::{
    ChangedControlNavigation, ComparisonSectionOrder, PatchComparisonChangedParameter,
    group_changed_parameters_by_section, navigate_changed_control,
};
use rizz_vm::forge::compare::DraftCompare;
use rizz_vm::forge::control::ControlSection;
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

fn target() -> Target {
    Target {
        track: TrackId::from_u128(53),
        slot: DeviceId::from_u128(530),
        revision: 1,
    }
}

fn factory(name: &str) -> Result<Preset, String> {
    Preset::from_factory(
        rizz_dsp::forge::presets::find(name).ok_or_else(|| format!("missing factory {name}"))?,
    )
}

const MATRIX_DEPTH_KEYS: &[&str] = &[
    "matrix.1.depth",
    "matrix.2.depth",
    "matrix.3.depth",
    "matrix.4.depth",
    "matrix.5.depth",
    "matrix.6.depth",
    "matrix.7.depth",
    "matrix.8.depth",
    "matrix.9.depth",
    "matrix.10.depth",
    "matrix.11.depth",
    "matrix.12.depth",
    "matrix.13.depth",
    "matrix.14.depth",
    "matrix.15.depth",
    "matrix.16.depth",
];

fn nav_json(nav: &ChangedControlNavigation) -> serde_json::Value {
    json!({
        "fromKey": nav.from_key,
        "key": nav.key,
        "flattenedChangeIndex": nav.flattened_change_index,
        "changeCount": nav.change_count,
        "wrapped": nav.wrapped,
        "sectionId": nav.section_id,
        "sectionVisualTitle": nav.section_visual_title
    })
}

fn main() -> Result<(), String> {
    let gold = factory("Gold Finch")?;
    let wobble = factory("Wobble 1/8T")?;
    let mut draft = Draft::new(target(), gold.patch.clone())?;
    draft.select(&wobble)?;
    let mut compare = DraftCompare::new();
    compare.begin(&draft)?;
    let view = compare.view(&draft)?;
    let changes = view
        .changes
        .iter()
        .map(|row| PatchComparisonChangedParameter {
            key: row.key.to_owned(),
            before: row.loaded.clone(),
            after: row.draft.clone(),
        })
        .collect::<Vec<_>>();

    let section_keys = ControlSection::ALL
        .iter()
        .map(|section| {
            DESCRIPTORS
                .iter()
                .filter(|descriptor| {
                    rizz_vm::forge::control::control_section(descriptor.key) == Some(*section)
                })
                .map(|descriptor| descriptor.key)
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let mut section_orders = ControlSection::ALL
        .iter()
        .zip(&section_keys)
        .map(|(section, keys)| ComparisonSectionOrder {
            section_id: match section {
                ControlSection::Voice => "voice",
                ControlSection::Oscillator1 => "oscillator1",
                ControlSection::Oscillator2 => "oscillator2",
                ControlSection::Filter1 => "filter1",
                ControlSection::Filter2 => "filter2",
                ControlSection::Envelope1 => "envelope1",
                ControlSection::Envelope2 => "envelope2",
                ControlSection::Envelope3 => "envelope3",
                ControlSection::Lfo1 => "lfo1",
                ControlSection::Lfo2 => "lfo2",
                ControlSection::Lfo3 => "lfo3",
                ControlSection::Lfo4 => "lfo4",
                ControlSection::Steps1 => "steps1",
                ControlSection::Steps2 => "steps2",
                ControlSection::Steps3 => "steps3",
                ControlSection::Steps4 => "steps4",
                ControlSection::Macros => "macros",
            },
            visual_title: section.title(),
            accessibility_caption: section.accessibility_caption(),
            ordered_keys: keys.as_slice(),
        })
        .collect::<Vec<_>>();
    section_orders.push(ComparisonSectionOrder {
        section_id: "matrix",
        visual_title: "Matrix",
        accessibility_caption: "Modulation matrix",
        ordered_keys: MATRIX_DEPTH_KEYS,
    });

    let grouping = group_changed_parameters_by_section(&section_orders, &changes)?;
    let first = navigate_changed_control(&grouping, None, 1)?.unwrap();
    let second = navigate_changed_control(&grouping, Some(&first.key), 1)?.unwrap();
    let wrapped_previous = navigate_changed_control(&grouping, Some(&first.key), -1)?.unwrap();
    let missing_next = navigate_changed_control(&grouping, Some("osc2.pos"), 1)?.unwrap();

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw53-54-changed-control-sections",
            "schema":1,
            "studioConsumerPin":"9b31016a7ff912852fe770da1f05fde25b2a50dd",
            "runeCallSite":{
                "path":"experimental/rune/src/studio/forge/editor.rs",
                "function":"compare_surface",
                "lineAtLocalRuneSource":line("../rune/src/studio/forge/editor.rs","fn compare_surface("),
                "lineAtStudioPin9b31016":544,
                "readoutKeyPattern":"forge-compare-row-{key}",
                "integrationPoint":"project grouped/navigation state inside the existing compare surface; no second browser and no Rune edit made here"
            },
            "canonicalSource":{
                "sectionMembership":"rizz_vm::forge::control::control_section plus ControlSection titles/captions",
                "descriptorIdentity":"rizz_dsp::forge::params::DESCRIPTORS keys",
                "differenceCalculation":"rizz_vm::forge::compare::DraftCompareView",
                "orderingBoundary":"this example uses canonical registry order inside each visible section and appends the visible Matrix depth slots in slot order; it does not duplicate Rune layout"
            },
            "comparison":{
                "canonicalStatus":view.status_text,
                "changeCount":grouping.change_count,
                "sections":grouping.sections.iter().map(|section| json!({
                    "sectionId":section.section_id,
                    "visualTitle":section.visual_title,
                    "accessibilityCaption":section.accessibility_caption,
                    "changes":section.changes.iter().map(|change| json!({
                        "key":change.key,
                        "before":change.before,
                        "after":change.after,
                        "sectionChangeIndex":change.section_change_index,
                        "flattenedChangeIndex":change.flattened_change_index
                    })).collect::<Vec<_>>()
                })).collect::<Vec<_>>(),
                "flattenedKeys":grouping.flattened_keys
            },
            "navigation":{
                "firstFromNoSelection":nav_json(&first),
                "nextAfterFirst":nav_json(&second),
                "previousFromFirstWraps":nav_json(&wrapped_previous),
                "missingSelectionNext":nav_json(&missing_next)
            },
            "boundaries":[
                "control/UI-thread projection only; no patch parsing duplication, browser UI, Rune mutation or fixture bundle",
                "unknown changed descriptor keys are errors rather than silently dropped",
                "matrix depth keys are grouped under the visible Matrix page because canonical ControlSection intentionally excludes matrix controls"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
