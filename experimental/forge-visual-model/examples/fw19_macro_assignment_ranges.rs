use rizz_core::{DeviceId, TrackId};
use rizz_dsp::forge::params::V1;
use rizz_vm::forge::control;
use rizz_vm::forge::macro_strip::macro_strip_view;
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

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
        "preset":"FW19",
        "set":{
            "filter1.cutoff":0.5,
            "osc1.pos":0.75,
            "macro1":0.625,
            "macro2":0.25
        },
        "route":[
            {"slot":1,"source":"macro1","dest":"filter1.cutoff","depth":0.4},
            {"slot":2,"source":"macro2","dest":"filter1.cutoff","depth":-0.45},
            {"slot":3,"source":"macro1","dest":"osc1.pos","depth":-0.2}
        ]
    })
}

fn draft() -> Result<Draft, String> {
    Draft::new(target(), opening_patch())
}

fn interval_intersection(a: (f64, f64), b: (f64, f64)) -> Value {
    let low = a.0.max(b.0);
    let high = a.1.min(b.1);
    if low < high {
        json!({"kind":"interval","low":low,"high":high,"width":high-low})
    } else if low == high {
        json!({"kind":"point","low":low,"high":high,"width":0.0})
    } else {
        json!({"kind":"none","low":null,"high":null,"width":0.0})
    }
}

fn destination_base(draft: &Draft, destination: &str) -> Result<f64, String> {
    let descriptor = V1::get(destination).ok_or_else(|| format!("missing {destination}"))?;
    control::position(
        descriptor,
        &draft.value(destination).ok_or("missing value")?,
    )
    .ok_or_else(|| format!("invalid {destination}"))
}

fn direct_route_model(draft: &Draft, macro_key: &str, destination: &str) -> Result<Value, String> {
    let base = destination_base(draft, destination)?;
    let routes = draft
        .routes_from(macro_key)
        .into_iter()
        .filter(|route| route.destination == destination)
        .map(|route| {
            let raw_end = base + route.depth;
            let end = raw_end.clamp(0., 1.);
            let low = base.min(end);
            let high = base.max(end);
            json!({
                "slot":route.slot,
                "macro":macro_key,
                "destination":destination,
                "baseNormalized":base,
                "baseDepth":route.base_depth,
                "effectiveDepth":route.depth,
                "depthOverridden":route.depth_overridden,
                "rawEndNormalized":raw_end,
                "endNormalized":end,
                "orderedLow":low,
                "orderedHigh":high,
                "width":high-low,
                "reversed":end<base,
                "endpointClamped":raw_end<0.0||raw_end>1.0,
                "zeroWidth":high==low,
            })
        })
        .collect::<Vec<_>>();
    Ok(json!(routes))
}

fn strip_route(draft: &Draft, macro_key: &str, destination: &str) -> Result<Value, String> {
    let height = rizz_vm::forge::macro_strip::macro_strip_required_height(300.)?;
    let view = macro_strip_view(draft, 300., height)?;
    let item = view
        .items
        .iter()
        .find(|item| item.key == macro_key)
        .ok_or("missing macro item")?;
    let route = item
        .routes
        .iter()
        .find(|route| route.destination == destination)
        .ok_or("missing strip route")?;
    Ok(json!({
        "macroValueNormalized":item.normalized,
        "stateText":item.state_text,
        "slot":route.slot,
        "baseDepth":route.base_depth,
        "depth":route.depth,
        "depthOverridden":route.depth_overridden,
        "startNormalized":route.start_normalized,
        "endMinNormalized":route.end_min_normalized,
        "endMaxNormalized":route.end_max_normalized,
        "reversed":route.reversed,
        "viaScaled":route.via_scaled,
        "summary":route.summary,
        "compactSummary":route.compact_summary,
    }))
}

fn snapshot(draft: &Draft) -> Result<Value, String> {
    let cutoff_macro1 = direct_route_model(draft, "macro1", "filter1.cutoff")?;
    let cutoff_macro2 = direct_route_model(draft, "macro2", "filter1.cutoff")?;
    let pos_macro1 = direct_route_model(draft, "macro1", "osc1.pos")?;
    let m1 = cutoff_macro1[0].clone();
    let m2 = cutoff_macro2[0].clone();
    let intersection = interval_intersection(
        (
            m1["orderedLow"].as_f64().unwrap(),
            m1["orderedHigh"].as_f64().unwrap(),
        ),
        (
            m2["orderedLow"].as_f64().unwrap(),
            m2["orderedHigh"].as_f64().unwrap(),
        ),
    );
    let travel = draft
        .modulation_travel("filter1.cutoff")
        .ok_or("missing cutoff travel")?;
    Ok(json!({
        "patch":draft.patch(),
        "filter1CutoffBaseNormalized":destination_base(draft,"filter1.cutoff")?,
        "osc1PosBaseNormalized":destination_base(draft,"osc1.pos")?,
        "macro1Normalized":draft.value("macro1").and_then(|v|v.as_f64()),
        "macro2Normalized":draft.value("macro2").and_then(|v|v.as_f64()),
        "cutoffMacro1Routes":cutoff_macro1,
        "cutoffMacro2Routes":cutoff_macro2,
        "osc1PosMacro1Routes":pos_macro1,
        "sameDestinationIntersection":intersection,
        "aggregateCutoffTravel":{"low":travel.low,"base":travel.base,"high":travel.high},
        "canonicalMacroStrip":{
            "macro1Cutoff":strip_route(draft,"macro1","filter1.cutoff")?,
            "macro2Cutoff":strip_route(draft,"macro2","filter1.cutoff")?,
            "macro1Osc1Pos":strip_route(draft,"macro1","osc1.pos")?,
        }
    }))
}

fn main() -> Result<(), String> {
    let live = draft()?;
    let opening = snapshot(&live)?;

    let mut edited = draft()?;
    let before_revision = edited.edit_revision();
    edited.set("filter1.cutoff", json!(0.8))?;
    edited.set("matrix.2.depth", json!(0.75))?;
    let after_depth_revision = edited.edit_revision();
    let edited_snapshot = snapshot(&edited)?;
    let request = edited.request().ok_or("missing edit request")?;

    let mut macro_only = draft()?;
    macro_only.set("macro1", json!(0.2))?;
    macro_only.set("macro2", json!(0.9))?;
    let macro_only_snapshot = snapshot(&macro_only)?;

    let mut zero_depth = draft()?;
    zero_depth.set("matrix.1.depth", json!(0.5))?;
    let zero_depth_snapshot = snapshot(&zero_depth)?;

    let output = json!({
        "fixture":"fw19-macro-assignment-ranges",
        "schema":1,
        "source":"canonical rizz-vm Draft, route feedback, modulation travel and macro-strip oracle; intersection math is dev-only presentation analysis",
        "semantics":"per-macro ranges are isolated hypothetical full macro-sweep endpoint intervals in destination-normalized coordinates. Intersection is interval overlap only, not proof of simultaneous audible reachability; aggregate modulation travel is the conservative summed multi-source hull before destination clamp. Draft edits are local until a host publishes the canonical request.",
        "openingLivePatch":opening,
        "editedDraft":{
            "beforeRevision":before_revision,
            "afterRevision":after_depth_revision,
            "revisionChanged":after_depth_revision!=before_revision,
            "snapshot":edited_snapshot,
            "requestReplace":request.replace,
            "requestLastTouched":request.last_touched,
            "requestBodySet":request.body["set"],
            "requestBodyRoute":request.body["route"],
            "requestBodyOmitsOpeningPresetName":request.body.get("preset").is_none(),
        },
        "macroValueOnlyDraft":{
            "snapshot":macro_only_snapshot,
            "endpointIntervalsUnchangedFromOpening":macro_only_snapshot["cutoffMacro1Routes"]==opening["cutoffMacro1Routes"]&&macro_only_snapshot["cutoffMacro2Routes"]==opening["cutoffMacro2Routes"]&&macro_only_snapshot["osc1PosMacro1Routes"]==opening["osc1PosMacro1Routes"],
        },
        "zeroDepthDraft":{
            "snapshot":zero_depth_snapshot,
        },
        "measuredComparisons":{
            "draftCutoffBaseMoved":edited_snapshot["filter1CutoffBaseNormalized"]!=opening["filter1CutoffBaseNormalized"],
            "draftMacro2DepthReversedToPositive":edited_snapshot["cutoffMacro2Routes"][0]["effectiveDepth"]!=opening["cutoffMacro2Routes"][0]["effectiveDepth"],
            "openingMacro2Reversed":opening["cutoffMacro2Routes"][0]["reversed"],
            "editedMacro2Reversed":edited_snapshot["cutoffMacro2Routes"][0]["reversed"],
            "openingIntersectionIsPointAtBase":opening["sameDestinationIntersection"]["kind"]=="point"&&opening["sameDestinationIntersection"]["low"]==opening["filter1CutoffBaseNormalized"],
            "editedIntersectionIsWide":edited_snapshot["sameDestinationIntersection"]["kind"]=="interval",
            "zeroDepthRouteIsZeroWidth":zero_depth_snapshot["cutoffMacro1Routes"][0]["zeroWidth"],
            "macroValuesDoNotDefineSweepEndpoints":macro_only_snapshot["macro1Normalized"]!=opening["macro1Normalized"]&&macro_only_snapshot["macro2Normalized"]!=opening["macro2Normalized"],
        },
        "boundaries":[
            "macro1..macro8 knob values are matrix source states; the hypothetical assignment sweep spans the full source domain0..1 regardless of current knob value",
            "negative effective depth reverses endpoint order in destination-normalized presentation; matrix.N.depth normalized0.5 is exactly zero depth",
            "matrix.N.depth overrides are draft patch state until a host accepts and publishes the generated request; the live/opening patch does not change by editing the draft object",
            "same-destination interval intersection is only overlap of isolated per-macro endpoint intervals, not joint modulation truth",
            "aggregate modulation travel remains the conservative sum of independent source ranges and can be wider than either overlap or union endpoints imply",
            "routes using a macro as via are not flattened here because their endpoints depend on live primary-source signals"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
