use rizz_dsp::forge::params::V1;
use rizz_forge_visual_model::{CompactPhysicalText, compact_time_format};
use rizz_vm::forge::control::default_position;
use serde_json::{Value, json};

const RUNE_CONTROLS: &str = include_str!("../../rune/src/studio/forge/controls.rs");

fn line(source: &str, needle: &str) -> Option<usize> {
    source
        .lines()
        .position(|line| line.contains(needle))
        .map(|i| i + 1)
}
fn format_json(value: CompactPhysicalText) -> Value {
    json!({
        "compactText":value.compact_text,
        "accessibleText":value.accessible_text,
        "compactUnit":value.compact_unit,
        "accessibleUnit":value.accessible_unit,
        "fallbackUsed":value.fallback_used,
        "budget":{
            "maxUnicodeScalars":value.budget.max_unicode_scalars,
            "precisionPolicy":value.budget.precision_policy,
        },
    })
}
fn descriptor_row(key: &str, normalized: f64, label: &str) -> Result<Value, String> {
    let d = V1::get(key).ok_or_else(|| format!("missing descriptor {key}"))?;
    let seconds = d
        .denormalize(normalized)
        .ok_or_else(|| format!("descriptor {key} is not continuous time"))?;
    Ok(json!({
        "label":label,
        "descriptorKey":key,
        "normalizedWire":normalized,
        "physicalSeconds":seconds,
        "format":format_json(compact_time_format(seconds)?),
    }))
}

fn main() -> Result<(), String> {
    let mut descriptor_rows = Vec::new();
    for key in ["env1.attack", "env1.decay", "env1.release"] {
        let d = V1::get(key).ok_or_else(|| format!("missing descriptor {key}"))?;
        for (label, x) in [
            ("minimum", 0.0),
            ("default", default_position(d)),
            ("maximum", 1.0),
        ] {
            descriptor_rows.push(descriptor_row(key, x, label)?);
        }
    }
    let direct_rows = [
        0.0, 0.01025, 0.99994, 1.2345, 9.999, 10.0, 120.0, 150.0, 0.0001,
    ]
    .into_iter()
    .map(|seconds| {
        Ok(json!({
            "physicalSeconds":seconds,
            "format":format_json(compact_time_format(seconds)?),
        }))
    })
    .collect::<Result<Vec<_>, String>>()?;
    let invalid = [f64::NAN, f64::INFINITY, -0.001]
        .into_iter()
        .map(|x| json!({"input":format!("{x:?}"),"error":compact_time_format(x).err()}))
        .collect::<Vec<_>>();
    let output = json!({
        "fixture":"fw43-compact-physical-time",
        "schema":1,
        "studioConsumerPin":"875754ee96447c7c7c05dc4c56e8f983c33d70ea",
        "deliverableKind":"small host-consumable helper plus descriptor-driven examples",
        "helperApi":"rizz_forge_visual_model::compact_time_format(seconds) -> CompactPhysicalText",
        "precisionBudget":"0..1 s rounds to 0.1 ms; 1..10 s to 0.01 s; 10..=120 s to 0.1 s; compact text at most8 Unicode scalars",
        "unitPreservingFallback":"finite positive values outside0.0005..=120 s stay exact in seconds with unit s; negative/nonfinite input is an error",
        "exactAccessibleValues":"accessible_text is the shortest-round-trip f64 rendering in the same compact unit when conversion applies",
        "descriptorRows":descriptor_rows,
        "directRows":direct_rows,
        "invalidRows":invalid,
        "runeCallSite":{
            "path":"experimental/rune/src/studio/forge/controls.rs",
            "function":"tile",
            "lineAtLocalRuneSource":line(RUNE_CONTROLS,"let label = readout(d, &value);"),
            "lineAtStudioPin875754":430,
            "readoutKeyPattern":"forge-readout-{key}",
            "integrationPoint":"replace/augment the label construction for descriptors whose unit is s, then put CompactPhysicalText.accessible_text in the lane accessibility value; no Rune edit made here"
        },
        "existingImplementationAssessment":"canonical readout already emits compact physical time text, but it does not expose a precision-budget contract, separate exact accessible text or unit-preserving out-of-domain fallback; this helper adds those semantics without changing canonical parsing or DSP",
        "boundaries":["control/UI-thread formatting reference only; allocates strings and is not audio-thread code","no Studio/Rune runtime rendering measurement","no Studio, Rune, DSP or production consumer file was modified"]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
