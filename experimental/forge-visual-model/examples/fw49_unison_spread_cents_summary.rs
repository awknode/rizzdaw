use rizz_core::{DeviceId, TrackId};
use rizz_dsp::forge::params::V1;
use rizz_forge_visual_model::unison_spread_summary;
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

fn norm(key: &str, physical: f64) -> Result<f64, String> {
    V1::get(key)
        .and_then(|d| d.normalize(physical))
        .ok_or_else(|| format!("cannot normalize {key} {physical}"))
}

fn patch(unison: u64, detune: f64, curve: f64, spread: f64, blend: f64) -> Result<Value, String> {
    Ok(json!({
        "version":1,
        "preset":"FW49",
        "set":{
            "osc1.unison":unison,
            "osc1.detune":norm("osc1.detune",detune)?,
            "osc1.curve":norm("osc1.curve",curve)?,
            "osc1.spread":spread,
            "osc1.blend":blend
        }
    }))
}

fn row(name: &str, patch: Value) -> Result<Value, String> {
    let draft = Draft::new(target(), patch)?;
    let view = oscillator_section_view(&draft, 1, 700., 500.)?;
    let detunes: Vec<f64> = view
        .stack
        .lanes
        .iter()
        .map(|lane| f64::from(lane.detune_cents))
        .collect();
    let pans: Vec<f64> = view
        .stack
        .lanes
        .iter()
        .map(|lane| f64::from(lane.pan))
        .collect();
    let summary = unison_spread_summary(&detunes, &pans)?;
    Ok(json!({
        "name":name,
        "patch":draft.patch(),
        "canonicalTuningText":view.tuning_text,
        "canonicalLaneCountText":view.stack.lane_count_text,
        "canonicalAxisText":view.stack.axis_text,
        "canonicalAccessibilityHelp":view.stack.accessibility_help,
        "laneDetunesCents":detunes,
        "lanePans":pans,
        "summary":{
            "laneCount":summary.lane_count,
            "minDetuneCents":summary.min_detune_cents,
            "maxDetuneCents":summary.max_detune_cents,
            "detuneSpanCents":summary.detune_span_cents,
            "minPan":summary.min_pan,
            "maxPan":summary.max_pan,
            "symmetricDetune":summary.symmetric_detune,
            "allCenteredPitch":summary.all_centered_pitch,
            "allCenteredStereo":summary.all_centered_stereo,
            "compactText":summary.compact_text,
            "accessibleText":summary.accessible_text,
        }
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
        row("seven-wide-curved", patch(7, 25., 2., 1., 0.7)?)?,
        row("five-zero-detune-full-stereo", patch(5, 0., 1., 1., 0.5)?)?,
        row("single-default", patch(1, 10., 1., 0.5, 0.5)?)?,
    ];
    let output = json!({
        "fixture":"fw49-unison-spread-cents-summary",
        "schema":1,
        "studioConsumerPin":"875754ee96447c7c7c05dc4c56e8f983c33d70ea",
        "source":"canonical rizz-vm oscillator stack lane values plus isolated reusable summary helper; detune/curve/spread laws are not duplicated",
        "helper":{
            "repositoryPath":"experimental/forge-visual-model/src/lib.rs",
            "function":"unison_spread_summary(lane_detunes_cents, lane_pans)",
            "semantics":"summarizes canonical per-lane static base-patch tuning/stereo values in cents and stereo percent; not live modulation or oscillator DSP",
            "textPrecision":"cents text rounds to0.01 ct and stereo text to whole percent; exact numeric inputs remain in struct fields"
        },
        "runeCallSite":{
            "path":"experimental/rune/src/studio/forge/osection.rs",
            "function":"stack_display",
            "lineAtLocalRuneSource":line(RUNE_OSECTION,"fn stack_display("),
            "lineAtStudioPin875754":152,
            "readoutKeyPattern":"forge-osc{n}-stack",
            "integrationPoint":"augment the existing stack accessibility help/caption with UnisonSpreadSummary.compact_text or accessible_text; no Rune edit made here"
        },
        "existingImplementationAssessment":"canonical oscillator stack already exposes per-lane signed cents, pan text, axis explanation and accessibility help; the new helper only adds a concise aggregate spread/range summary for hosts",
        "rows":rows,
        "boundaries":[
            "input lane values are canonical static base-patch values before time-varying modulation",
            "detune is signed per-lane tuning in cents; spread remains stereo panning and is not relabeled as pitch width",
            "the helper does not calculate detune curve, blend, gain, phase scatter or audible output",
            "single-lane and zero-detune cases must remain explicit rather than disappearing as empty modulation/spread state"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
