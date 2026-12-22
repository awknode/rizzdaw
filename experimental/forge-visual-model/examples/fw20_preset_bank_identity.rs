use rizz_core::{DeviceId, TrackId};
use rizz_vm::forge::browser::{PresetBrowser, factory_browser_frame, factory_browser_view};
use rizz_vm::forge::{Draft, Preset, Target};
use serde_json::{Value, json};

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    }
}

fn factory_library() -> Result<Vec<Preset>, String> {
    rizz_dsp::forge::presets::ALL
        .iter()
        .map(Preset::from_factory)
        .collect()
}

fn bank(library: &[Preset], bank: &str) -> Vec<Preset> {
    library
        .iter()
        .filter(|preset| {
            rizz_dsp::forge::presets::find(&preset.name).is_some_and(|factory| factory.bank == bank)
        })
        .cloned()
        .collect()
}

fn named<'a>(library: &'a [Preset], name: &str) -> Result<&'a Preset, String> {
    library
        .iter()
        .find(|preset| preset.name == name)
        .ok_or_else(|| format!("missing {name}"))
}

fn draft_for(preset: &Preset) -> Result<Draft, String> {
    Draft::new(target(), preset.patch.clone())
}

fn match_names(browser: &PresetBrowser, presets: &[Preset]) -> Vec<String> {
    browser
        .matching_indices(presets)
        .into_iter()
        .map(|index| presets[index].name.clone())
        .collect()
}

fn library_index(library: &[Preset], name: &str) -> Option<usize> {
    library.iter().position(|preset| preset.name == name)
}

fn browser_snapshot(
    browser: &PresetBrowser,
    library: &[Preset],
    draft: &Draft,
) -> Result<Value, String> {
    let frame = factory_browser_frame(300., 240.)?;
    let view = factory_browser_view(browser, library, draft, frame);
    Ok(json!({
        "query":view.query,
        "statusText":view.status_text,
        "statusAccessibility":view.status_accessibility,
        "rowCount":view.rows.len(),
        "groupTitles":view.groups.iter().map(|group| group.title.clone()).collect::<Vec<_>>(),
        "groupRowCounts":view.groups.iter().map(|group| group.row_count).collect::<Vec<_>>(),
        "firstRows":view.rows.iter().take(4).map(|row| json!({
            "matchIndex":row.match_index,
            "libraryIndex":row.library_index,
            "focusOrder":row.focus_order,
            "name":row.name,
            "hierarchy":row.hierarchy,
            "metadataSummary":row.metadata_summary,
            "selected":row.selected,
            "cursor":row.cursor,
            "factory":row.factory,
        })).collect::<Vec<_>>(),
        "selectedRowNames":view.rows.iter().filter(|row|row.selected).map(|row|row.name.clone()).collect::<Vec<_>>(),
        "clearEnabled":view.clear.enabled,
        "clearRestoreMatchIndex":view.clear.restore_match_index,
    }))
}

fn main() -> Result<(), String> {
    let full = factory_library()?;
    let wobble = bank(&full, "Wobble");
    let bass = bank(&full, "Bass");
    let lead = bank(&full, "Lead");
    let mut wobble_bass = wobble.clone();
    wobble_bass.extend(bass.iter().cloned());
    let mut progressive = wobble_bass.clone();
    progressive.extend(lead.iter().cloned());
    let counts = json!({
        "fullFactory":full.len(),
        "wobblePartial":wobble.len(),
        "wobbleBassPartial":wobble_bass.len(),
        "leadPartial":lead.len(),
        "progressiveWobbleBassLead":progressive.len(),
    });

    let wobble1 = named(&full, "Wobble 1/8T")?;
    let copper = named(&full, "Copper Kite")?;
    let draft0 = draft_for(wobble1)?;
    let identity = json!({
        "copperKiteFullLibraryIndex":library_index(&full,"Copper Kite"),
        "copperKiteLeadPartialLibraryIndex":library_index(&lead,"Copper Kite"),
        "copperKiteProgressiveLibraryIndex":library_index(&progressive,"Copper Kite"),
        "wobbleFirstFullLibraryIndex":library_index(&full,"Wobble 1/8T"),
        "fullPatchEqualsLeadPartialPatch":named(&full,"Copper Kite")?.patch==named(&lead,"Copper Kite")?.patch,
        "fullMappingsEqualLeadPartialMappings":named(&full,"Copper Kite")?.mappings==named(&lead,"Copper Kite")?.mappings,
        "wobbleFullPatchEqualsWobblePartialPatch":named(&full,"Wobble 1/8T")?.patch==named(&wobble,"Wobble 1/8T")?.patch,
        "wobbleFullMappingsEqualWobblePartialMappings":named(&full,"Wobble 1/8T")?.mappings==named(&wobble,"Wobble 1/8T")?.mappings,
        "wobblePartialMappingCount":named(&wobble,"Wobble 1/8T")?.mappings.len(),
    });

    let mut query_browser = PresetBrowser::new();
    let query_counts = ["", "copper", "bank:\"Wobble\"", "bank:wobble", "genre:dubstep", "character:\"wide sweep\"", "dubstep wide sweep"]
        .into_iter()
        .map(|query| {
            query_browser.set_query(query);
            let names = match_names(&query_browser, &full);
            json!({"query":query,"count":names.len(),"firstNames":names.iter().take(6).cloned().collect::<Vec<_>>()})
        })
        .collect::<Vec<_>>();

    let mut absent_browser = PresetBrowser::new();
    absent_browser.set_query("copper");
    let absent_matches = match_names(&absent_browser, &wobble_bass);
    let present_matches = match_names(&absent_browser, &progressive);
    let partial_import_progression = json!({
        "query":"copper",
        "beforeLeadImportCount":absent_matches.len(),
        "beforeLeadImportNames":absent_matches,
        "afterLeadImportCount":present_matches.len(),
        "afterLeadImportNames":present_matches,
        "matchIndexAfterImport":0,
    });

    let mut stale = draft_for(wobble1)?;
    let stale_opening = stale.patch().clone();
    let mut stale_browser = PresetBrowser::new();
    stale_browser.set_query("copper");
    let stale_cursor = stale_browser.move_cursor(1, 1);
    let stale_error = stale_browser
        .choose_match_named(&mut stale, &wobble_bass, 0, "Copper Kite")
        .err();
    let stale_row_after_partial_removal = json!({
        "openingLibrary":"progressive/full conceptually had Copper Kite at match0",
        "cursorBefore":stale_cursor,
        "error":stale_error,
        "queryPreserved":stale_browser.query(),
        "cursorPreserved":stale_browser.cursor(),
        "draftPatchUnchanged":stale.patch()==&stale_opening,
        "draftNameUnchanged":stale.name()==draft0.name(),
    });

    let mut reversed = full.clone();
    reversed.reverse();
    let mut reorder_draft = draft_for(wobble1)?;
    let reorder_opening = reorder_draft.patch().clone();
    let mut reorder_browser = PresetBrowser::new();
    reorder_browser.set_query("bank:\"Wobble\"");
    let reordered_names = match_names(&reorder_browser, &reversed);
    let reorder_error = reorder_browser
        .choose_match_named(&mut reorder_draft, &reversed, 0, "Wobble 1/8T")
        .err();
    let stale_row_after_reorder = json!({
        "firstReorderedMatches":reordered_names.iter().take(4).cloned().collect::<Vec<_>>(),
        "error":reorder_error,
        "draftPatchUnchanged":reorder_draft.patch()==&reorder_opening,
        "queryPreserved":reorder_browser.query(),
        "cursorPreserved":reorder_browser.cursor(),
    });

    let mut select_draft = draft_for(wobble1)?;
    let mut select_browser = PresetBrowser::new();
    select_browser.set_query("copper");
    let selected = select_browser.choose_match_named(&mut select_draft, &lead, 0, "Copper Kite")?;
    let valid_selection = json!({
        "selectedName":selected.name,
        "draftName":select_draft.name(),
        "draftPatchEqualsLibraryEntry":select_draft.patch()==&copper.patch,
        "draftMappingsEqualLibraryEntry":select_draft.mappings(&[])==copper.mappings.as_slice(),
        "queryAfterSuccess":select_browser.query(),
        "cursorAfterSuccess":select_browser.cursor(),
        "selectionLibraryIndexUsed":0,
        "selectionMatchIndexUsed":0,
    });

    let mut lead_invalid = lead.clone();
    let valid_patch = copper.patch.clone();
    let broken_index = library_index(&lead_invalid, "Copper Kite").ok_or("missing copper")?;
    lead_invalid[broken_index] = Preset {
        name: "Copper Kite".into(),
        patch: json!({"version":1,"preset":"Copper Kite","set":{"osc1.pos":2.0}}),
        mappings: copper.mappings.clone(),
    };
    let mut invalid_draft = draft_for(wobble1)?;
    let invalid_opening = invalid_draft.patch().clone();
    let mut invalid_browser = PresetBrowser::new();
    invalid_browser.set_query("copper");
    let invalid_cursor = invalid_browser.move_cursor(1, 1);
    let invalid_error = invalid_browser
        .choose_match_named(&mut invalid_draft, &lead_invalid, 0, "Copper Kite")
        .err();
    let failed_validation = json!({
        "invalidEntryPatch":{"version":1,"preset":"Copper Kite","set":{"osc1.pos":2.0}},
        "validReferencePatch":valid_patch,
        "cursorBefore":invalid_cursor,
        "error":invalid_error,
        "draftPatchUnchanged":invalid_draft.patch()==&invalid_opening,
        "draftNameUnchanged":invalid_draft.name()==draft0.name(),
        "queryPreserved":invalid_browser.query(),
        "cursorPreserved":invalid_browser.cursor(),
        "selectionDidNotClearQuery":!invalid_browser.query().is_empty(),
    });

    let mut clear_browser = PresetBrowser::new();
    clear_browser.set_query("zzz-no-match");
    let restore_present = clear_browser.clear_query_to_selection(&full, "Copper Kite");
    let mut clear_partial_browser = PresetBrowser::new();
    clear_partial_browser.set_query("zzz-no-match");
    let restore_absent = clear_partial_browser.clear_query_to_selection(&lead, "Wobble 1/8T");
    let clear_restore = json!({
        "presentSelectionRestoreMatchIndex":restore_present,
        "presentRestoredRowName":restore_present.map(|index| full[index].name.clone()),
        "absentSelectionRestoreMatchIndex":restore_absent,
        "queriesCleared":[clear_browser.query().is_empty(),clear_partial_browser.query().is_empty()],
    });

    let browser_view_snapshot = browser_snapshot(&select_browser, &lead, &select_draft)?;
    let output = json!({
        "fixture":"fw20-preset-bank-identity",
        "schema":1,
        "source":"canonical rizz-vm PresetBrowser/Draft/factory metadata oracle; partial import is modeled by host-supplied library snapshots, no persistence/import implementation added",
        "libraryCounts":counts,
        "identity":identity,
        "queryMeasurements":query_counts,
        "partialImportProgression":partial_import_progression,
        "staleRowAfterPartialRemoval":stale_row_after_partial_removal,
        "staleRowAfterLibraryReorder":stale_row_after_reorder,
        "validSelection":valid_selection,
        "failedImportValidation":failed_validation,
        "clearRestore":clear_restore,
        "browserAfterValidSelection":browser_view_snapshot,
        "boundaries":[
            "preset identity is exact preset name plus exact expanded patch bytes and mappings; match or library indices are presentation positions, not durable identity",
            "partial imports are host-supplied library snapshots: rows can appear, disappear or reorder as banks complete, so row activation must validate both match index and expected name",
            "failed draft validation rejects the imported preset before mutation and preserves browser query/cursor for correction or cancellation",
            "a factory bank/name metadata match does not validate patch contents; validation occurs when selecting the expanded preset",
            "successful explicit selection clears query and cursor; keyboard preview semantics are separate",
            "this fixture does not implement filesystem import, persistence, overwrite, undo or asynchronous bank loading"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
