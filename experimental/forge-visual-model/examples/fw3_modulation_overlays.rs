use rizz_forge_visual_model::{
    FORGE_ROTARY_START_ANGLE, FORGE_ROTARY_SWEEP_ANGLE, LogicalPoint, rotary_modulation_overlay,
};
use rizz_vm::forge::modulation::SOURCES;
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

fn fnum(value: f32) -> String {
    format!("{value:?}")
}

fn dnum(value: f64) -> String {
    format!("{value:?}")
}

fn point(point: LogicalPoint) -> String {
    format!("{{\"x\":{},\"y\":{}}}", fnum(point.x), fnum(point.y))
}

fn points(points: &[LogicalPoint]) -> String {
    format!(
        "[{}]",
        points
            .iter()
            .map(|p| point(*p))
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn draft(patch: Value) -> Draft {
    Draft::new(
        Target {
            track: rizz_core::TrackId::new(),
            slot: rizz_core::DeviceId::new(),
            revision: 1,
        },
        patch,
    )
    .expect("draft")
}

fn routes_json(draft: &Draft, destination: &str) -> String {
    draft
        .routes_to(destination)
        .iter()
        .map(|route| {
            format!(
                "{{\"slot\":{},\"source\":\"{}\",\"via\":{},\"destination\":\"{}\",\"baseDepth\":{},\"depth\":{},\"depthOverridden\":{}}}",
                route.slot,
                route.source,
                route.via.map_or("null".into(), |via| format!("\"{via}\"")),
                route.destination,
                dnum(route.base_depth),
                dnum(route.depth),
                route.depth_overridden,
            )
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn scenario_json(name: &str, destination: &str, patch: Value, expected: (f64, f64, f64)) -> String {
    let d = draft(patch);
    let travel = d.modulation_travel(destination).expect("travel");
    assert!(
        (travel.low - expected.0).abs() < 1e-12,
        "{name} low {}",
        travel.low
    );
    assert!(
        (travel.base - expected.1).abs() < 1e-12,
        "{name} base {}",
        travel.base
    );
    assert!(
        (travel.high - expected.2).abs() < 1e-12,
        "{name} high {}",
        travel.high
    );
    let overlay = rotary_modulation_overlay(
        LogicalPoint { x: 64.0, y: 72.0 },
        24.0,
        travel.low,
        travel.base,
        travel.high,
    )
    .expect("overlay");
    format!(
        "{{\"name\":\"{}\",\"destination\":\"{}\",\"travel\":{{\"low\":{},\"base\":{},\"high\":{}}},\"routes\":[{}],\"overlay\":{{\"center\":{},\"radius\":{},\"lowAngle\":{},\"baseAngle\":{},\"highAngle\":{},\"rangeStartAngle\":{},\"rangeEndAngle\":{},\"pointCount\":{},\"basePoint\":{},\"rangePoints\":{}}}}}",
        name,
        destination,
        dnum(travel.low),
        dnum(travel.base),
        dnum(travel.high),
        routes_json(&d, destination),
        point(overlay.center),
        fnum(overlay.radius),
        fnum(overlay.low_angle),
        fnum(overlay.base_angle),
        fnum(overlay.high_angle),
        fnum(overlay.range_start_angle),
        fnum(overlay.range_end_angle),
        overlay.range_points.len(),
        point(overlay.base_point),
        points(&overlay.range_points),
    )
}

fn scenarios() -> String {
    [
        scenario_json(
            "unipolar-lfo-negative-depth-plus-constant",
            "filter1.cutoff",
            json!({
                "version":1,
                "set":{"filter1.cutoff":0.5,"lfo1.bipolar":false},
                "route":[
                    {"slot":2,"source":"constant","dest":"filter1.cutoff","depth":0.1},
                    {"slot":1,"source":"lfo1","dest":"filter1.cutoff","depth":-0.4}
                ]
            }),
            (0.2, 0.5, 0.6),
        ),
        scenario_json(
            "envelope-via-bend-multiplication",
            "filter1.cutoff",
            json!({
                "version":1,
                "set":{"filter1.cutoff":0.5},
                "route":[{"slot":1,"source":"env1","via":"bend","dest":"filter1.cutoff","depth":0.3}]
            }),
            (0.2, 0.5, 0.8),
        ),
        scenario_json(
            "depth-override-clamps-full-span",
            "filter1.cutoff",
            json!({
                "version":1,
                "set":{"filter1.cutoff":0.5,"matrix.1.depth":0.9},
                "route":[{"slot":1,"source":"lfo1","dest":"filter1.cutoff","depth":0.2}]
            }),
            (0.0, 0.5, 1.0),
        ),
        scenario_json(
            "two-positive-constants-sum-and-clamp-high",
            "osc1.pos",
            json!({
                "version":1,
                "set":{"osc1.pos":0.35},
                "route":[
                    {"slot":1,"source":"constant","dest":"osc1.pos","depth":0.4},
                    {"slot":2,"source":"constant","dest":"osc1.pos","depth":0.4}
                ]
            }),
            (1.0, 0.35, 1.0),
        ),
    ]
    .join(",")
}

fn main() {
    println!(
        "{{\"fixture\":\"fw3-modulation-overlays\",\"schema\":1,\"source\":\"canonical rizz-vm Draft::modulation_travel and route feedback; visual crate owns normalized rotary overlay geometry only\",\"rotaryLaw\":{{\"startAngleRadians\":{},\"sweepAngleRadians\":{},\"angle\":\"start+sweep*normalized\",\"coordinateSystem\":\"y-down logical points\",\"arcSegmentRadians\":0.08}},\"sourceOrder\":{:?},\"sourceRanges\":{{\"lfo\":\"bipolar true [-1,1], bipolar false [0,1]\",\"env\":\"[0,1]\",\"macro\":\"[0,1]\",\"velocity/wheel/pressure\":\"[0,1]\",\"key/random/bend\":\"[-1,1]\",\"constant\":\"[1,1]\"}},\"depthOverrideExample\":\"matrix.N.depth normalized 0.9 maps to physical 0.8 because matrix depth is linear -1..1\",\"centerAndRadius\":{{\"x\":64.0,\"y\":72.0,\"radius\":24.0}},\"scenarios\":[{}],\"unavailable\":[{{\"case\":\"discrete destination filter1.mode\",\"result\":null}},{{\"case\":\"continuous destination without routes\",\"result\":null}},{{\"case\":\"non-finite,out-of-range or unordered overlay input\",\"result\":null}}]}}",
        fnum(FORGE_ROTARY_START_ANGLE),
        fnum(FORGE_ROTARY_SWEEP_ANGLE),
        SOURCES,
        scenarios(),
    );
}
