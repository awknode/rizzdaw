use rizz_core::edit::{self, EditCommand};
use rizz_core::undo::UndoStack;
use rizz_core::{
    Clip, ClipId, DeviceId, Document, MediaId, NativeInstrumentSlot, Passthrough, ProjectId,
    ProjectMeta, Rgb, Ticks, Track, TrackId,
};
use rizz_vm::forge::editor::SlotEditor;
use serde_json::{Value, json};
use std::sync::Arc;

const PATCH: &str = r#"{"set":{},"version":1}"#;
const REPLACEMENT: &str = r#"{"set":{"osc1.pos":0.25},"version":1}"#;

fn slot(id: DeviceId, patch: &str) -> NativeInstrumentSlot {
    NativeInstrumentSlot {
        id,
        enabled: true,
        patch_json: patch.into(),
    }
}

fn fixture() -> (Document, TrackId, ClipId, DeviceId) {
    let track_id = TrackId::new();
    let clip_id = ClipId::new();
    let device = DeviceId::new();
    let pattern = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{"version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":[{"start":0,"duration":480,"key":60,"velocity":100}]}}});
    let clip = Clip::new(clip_id, MediaId::new(), Ticks::ZERO, Ticks(3840))
        .unwrap()
        .with_passthrough(Passthrough::from_json(pattern.to_string()));
    let track = Track::new(track_id, "FW25 MIDI", Rgb::new(1, 2, 3))
        .with_native_instrument(Some(slot(device, PATCH)))
        .with_clip(clip.into());
    let meta = ProjectMeta::new(ProjectId::new(), "FW25", "2026-12-22T00:00:00Z", "0.0.0");
    (
        Document::new(meta).with_tracks(vec![track.into()]),
        track_id,
        clip_id,
        device,
    )
}

fn err<T>(result: Result<T, String>) -> Value {
    match result {
        Ok(_) => json!({"accepted":true,"error":null}),
        Err(error) => json!({"accepted":false,"error":error}),
    }
}

fn main() {
    let (doc, track_id, clip_id, device) = fixture();
    let doc = Arc::new(doc);
    let original_track = doc.track(track_id).unwrap().clone();
    let mut editor = SlotEditor::open(&original_track, 10).unwrap();
    editor.draft_mut().set_plain("osc1.pos", 0.75).unwrap();
    let opening_patch_json = original_track
        .native_instrument()
        .unwrap()
        .patch_json
        .clone();
    let opening_patch_value = editor.draft().original().clone();
    let original_request = editor.apply_request(&original_track, 10).unwrap();
    let edited_patch_value = editor.draft().patch().clone();

    let move_cmd = EditCommand::MoveClip {
        clip: clip_id,
        dx: Ticks(960),
        to_track: None,
    };
    let midi_changed = edit::apply(&doc, &move_cmd).unwrap();
    let midi_track = midi_changed.track(track_id).unwrap().clone();
    let midi_slot = midi_track.native_instrument().unwrap();

    let mut history = UndoStack::new(doc.clone());
    history.push(move_cmd.label(), midi_changed.clone());
    let undo_identical = history.undo().unwrap();
    let undo_track = undo_identical.track(track_id).unwrap().clone();
    let undo_slot = undo_track.native_instrument().unwrap();

    let replacement_same_id = edit::apply(
        &doc,
        &EditCommand::SetNativeInstrument {
            track: track_id,
            slot: Some(slot(device, REPLACEMENT)),
        },
    )
    .unwrap();
    let replacement_track = replacement_same_id.track(track_id).unwrap().clone();
    let replacement_slot = replacement_track.native_instrument().unwrap();
    let reopened_replacement = SlotEditor::open(&replacement_track, 12).unwrap();

    let wrong_id = DeviceId::new();
    let replacement_different_id = edit::apply(
        &doc,
        &EditCommand::SetNativeInstrument {
            track: track_id,
            slot: Some(slot(wrong_id, REPLACEMENT)),
        },
    );

    let output = json!({
        "fixture":"fw25-patch-identity-rebase",
        "schema":1,
        "source":"synthetic MIDI-pattern document using real rizz-core EditCommand/UndoStack identity semantics and rizz-vm SlotEditor validation",
        "opening":{
            "hostRevision":10,
            "patchJson":opening_patch_json,
            "cleanApplyRequestIsNone":original_request.is_none(),
            "draftEdit":"osc1.pos=0.75",
            "editedPatchDiffers":edited_patch_value!=opening_patch_value,
        },
        "midiOnlyMove":{
            "command":"MoveClip dx=960 same track",
            "documentChanged":midi_changed.as_ref()!=doc.as_ref(),
            "clipStartTicks":midi_track.clips()[0].start().get(),
            "sameDeviceId":midi_slot.id==device,
            "patchJsonBitEqual":midi_slot.patch_json==opening_patch_json,
            "patchValueEqual":serde_json::from_str::<Value>(&midi_slot.patch_json).unwrap()==opening_patch_value,
            "oldEditorAtNewRevision11":err(editor.apply_request(&midi_track,11)),
            "oldEditorIfHostIncorrectlyReusesRevision10":err(editor.apply_request(&midi_track,10)),
            "rebaseApiAvailable":false,
            "integrationConclusion":"MIDI-only movement preserves exact slot identity and patch bytes, so a host may rebind/reopen at its new revision after proving those identities; existing SlotEditor has no draft rebase API and the old session remains stale when the host revision advances",
        },
        "undoToIdentical":{
            "documentExactlyEqualToOpening":undo_identical.as_ref()==doc.as_ref(),
            "patchJsonBitEqual":undo_slot.patch_json==opening_patch_json,
            "clipStartTicks":undo_track.clips()[0].start().get(),
            "oldEditorAtOriginalRevision10":err(editor.apply_request(&undo_track,10)),
            "integrationConclusion":"undo restores bit-identical document/slot content in this synthetic case, but revision generation is host-owned; content identity alone does not authorize reuse of an old host revision",
        },
        "actualSlotReplacementSameId":{
            "commandAccepted":true,
            "sameDeviceId":replacement_slot.id==device,
            "patchJson":replacement_slot.patch_json,
            "patchDiffersFromOpening":replacement_slot.patch_json!=opening_patch_json,
            "oldEditorAtOriginalRevision10":err(editor.apply_request(&replacement_track,10)),
            "oldEditorAtNewRevision12":err(editor.apply_request(&replacement_track,12)),
            "reopenedRevision12OpeningDiffers":reopened_replacement.draft().original()!=&opening_patch_value,
            "integrationConclusion":"same-ID patch replacement is a real instrument edit, never a MIDI-only rebase; exact patch-string comparison rejects the old editor even before considering host revision policy",
        },
        "actualSlotReplacementDifferentId":{
            "commandAccepted":replacement_different_id.is_ok(),
            "errorPrefix":replacement_different_id.as_ref().err().map(|e|{
                let text=e.to_string();
                text.strip_suffix(&device.to_string()).unwrap_or(&text).to_string()
            }),
            "errorEndsWithOriginalDeviceId":replacement_different_id.as_ref().err().is_some_and(|e|e.to_string().ends_with(&device.to_string())),
            "openingDocumentUnchangedByFailedCommand":doc.track(track_id).unwrap().native_instrument().unwrap().patch_json==opening_patch_json,
        },
        "boundaries":[
            "rizz-core documents carry no host undo revision; revisions in this fixture are explicit host inputs to SlotEditor",
            "SlotEditor validates exact track id, host revision, enabled slot id and exact patch string; it does not inspect MIDI clips because they are outside patch identity",
            "a MIDI-only edit preserving patch bytes is a potential host rebase precondition, not an existing rebase implementation or permission to ignore revision advancement",
            "no conversion, print rendering, Studio mutation or user project access occurs"
        ]
    });
    println!("{}", serde_json::to_string_pretty(&output).unwrap());
}
