use rizz_core::{DeviceId, TrackId};
use rizz_forge_visual_model::continuous_step_conversion;
use rizz_vm::forge::control::{Gesture, ScalarControl, readout};
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    }
}
fn draft() -> Result<Draft, String> {
    Draft::new(target(), json!({"version":1,"set":{}}))
}
fn wire_number(draft: &Draft, key: &str) -> Result<f64, String> {
    draft.patch()["set"]
        .get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| format!("missing numeric wire {key}"))
}

fn legacy_studio_f32_step(key: &str, delta: f32, fine: bool) -> Result<(f64, f64), String> {
    // Exact structural mirror of the current Studio continuous Knob path in
    // crates/rizz-ui/src/views/forge/mod.rs plus widgets/knob.rs: normalized
    // f64 state is copied to f32, the key step is f32, arithmetic is f32, and
    // the widened f32 is written through Gesture::SetPosition.
    let mut d = draft()?;
    let control = ScalarControl::bind(&d, key).ok_or("missing control")?;
    let step = control.normalized_step() as f32;
    let key_step = if fine { step * 0.1 } else { step };
    let x = (control.normalized() as f32 + delta * key_step).clamp(0., 1.);
    let gesture = Gesture::SetPosition(f64::from(x));
    let next = control.change(gesture.clone())?;
    control.apply(&mut d, gesture)?;
    Ok((
        next.as_f64().ok_or("legacy nonnumeric wire")?,
        wire_number(&d, key)?,
    ))
}

fn probe(key: &str) -> Result<Value, String> {
    let d = draft()?;
    let control = ScalarControl::bind(&d, key).ok_or("missing control")?;
    let start = control.normalized();
    let step = control.normalized_step();
    let conversion = continuous_step_conversion(start, step, 1.0)?;

    let canonical_step_wire = control.change(control.step_gesture(1., false))?;
    let helper_wire = control.change(Gesture::SetPosition(conversion.canonical_position))?;
    let automation_wire = control.change(Gesture::SetPosition(conversion.canonical_position))?;
    let (legacy_change_wire, legacy_applied_wire) = legacy_studio_f32_step(key, 1., false)?;

    let public_precision_position = 0.625123456789_f64;
    let descriptor = control.descriptor();
    let public_precision_wire = control.change(Gesture::SetPosition(public_precision_position))?;
    let public_precision_readout = readout(descriptor, &public_precision_wire);

    let canonical_step_number = canonical_step_wire
        .as_f64()
        .ok_or("canonical nonnumeric wire")?;
    Ok(json!({
        "key":key,
        "unit":descriptor.unit,
        "startPosition":start,
        "normalizedStep":step,
        "canonicalStepWire":canonical_step_wire,
        "helper":{
            "canonicalPosition":conversion.canonical_position,
            "displayPositionF32":conversion.display_position_f32,
            "f32WritebackPosition":conversion.f32_writeback_position,
            "f32WritebackAbsError":conversion.f32_writeback_abs_error,
            "clamp":format!("{:?}",conversion.clamp),
        },
        "helperWire":helper_wire,
        "helperEqualsCanonicalStep":helper_wire==canonical_step_wire,
        "automationNormalizedWriteWire":automation_wire,
        "automationEqualsHelperStep":automation_wire==helper_wire,
        "legacyStudioF32Mirror":{
            "wireFromChange":legacy_change_wire,
            "wireAfterApply":legacy_applied_wire,
            "equalsCanonicalStep":legacy_applied_wire==canonical_step_number,
            "absDifferenceFromCanonical":(legacy_applied_wire-canonical_step_number).abs(),
        },
        "publicPrecision":{
            "directNormalizedInput":public_precision_position,
            "directWire":public_precision_wire,
            "directInputPreservedExactly":public_precision_wire.as_f64()==Some(public_precision_position),
            "helperDoesNotQuantizeDirectInput":true,
            "directReadout":public_precision_readout,
        }
    }))
}

fn main() -> Result<(), String> {
    let env = probe("env1.attack_curve")?;
    let osc = probe("osc1.pos")?;
    let output = json!({
        "fixture":"fw35-canonical-step-conversion",
        "schema":1,
        "studioConsumerPin":"6e060c47522d7256beadd22bcf2902cd1a1f2d08",
        "consumerPathsReadOnly":[
            "crates/rizz-ui/src/views/forge/mod.rs",
            "crates/rizz-ui/src/widgets/knob.rs",
            "crates/rizz-vm/src/forge/control.rs"
        ],
        "source":"canonical ScalarControl execution plus exact structural mirror of current Studio continuous Knob f32 conversion; no rendered UI",
        "helper":{
            "repositoryPath":"experimental/forge-visual-model/src/lib.rs",
            "function":"continuous_step_conversion",
            "writeBackRule":"write canonical_position f64 only; display_position_f32 is presentation-only and must not be written back",
            "precisionRule":"step helper is modality-scoped; direct typed, drag and automation normalized input is not quantized to the step grid"
        },
        "env1AttackCurve":env,
        "osc1Pos":osc,
        "integrationExpectedData":{
            "keyboardStep":"compute start_position + delta_steps * normalized_step in f64, clamp once, write that exact f64 normalized position",
            "display":"cast to f32 only for legacy knob geometry/readout placement after the canonical value is decided",
            "automationEquivalence":"a host automation write of the same f64 normalized position must serialize the same wire value as the keyboard step",
            "publicPrecision":"do not round direct continuous input to 1% or 0.1% step grid"
        },
        "boundaries":[
            "structural mirror is exact arithmetic/control-flow evidence, not rendered egui measurement",
            "the helper is isolated experimental reference code and is not joined to Studio",
            "automation equivalence means normalized host writes through canonical patch state, not a DAW automation lane execution",
            " audible output is unaffected because this fixture compares input/state wire values only"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
