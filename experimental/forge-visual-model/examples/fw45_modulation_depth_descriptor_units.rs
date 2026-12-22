use rizz_core::{DeviceId, TrackId};
use rizz_dsp::forge::params::{Taper, V1};
use rizz_forge_visual_model::{
    ControlTaper, modulation_depth_endpoints, modulation_route_depth_state,
};
use rizz_vm::forge::control;
use rizz_vm::forge::modulation::RouteFeedback;
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

const RUNE_MATRIX: &str = include_str!("../../rune/src/studio/forge/matrix.rs");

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
        "preset":"FW45",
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
            Err("discrete destination is outside continuous modulation depth".into())
        }
    }
}

fn base_normalized(draft: &Draft, destination: &str) -> Result<f64, String> {
    let descriptor = V1::get(destination).ok_or_else(|| format!("missing {destination}"))?;
    control::position(
        descriptor,
        &draft
            .value(destination)
            .ok_or_else(|| format!("missing {destination} value"))?,
    )
    .ok_or_else(|| format!("invalid {destination} value"))
}

fn endpoint_json(endpoint: rizz_forge_visual_model::ModulationDepthEndpoint) -> Value {
    json!({
        "rawNormalized":endpoint.raw_normalized,
        "normalized":endpoint.normalized,
        "physical":endpoint.physical,
        "deltaPhysical":endpoint.delta_physical,
        "endpointClamped":endpoint.endpoint_clamped,
    })
}

fn route_row(draft: &Draft, route: &RouteFeedback<'_>) -> Result<Value, String> {
    let descriptor = V1::get(route.destination)
        .ok_or_else(|| format!("missing destination {}", route.destination))?;
    let base = base_normalized(draft, route.destination)?;
    let endpoints = modulation_depth_endpoints(
        presentation_taper(descriptor.taper)?,
        f64::from(descriptor.min),
        f64::from(descriptor.max),
        base,
        route.depth,
    )?;
    let state = modulation_route_depth_state(true, Some(route.depth))?;
    Ok(json!({
        "slot":route.slot,
        "source":route.source,
        "via":route.via,
        "destination":route.destination,
        "destinationUnit":descriptor.unit,
        "destinationTaper":format!("{:?}",descriptor.taper),
        "baseDepth":route.base_depth,
        "effectiveDepth":route.depth,
        "depthOverridden":route.depth_overridden,
        "routeState":format!("{:?}",state),
        "zeroDepthIsNotDisabled":state==rizz_forge_visual_model::ModulationRouteDepthState::ZeroDepthRoute,
        "baseNormalized":endpoints.base_normalized,
        "basePhysical":endpoints.base_physical,
        "positiveFullDepthCoefficientEndpoint":endpoint_json(endpoints.positive_depth_endpoint),
        "negativeFullDepthCoefficientEndpoint":endpoint_json(endpoints.negative_depth_endpoint),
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
    let cutoff_routes = draft.routes_to("filter1.cutoff");
    let osc_routes = draft.routes_to("osc1.pos");
    let mut rows = Vec::new();
    for route in cutoff_routes.iter().chain(osc_routes.iter()) {
        rows.push(route_row(&draft, route)?);
    }
    let absent = modulation_route_depth_state(false, None)?;
    let output = json!({
        "fixture":"fw45-modulation-depth-descriptor-units",
        "schema":1,
        "studioConsumerPin":"875754ee96447c7c7c05dc4c56e8f983c33d70ea",
        "source":"canonical rizz-vm Draft route feedback and descriptor normalization plus isolated reusable endpoint conversion helper",
        "helper":{
            "repositoryPath":"experimental/forge-visual-model/src/lib.rs",
            "functions":[
                "modulation_depth_endpoints(taper, minimum, maximum, base_normalized, depth_normalized)",
                "modulation_route_depth_state(route_present, depth_normalized)"
            ],
            "semantics":"static signed coefficient endpoints in destination physical units; never live modulation playback or audio-thread data",
            "linearRule":"physical deltas are base-independent for linear destinations",
            "logRule":"log destinations expose separate upward/downward physical deltas because one normalized depth step is multiplicative"
        },
        "runeCallSite":{
            "path":"experimental/rune/src/studio/forge/matrix.rs",
            "function":"Row::depth",
            "lineAtLocalRuneSource":line(RUNE_MATRIX,"let readout = format!(\"{:+.1}%\", value * 100.);"),
            "lineAtStudioPin875754":242,
            "readoutKeyPattern":"forge-matrix-{slot}-depth",
            "integrationPoint":"augment the signed percent depth accessibility/help copy with destination-unit endpoint values for the row destination; no Rune edit made here"
        },
        "existingImplementationAssessment":"canonical macro-strip route views already expose normalized isolated endpoints and signed normalized depth, but not destination-unit endpoint conversion; matrix depth readout is signed percent only",
        "patch":draft.patch(),
        "rows":rows,
        "absentRouteState":format!("{:?}",absent),
        "zeroAndDisabledDistinct":rows.iter().any(|row|row["zeroDepthIsNotDisabled"]==true)&&format!("{:?}",absent)=="DisabledNoRoute",
        "boundaries":[
            "positive/negative endpoints are full signed coefficient directions around the current base; source and via ranges determine which parts are statically reachable",
            "values are static patch-derived ranges, not live LFO/envelope/macro playback or host automation output",
            "endpoint physical conversion uses the destination taper once after normalized clamping, matching canonical matrix destination resolution",
            "matrix.N.depth normalized0.5 is exactly zero depth; FW45 uses effective depth after any canonical override",
            "discrete destinations intentionally return an error because matrix modulation is continuous"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
