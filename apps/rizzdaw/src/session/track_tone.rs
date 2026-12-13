//! Native track voices are opt-in. Keep the stored MIDI recipes playable by
//! every existing renderer; WAVs (possibly shared) are never edited in place.
use super::{
    ActionResult, CommandId, DocumentController, EditCommand, ModelAction, Session, UiModel,
};
use crate::{
    midi::{MidiStudio, Tone},
    studio::pattern,
};
use rizz_core::{Clip, Document, Passthrough, Track, TrackId};
use serde_json::{Value, json};

pub(super) const KEY: &str = "org.rizzdaw.instrument";
const UNSUPPORTED: &str = "Unsupported track instrument · original data retained";

fn fields(track: &Track) -> Result<Value, String> {
    let data: Value = serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))
        .map_err(|_| UNSUPPORTED)?;
    if !data.is_object() {
        return Err(UNSUPPORTED.into());
    }
    Ok(data)
}

fn decode(data: &Value) -> Result<Option<Tone>, String> {
    let Some(voice) = data.get(KEY) else {
        return Ok(None);
    };
    if voice["version"].as_u64() != Some(1)
        || voice["instrument"] != "synth"
        || voice.as_object().is_none_or(|v| v.len() != 3)
    {
        return Err(UNSUPPORTED.into());
    }
    serde_json::from_value(voice["tone"].clone())
        .map(Some)
        .map_err(|_| UNSUPPORTED.into())
}

pub(crate) fn assigned(doc: &Document, id: TrackId) -> Result<Option<Tone>, String> {
    let track = doc.track(id).ok_or("MIDI destination was removed")?;
    decode(&fields(track)?)
}

fn retone(clip: &Clip, tone: Tone) -> Result<Option<Passthrough>, String> {
    let Some(text) = clip.passthrough().as_json() else {
        return Ok(None);
    };
    let mut data: Value = serde_json::from_str(text).map_err(|_| "Invalid clip metadata")?;
    if data[pattern::KEY]["instrument"] != "synth" {
        return Ok(None);
    }
    let mut midi = MidiStudio::default();
    pattern::restore(&mut midi, &data).map_err(|e| format!("{} · {e}", clip.name()))?;
    if midi.tone() == tone {
        return Ok(None);
    }
    data[pattern::KEY]["midi"]["tone"] = json!(tone);
    let encoded = data.to_string();
    // Above this limit the engine would fall back to the old WAV instead.
    if encoded.len() > 1024 * 1024 {
        return Err("MIDI clip metadata exceeds 1 MiB".into());
    }
    Ok(Some(Passthrough::from_json(encoded)))
}

impl Session {
    /// A single project undo step, including the assignment on an empty track.
    /// Unlinking keeps the current voices and restores independent clip editing.
    pub(crate) fn set_track_tone(&mut self, id: TrackId, tone: Option<Tone>) -> Result<(), String> {
        if self.read_only
            || self.waiting.is_some()
            || self.editor.undo_stack().in_gesture()
            || self.is_saving()
            || self.media.importing()
        {
            return Err("Cannot change track tone while locked or editing".into());
        }
        let track = self.document().track(id).ok_or("Missing MIDI track")?;
        rizz_engine::freeze::ensure_editable(track)?;
        let mut data = fields(track)?;
        let current = decode(&data)?;
        if let Some(voice) = tone {
            data[KEY] = json!({"version":1,"instrument":"synth","tone":voice});
        } else if current.is_some() {
            if let Some(fields) = data.as_object_mut() {
                fields.remove(KEY);
            }
        } else {
            return Ok(());
        }
        data.sort_all_objects();
        if self.editor.edit_recipes(
            "Set track tone",
            id,
            Passthrough::from_json(data.to_string()),
            |clip| match tone {
                Some(tone) => retone(clip, tone),
                None => Ok(None),
            },
        )? {
            self.audio.rebuild = true;
        }
        Ok(())
    }
}

/// Inherit the destination voice when a clip arrives through Arrange instead
/// of Studio. Stage both changes before publishing, even inside a drag gesture.
pub(super) fn apply(editor: &mut DocumentController, action: &ModelAction) -> ActionResult {
    use ModelAction as A;
    let target = match action {
        A::Edit(
            EditCommand::AddClip { track, .. }
            | EditCommand::PasteClips { track, .. }
            | EditCommand::MoveClip {
                to_track: Some(track),
                ..
            },
        ) => Some(*track),
        A::Paste { .. } | A::Command(CommandId::Paste) => editor
            .selection()
            .track
            .or_else(|| editor.document().tracks().first().map(|t| t.id())),
        _ => None,
    };
    let Some(track) = target.and_then(|id| editor.document().track(id)) else {
        return editor.apply(action.clone());
    };
    let Ok(Some(tone)) = decode(&fields(track)?) else {
        return editor.apply(action.clone());
    };
    let mut next = editor.clone();
    let gesture = !next.undo_stack().in_gesture();
    if gesture {
        let label = match action {
            A::Edit(cmd) => cmd.label(),
            _ => "Paste",
        };
        next.apply(A::BeginGesture(label.into()))?;
    }
    let result = next.apply(action.clone())?;
    let incoming = match action {
        A::Edit(EditCommand::AddClip { clip, .. }) => vec![clip.id()],
        A::Edit(EditCommand::MoveClip { clip, .. }) => vec![*clip],
        A::Edit(EditCommand::PasteClips { new_ids, .. }) => new_ids.clone(),
        _ => next.selection().clips.clone(),
    };
    next.edit_recipes(
        "Inherit track tone",
        track.id(),
        track.passthrough().clone(),
        |clip| {
            if incoming.contains(&clip.id()) {
                retone(clip, tone)
            } else {
                Ok(None)
            }
        },
    )?;
    if gesture {
        next.apply(A::EndGesture)?;
    }
    *editor = next;
    Ok(result)
}
