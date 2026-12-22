use rizz_core::{DeviceId, TrackId};
use rizz_forge_visual_model::{
    FactoryDraftComparisonError, compare_ambiguous_user_names_by_source,
    compare_factory_patch_to_draft, forge_stable_source_identity,
};
use rizz_vm::forge::{Draft, Preset, Target};
use serde_json::json;

fn main() -> Result<(), String> {
    let left_target = Target {
        track: TrackId::from_u128(6301),
        slot: DeviceId::from_u128(6401),
        revision: 1,
    };
    let right_target = Target {
        track: TrackId::from_u128(6302),
        slot: DeviceId::from_u128(6402),
        revision: 1,
    };
    let ambiguous = compare_ambiguous_user_names_by_source("My Bass", &left_target, &right_target)?;
    let revision_changed = Target {
        revision: 99,
        ..left_target
    };

    let factory = Preset::from_factory(
        rizz_dsp::forge::presets::find("Gold Finch").ok_or("missing factory Gold Finch")?,
    )?;
    let mut draft = Draft::new(left_target, factory.patch)?;
    draft.set_plain("filter1.cutoff", 8000.0)?;
    draft.set_plain("osc1.pos", 0.72)?;
    let before_patch = serde_json::to_string(draft.patch()).map_err(|e| e.to_string())?;
    let before_revision = draft.edit_revision();
    let missing = compare_factory_patch_to_draft("Missing Factory", &draft, 64).unwrap_err();
    let missing_message = match &missing {
        FactoryDraftComparisonError::UnknownFactory(message) => message.clone(),
        other => {
            return Err(format!(
                "missing factory produced wrong typed error: {other:?}"
            ));
        }
    };
    let after_patch = serde_json::to_string(draft.patch()).map_err(|e| e.to_string())?;

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw63-72-fallbacks",
            "schema":1,
            "studioConsumerPin":"debfe99ba9591aed14dbd84bd218b80e4f99baa6",
            "ambiguousUserNames":{
                "displayName":ambiguous.display_name,
                "leftSourceIdentity":ambiguous.left_source_identity,
                "rightSourceIdentity":ambiguous.right_source_identity,
                "displayNamesAmbiguous":ambiguous.display_names_ambiguous,
                "stableSourcesDistinct":ambiguous.stable_sources_distinct,
                "comparisonIdentityKey":ambiguous.comparison_identity_key,
                "compactText":ambiguous.compact_text,
                "accessibleText":ambiguous.accessible_text,
                "revisionIsNotSourceIdentity":forge_stable_source_identity(&left_target)==forge_stable_source_identity(&revision_changed),
                "sameStableSourceIsNotDistinct":compare_ambiguous_user_names_by_source("My Bass",&left_target,&revision_changed)?.stable_sources_distinct
            },
            "unavailableFactoryReference":{
                "typedError":"UnknownFactory",
                "message":missing_message,
                "patchBytesUnchanged":before_patch==after_patch,
                "revisionUnchanged":draft.edit_revision()==before_revision,
                "liveEditsRetained":(draft.plain("filter1.cutoff").unwrap_or_default()-8000.).abs()<0.01 && (draft.plain("osc1.pos").unwrap_or_default()-0.72).abs()<0.001,
                "revision":draft.edit_revision()
            },
            "boundaries":[
                "TrackId/DeviceId are canonical stable save/load identities; Target.revision is a document-generation guard and is excluded",
                "ambiguous display names remain presentation metadata and never decide comparison identity by themselves",
                "unknown factory reference fails before comparison and cannot consume or mutate the live draft",
                "fallback evidence only; no fixture bundle, Studio/Rune mutation or audio claim"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
