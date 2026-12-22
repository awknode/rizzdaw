use rizz_core::{DeviceId, TrackId};
use rizz_vm::forge::control::{self, ScalarControl};
use rizz_vm::forge::matrix::matrix_section_view;
use rizz_vm::forge::{Draft, Preset, Target};
use serde_json::json;

fn scalar_json(draft: &Draft, key: &str, caption: &str) -> Result<serde_json::Value, String> {
    let control = ScalarControl::bind(draft, key).ok_or_else(|| format!("missing {key}"))?;
    Ok(json!({
        "key":key,
        "caption":caption,
        "role":format!("{:?}",control.role()),
        "wire":control.value(),
        "normalized":control.normalized(),
        "plain":control.plain(),
        "readout":control.readout(),
        "accessibilityLabel":control.accessibility_label(caption),
        "help":control.accessibility_help(),
    }))
}

fn main() -> Result<(), String> {
    let preset = rizz_dsp::forge::presets::find("Twin Tunnels").ok_or("missing Twin Tunnels")?;
    let factory = Preset::from_factory(preset)?;
    let target = Target {
        track: TrackId::from_u128(9101),
        slot: DeviceId::from_u128(9102),
        revision: 1,
    };
    let mut draft = Draft::new(target, factory.patch.clone())?;
    draft.select(&factory)?;
    let before_routes = draft
        .routes_to("filter1.cutoff")
        .iter()
        .map(|r| {
            json!({"slot":r.slot,"baseDepth":r.base_depth,"effectiveDepth":r.depth,"overridden":r.depth_overridden})
        })
        .collect::<Vec<_>>();
    let pitch_rows = [
        scalar_json(&draft, "osc1.detune", "Detune")?,
        scalar_json(&draft, "glide.time", "Glide time")?,
    ];
    let stepped_rows = [
        scalar_json(&draft, "osc1.unison", "Unison")?,
        scalar_json(&draft, "polyphony", "Polyphony")?,
        scalar_json(&draft, "mode", "Mode")?,
        scalar_json(&draft, "glide.trigger", "Glide trigger")?,
        scalar_json(&draft, "glide.type", "Glide type")?,
    ];
    let before_depth = scalar_json(&draft, "matrix.1.depth", "Depth")?;
    let before_matrix = matrix_section_view(&draft, 900.0, 420.0)?;
    let before_matrix_text = before_matrix.rows[0].depth.value_text.clone();

    draft.set_plain("matrix.1.depth", -0.35)?;
    let after_depth = scalar_json(&draft, "matrix.1.depth", "Depth")?;
    let after_routes = draft.routes_to("filter1.cutoff");
    let after_matrix = matrix_section_view(&draft, 900.0, 420.0)?;
    let after_matrix_text = after_matrix.rows[0].depth.value_text.clone();
    let wire = draft.patch()["set"]["matrix.1.depth"].clone();
    let descriptor =
        rizz_dsp::forge::params::V1::get("matrix.1.depth").ok_or("missing matrix descriptor")?;
    let canonical_generic = control::readout(descriptor, &wire);
    let musician_percent = format!("{:+.1}%", -0.35 * 100.0);
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw91-92-readout-matrix-depth",
            "schema":1,
            "realPreset":"Twin Tunnels",
            "continuousPitchReadouts":pitch_rows,
            "steppedControlReadouts":stepped_rows,
            "matrixDepthEdit":{
                "beforeScalar":before_depth,
                "beforeCanonicalMatrixValueText":before_matrix_text,
                "beforeRouteRows":before_routes,
                "edit":"Draft::set_plain(matrix.1.depth,-0.35)",
                "afterScalar":after_depth,
                "afterCanonicalMatrixValueText":after_matrix_text,
                "afterGenericDescriptorReadout":canonical_generic,
                "musicianPercentEquivalent":musician_percent,
                "afterWire":wire,
                "expectedWireForMinus35Percent":0.325,
                "wireExact":(wire.as_f64().unwrap_or_default()-0.325).abs()<1e-12,
                "afterRouteRows":after_routes.iter().map(|r|json!({"slot":r.slot,"baseDepth":r.base_depth,"effectiveDepth":r.depth,"overridden":r.depth_overridden})).collect::<Vec<_>>(),
                "effectiveDepthExactlyMinus35Percent":after_routes.first().is_some_and(|r|(r.depth+0.35).abs()<1e-12),
                "routeBaseDepthPreserved":after_routes.first().is_some_and(|r|(r.base_depth-0.08).abs()<1e-12),
            },
            "musicianVisibleFindings":[
                {
                    "status":"mismatch",
                    "observation":"matrix depth edit is correct internally (-35% effective depth, normalized wire0.325) but canonical scalar/matrix value text is '-0.350' with no percent sign or unit, while musician-facing matrix convention elsewhere is signed percent '-35.0%'",
                    "impact":"a performer can misread the scale or miss that this is a bipolar percentage coefficient",
                    "minimalFixClaim":"presentation-only: format matrix.N.depth as signed percent (`plain * 100`, one decimal) in the shared matrix/deep scalar readout layer; do not change patch wire values, descriptor ranges, DSP or automation IDs"
                },
                {
                    "status":"no mismatch found",
                    "observation":"continuous pitch readout remains continuous and unit-qualified ('8.00 cents' detune; glide time uses ms/s), while stepped controls remain discrete (integer unison/polyphony values and exact choice labels)",
                    "minimalFixClaim":"none for the continuous-versus-stepped distinction in this preset evidence"
                }
            ],
            "boundaries":[
                "one real factory preset is used exactly as expanded; readout/edit evidence is control-thread only",
                "no Studio/Rune mutation, DSP change, audio/listening claim or host automation execution",
                "minimal fix is a claim/recommendation only; this lane does not mutate canonical UI or shared contracts"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
