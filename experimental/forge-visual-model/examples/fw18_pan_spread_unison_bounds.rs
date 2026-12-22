use rizz_core::{DeviceId, TrackId};
use rizz_vm::forge::oscillator::{
    osc1_section_view, osc2_section_view, oscillator_section_frame,
    oscillator_section_required_height,
};
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    }
}

fn tuning_patch(n: usize, unison: f64, detune: f64, curve: f64, spread: f64, blend: f64) -> Value {
    let curve_wire = (curve / 0.25).ln() / 16.0f64.ln();
    json!({
        format!("osc{n}.unison"):unison as u64,
        format!("osc{n}.detune"):detune / 100.0,
        format!("osc{n}.curve"):curve_wire,
        format!("osc{n}.spread"):spread,
        format!("osc{n}.blend"):blend,
    })
}

fn patch_with(osc1: Value, osc2: Value) -> Value {
    let mut set = serde_json::Map::new();
    for source in [osc1, osc2] {
        if let Value::Object(entries) = source {
            set.extend(entries);
        }
    }
    json!({"version":1,"preset":"FW18","set":Value::Object(set)})
}

fn draft(patch: Value) -> Result<Draft, String> {
    Draft::new(target(), patch)
}

fn lane_summary(view: &rizz_vm::forge::oscillator::OscillatorSectionView) -> Value {
    let plot = view.stack.plot_bounds;
    let lanes = view
        .stack
        .lanes
        .iter()
        .map(|lane| {
            let left_margin = lane.center.x - lane.radius - plot.x;
            let right_margin = plot.right() - (lane.center.x + lane.radius);
            let top_margin = lane.center.y - lane.radius - plot.y;
            let bottom_margin = plot.bottom() - (lane.center.y + lane.radius);
            json!({
                "index":lane.index,
                "offset":lane.offset,
                "detuneCents":lane.detune_cents,
                "pan":lane.pan,
                "centre":lane.centre,
                "gain":lane.gain,
                "centerX":lane.center.x,
                "centerY":lane.center.y,
                "radius":lane.radius,
                "tuningText":lane.tuning_text,
                "panText":lane.pan_text,
                "plotMargins":{"left":left_margin,"right":right_margin,"top":top_margin,"bottom":bottom_margin},
                "circleInsidePlot":left_margin>=0.0&&right_margin>=0.0&&top_margin>=0.0&&bottom_margin>=0.0,
            })
        })
        .collect::<Vec<_>>();
    let min_x = lanes
        .iter()
        .map(|lane| lane["centerX"].as_f64().unwrap())
        .fold(f64::INFINITY, f64::min);
    let max_x = lanes
        .iter()
        .map(|lane| lane["centerX"].as_f64().unwrap())
        .fold(f64::NEG_INFINITY, f64::max);
    let min_y = lanes
        .iter()
        .map(|lane| lane["centerY"].as_f64().unwrap())
        .fold(f64::INFINITY, f64::min);
    let max_y = lanes
        .iter()
        .map(|lane| lane["centerY"].as_f64().unwrap())
        .fold(f64::NEG_INFINITY, f64::max);
    json!({
        "operator":view.number,
        "frame":{"width":view.frame.width,"height":view.frame.height,"requiredHeight":view.frame.required_height,"compact":view.frame.compact},
        "plotBounds":{"x":plot.x,"y":plot.y,"width":plot.width,"height":plot.height,"right":plot.right(),"bottom":plot.bottom()},
        "laneCount":lanes.len(),
        "laneCountText":view.stack.lane_count_text,
        "axisText":view.stack.axis_text,
        "centerXRange":[min_x,max_x],
        "centerYRange":[min_y,max_y],
        "allCirclesInsidePlot":lanes.iter().all(|lane| lane["circleInsidePlot"].as_bool().unwrap()),
        "lanes":lanes,
    })
}

#[derive(Clone, Copy)]
struct CaseInput {
    unison: f64,
    detune: f64,
    curve: f64,
    spread: f64,
    blend: f64,
}

fn measured_case(n: usize, width: f32, compact: bool, input: CaseInput) -> Result<Value, String> {
    let patch = patch_with(
        tuning_patch(
            1,
            input.unison,
            input.detune,
            input.curve,
            input.spread,
            input.blend,
        ),
        tuning_patch(
            2,
            input.unison,
            input.detune,
            input.curve,
            input.spread,
            input.blend,
        ),
    );
    let draft = draft(patch)?;
    let height = oscillator_section_required_height(compact);
    let view = if n == 1 {
        osc1_section_view(&draft, width, height)?
    } else {
        osc2_section_view(&draft, width, height)?
    };
    let mut out = lane_summary(&view);
    out["input"] = json!({"unison":input.unison,"detune":input.detune,"curve":input.curve,"spread":input.spread,"blend":input.blend});
    out["controlValues"] = view
        .tuning_controls
        .iter()
        .map(|control| {
            json!({"key":control.key,"physical":control.physical_value,"normalized":control.normalized,"readout":control.value_text})
        })
        .collect::<Vec<_>>()
        .into();
    Ok(out)
}

fn geometry_case(width: f32, height: f32) -> Value {
    match oscillator_section_frame(width, height) {
        Ok(frame) => json!({
            "width":width,"height":height,"accepted":true,"compact":frame.compact,
            "requiredHeight":frame.required_height,
            "stackBounds":{"x":frame.stack_bounds.x,"y":frame.stack_bounds.y,"width":frame.stack_bounds.width,"height":frame.stack_bounds.height},
            "plotBounds":{"x":frame.stack_plot_bounds.x,"y":frame.stack_plot_bounds.y,"width":frame.stack_plot_bounds.width,"height":frame.stack_plot_bounds.height},
        }),
        Err(error) => json!({"width":width,"height":height,"accepted":false,"error":error}),
    }
}

fn main() -> Result<(), String> {
    let compact_height = oscillator_section_required_height(true);
    let expanded_height = oscillator_section_required_height(false);
    let cases = [
        ("default-unison1", 1, 280.0, true, 1.0, 10.0, 1.0, 0.5, 0.5),
        (
            "unison2-endpoints",
            1,
            280.0,
            true,
            2.0,
            100.0,
            1.0,
            1.0,
            0.5,
        ),
        (
            "unison3-flat-center",
            1,
            280.0,
            true,
            3.0,
            0.0,
            1.0,
            0.0,
            0.5,
        ),
        ("unison4-full", 1, 280.0, true, 4.0, 100.0, 1.0, 1.0, 0.5),
        (
            "unison16-quarter-curve",
            1,
            280.0,
            true,
            16.0,
            100.0,
            0.25,
            1.0,
            0.5,
        ),
        (
            "unison16-fourth-curve",
            1,
            280.0,
            true,
            16.0,
            100.0,
            4.0,
            1.0,
            0.5,
        ),
        ("blend-zero", 1, 280.0, true, 5.0, 50.0, 1.0, 1.0, 0.0),
        ("blend-one", 1, 280.0, true, 5.0, 50.0, 1.0, 1.0, 1.0),
        (
            "expanded-unison4",
            1,
            560.0,
            false,
            4.0,
            100.0,
            1.0,
            1.0,
            0.5,
        ),
    ];
    let mut measured = Vec::new();
    for (name, n, width, compact, unison, detune, curve, spread, blend) in cases {
        let input = CaseInput {
            unison,
            detune,
            curve,
            spread,
            blend,
        };
        let mut row = measured_case(n, width, compact, input)?;
        row["name"] = name.into();
        measured.push(row);
    }

    let independent_patch = patch_with(
        tuning_patch(1, 4.0, 100.0, 1.0, 1.0, 0.5),
        tuning_patch(2, 3.0, 50.0, 0.25, 0.75, 0.25),
    );
    let independent = draft(independent_patch)?;
    let osc1 = osc1_section_view(&independent, 280.0, compact_height)?;
    let osc2 = osc2_section_view(&independent, 280.0, compact_height)?;
    let operator_rows = json!({
        "osc1":lane_summary(&osc1),
        "osc2":lane_summary(&osc2),
        "distinctLaneCounts":[osc1.stack.lanes.len(),osc2.stack.lanes.len()],
        "independentStatePreserved":osc1.stack.lanes.len()==4&&osc2.stack.lanes.len()==3,
    });
    let same_patch = patch_with(
        tuning_patch(1, 4.0, 100.0, 1.0, 1.0, 0.5),
        tuning_patch(2, 4.0, 100.0, 1.0, 1.0, 0.5),
    );
    let same = draft(same_patch)?;
    let same1 = osc1_section_view(&same, 280.0, compact_height)?;
    let same2 = osc2_section_view(&same, 280.0, compact_height)?;
    let lanes_equal = same1
        .stack
        .lanes
        .iter()
        .zip(&same2.stack.lanes)
        .all(|(a, b)| {
            a.offset == b.offset
                && a.detune_cents == b.detune_cents
                && a.pan == b.pan
                && a.centre == b.centre
                && a.gain == b.gain
                && a.center == b.center
                && a.radius == b.radius
                && a.tuning_text == b.tuning_text
                && a.pan_text == b.pan_text
        });
    let geometry = [
        geometry_case(279.0, compact_height),
        geometry_case(280.0, compact_height),
        geometry_case(280.0, compact_height - 1.0),
        geometry_case(519.0, oscillator_section_required_height(true)),
        geometry_case(520.0, expanded_height),
        geometry_case(800.0, expanded_height),
    ];
    let output = json!({
        "fixture":"fw18-pan-spread-unison-bounds",
        "schema":1,
        "source":"canonical rizz-vm oscillator section presentation oracle; no DSP implementation and no UI join",
        "descriptorDomains":{
            "unison":{"unit":"","minimum":1.0,"maximum":16.0,"default":1.0,"taper":"Integer"},
            "detune":{"unit":"cents","minimum":0.0,"maximum":100.0,"default":10.0,"taper":"Linear"},
            "curve":{"unit":"r","minimum":0.25,"maximum":4.0,"default":1.0,"taper":"Log"},
            "spread":{"unit":"r","minimum":0.0,"maximum":1.0,"default":0.5,"taper":"Linear"},
            "blend":{"unit":"r","minimum":0.0,"maximum":1.0,"default":0.5,"taper":"Linear"}
        },
        "presentationLaw":"offset=(2*index+1-lanes)/max(lanes-1,1); detune=sign(offset)*abs(offset)^curve*(100*clamp(detune/100,0,1)); centre is index0 for lanes2 otherwise abs(integerOffset)<=1; gain=1 for one lane, 1-blend for centre lanes and blend otherwise; pan=offset*clamp(spread,0,1); stereoX=clamp((pan+1)/2,0,1); tuningY=clamp(0.5-detune/200,0,1); positive tuning moves upward in y-down coordinates; marker radius=3.5+gain*1.5",
        "geometryCases":geometry,
        "operatorIndependence":operator_rows,
        "identicalSettingsLaneModelEquality":lanes_equal,
        "measuredCases":measured,
        "boundaries":[
            "lane markers are presentation geometry, not audio voice positions or output metering",
            "pan coordinate is semantic center pan before equal-power square-root gain conversion; left/right coefficients are not shown",
            "gain/radius reflect center-side blend presentation, not post-normalization loudness; adaptive coherence normalization is outside the static lane display",
            "valid descriptor domains keep canonical coordinates inside their fixed axes; coordinate clamps are defensive host-neutral bounds, not extra editable ranges",
            "the display uses base patch scalar values only and does not animate phase, detune beating, coherence, or time-varying state",
            "osc1 and osc2 use the same presentation law with independent patch state; there is no cross-operator coupling in this display"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
