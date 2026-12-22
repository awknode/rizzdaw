use rizz_core::{DeviceId, TrackId};
use rizz_forge_visual_model::{
    ExternalLevelModulation, PatchComparisonChangedParameter, annotate_comparison_change_activity,
    filter_control_activity, oscillator_control_activity,
};
use rizz_vm::forge::modulation::RouteField;
use rizz_vm::forge::{Draft, Preset, Target};
use serde_json::{Value, json};

fn line(path: &str, needle: &str) -> usize {
    std::fs::read_to_string(path)
        .expect("read Rune source")
        .lines()
        .position(|line| line.contains(needle))
        .expect("find Rune call-site line")
        + 1
}

fn target() -> Target {
    Target {
        track: TrackId::from_u128(59),
        slot: DeviceId::from_u128(590),
        revision: 1,
    }
}

fn factory(name: &str) -> Result<Preset, String> {
    Preset::from_factory(
        rizz_dsp::forge::presets::find(name).ok_or_else(|| format!("missing factory {name}"))?,
    )
}

fn activity_json(row: rizz_forge_visual_model::ControlPathActivity) -> Value {
    json!({
        "key":row.key,
        "activity":row.activity.label(),
        "enableControl":row.enable_control,
        "reason":row.reason,
        "compactText":row.compact_text,
        "accessibleText":row.accessible_text
    })
}

fn main() -> Result<(), String> {
    let gold = factory("Gold Finch")?;
    let mut draft = Draft::new(target(), gold.patch)?;
    let osc1_level = draft.plain("osc1.level").ok_or("missing osc1 level")?;
    let osc2_level = draft.plain("osc2.level").ok_or("missing osc2 level")?;
    // Canonical v1 defaults are low/off; omitted scalar choices therefore do
    // not appear in `set` or `Draft::plain`. Read the real patch material and
    // apply those documented defaults only for absent fields.
    let filter1_mode = draft.patch()["set"]["filter1.mode"]
        .as_str()
        .unwrap_or("low")
        .to_owned();
    let filter2_mode = draft.patch()["set"]["filter2.mode"]
        .as_str()
        .unwrap_or("off")
        .to_owned();

    let active_osc1_pos =
        oscillator_control_activity("osc1.pos", osc1_level, ExternalLevelModulation::Absent)?;
    let inactive_osc2_pos =
        oscillator_control_activity("osc2.pos", osc2_level, ExternalLevelModulation::Absent)?;
    let osc2_level_enable =
        oscillator_control_activity("osc2.level", osc2_level, ExternalLevelModulation::Absent)?;
    let inactive_filter2_cutoff = filter_control_activity("filter2.cutoff", &filter2_mode)?;
    let filter2_mode_enable = filter_control_activity("filter2.mode", &filter2_mode)?;
    let active_filter1_cutoff = filter_control_activity("filter1.cutoff", &filter1_mode)?;

    let slot = draft.first_free_route_slot().ok_or("no free route slot")?;
    draft.set_route_present(slot, true)?;
    draft.set_route_field(slot, RouteField::Source, Some("lfo1"))?;
    draft.set_route_field(slot, RouteField::Destination, Some("osc2.level"))?;
    let unknown_after_real_route =
        oscillator_control_activity("osc2.pos", osc2_level, ExternalLevelModulation::Present)?;

    let comparison = PatchComparisonChangedParameter {
        key: "osc2.pos".into(),
        before: "0.25".into(),
        after: "0.75".into(),
    };
    let annotated_inactive = annotate_comparison_change_activity(&comparison, &inactive_osc2_pos)?;
    let annotated_unknown =
        annotate_comparison_change_activity(&comparison, &unknown_after_real_route)?;

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw59-60-active-path-activity",
            "schema":1,
            "studioConsumerPin":"9b31016a7ff912852fe770da1f05fde25b2a50dd",
            "runeCallSite":{
                "path":"experimental/rune/src/studio/forge/editor.rs",
                "function":"compare_surface",
                "lineAtLocalRuneSource":line("../rune/src/studio/forge/editor.rs","fn compare_surface("),
                "lineAtStudioPin9b31016":544,
                "readoutKeyPattern":"forge-compare-row-{key}",
                "integrationPoint":"prefix or annotate compare rows with active-path badges in the existing comparison surface; no Rune edit made here"
            },
            "realDefaults":{
                "factory":"Gold Finch",
                "osc1Level":osc1_level,
                "osc2Level":osc2_level,
                "filter1Mode":filter1_mode,
                "filter2Mode":filter2_mode,
                "addedRealRoute":{"slot":slot,"source":"lfo1","destination":"osc2.level"}
            },
            "classifications":[
                {"case":"osc1 position nonzero static level","row":activity_json(active_osc1_pos)},
                {"case":"osc2 position zero static level no external modulation","row":activity_json(inactive_osc2_pos)},
                {"case":"osc2 level enable control itself","row":activity_json(osc2_level_enable)},
                {"case":"osc2 position zero level with real route to level","row":activity_json(unknown_after_real_route)},
                {"case":"filter1 cutoff enabled low mode","row":activity_json(active_filter1_cutoff)},
                {"case":"filter2 cutoff off mode","row":activity_json(inactive_filter2_cutoff)},
                {"case":"filter2 mode enable control itself","row":activity_json(filter2_mode_enable)}
            ],
            "comparisonAnnotations":[
                {"case":"inactive osc2 position change","compactText":annotated_inactive.compact_text,"accessibleText":annotated_inactive.accessible_text},
                {"case":"unknown osc2 position change","compactText":annotated_unknown.compact_text,"accessibleText":annotated_unknown.accessible_text}
            ],
            "negativeExamples":{
                "unknownOscillator":oscillator_control_activity("osc3.pos",0.5,ExternalLevelModulation::Absent).unwrap_err(),
                "outOfRangeLevelStillHonest":oscillator_control_activity("osc1.pos",1.1,ExternalLevelModulation::Absent)?.activity.label(),
                "emptyFilterMode":filter_control_activity("filter1.cutoff","").unwrap_err(),
                "unknownFilterModeStillHonest":filter_control_activity("filter1.cutoff","surprise")?.activity.label()
            },
            "boundaries":[
                "activity is static comparison presentation, not proof that audio is currently audible",
                "zero oscillator level plus any present or unknown external level modulation is reported as unknown rather than falsely inactive",
                "filter mode is treated as active because it is the enable control even when currently off",
                "host automation outside the supplied projection remains unknown unless the caller supplies it",
                "no fixture bundle, Studio/Rune mutation or audition claim"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
