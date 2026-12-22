use rizz_core::{DeviceId, TrackId};
use rizz_vm::forge::control::{
    Gesture, ScalarControl, ScalarTransaction, rotary_control_begin, rotary_control_reset,
    rotary_control_step, rotary_control_type,
};
use rizz_vm::forge::envelope::{envelope_adsr_required_height, envelope_adsr_view, reset_envelope};
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    }
}

fn empty_draft() -> Result<Draft, String> {
    Draft::new(target(), json!({"version":1,"preset":"FW15","set":{}}))
}

fn scalar_state(draft: &Draft, key: &str) -> Result<Value, String> {
    let control = ScalarControl::bind(draft, key).ok_or_else(|| format!("missing {key}"))?;
    Ok(json!({
        "key":key,
        "wire":control.value(),
        "normalized":control.normalized(),
        "physical":control.plain(),
        "readout":control.readout(),
        "explicitWirePresent":draft.patch()["set"].get(key).is_some(),
    }))
}

fn type_scalar(draft: &mut Draft, key: &str, text: &str) -> Result<bool, String> {
    let mut tx =
        rotary_control_begin(draft, key).ok_or_else(|| format!("missing transaction {key}"))?;
    let changed = rotary_control_type(&mut tx, draft, text)?;
    tx.commit(draft)?;
    Ok(changed)
}

fn step_scalar(draft: &mut Draft, key: &str, steps: f64, fine: bool) -> Result<bool, String> {
    let mut tx =
        rotary_control_begin(draft, key).ok_or_else(|| format!("missing transaction {key}"))?;
    let changed = rotary_control_step(&mut tx, draft, steps, fine)?;
    tx.commit(draft)?;
    Ok(changed)
}

fn choice_step(draft: &mut Draft, key: &str, steps: f64, fine: bool) -> Result<bool, String> {
    let mut tx =
        ScalarTransaction::begin(draft, key).ok_or_else(|| format!("missing transaction {key}"))?;
    let gesture = tx.control().step_gesture(steps, fine);
    let changed = tx.change(draft, gesture)?;
    tx.commit(draft)?;
    Ok(changed)
}

fn retrigger_feedback(mode: &str) -> Result<Value, String> {
    let mut draft = empty_draft()?;
    let mut tx = ScalarTransaction::begin(&draft, "env1.retrigger").ok_or("missing retrigger")?;
    tx.change(&mut draft, Gesture::Type(mode.into()))?;
    tx.commit(&mut draft)?;
    let height = envelope_adsr_required_height(true);
    let view = envelope_adsr_view(&draft, 1, 300., height)?;
    Ok(json!({
        "mode":mode,
        "wire":draft.patch()["set"]["env1.retrigger"],
        "explicitWirePresent":draft.patch()["set"].get("env1.retrigger").is_some(),
        "choiceValue":view.retrigger.value,
        "previewMode":view.preview.retrigger_mode,
        "retriggerText":view.retrigger_text,
        "accessibilityStatus":view.accessibility_status,
        "previewSampleCount":view.preview.samples.len(),
        "previewPeak":view.preview.samples.iter().copied().fold(0.0f32,f32::max),
    }))
}

fn main() -> Result<(), String> {
    let mut retrigger_steps = empty_draft()?;
    let retrigger_initial = scalar_state(&retrigger_steps, "env1.retrigger")?;
    let step1_changed = choice_step(&mut retrigger_steps, "env1.retrigger", 1., false)?;
    let after_step1 = scalar_state(&retrigger_steps, "env1.retrigger")?;
    let step2_changed = choice_step(&mut retrigger_steps, "env1.retrigger", 1., false)?;
    let after_step2 = scalar_state(&retrigger_steps, "env1.retrigger")?;
    let top_outward_changed = choice_step(&mut retrigger_steps, "env1.retrigger", 1., false)?;
    let after_top_outward = scalar_state(&retrigger_steps, "env1.retrigger")?;
    let reverse_changed = choice_step(&mut retrigger_steps, "env1.retrigger", -1., false)?;
    let after_reverse = scalar_state(&retrigger_steps, "env1.retrigger")?;
    let fine_changed = choice_step(&mut retrigger_steps, "env1.retrigger", 1., true)?;
    let after_fine = scalar_state(&retrigger_steps, "env1.retrigger")?;
    let mut reset_tx =
        ScalarTransaction::begin(&retrigger_steps, "env1.retrigger").ok_or("missing reset tx")?;
    let reset_changed = reset_tx.change(&mut retrigger_steps, Gesture::Reset)?;
    reset_tx.commit(&mut retrigger_steps)?;
    let after_reset = scalar_state(&retrigger_steps, "env1.retrigger")?;

    let mut cancel = empty_draft()?;
    let cancel_opening = cancel.patch().clone();
    let mut cancel_tx =
        ScalarTransaction::begin(&cancel, "env1.retrigger").ok_or("missing cancel tx")?;
    let cancel_gesture = cancel_tx.control().step_gesture(1., false);
    cancel_tx.change(&mut cancel, cancel_gesture)?;
    let cancel_end = cancel_tx.cancel(&mut cancel)?;
    let cancel_exact = cancel.patch() == &cancel_opening;
    let cancel_after = scalar_state(&cancel, "env1.retrigger")?;

    let mut invalid = empty_draft()?;
    let invalid_opening = invalid.patch().clone();
    let invalid_error = {
        let mut tx =
            ScalarTransaction::begin(&invalid, "env1.retrigger").ok_or("missing invalid tx")?;
        tx.change(&mut invalid, Gesture::Type("invert".into()))
            .err()
    };
    let invalid_nonmutating = invalid.patch() == &invalid_opening;

    let mut env2 = empty_draft()?;
    choice_step(&mut env2, "env2.retrigger", 1., false)?;
    let env2_after = scalar_state(&env2, "env2.retrigger")?;
    let env2_env1_unchanged = scalar_state(&env2, "env1.retrigger")?;

    let feedback = ["restart", "legato", "reset-to-zero"]
        .into_iter()
        .map(retrigger_feedback)
        .collect::<Result<Vec<_>, _>>()?;

    let bend_keys = ["attack_curve", "decay_curve", "release_curve"];
    let inventory = (1..=3usize)
        .map(|n| {
            bend_keys
                .iter()
                .map(|suffix| {
                    let key = format!("env{n}.{suffix}");
                    let draft = empty_draft()?;
                    let control = ScalarControl::bind(&draft, &key)
                        .ok_or_else(|| format!("missing {key}"))?;
                    Ok(json!({
                        "key":key,
                        "minimum":control.descriptor().min,
                        "maximum":control.descriptor().max,
                        "defaultPhysical":control.descriptor().default,
                        "unit":control.descriptor().unit,
                        "initialNormalized":control.normalized(),
                        "initialReadout":control.readout(),
                        "keyboardStep":control.normalized_step(),
                        "keyboardFineStep":control.normalized_step()*0.1,
                    }))
                })
                .collect::<Result<Vec<_>, String>>()
        })
        .collect::<Result<Vec<_>, String>>()?
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();

    let mut bend_coarse = empty_draft()?;
    let bend_initial = scalar_state(&bend_coarse, "env1.attack_curve")?;
    let coarse_changed = step_scalar(&mut bend_coarse, "env1.attack_curve", 1., false)?;
    let bend_after_coarse = scalar_state(&bend_coarse, "env1.attack_curve")?;
    let reset_input_changed = {
        let mut tx =
            rotary_control_begin(&bend_coarse, "env1.attack_curve").ok_or("missing reset bend")?;
        let changed = rotary_control_reset(&mut tx, &mut bend_coarse)?;
        tx.commit(&mut bend_coarse)?;
        changed
    };
    let bend_after_scalar_reset = scalar_state(&bend_coarse, "env1.attack_curve")?;

    let mut bend_fine = empty_draft()?;
    let fine_input_changed = step_scalar(&mut bend_fine, "env1.attack_curve", 1., true)?;
    let bend_after_fine = scalar_state(&bend_fine, "env1.attack_curve")?;

    let mut bend_negative = empty_draft()?;
    type_scalar(&mut bend_negative, "env1.decay_curve", "-100")?;
    let bend_at_negative = scalar_state(&bend_negative, "env1.decay_curve")?;
    let negative_outward_changed = step_scalar(&mut bend_negative, "env1.decay_curve", -1., false)?;
    let after_negative_outward = scalar_state(&bend_negative, "env1.decay_curve")?;
    let negative_reverse_changed = step_scalar(&mut bend_negative, "env1.decay_curve", 1., false)?;
    let after_negative_reverse = scalar_state(&bend_negative, "env1.decay_curve")?;

    let mut bend_positive = empty_draft()?;
    type_scalar(&mut bend_positive, "env1.release_curve", "100")?;
    let bend_at_positive = scalar_state(&bend_positive, "env1.release_curve")?;
    let positive_outward_changed =
        step_scalar(&mut bend_positive, "env1.release_curve", 1., false)?;
    let after_positive_outward = scalar_state(&bend_positive, "env1.release_curve")?;
    let positive_reverse_changed =
        step_scalar(&mut bend_positive, "env1.release_curve", -1., false)?;
    let after_positive_reverse = scalar_state(&bend_positive, "env1.release_curve")?;

    let mut bend_cancel = empty_draft()?;
    let bend_cancel_opening = bend_cancel.patch().clone();
    let mut bend_cancel_tx =
        rotary_control_begin(&bend_cancel, "env1.attack_curve").ok_or("missing bend cancel")?;
    rotary_control_step(&mut bend_cancel_tx, &mut bend_cancel, 1., false)?;
    let bend_cancel_end = bend_cancel_tx.cancel(&mut bend_cancel)?;
    let bend_cancel_exact = bend_cancel.patch() == &bend_cancel_opening;
    let bend_cancel_after = scalar_state(&bend_cancel, "env1.attack_curve")?;

    let mut reconstructed = Draft::new(
        target(),
        json!({"version":1,"preset":"FW15","set":{},"route":[{"slot":1,"source":"env1","dest":"filter1.cutoff","depth":0.3}]}),
    )?;
    type_scalar(&mut reconstructed, "env1.attack", "0.25")?;
    type_scalar(&mut reconstructed, "env1.attack_curve", "20")?;
    type_scalar(&mut reconstructed, "env2.attack_curve", "-20")?;
    {
        let mut tx = ScalarTransaction::begin(&reconstructed, "env1.retrigger")
            .ok_or("missing env1 retr")?;
        tx.change(&mut reconstructed, Gesture::Type("legato".into()))?;
        tx.commit(&mut reconstructed)?;
    }
    let before_reset = reconstructed.patch().clone();
    let height = envelope_adsr_required_height(true);
    let env1_before_reset = envelope_adsr_view(&reconstructed, 1, 300., height)?;
    let reset_revision_before = reconstructed.edit_revision();
    let section_reset_changed = reset_envelope(&mut reconstructed, 1)?;
    let reset_revision_delta = reconstructed.edit_revision() as i64 - reset_revision_before as i64;
    let revision_after_first_reset = reconstructed.edit_revision();
    let second_reset_changed = reset_envelope(&mut reconstructed, 1)?;
    let second_reset_revision_delta =
        reconstructed.edit_revision() as i64 - revision_after_first_reset as i64;
    let env1_after_reset = envelope_adsr_view(&reconstructed, 1, 300., height)?;
    let section_reset_report = json!({
        "changed":section_reset_changed,
        "revisionDelta":reset_revision_delta,
        "beforeChangedControlCount":env1_before_reset.reset.changed_control_count,
        "changedControlCount":env1_after_reset.reset.changed_control_count,
        "resetEnabled":env1_after_reset.reset.enabled,
        "secondResetChanged":second_reset_changed,
        "secondResetRevisionDelta":second_reset_revision_delta,
        "env1AttackExplicitAfter":reconstructed.patch()["set"].get("env1.attack").is_some(),
        "env1AttackCurveExplicitAfter":reconstructed.patch()["set"].get("env1.attack_curve").is_some(),
        "env1RetriggerExplicitAfter":reconstructed.patch()["set"].get("env1.retrigger").is_some(),
        "env1AttackCurveAfter":scalar_state(&reconstructed,"env1.attack_curve")?,
        "env1RetriggerAfter":scalar_state(&reconstructed,"env1.retrigger")?,
        "env2AttackCurveAfter":scalar_state(&reconstructed,"env2.attack_curve")?,
        "routeAfter":reconstructed.patch()["route"],
        "routePreserved":reconstructed.patch()["route"]==before_reset["route"],
    });

    let output = json!({
        "fixture":"fw15-retrigger-bend-invariants",
        "schema":1,
        "source":"canonical rizz-vm envelope ADSR, scalar transaction and scoped reset contracts",
        "retrigger":{
            "canonicalChoices":["restart","legato","reset-to-zero"],
            "choiceKeyboardStep":0.5,
            "fineMode":"ignored for discrete choice input; one step remains one item",
            "initialImplicit":retrigger_initial,
            "stepSequence":{
                "firstCoarseChanged":step1_changed,
                "afterFirstCoarse":after_step1,
                "secondCoarseChanged":step2_changed,
                "afterSecondCoarse":after_step2,
                "topOutwardChanged":top_outward_changed,
                "afterTopOutward":after_top_outward,
                "reverseChanged":reverse_changed,
                "afterReverse":after_reverse,
                "fineChanged":fine_changed,
                "afterFine":after_fine,
                "resetChanged":reset_changed,
                "afterReset":after_reset,
            },
            "cancel":{
                "end":cancel_end,
                "exactOpeningPatchRestored":cancel_exact,
                "after":cancel_after,
            },
            "invalidType":{
                "text":"invert",
                "error":invalid_error,
                "nonmutating":invalid_nonmutating,
            },
            "env2IndependentWitness":{
                "env2AfterOneCoarseStep":env2_after,
                "env1Unchanged":env2_env1_unchanged,
            },
            "feedback":feedback,
            "previewBoundary":"preview samples are one initial gate-on/hold/gate-off cycle generated with restart semantics; retrigger choice changes preview labeling/status but does not demonstrate multi-note retrigger playback or audio DSP behavior",
        },
        "bipolarBend":{
            "descriptorInventory":inventory,
            "centerDefaultLaw":"physical -100..100 percent maps linearly to normalized 0..1, so bipolar center/default 0 percent is normalized 0.5 rather than normalized zero",
            "initial":bend_initial,
            "coarseKeyboard":{
                "changed":coarse_changed,
                "after":bend_after_coarse,
                "scalarResetChanged":reset_input_changed,
                "afterScalarReset":bend_after_scalar_reset,
            },
            "fineKeyboard":{
                "changed":fine_input_changed,
                "after":bend_after_fine,
            },
            "negativeBoundary":{
                "atNegative100":bend_at_negative,
                "outwardChanged":negative_outward_changed,
                "afterOutward":after_negative_outward,
                "reverseChanged":negative_reverse_changed,
                "afterReverse":after_negative_reverse,
            },
            "positiveBoundary":{
                "atPositive100":bend_at_positive,
                "outwardChanged":positive_outward_changed,
                "afterOutward":after_positive_outward,
                "reverseChanged":positive_reverse_changed,
                "afterReverse":after_positive_reverse,
            },
            "cancel":{
                "end":bend_cancel_end,
                "exactOpeningPatchRestored":bend_cancel_exact,
                "after":bend_cancel_after,
            },
            "scopedEnvelopeReset":section_reset_report,
        },
        "unavailable":[
            "retrigger choice is patch/DSP semantics metadata here; this fixture does not allocate voices or render multi-note audio",
            "host keyboard focus, key repeat, platform key identity and accessibility event delivery remain host-owned",
            "pitch-bend wheel/keyboard performance input is not part of this envelope bend evidence"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
