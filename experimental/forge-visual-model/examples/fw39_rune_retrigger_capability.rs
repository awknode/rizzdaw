use rizz_core::{DeviceId, TrackId};
use rizz_vm::forge::control::{Gesture, ScalarControl, ScalarTransaction};
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

const COHESIVE: &str = include_str!("../../rune/src/studio/forge/cohesive.rs");
const ADSR: &str = include_str!("../../rune/src/studio/forge/adsr.rs");
const EDITOR_TESTS: &str = include_str!("../../rune/src/studio/forge/editor.rs");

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
fn line(source: &str, needle: &str) -> Option<usize> {
    source
        .lines()
        .position(|line| line.contains(needle))
        .map(|i| i + 1)
}
fn choice_value(draft: &Draft, key: &str) -> Option<String> {
    draft.value(key)?.as_str().map(str::to_owned)
}
fn canonical_retrigger_evidence() -> Result<Value, String> {
    let key = "env1.retrigger";
    let mut stepped = draft()?;
    let initial = choice_value(&stepped, key);
    let mut sequence = Vec::new();
    for delta in [1.0, 1.0, 1.0, -1.0, -1.0] {
        let control = ScalarControl::bind(&stepped, key).ok_or("missing retrigger")?;
        let changed = control.apply(&mut stepped, control.step_gesture(delta, false))?;
        sequence.push(json!({"delta":delta,"changed":changed,"value":choice_value(&stepped,key)}));
    }
    let control = ScalarControl::bind(&stepped, key).ok_or("missing retrigger")?;
    control.apply(&mut stepped, Gesture::Reset)?;
    let reset_value = choice_value(&stepped, key);
    let mut typed = draft()?;
    let control = ScalarControl::bind(&typed, key).ok_or("missing retrigger")?;
    control.apply(&mut typed, Gesture::Type("legato".into()))?;

    let mut cancel_draft = draft()?;
    let before = cancel_draft.patch().clone();
    let mut transaction =
        ScalarTransaction::begin(&cancel_draft, key).ok_or("missing transaction")?;
    transaction.change(&mut cancel_draft, control.step_gesture(1., false))?;
    let during = choice_value(&cancel_draft, key);
    transaction.cancel(&mut cancel_draft)?;

    Ok(json!({
        "initial":initial,
        "stepSequence":sequence,
        "resetAfterSteps":reset_value,
        "typeLegato":choice_value(&typed,key),
        "transactionDuring":during,
        "transactionCancelRestoresOpeningPatch":cancel_draft.patch()==&before,
        "transactionCancelValue":choice_value(&cancel_draft,key),
    }))
}

fn main() -> Result<(), String> {
    let canonical = canonical_retrigger_evidence()?;
    let evidence = json!({
        "retriggerLaneCallsChoiceLane":ADSR.contains("retrigger_lane")&&ADSR.contains("super::cohesive::choice_lane"),
        "choiceLaneUsesCanonicalScalarStep":COHESIVE.contains("ScalarControl::bind(draft, key)")&&COHESIVE.contains("control.step_gesture(delta, false)")&&COHESIVE.contains("control.apply(draft, gesture)?"),
        "keyboardStepArms":COHESIVE.contains("rune::Key::Left | rune::Key::Down => step_control")&&COHESIVE.contains("rune::Key::Right | rune::Key::Up => step_control"),
        "pointerChevronHitZones":COHESIVE.contains("chevron(\"‹\", -1., \"back\")")&&COHESIVE.contains("chevron(\"›\", 1., \"forward\")"),
        "wheelStepPath":COHESIVE.contains(".on_wheel")&&COHESIVE.contains("step_control(s, target, key, f64::from(ticks))"),
        "accesskitOrHostStepPath":COHESIVE.contains(".on_step(move |s: &mut Studio, delta, _|"),
        "sessionCancelEvidence":EDITOR_TESTS.contains("cancel must restore the patch")&&EDITOR_TESTS.contains("forge-deep-env1.retrigger-forward"),
        "deleteResetArmInChoiceLane":COHESIVE[COHESIVE.find("fn finish_lane").unwrap_or(0)..].contains("rune::Key::Delete"),
        "textOrEnterEntryArmInChoiceLane":COHESIVE[COHESIVE.find("fn finish_lane").unwrap_or(0)..].contains("rune::Key::Text")||COHESIVE[COHESIVE.find("fn finish_lane").unwrap_or(0)..].contains("rune::Key::Enter"),
        "setValueArmInChoiceLane":COHESIVE[COHESIVE.find("fn finish_lane").unwrap_or(0)..].contains(".on_set_value"),
    });
    let output = json!({
        "fixture":"fw39-rune-retrigger-capability",
        "schema":1,
        "studioConsumerPin":"6e060c47522d7256beadd22bcf2902cd1a1f2d08",
        "source":"canonical ScalarControl/ScalarTransaction execution plus direct compile-time inclusion of real Rune source; Rune test binary was not compiled in this lane",
        "runeSourcesReadOnly":[
            {"path":"experimental/rune/src/studio/forge/cohesive.rs","keyLines":{"stepControl":line(COHESIVE,"pub(super) fn step_control"),"choiceLane":line(COHESIVE,"pub(super) fn choice_lane"),"finishLane":line(COHESIVE,"fn finish_lane")}},
            {"path":"experimental/rune/src/studio/forge/adsr.rs","keyLines":{"retriggerLane":line(ADSR,"fn retrigger_lane"),"mount":line(ADSR,"forge-adsr-retrigger")}},
            {"path":"experimental/rune/src/studio/forge/editor.rs","keyLines":{"runtimeAdsrTest":line(EDITOR_TESTS,"fn adsr1_section_curve_edits_cancel_reopen"),"keyboardStepAssertion":line(EDITOR_TESTS,"retrigger lane did not step the choice"),"cancelAssertion":line(EDITOR_TESTS,"cancel must restore the patch")}}
        ],
        "canonicalCapabilityOracle":canonical,
        "runeSourceComparison":evidence,
        "exactRenderBoundsEvidence":{
            "status":"source/test-structure exact; Rune runtime was not recompiled here",
            "primaryRuntimeFixture":{"width":1100.0,"height":760.0,"group":5,"requiredKeys":["forge-adsr1","forge-adsr1-preview","forge-adsr-lanes","forge-adsr-curve-lanes","forge-adsr-retrigger"]},
            "retriggerElementKeys":["forge-adsr-retrigger","forge-deep-env1.retrigger","forge-deep-env1.retrigger-value","forge-deep-env1.retrigger-back","forge-deep-env1.retrigger-forward"],
            "canonicalChoiceNames":["restart","legato","reset-to-zero"],
            "focusOrder":"seven ADSR scalar lanes then retrigger at index7/focus stop8 in cohesive ENV section"
        },
        "fw32ClaimDisposition":{
            "originalScope":"Studio egui ComboBox direct draft.set in FW32, not Rune",
            "retiredForRune":["canonical keyboard step","pointer/wheel/host step path","draft/session cancellation evidence"],
            "stillOpenForRune":["per-choice reset input","exact type entry for choice labels","per-control ScalarTransaction cancellation"],
            "stillOpenForStudioEgui":"unchanged; this row does not fix or invalidate the FW32 Studio egui gap"
        },
        "minimalFailingInputsForRemainingRuneGaps":[
            {"input":"focus forge-deep-env1.retrigger after stepping to legato, press Delete","expectedCanonical":"Gesture::Reset restores restart","staticFailure":"finish_lane key match has Left/Down/Right/Up and paging only; no Delete arm"},
            {"input":"focus forge-deep-env1.retrigger, press Enter or type legato","expectedCanonical":"Gesture::Type(\"legato\") selects legato exactly","staticFailure":"finish_lane has no Enter/Text arm and choice lane mounts no exact-entry editor"},
            {"input":"start a retrigger edit then request per-control local cancel without cancelling whole draft","expectedCanonical":"ScalarTransaction::cancel restores baseline representation","staticFailure":"choice_lane/step_control applies immediate draft edits and does not create ScalarTransaction"}
        ],
        "integrationReadyAssertion":"Rune retrigger is not the FW32 Studio ComboBox gap for step/session-cancel behavior, but reset/type/per-control transaction remain concrete minimal capability gaps",
        "boundaries":[
            "Rune source was inspected exactly through compile-time inclusion; Rune runtime tests were not recompiled or rerun",
            "canonical oracle operations were executed in rizz-vm, not inside the Rune process",
            "render bounds are checked-in Rune runtime fixture dimensions/keys, not new screenshots",
            "no Studio, Rune, DSP or production consumer file was modified"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
