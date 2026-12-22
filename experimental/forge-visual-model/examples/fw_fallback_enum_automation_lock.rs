use rizz_forge_visual_model::{automation_lock_explanation, enum_choice_label_fallback};
use serde_json::json;

fn line(path: &str, needle: &str) -> usize {
    std::fs::read_to_string(path)
        .expect("read Rune source")
        .lines()
        .position(|line| line.contains(needle))
        .expect("find Rune call-site line")
        + 1
}

fn main() -> Result<(), String> {
    let retrigger = ["restart", "legato", "reset-to-zero"];
    let known = enum_choice_label_fallback("ENV1 retrigger", "legato", &retrigger)?;
    let unknown = enum_choice_label_fallback("ENV1 retrigger", "glide", &retrigger)?;
    let unlocked = automation_lock_explanation("filter1 cutoff", false, None)?;
    let locked_reason = automation_lock_explanation(
        "filter1 cutoff",
        true,
        Some("lane automation is playing back"),
    )?;
    let locked_fallback = automation_lock_explanation("filter1 cutoff", true, None)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "fixture":"fw-fallback-enum-automation-lock",
            "schema":1,
            "studioConsumerPin":"875754ee96447c7c7c05dc4c56e8f983c33d70ea",
            "runeCallSite":{
                "path":"experimental/rune/src/studio/forge/controls.rs",
                "function":"knob",
                "lineAtLocalRuneSource":line("../rune/src/studio/forge/controls.rs","fn knob("),
                "lineAtStudioPin875754":190,
                "readoutKeyPattern":"forge-deep-{key}",
                "integrationPoint":"use the fallback label/explanation only when host control state actually supplies an unknown enum or automation lock; no Rune edit made here"
            },
            "enumRows":[
                {
                    "case":"canonical-choice",
                    "canonical":known.canonical,
                    "compactText":known.compact_text,
                    "accessibleText":known.accessible_text
                },
                {
                    "case":"unknown-choice",
                    "canonical":unknown.canonical,
                    "compactText":unknown.compact_text,
                    "accessibleText":unknown.accessible_text
                }
            ],
            "automationRows":[
                {
                    "case":"unlocked",
                    "state":format!("{:?}",unlocked.state),
                    "fallbackReasonUsed":unlocked.fallback_reason_used,
                    "compactText":unlocked.compact_text,
                    "accessibleText":unlocked.accessible_text
                },
                {
                    "case":"locked-with-host-reason",
                    "state":format!("{:?}",locked_reason.state),
                    "reason":locked_reason.reason,
                    "fallbackReasonUsed":locked_reason.fallback_reason_used,
                    "compactText":locked_reason.compact_text,
                    "accessibleText":locked_reason.accessible_text
                },
                {
                    "case":"locked-fallback-reason",
                    "state":format!("{:?}",locked_fallback.state),
                    "fallbackReasonUsed":locked_fallback.fallback_reason_used,
                    "compactText":locked_fallback.compact_text,
                    "accessibleText":locked_fallback.accessible_text
                }
            ],
            "negativeExamples":{
                "emptyEnumChoices":enum_choice_label_fallback("ENV1 retrigger","restart",&[]).unwrap_err(),
                "lineBreakEnumValue":enum_choice_label_fallback("ENV1 retrigger","bad\nvalue",&retrigger).unwrap_err(),
                "emptyAutomationControl":automation_lock_explanation("",true,None).unwrap_err(),
                "unlockedWithReason":automation_lock_explanation("filter1 cutoff",false,Some("not valid")).unwrap_err()
            },
            "boundaries":[
                "control/UI-thread fallback copy only; no canonical enum acceptance, host automation policy or edit lock behavior is changed",
                "unknown choices are surfaced as unknown data without nearest-label substitution",
                "automation lock copy explains host-supplied state but does not decide or enforce locking",
                "no Studio/Rune/app/shared/DSP mutation"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
