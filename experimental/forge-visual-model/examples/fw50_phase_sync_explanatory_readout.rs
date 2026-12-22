use rizz_core::{DeviceId, TrackId};
use rizz_forge_visual_model::warp_phase_explanation;
use rizz_vm::forge::control::ScalarControl;
use rizz_vm::forge::oscillator::oscillator_section_view;
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

const RUNE_OSECTION: &str = include_str!("../../rune/src/studio/forge/osection.rs");

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    }
}

fn row(mode: &str, amount: f64) -> Result<Value, String> {
    let draft = Draft::new(
        target(),
        json!({"version":1,"preset":"FW50","set":{"osc1.warp.mode":mode,"osc1.warp.amount":amount}}),
    )?;
    let control = ScalarControl::bind(&draft, "osc1.warp.amount").ok_or("missing warp amount")?;
    let actual_amount = control.plain().ok_or("warp amount is not scalar")?;
    let explanation = warp_phase_explanation(mode, actual_amount)?;
    let view = oscillator_section_view(&draft, 1, 700., 500.)?;
    Ok(json!({
        "wireMode":mode,
        "requestedAmount":amount,
        "actualAmount":actual_amount,
        "canonicalWarpAmountReadout":control.readout(),
        "canonicalPreviewAccessibilityHelp":view.preview.accessibility_help,
        "explanation":{
            "syncPhaseScale":explanation.sync_phase_scale,
            "amountZeroIdentity":explanation.amount_zero_identity,
            "antiAliasedVariant":explanation.anti_aliased_variant,
            "compactText":explanation.compact_text,
            "accessibleText":explanation.accessible_text,
            "staticPreviewVisualLabel":explanation.static_preview_disclosure.visual_label,
            "staticPreviewOmits":explanation.static_preview_disclosure.omits,
        },
        "doesNotInventAnimatedWave":true,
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
    let rows = [
        row("sync", 0.5)?,
        row("sync", 0.0)?,
        row("sync-aa", 0.25)?,
        row("none", 0.3)?,
        row("pulse-width", 0.4)?,
    ];
    let output = json!({
        "fixture":"fw50-phase-sync-explanatory-readout",
        "schema":1,
        "studioConsumerPin":"875754ee96447c7c7c05dc4c56e8f983c33d70ea",
        "source":"canonical warp mode/amount patch values and existing static-preview disclosure plus isolated reusable explanatory-copy helper",
        "helper":{
            "repositoryPath":"experimental/forge-visual-model/src/lib.rs",
            "function":"warp_phase_explanation(warp_mode, amount)",
            "semantics":"textual phase/sync explanation only; no waveform is synthesized, animated or claimed to represent time-varying oscillator output",
            "syncRule":"sync/sync-aa report exact phase-read multiplier 1 + 7 × amount; amount zero remains identity"
        },
        "runeCallSite":{
            "path":"experimental/rune/src/studio/forge/osection.rs",
            "function":"waveform_strip",
            "lineAtLocalRuneSource":line(RUNE_OSECTION,"fn waveform_strip("),
            "lineAtStudioPin875754":53,
            "readoutKeyPattern":"forge-osc{n}-waveform",
            "integrationPoint":"augment waveform accessibility/help with WarpPhaseExplanation.accessible_text while retaining the static table-cycle disclosure; no Rune edit made here"
        },
        "existingImplementationAssessment":"canonical oscillator preview accurately shows the interpolated table frame and direct position sweep, but its accessibility help does not explain that warp/sync phase scaling and seeded voice history are omitted",
        "rows":rows,
        "invalidExamples":{
            "unknownMode":warp_phase_explanation("hard-sync",0.5).unwrap_err(),
            "outOfRangeAmount":warp_phase_explanation("sync",1.1).unwrap_err()
        },
        "boundaries":[
            "sync is self-warp phase multiplication, not external hard-sync input",
            "sync-aa uses the same phase scale with anti-aliased seam handling; it is not a different musical ratio",
            "explanatory text does not synthesize or animate a waveform and does not claim the static morph frame is time-varying output",
            "random phase scatter, unison/detune and voice history remain explicitly omitted from the static preview",
            "no parsing, DSP, Studio or Rune mutation"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
