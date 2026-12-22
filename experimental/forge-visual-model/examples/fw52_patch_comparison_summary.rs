use rizz_core::{DeviceId, TrackId};
use rizz_forge_visual_model::{
    PatchComparisonChangedParameter, PatchComparisonContext, patch_comparison_summary,
};
use rizz_vm::forge::compare::DraftCompare;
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
        track: TrackId::from_u128(52),
        slot: DeviceId::from_u128(520),
        revision: 1,
    }
}

fn factory(name: &str) -> Result<Preset, String> {
    Preset::from_factory(
        rizz_dsp::forge::presets::find(name).ok_or_else(|| format!("missing factory {name}"))?,
    )
}

fn convert(
    context: PatchComparisonContext,
    draft: &Draft,
) -> Result<rizz_forge_visual_model::PatchComparisonSummary, String> {
    let mut compare = DraftCompare::new();
    compare.begin(draft)?;
    let view = compare.view(draft)?;
    let rows = view
        .changes
        .iter()
        .map(|row| PatchComparisonChangedParameter {
            key: row.key.to_owned(),
            before: row.loaded.clone(),
            after: row.draft.clone(),
        })
        .collect::<Vec<_>>();
    patch_comparison_summary(
        context,
        view.scalar_change_count,
        view.route_change_count,
        view.rate_pattern_change_count,
        view.preset_identity_changed,
        &rows,
    )
}

fn summary_json(
    case: &str,
    summary: rizz_forge_visual_model::PatchComparisonSummary,
    canonical_status: String,
) -> Value {
    json!({
        "case": case,
        "canonicalDraftCompareStatus": canonical_status,
        "compactText": summary.compact_text,
        "accessibleText": summary.accessible_text,
        "scalarChangeCount": summary.scalar_change_count,
        "routeChangeCount": summary.route_change_count,
        "ratePatternChangeCount": summary.rate_pattern_change_count,
        "presetIdentityChanged": summary.preset_identity_changed,
        "omittedScalarChangeCount": summary.omitted_scalar_change_count,
        "representationOnly": summary.representation_only,
        "detailRows": summary.changed_parameters.iter().map(|row| json!({
            "key": row.key,
            "before": row.before,
            "after": row.after
        })).collect::<Vec<_>>()
    })
}

fn main() -> Result<(), String> {
    let gold = factory("Gold Finch")?;
    let wobble = factory("Wobble 1/8T")?;

    let mut preset_switch = Draft::new(target(), gold.patch.clone())?;
    preset_switch.select(&wobble)?;
    let preset_summary = convert(PatchComparisonContext::PresetSelection, &preset_switch)?;
    let mut preset_compare = DraftCompare::new();
    preset_compare.begin(&preset_switch)?;
    let preset_status = preset_compare.view(&preset_switch)?.status_text;

    let mut before_undo = Draft::new(target(), gold.patch.clone())?;
    before_undo.set_plain("filter1.cutoff", 8000.0)?;
    before_undo.set_plain("osc1.pos", 0.8)?;
    let undo_snapshot = before_undo.patch().clone();
    let mut after_undo = Draft::new(target(), undo_snapshot)?;
    after_undo.set_plain("osc1.pos", 0.75)?;
    let undo_summary = convert(PatchComparisonContext::UndoRedo, &after_undo)?;
    let mut undo_compare = DraftCompare::new();
    undo_compare.begin(&after_undo)?;
    let undo_status = undo_compare.view(&after_undo)?.status_text;

    let unchanged = Draft::new(target(), gold.patch.clone())?;
    let unchanged_error =
        patch_comparison_summary(PatchComparisonContext::LoadedDraft, 0, 0, 0, false, &[])?;
    let invalid = patch_comparison_summary(
        PatchComparisonContext::UndoRedo,
        0,
        0,
        0,
        false,
        &[PatchComparisonChangedParameter {
            key: "osc1.pos".into(),
            before: "0.5".into(),
            after: "0.7".into(),
        }],
    )
    .unwrap_err();

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "fixture": "fw52-patch-comparison-summary",
            "schema":1,
            "studioConsumerPin":"875754ee96447c7c7c05dc4c56e8f983c33d70ea",
            "runeCallSite": {
                "path": "experimental/rune/src/studio/forge/editor.rs",
                "symbol": "compare_surface",
                "lineAtLocalRuneSource": line("../rune/src/studio/forge/editor.rs", "fn compare_surface("),
                "lineAtStudioPin875754": 544,
                "readoutKeyPattern": "forge-compare-surface"
            },
            "canonicalSource": {
                "calculation": "rizz_vm::forge::compare::DraftCompareView supplies descriptor-unit detail rows, scalar/route/rate-pattern counts and preset-identity state",
                "helperRole": "patch_comparison_summary adapts those canonical results into reusable compact/accessibility summaries for loaded draft, preset or undo contexts without reparsing patches"
            },
            "rows": [
                summary_json("preset-selection", preset_summary, preset_status),
                summary_json("undo-redo-snapshots", undo_summary, undo_status)
            ],
            "representationOnlyExample": {
                "compactText": unchanged_error.compact_text,
                "accessibleText": unchanged_error.accessible_text,
                "representationOnly": unchanged_error.representation_only
            },
            "unchangedDraftCompareAvailable": DraftCompare::new().begin(&unchanged)?,
            "negativeExamples": {
                "detailRowsExceedCount": invalid,
                "emptyRowText": patch_comparison_summary(PatchComparisonContext::LoadedDraft,1,0,0,false,&[PatchComparisonChangedParameter{key:"osc1.pos".into(),before:"".into(),after:"1".into()}]).unwrap_err()
            },
            "boundaries": [
                "control/UI-thread presentation only; canonical DraftCompare remains the descriptor-aware difference calculation",
                "helper does not parse patches, execute undo, mutate drafts or alter Studio/Rune",
                "detail rows are bounded by the caller; omitted scalar differences remain explicit in counts"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
