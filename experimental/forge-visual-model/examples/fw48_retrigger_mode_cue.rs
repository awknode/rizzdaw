use rizz_core::{DeviceId, TrackId};
use rizz_vm::forge::envelope::{envelope_adsr_required_height, envelope_adsr_view};
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

const RUNE_ADSR: &str = include_str!("../../rune/src/studio/forge/adsr.rs");

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    }
}

fn draft_with_mode(mode: &str) -> Result<Draft, String> {
    Draft::new(
        target(),
        json!({"version":1,"preset":"FW48","set":{"env1.retrigger":mode}}),
    )
}

fn mode_row(mode: &str) -> Result<Value, String> {
    let draft = draft_with_mode(mode)?;
    let height = envelope_adsr_required_height(false);
    let view = envelope_adsr_view(&draft, 1, 600., height)?;
    Ok(json!({
        "wireMode":mode,
        "choiceValue":view.retrigger.value,
        "previewMode":view.preview.retrigger_mode,
        "retriggerText":view.retrigger_text,
        "accessibilityStatus":view.accessibility_status,
        "choiceAccessibilityValue":view.retrigger.accessibility_value,
        "modeDrivenByActualPatchWire":view.retrigger.value==mode&&view.preview.retrigger_mode==mode,
    }))
}

fn line(source: &str, needle: &str) -> usize {
    source
        .lines()
        .enumerate()
        .find_map(|(i, line)| line.contains(needle).then_some(i + 1))
        .unwrap_or(0)
}

fn main() -> Result<(), String> {
    let rows = ["restart", "legato", "reset-to-zero"]
        .into_iter()
        .map(mode_row)
        .collect::<Result<Vec<_>, _>>()?;
    let output = json!({
        "fixture":"fw48-retrigger-mode-cue",
        "schema":1,
        "studioConsumerPin":"875754ee96447c7c7c05dc4c56e8f983c33d70ea",
        "source":"documented existing canonical implementation: rizz-vm envelope_adsr_view derives mode and explanation from actual env1.retrigger patch wire; no new helper added",
        "existingImplementation":{
            "canonicalPath":"crates/rizz-vm/src/forge/envelope.rs",
            "canonicalFunctions":["retrigger_mode_name","retrigger_behavior","envelope_adsr_view"],
            "reasonNoNewHelper":"the requested mode-specific cue already exists in canonical retrigger_text/accessibility_status; FW48 documents it rather than duplicating copy"
        },
        "runeCallSite":{
            "path":"experimental/rune/src/studio/forge/adsr.rs",
            "function":"view",
            "lineAtLocalRuneSource":line(RUNE_ADSR,"text(view.retrigger_text.clone())"),
            "linesAtStudioPin875754":[388,393,396],
            "readoutKeyPattern":"forge-adsr{n}-retrigger",
            "integrationPoint":"existing Rune already displays or exposes view.retrigger_text; preserve exact canonical copy and truncation help rather than inventing a parallel cue"
        },
        "rows":rows,
        "expectedCopy":{
            "restart":"new gates attack again from the current level without a click",
            "legato":"new gates continue attack progress from the current level",
            "reset-to-zero":"new gates snap to zero before attacking"
        },
        "boundaries":[
            "the mode strings are canonical patch/DSP choices, not aliases or localized display names",
            "the explanation is control/UI accessibility copy derived from the actual patch mode; it is not an audio-render trace",
            "restart and legato both preserve current level but differ in attack progress law; the canonical copy intentionally names that difference",
            "Studio/Rune layout truncation is host-owned; the exact canonical text must remain available to accessibility/truncation help"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
