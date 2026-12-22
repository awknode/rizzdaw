use rizz_core::{DeviceId, TrackId};
use rizz_dsp::forge::params::{Taper, V1};
use rizz_forge_visual_model::{ControlTaper, clamped_modulation_span};
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

const RUNE_CONTROLS: &str = include_str!("../../rune/src/studio/forge/controls.rs");

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    }
}

fn opening_patch() -> Value {
    json!({
        "version":1,
        "preset":"FW46",
        "set":{
            "filter1.cutoff":0.8,
            "osc1.pos":0.5,
            "matrix.2.depth":0.4
        },
        "route":[
            {"slot":1,"source":"lfo1","dest":"filter1.cutoff","depth":0.25},
            {"slot":2,"source":"env1","via":"wheel","dest":"filter1.cutoff","depth":0.3},
            {"slot":3,"source":"constant","dest":"osc1.pos","depth":0.0}
        ]
    })
}

fn presentation_taper(taper: Taper) -> Result<ControlTaper, String> {
    match taper {
        Taper::Linear => Ok(ControlTaper::Linear),
        Taper::Log => Ok(ControlTaper::Log),
        Taper::Integer | Taper::Choice(_) => {
            Err("discrete destination is outside continuous modulation span".into())
        }
    }
}

fn span_row(draft: &Draft, destination: &str) -> Result<Value, String> {
    let descriptor = V1::get(destination).ok_or_else(|| format!("missing {destination}"))?;
    let Some(travel) = draft.modulation_travel(destination) else {
        return Ok(json!({
            "destination":destination,
            "state":"disabled-no-routes",
            "canonicalTravelPresent":false,
            "zeroWidth":false,
            "staticNotLive":true,
        }));
    };
    let span = clamped_modulation_span(
        presentation_taper(descriptor.taper)?,
        f64::from(descriptor.min),
        f64::from(descriptor.max),
        travel.low,
        travel.base,
        travel.high,
    )?;
    Ok(json!({
        "destination":destination,
        "state":"routed",
        "canonicalTravelPresent":true,
        "destinationUnit":descriptor.unit,
        "destinationTaper":format!("{:?}",descriptor.taper),
        "canonicalNormalizedTravel":{"low":travel.low,"base":travel.base,"high":travel.high},
        "physicalSpan":{
            "low":span.low_physical,
            "base":span.base_physical,
            "high":span.high_physical,
            "width":span.physical_width,
            "downward":span.downward_physical_span,
            "upward":span.upward_physical_span,
        },
        "normalizedWidth":span.normalized_width,
        "atNormalizedMinimum":span.at_normalized_minimum,
        "atNormalizedMaximum":span.at_normalized_maximum,
        "zeroWidth":span.zero_width,
        "zeroWidthRouteIsNotDisabled":span.zero_width,
        "staticNotLive":true,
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
    let draft = Draft::new(target(), opening_patch())?;
    let filter1 = span_row(&draft, "filter1.cutoff")?;
    let osc1 = span_row(&draft, "osc1.pos")?;
    let filter2 = span_row(&draft, "filter2.cutoff")?;
    let output = json!({
        "fixture":"fw46-clamped-modulation-span-units",
        "schema":1,
        "studioConsumerPin":"875754ee96447c7c7c05dc4c56e8f983c33d70ea",
        "source":"canonical rizz-vm Draft::modulation_travel plus isolated reusable descriptor-unit conversion helper",
        "helper":{
            "repositoryPath":"experimental/forge-visual-model/src/lib.rs",
            "function":"clamped_modulation_span(taper, minimum, maximum, low_normalized, base_normalized, high_normalized)",
            "semantics":"converts the already clamped conservative static source-range hull into destination physical units; not live modulation playback"
        },
        "runeCallSite":{
            "path":"experimental/rune/src/studio/forge/controls.rs",
            "function":"knob",
            "lineAtLocalRuneSource":line(RUNE_CONTROLS,"format!(\" Modulated by {modulated}.\")"),
            "lineAtStudioPin875754":224,
            "readoutKeyPattern":"forge-deep-{key}",
            "integrationPoint":"augment the existing 'Modulated by …' accessibility/help copy with clamped destination-unit span; no Rune edit made here"
        },
        "existingImplementationAssessment":"Rune marks modulated controls and names sources, but does not disclose clamped destination-unit span; canonical Draft::modulation_travel already owns the static normalized hull",
        "patch":draft.patch(),
        "filter1Cutoff":filter1,
        "osc1PosZeroDepthRoute":osc1,
        "filter2CutoffNoRoutes":filter2,
        "boundaries":[
            "the span is a conservative static hull across full source ranges, not live modulation playback, host automation output or audio-thread values",
            "via multiplication and bipolar/unipolar source range semantics are inherited from canonical Draft::modulation_travel rather than reimplemented here",
            "physical endpoints are converted after normalized clamping; log destinations therefore have asymmetric downward/upward physical spans",
            "a zero-width routed span remains routed and must not render as disabled; no routes is the disabled/no-route state",
            "discrete destinations intentionally return an error because canonical modulation travel applies only to continuous linear/log destinations"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
