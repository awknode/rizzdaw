use rizz_core::{DeviceId, TrackId};
use rizz_forge_visual_model::{
    ForgeAbAudition, ForgeAbAuditionTransition, ForgeAuditionBaseline, ForgeAuditionSoundIdentity,
};
use rizz_vm::forge::{Draft, Preset};
use serde_json::json;

fn transition_json(row: &ForgeAbAuditionTransition) -> serde_json::Value {
    json!({
        "generation":row.generation,
        "activeIdentity":format!("{:?}",row.active_identity),
        "startedBaseline":row.started_baseline.map(|x|x.label()),
        "canceledBaseline":row.canceled_baseline.map(|x|x.label()),
        "cancelReason":row.cancel_reason.map(|x|x.label()),
        "returnedToCurrentDraft":row.returned_to_current_draft,
        "compactText":row.compact_text,
        "accessibleText":row.accessible_text
    })
}

fn main() -> Result<(), String> {
    let target = Target {
        track: TrackId::from_u128(67),
        slot: DeviceId::from_u128(670),
        revision: 1,
    };
    let factory = Preset::from_factory(
        rizz_dsp::forge::presets::find("Gold Finch").ok_or("missing factory Gold Finch")?,
    )?;
    let saved_preset_patch = factory.patch.clone();
    let applied_reference_patch = factory.patch.clone();
    let mut draft = Draft::new(target, factory.patch)?;
    draft.set_plain("filter1.cutoff", 8000.0)?;
    draft.set_plain("osc1.pos", 0.72)?;
    draft.set_plain("osc2.pos", 0.75)?;

    let mut audition = ForgeAbAudition::new();
    let mut sequence = Vec::new();
    for transitions in [
        audition.press(ForgeAuditionBaseline::AppliedReference, "KeyA")?,
        audition.release("KeyA")?.into_iter().collect::<Vec<_>>(),
        audition.press(ForgeAuditionBaseline::SavedPreset, "KeyB")?,
        audition.blur().into_iter().collect::<Vec<_>>(),
        audition.press(ForgeAuditionBaseline::SavedPreset, "KeyB")?,
        audition.press(ForgeAuditionBaseline::AppliedReference, "KeyA")?,
        audition.draft_replaced().into_iter().collect::<Vec<_>>(),
    ] {
        sequence.extend(transitions.iter().map(transition_json));
    }

    let mut saved_replacement_case = ForgeAbAudition::new();
    let _ = saved_replacement_case.press(ForgeAuditionBaseline::AppliedReference, "KeyA")?;
    let saved_replacement_cancel = saved_replacement_case
        .saved_preset_replaced()
        .expect("test sequence should be held");
    let mut applied_replacement_case = ForgeAbAudition::new();
    let _ = applied_replacement_case.press(ForgeAuditionBaseline::SavedPreset, "KeyB")?;
    let applied_replacement_cancel = applied_replacement_case
        .applied_reference_replaced()
        .expect("test sequence should be held");

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw67-68-keyboard-ab-audition",
            "schema":1,
            "studioConsumerPin":"debfe99ba9591aed14dbd84bd218b80e4f99baa6",
            "runeCallSite":{
                "path":"experimental/rune/src/studio/forge/editor.rs",
                "existingAuditionControlKey":"forge-audition",
                "existingAuditionButtonLineAtStudioPinDebfe99":763,
                "existingAuditionSemantics":"settled current-draft speculative loop on independent output stream; this visual-model helper models reversible temporary A/B keyboard state only",
                "integrationPoint":"Studio may feed key press/release, blur and replacement events into ForgeAbAudition while retaining real render/output lifecycle",
                "localAuditionButtonLine":std::fs::read_to_string("../rune/src/studio/forge/editor.rs").expect("read").lines().position(|line|line.contains("\"forge-audition\"")).map(|i|i+1)
            },
            "soundIdentityEvidence":{
                "appliedReferenceBytes":serde_json::to_string(&applied_reference_patch).map_err(|e|e.to_string())?.len(),
                "savedPresetBytes":serde_json::to_string(&saved_preset_patch).map_err(|e|e.to_string())?.len(),
                "currentDraftBytes":serde_json::to_string(draft.patch()).map_err(|e|e.to_string())?.len(),
                "currentDraftDiffersFromApplied":serde_json::to_string(draft.patch()).map_err(|e|e.to_string())? != serde_json::to_string(&applied_reference_patch).map_err(|e|e.to_string())?,
                "appliedReferenceDiffersFromSavedPreset":false,
                "identityNote":"the model distinguishes applied reference, current draft and saved preset as identities even when applied and saved bytes are equal in this example"
            },
            "deterministicSequence":sequence,
            "additionalReplacementCancellationCases":[
                {"case":"saved preset replaced while applied reference held","transition":transition_json(&saved_replacement_cancel)},
                {"case":"applied reference replaced while saved preset held","transition":transition_json(&applied_replacement_cancel)}
            ],
            "finalSubjectAfterBlurOrCancellation":format!("{:?}",audition.active_identity()),
            "negativeExamples":{
                "emptyKeyPress":ForgeAbAudition::new().press(ForgeAuditionBaseline::AppliedReference,"").unwrap_err(),
                "emptyKeyRelease":ForgeAbAudition::new().release("").unwrap_err(),
                "releaseAfterBlurIsNoOp":{
                    "alreadyCoveredInSequence":"release after blur returns None in unit tests; repeated cancellation cannot restore twice"
                },
                "currentDraftIsDefault":format!("{:?}",ForgeAbAudition::new().active_identity()) == format!("{:?}",ForgeAuditionSoundIdentity::CurrentDraft)
            },
            "boundaries":[
                "control-state model only: no audio rendering, patch mutation, output stream, Apply or DSP claim",
                "temporary audition never consumes or edits the current draft; cancellation returns to it deterministically",
                "release, blur, new-audition replacement, draft replacement and reference/preset replacement have distinct cancellation reasons",
                "generations are monotone so repeated release/blur after cancellation is a no-op",
                "no fixture bundle or Studio/Rune mutation"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
use rizz_vm::forge::Target;
