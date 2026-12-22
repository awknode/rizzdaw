use rizz_dsp::forge::params::DESCRIPTORS;
use rizz_vm::forge::control::{readout, wire};
use serde_json::{Value, json};

const STUDIO_SCALAR: &str = include_str!("../../../crates/rizz-ui/src/views/forge/scalar.rs");
const STUDIO_MOD: &str = include_str!("../../../crates/rizz-ui/src/views/forge/mod.rs");
const STUDIO_TESTS: &str = include_str!("../../../crates/rizz-ui/src/views/forge/tests.rs");
const RUNE_CONTROLS: &str = include_str!("../../rune/src/studio/forge/controls.rs");
const RUNE_EDITOR_TESTS: &str = include_str!("../../rune/src/studio/forge/editor.rs");

fn line(source: &str, needle: &str) -> Option<usize> {
    source
        .lines()
        .position(|line| line.contains(needle))
        .map(|i| i + 1)
}
fn metric(text: &str) -> Value {
    json!({
        "text":text,
        "unicodeScalars":text.chars().count(),
        "utf8Bytes":text.len(),
        "utf16Units":text.encode_utf16().count(),
        "nonAscii":!text.is_ascii(),
    })
}
fn readout_metrics() -> (Vec<Value>, Value) {
    let mut rows = Vec::new();
    let mut max_chars = 0usize;
    let mut max_bytes = 0usize;
    let mut non_ascii = 0usize;
    for d in &DESCRIPTORS {
        let endpoints = [
            ("min", wire(d, 0.)),
            ("default", json!(d.default)),
            ("max", wire(d, 1.)),
        ]
        .into_iter()
        .map(|(name, wire_value)| {
            let text = readout(d, &wire_value);
            max_chars = max_chars.max(text.chars().count());
            max_bytes = max_bytes.max(text.len());
            non_ascii += usize::from(!text.is_ascii());
            json!({"endpoint":name,"readout":metric(&text)})
        })
        .collect::<Vec<_>>();
        let longest = endpoints
            .iter()
            .map(|row| row["readout"]["unicodeScalars"].as_u64().unwrap_or(0))
            .max()
            .unwrap_or(0);
        rows.push(json!({
            "key":d.key,
            "unit":d.unit,
            "longestUnicodeScalars":longest,
            "endpoints":endpoints,
        }));
    }
    rows.sort_by(|a, b| {
        b["longestUnicodeScalars"]
            .as_u64()
            .cmp(&a["longestUnicodeScalars"].as_u64())
            .then_with(|| a["key"].as_str().cmp(&b["key"].as_str()))
    });
    (
        rows.iter().take(24).cloned().collect(),
        json!({
            "descriptorCount":DESCRIPTORS.len(),
            "maxUnicodeScalars":max_chars,
            "maxUtf8Bytes":max_bytes,
            "endpointReadoutsWithNonAscii":non_ascii,
        }),
    )
}

fn main() -> Result<(), String> {
    let (longest_rows, readout_summary) = readout_metrics();
    let studio_static = json!({
        "compactThresholdLogicalPoints":280.0,
        "compactRailFormula":"(available - 96.).clamp(64., 160.)",
        "expandedRailFormula":"(available - 180.).clamp(160., 420.)",
        "physicalUnitReadoutPath":STUDIO_SCALAR.contains("control::readout(descriptor, &wire)"),
        "captionOmittedWhenCompact":STUDIO_SCALAR.contains("let caption = (!compact).then(|| ui.label(caption));"),
        "accesskitNumericStepPresent":STUDIO_SCALAR.contains("builder.set_numeric_value_step(control.normalized_step())"),
        "narrowWidthTest":STUDIO_TESTS.contains("fn shared_scalar_slider_compacts_within_narrow_width"),
        "narrowWidthTestLogicalWidth":240.0,
        "narrowWidthAssertion":"control width <= 240 logical points",
        "narrowEditorAssertion":"Cutoff · filter1.cutoff rect right <= 440 logical points",
        "highDpiTestScales":[1.0,2.0],
        "highDpiTestCoversReadoutFit":false,
        "highDpiTestActuallyCovers":"preset search/selection and canonical keyboard step at 760×1100 logical points",
        "narrowPresetChromeUsesLogicalWidths":STUDIO_MOD.contains("desired_width(if narrow { 112. } else { 192. })")&&STUDIO_MOD.contains(".width(if narrow { 166. } else { 270. })"),
    });
    let rune_static = json!({
        "canonicalReadoutPath":RUNE_CONTROLS.contains("let label = readout(d, &value);"),
        "exactEntryReplacesReadout":RUNE_CONTROLS.contains("glitch against the small knob readout it replaces"),
        "narrowInspectorRuntimeTest":RUNE_EDITOR_TESTS.contains("fn forge_pedal_keeps_controls_inside_narrow_and_short_inspectors"),
        "narrowInspectorScales":[1.5,1.25,1.0,1.5],
        "narrowInspectorLogicalSizes":[["911","512"],["1093","614"],["900","360"],["911","114"]],
        "narrowInspectorAssertion":"chrome controls inside pedal within0.5 logical point, minimum20×20, no overlap",
        "narrowInspectorCoversDeepScalarReadoutTextFit":false,
        "dockEditorKeyboardScale":1.5,
    });
    let output = json!({
        "fixture":"fw41-high-dpi-narrow-readout-fit",
        "schema":1,
        "studioConsumerPin":"6e060c47522d7256beadd22bcf2902cd1a1f2d08",
        "source":"canonical descriptor/readout execution plus direct compile-time inclusion of Studio and Rune source/tests; neither Studio nor Rune UI was recompiled in this lane",
        "sourceLineReferences":{
            "studioScalar":line(STUDIO_SCALAR,"pub fn scalar_slider"),
            "studioMod":line(STUDIO_MOD,"fn instrument_page"),
            "studioNarrowTest":line(STUDIO_TESTS,"fn shared_scalar_slider_compacts_within_narrow_width"),
            "studioHighDpiTest":line(STUDIO_TESTS,"fn preset_search_and_keyboard_step_work_at_high_dpi"),
            "runeReadout":line(RUNE_CONTROLS,"let label = readout(d, &value);"),
            "runeNarrowTest":line(RUNE_EDITOR_TESTS,"fn forge_pedal_keeps_controls_inside_narrow_and_short_inspectors"),
        },
        "canonicalPhysicalReadoutInventory":{
            "summary":readout_summary,
            "longest24Rows":longest_rows,
            "meaning":"exact canonical text lengths at min/default/max endpoints; these are text inputs to rendering, not font-pixel measurements"
        },
        "studioComparison":studio_static,
        "runeComparison":rune_static,
        "explicitUnmeasuredStatus":{
            "status":"UNMEASURED",
            "missingMeasurement":"no current evidence measures rendered font glyph width, clipping, ellipsis or physical-pixel bounds of deep scalar readouts in a narrow pane at high-DPI scale",
            "whyNotClaimed":"existing tests measure logical-point widget rectangles or exercise high-DPI interaction; they do not assert that canonical physical-unit readout text physically fits inside the value widget",
            "physicalPixelRelationship":"egui/Rune logical-point geometry scales by pixels_per_point; a passing logical rectangle does not prove glyph fit or clipping",
            "noProvenProductDefect":"this row produces no failing input and does not classify the gap as product drift"
        },
        "minimalMeasurementInputsForConsumers":[
            {"host":"Studio egui","surface":"shared scalar_slider","key":"filter1.cutoff","value":"maximum endpoint","paneLogicalWidth":240.0,"pixelsPerPoint":[1.0,1.5,2.0],"requiredAssertion":"rendered DragValue text is present, not clipped/overlapping, and its physical-pixel bounds remain inside the value widget"},
            {"host":"Studio egui","surface":"deep instrument page","key":"osc1.pos","value":"default and maximum endpoint","paneLogicalWidth":240.0,"pixelsPerPoint":[1.0,2.0],"requiredAssertion":"physical-unit readout and caption layout remain inside editor bounds"},
            {"host":"Rune","surface":"cohesive rotary tile","key":"filter1.cutoff","value":"maximum endpoint","paneLogicalWidth":364.0,"pixelsPerPoint":[1.0,1.5,2.0],"requiredAssertion":"forge-readout-filter1.cutoff text bounds remain inside forge-tile-filter1.cutoff without clipping"}
        ],
        "integrationReadyAssertion":"direct consumer applicability is a measurement requirement plus exact canonical endpoint strings; no reusable renderer or production UI mutation is supplied by the isolated lane",
        "boundaries":[
            "explicitly unmeasured for rendered font/accessibility-tree physical text bounds",
            "existing Studio/Rune test evidence was inspected as source only and not rerun",
            "canonical endpoint strings are exact, but character count is not a pixel width",
            "no Studio, Rune, DSP or production consumer file was modified"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
