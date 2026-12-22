use rizz_core::{DeviceId, TrackId};
use rizz_forge_visual_model::{
    ControlRestoreError, explain_control_restore_lock, restore_original_control,
};
use rizz_vm::forge::{Draft, Preset, Target};
use serde_json::json;

fn restore_json(row: &rizz_forge_visual_model::PerControlRestore) -> serde_json::Value {
    json!({
        "key":row.key,
        "beforeValue":row.before_value,
        "restoredValue":row.restored_value,
        "changed":row.changed,
        "editRevisionBefore":row.edit_revision_before,
        "editRevisionAfter":row.edit_revision_after,
        "originalValueMatches":row.original_value_matches,
        "representationResidue":row.representation_residue,
        "compactText":row.compact_text,
        "accessibleText":row.accessible_text
    })
}

fn main() -> Result<(), String> {
    let target = Target {
        track: TrackId::from_u128(69),
        slot: DeviceId::from_u128(690),
        revision: 1,
    };
    let factory = Preset::from_factory(
        rizz_dsp::forge::presets::find("Gold Finch").ok_or("missing factory Gold Finch")?,
    )?;
    let mut draft = Draft::new(target, factory.patch.clone())?;
    draft.set_plain("filter1.cutoff", 8000.0)?;
    draft.set_plain("osc1.pos", 0.72)?;
    draft.set_plain("osc2.pos", 0.75)?;
    let initial_revision = draft.edit_revision();

    let cutoff_restore = restore_original_control(&mut draft, "filter1.cutoff")
        .map_err(|error| error.to_string())?;
    let osc2_restore =
        restore_original_control(&mut draft, "osc2.pos").map_err(|error| error.to_string())?;
    let noop_revision = draft.edit_revision();
    let osc2_noop =
        restore_original_control(&mut draft, "osc2.pos").map_err(|error| error.to_string())?;
    let unknown_error = match restore_original_control(&mut draft, "unknown.control") {
        Err(ControlRestoreError::UnknownControl(message)) => message,
        other => return Err(format!("unknown restore did not fail closed: {other:?}")),
    };

    let mut inactive_draft = Draft::new(target, factory.patch)?;
    inactive_draft.set("mode", json!("mono"))?;
    inactive_draft.set_plain("glide.time", 0.0)?;
    let inactive_before = inactive_draft.value("glide.trigger");
    let inactive_revision = inactive_draft.edit_revision();
    let inactive_error = match restore_original_control(&mut inactive_draft, "glide.trigger") {
        Err(ControlRestoreError::InactiveVoiceLane(message)) => message,
        other => return Err(format!("inactive restore did not fail closed: {other:?}")),
    };
    let inactive_lock =
        explain_control_restore_lock(&inactive_draft, "glide.trigger", true, false)?;
    let writable_lock = explain_control_restore_lock(&draft, "osc1.pos", true, true)?;
    let busy_lock = explain_control_restore_lock(&draft, "osc1.pos", false, false)?;

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw69-70-per-control-restore",
            "schema":1,
            "studioConsumerPin":"debfe99ba9591aed14dbd84bd218b80e4f99baa6",
            "runeCallSite":{
                "voiceLaneContractPath":"experimental/rune/src/studio/forge/vsection.rs",
                "inactiveLaneCommentLineAtStudioPinDebfe99":45,
                "automationTrackLockPath":"experimental/rune/src/studio/automation/mix.rs",
                "automationTrackLockLineAtStudioPinDebfe99":172,
                "editorBusyPath":"experimental/rune/src/studio/forge/editor.rs",
                "editorBusyLineAtStudioPinDebfe99":191,
                "coordination":"inactive cohesive voice lanes are inert across input; mixer automation track lock is explanatory context only because pinned Studio has no canonical per-control Forge automation lock"
            },
            "realDraft":{
                "factory":"Gold Finch",
                "initialEdits":["filter1.cutoff=8000Hz","osc1.pos=0.72","osc2.pos=0.75"],
                "initialRevision":initial_revision,
                "restores":[
                    {"case":"explicit original wire value","restore":restore_json(&cutoff_restore)},
                    {"case":"omitted original wire value exposes representation residue","restore":restore_json(&osc2_restore)},
                    {"case":"repeat restore is no-op","restore":restore_json(&osc2_noop)}
                ],
                "afterRestore":{
                    "filter1CutoffPhysical":draft.plain("filter1.cutoff"),
                    "osc1PosPhysical":draft.plain("osc1.pos"),
                    "osc2PosPhysical":draft.plain("osc2.pos"),
                    "revision":draft.edit_revision(),
                    "repeatNoopRevisionUnchanged":draft.edit_revision() == noop_revision,
                    "otherEditsUntouched":(draft.plain("osc1.pos").unwrap_or_default()-0.72).abs()<0.001
                }
            },
            "voiceAndAutomationLockExplanations":{
                "inactiveVoiceLane":{
                    "error":inactive_error,
                    "mutationPrevented":inactive_draft.value("glide.trigger") == inactive_before && inactive_draft.edit_revision() == inactive_revision,
                    "explanation":{
                        "canRestore":inactive_lock.can_restore,
                        "voiceLane":inactive_lock.voice_lane,
                        "voiceLaneActive":inactive_lock.voice_lane_active,
                        "voiceActivityText":inactive_lock.voice_activity_text,
                        "compactText":inactive_lock.compact_text,
                        "accessibleText":inactive_lock.accessible_text
                    }
                },
                "automationTrackLockContext":{
                    "canRestore":writable_lock.can_restore,
                    "automationTrackLocked":writable_lock.automation_track_locked,
                    "automationLockSupported":writable_lock.automation_lock_supported,
                    "accessibleText":writable_lock.accessible_text
                },
                "draftBusyOrSourceChanged":{
                    "canRestore":busy_lock.can_restore,
                    "editorWritable":busy_lock.editor_writable,
                    "accessibleText":busy_lock.accessible_text
                }
            },
            "negativeExamples":{
                "unknownControl":unknown_error,
                "inactiveVoiceLaneErrorIsTyped":true
            },
            "boundaries":[
                "restore uses canonical descriptors through Draft::value and validating Draft::set; unknown keys fail closed",
                "restore is semantic per control and leaves other edits untouched",
                "public Draft has no per-key omission-removal operation, so omitted original keys can leave disclosed representation residue after semantic restore",
                "inactive voice lanes refuse without mutation; automation track lock is explanatory context, not an invented Forge parameter lock",
                "no fixture bundle, Studio/Rune mutation, undo/document publication or audio claim"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
