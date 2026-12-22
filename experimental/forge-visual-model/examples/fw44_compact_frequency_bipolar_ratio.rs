use rizz_dsp::forge::params::V1;
use rizz_forge_visual_model::{
    BipolarRatioText, CompactPhysicalText, bipolar_ratio_format, compact_frequency_format,
};
use rizz_vm::forge::control::default_position;
use serde_json::{Value, json};

const RUNE_CONTROLS: &str = include_str!("../../rune/src/studio/forge/controls.rs");
const RUNE_MATRIX: &str = include_str!("../../rune/src/studio/forge/matrix.rs");

fn line(source: &str, needle: &str) -> Option<usize> {
    source
        .lines()
        .position(|line| line.contains(needle))
        .map(|i| i + 1)
}
fn physical_json(value: CompactPhysicalText) -> Value {
    json!({
        "compactText":value.compact_text,
        "accessibleText":value.accessible_text,
        "compactUnit":value.compact_unit,
        "accessibleUnit":value.accessible_unit,
        "fallbackUsed":value.fallback_used,
        "budget":{"maxUnicodeScalars":value.budget.max_unicode_scalars,"precisionPolicy":value.budget.precision_policy},
    })
}
fn ratio_json(value: BipolarRatioText) -> Value {
    json!({
        "compactText":value.compact_text,
        "accessibleText":value.accessible_text,
        "ratioText":value.ratio_text,
        "percentText":value.percent_text,
        "polarity":format!("{:?}",value.polarity),
        "fallbackUsed":value.fallback_used,
        "budget":{"maxUnicodeScalars":value.budget.max_unicode_scalars,"precisionPolicy":value.budget.precision_policy},
    })
}
fn frequency_descriptor_row(key: &str, normalized: f64, label: &str) -> Result<Value, String> {
    let d = V1::get(key).ok_or_else(|| format!("missing descriptor {key}"))?;
    let hz = d
        .denormalize(normalized)
        .ok_or_else(|| format!("descriptor {key} is not continuous frequency"))?;
    Ok(json!({
        "label":label,
        "descriptorKey":key,
        "normalizedWire":normalized,
        "physicalHz":hz,
        "format":physical_json(compact_frequency_format(hz)?),
    }))
}

fn main() -> Result<(), String> {
    let mut frequency_rows = Vec::new();
    for key in ["filter1.cutoff", "lfo1.rate"] {
        let d = V1::get(key).ok_or_else(|| format!("missing descriptor {key}"))?;
        for (label, x) in [
            ("minimum", 0.0),
            ("default", default_position(d)),
            ("maximum", 1.0),
        ] {
            frequency_rows.push(frequency_descriptor_row(key, x, label)?);
        }
    }
    let frequency_direct = [
        0.0, 0.01, 20.0, 112.47, 999.99, 1000.0, 8800.0, 20000.0, 21000.0,
    ]
    .into_iter()
    .map(|hz| Ok(json!({"physicalHz":hz,"format":physical_json(compact_frequency_format(hz)?)})))
    .collect::<Result<Vec<_>, String>>()?;
    let ratio_rows = [-1.0, -0.325, 0.0, 0.32, 1.0, 1.25]
        .into_iter()
        .map(|ratio| Ok(json!({"ratio":ratio,"format":ratio_json(bipolar_ratio_format(ratio)?)})))
        .collect::<Result<Vec<_>, String>>()?;
    let ratio_descriptor = V1::get("matrix.1.depth").ok_or("missing matrix.1.depth")?;
    let output = json!({
        "fixture":"fw44-compact-frequency-bipolar-ratio",
        "schema":1,
        "studioConsumerPin":"875754ee96447c7c7c05dc4c56e8f983c33d70ea",
        "deliverableKind":"small host-consumable helpers plus descriptor-driven examples",
        "helperApis":[
            "rizz_forge_visual_model::compact_frequency_format(hz) -> CompactPhysicalText",
            "rizz_forge_visual_model::bipolar_ratio_format(value) -> BipolarRatioText"
        ],
        "frequencyBudget":"0.01 Hz resolution below1 kHz;0.001 kHz below10 kHz;0.01 kHz at/above10 kHz; compact text at most9 Unicode scalars",
        "ratioBudget":"signed percent to0.1% and signed ratio to0.001 within ±1; compact text at most7 Unicode scalars",
        "unitPreservingFallback":"out-of-domain finite frequency remains exact in Hz; out-of-range finite ratio remains signed ratio/percent and is marked fallback rather than clamped",
        "exactAccessibleValues":"frequency accessible_text is the shortest-round-trip f64 rendering in the compact unit; ratio accessible_text carries shortest-round-trip ratio and percent forms",
        "frequencyDescriptorRows":frequency_rows,
        "frequencyDirectRows":frequency_direct,
        "ratioDescriptor":{"key":ratio_descriptor.key,"unit":ratio_descriptor.unit,"min":ratio_descriptor.min,"max":ratio_descriptor.max},
        "ratioRows":ratio_rows,
        "runeCallSites":{
            "frequency":{
                "path":"experimental/rune/src/studio/forge/controls.rs",
                "function":"tile",
                "lineAtLocalRuneSource":line(RUNE_CONTROLS,"let label = readout(d, &value);"),
                "lineAtStudioPin875754":430,
                "readoutKeyPattern":"forge-readout-{key}",
                "integrationPoint":"use compact_frequency_format for descriptors whose unit is Hz and publish accessible_text as the lane accessibility value; no Rune edit made here"
            },
            "bipolarRatio":{
                "path":"experimental/rune/src/studio/forge/matrix.rs",
                "function":"DepthLane::view",
                "lineAtLocalRuneSource":line(RUNE_MATRIX,"let readout = format!(\"{:+.1}%\", value * 100.);"),
                "lineAtStudioPin875754":242,
                "readoutKeyPattern":"forge-matrix-{slot}-depth",
                "integrationPoint":"replace the inline percent construction with bipolar_ratio_format and use accessible_text for a11y_value; no Rune edit made here"
            }
        },
        "existingImplementationAssessment":"canonical readout already compactly formats frequency, and Rune matrix depth already displays signed percent, but neither exposes a shared explicit precision budget plus exact accessible value and unit-preserving fallback; these helpers add those semantics without changing canonical parsing or DSP",
        "boundaries":["control/UI-thread formatting reference only; allocates strings and is not audio-thread code","no Studio/Rune runtime rendering measurement","no Studio, Rune, DSP or production consumer file was modified"]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
