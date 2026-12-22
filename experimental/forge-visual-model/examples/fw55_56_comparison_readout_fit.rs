use rizz_core::{DeviceId, TrackId};
use rizz_forge_visual_model::{
    ComparisonReadoutUnit, continuous_comparison_readout, enumerated_comparison_readout,
};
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
        track: TrackId::from_u128(55),
        slot: DeviceId::from_u128(550),
        revision: 1,
    }
}

fn factory(name: &str) -> Result<Preset, String> {
    Preset::from_factory(
        rizz_dsp::forge::presets::find(name).ok_or_else(|| format!("missing factory {name}"))?,
    )
}

fn main() -> Result<(), String> {
    let gold = factory("Gold Finch")?;
    let wobble = factory("Wobble 1/8T")?;
    let before = Draft::new(target(), gold.patch.clone())?;
    let mut after = Draft::new(target(), gold.patch.clone())?;
    after.select(&wobble)?;

    let cutoff_before = before
        .plain("filter1.cutoff")
        .ok_or("missing cutoff before")?;
    let cutoff_after = after
        .plain("filter1.cutoff")
        .ok_or("missing cutoff after")?;
    let cutoff = continuous_comparison_readout(
        "filter1.cutoff",
        cutoff_before,
        cutoff_after,
        ComparisonReadoutUnit::FrequencyHz,
    )?;

    let mut time_after = Draft::new(target(), gold.patch.clone())?;
    time_after.set_plain("env1.decay", 0.5)?;
    let decay_before = before.plain("env1.decay").ok_or("missing decay before")?;
    let decay_after = time_after
        .plain("env1.decay")
        .ok_or("missing decay after")?;
    let decay = continuous_comparison_readout(
        "env1.decay",
        decay_before,
        decay_after,
        ComparisonReadoutUnit::TimeSeconds,
    )?;

    let table = enumerated_comparison_readout(
        "osc1.table",
        before
            .value("osc1.table")
            .and_then(|v| v.as_str().map(str::to_owned))
            .as_deref()
            .ok_or("missing table before")?,
        after
            .value("osc1.table")
            .and_then(|v| v.as_str().map(str::to_owned))
            .as_deref()
            .ok_or("missing table after")?,
    )?;

    let mut tiny_before_patch = gold.patch.clone();
    tiny_before_patch["set"]["osc1.pos"] = json!(0.5);
    let tiny_before = Draft::new(target(), tiny_before_patch)?;
    let mut tiny_after = Draft::new(target(), tiny_before.patch().clone())?;
    tiny_after.set("osc1.pos", json!(0.500001))?;
    let tiny = continuous_comparison_readout(
        "osc1.pos",
        tiny_before.plain("osc1.pos").ok_or("missing tiny before")?,
        tiny_after.plain("osc1.pos").ok_or("missing tiny after")?,
        ComparisonReadoutUnit::Custom(""),
    )?;

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw55-56-comparison-readout-fit",
            "schema":1,
            "studioConsumerPin":"9b31016a7ff912852fe770da1f05fde25b2a50dd",
            "runeCallSite":{
                "path":"experimental/rune/src/studio/forge/editor.rs",
                "function":"compare_surface",
                "lineAtLocalRuneSource":line("../rune/src/studio/forge/editor.rs","fn compare_surface("),
                "lineAtStudioPin9b31016":544,
                "readoutKeyPattern":"forge-compare-row-{key}",
                "integrationPoint":"replace row-local before/after text assembly inside the existing compare surface; no Rune edit made here"
            },
            "rows":[
                {
                    "key":"filter1.cutoff",
                    "kind":"frequency",
                    "canonicalBefore":"3.098 kHz",
                    "canonicalAfter":"799.89 Hz",
                    "physicalBeforeHz":cutoff_before,
                    "physicalAfterHz":cutoff_after,
                    "compactText":cutoff.compact_text,
                    "accessibleText":cutoff.accessible_text,
                    "sharedUnit":cutoff.shared_unit,
                    "exactBeforeText":cutoff.exact_before_text,
                    "exactAfterText":cutoff.exact_after_text,
                    "exactDeltaText":cutoff.exact_delta_text,
                    "compactWithinBudget":cutoff.compact_within_budget
                },
                {
                    "key":"env1.decay",
                    "kind":"time",
                    "physicalBeforeSeconds":decay_before,
                    "physicalAfterSeconds":decay_after,
                    "compactText":decay.compact_text,
                    "accessibleText":decay.accessible_text,
                    "sharedUnit":decay.shared_unit,
                    "exactDeltaText":decay.exact_delta_text,
                    "compactWithinBudget":decay.compact_within_budget
                },
                {
                    "key":"osc1.pos",
                    "kind":"tiny-unitless-delta",
                    "physicalBefore":tiny_before.plain("osc1.pos"),
                    "physicalAfter":tiny_after.plain("osc1.pos"),
                    "compactText":tiny.compact_text,
                    "accessibleText":tiny.accessible_text,
                    "decimalsUsed":tiny.decimals_used,
                    "tinyDeltaPreserved":tiny.tiny_delta_preserved,
                    "exactDeltaText":tiny.exact_delta_text,
                    "compactWithinBudget":tiny.compact_within_budget
                },
                {
                    "key":"osc1.table",
                    "kind":"enumerated",
                    "compactText":table.compact_text,
                    "accessibleText":table.accessible_text,
                    "exactBeforeText":table.exact_before_text,
                    "exactAfterText":table.exact_after_text,
                    "compactWithinBudget":table.compact_within_budget
                }
            ],
            "negativeExamples":{
                "nonfiniteContinuous":continuous_comparison_readout("osc1.pos",f64::NAN,1.0,ComparisonReadoutUnit::Custom("")).unwrap_err(),
                "emptyEnumerated":enumerated_comparison_readout("osc1.table","","Basic").unwrap_err()
            },
            "boundaries":[
                "control/UI-thread text projection only; no rounding of stored patch data, no draft mutation beyond local example construction, no Rune edit",
                "shared units are exact unit scaling within one physical family, never a claim that enumerated choices are numeric",
                "compact rows expose budget status; accessible text carries exact scaled values and exact base-unit delta"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
