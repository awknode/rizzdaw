//! Explicit source links. A shared media ID alone never implies a link.
use super::*;
use rizz_core::{Clip, MediaRef, Passthrough, Samples};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

/// CR-002 clip field owned by the undoable document, not the legacy side map.
pub const KEY: &str = "org.rizzdaw.link";

fn fields(clip: &Clip) -> Result<Map<String, Value>, String> {
    serde_json::from_str(clip.passthrough().as_json().unwrap_or("{}"))
        .map_err(|e| format!("Invalid clip metadata: {e}"))
}

fn write(clip: Clip, data: Map<String, Value>) -> Clip {
    let payload = if data.is_empty() {
        Passthrough::default()
    } else {
        let mut value = Value::Object(data);
        value.sort_all_objects();
        Passthrough::from_json(value.to_string())
    };
    clip.with_passthrough(payload)
}

pub(super) fn group(clip: &Clip) -> Result<Option<ClipId>, String> {
    if clip
        .passthrough()
        .as_json()
        .is_none_or(|s| !s.contains(KEY))
    {
        return Ok(None);
    }
    let data = fields(clip)?;
    let Some(link) = data.get(KEY) else {
        return Ok(None);
    };
    if link["version"] == 1
        && link.as_object().is_some_and(|m| m.len() == 2)
        && let Some(id) = link["group"].as_str().and_then(|s| s.parse().ok())
    {
        return Ok(Some(id));
    }
    Err("Unsupported clip link metadata".into())
}

/// Linking or unlinking alone doesn't invalidate an open editor's draft.
#[must_use]
pub fn same_source(a: &Clip, b: &Clip) -> bool {
    if a.media() != b.media() {
        return false;
    }
    if a.passthrough() == b.passthrough() {
        return true;
    }
    let (Ok(mut left), Ok(mut right)) = (fields(a), fields(b)) else {
        return false;
    };
    left.remove(KEY);
    right.remove(KEY);
    left == right
}

// Stage replacements in their original slots: a covered clip must never
// jump in front of later clips at the same tick, even across linked tracks.
fn rewrite(
    doc: &mut Arc<Document>,
    mut update: impl FnMut(&Clip) -> Result<Option<Clip>, String>,
) -> Result<(), String> {
    let mut tracks = doc.tracks().to_vec();
    let mut changed = false;
    for track in &mut tracks {
        let mut clips = None;
        for (i, old) in track.clips().iter().enumerate() {
            if let Some(new) = update(old)? {
                clips.get_or_insert_with(|| track.clips().to_vec())[i] = Arc::new(new);
            }
        }
        if let Some(clips) = clips {
            *track = Arc::new((**track).clone().with_clips(clips));
            changed = true;
        }
    }
    if changed {
        *doc = Arc::new((**doc).clone().with_tracks(tracks));
    }
    Ok(())
}

fn detached(clip: &Clip) -> Result<Clip, String> {
    let mut data = fields(clip)?;
    data.remove(KEY);
    Ok(write(clip.clone(), data))
}

pub(super) fn detach_copies(doc: &mut Arc<Document>, ids: &[ClipId]) {
    let ids: HashSet<_> = ids.iter().copied().collect();
    // Only strip recognized links. Opaque future data still round trips.
    let _ = rewrite(doc, |c| {
        if ids.contains(&c.id()) && group(c).is_ok_and(|g| g.is_some()) {
            return detached(c).map(Some);
        }
        Ok(None)
    });
}

impl DocumentController {
    fn link_target(&self, id: ClipId) -> Result<(TrackId, &Clip), String> {
        if self.undo.in_gesture() {
            return Err("Finish the current edit first".into());
        }
        self.document()
            .tracks()
            .iter()
            .find_map(|t| t.clip(id).map(|c| (t.id(), c.as_ref())))
            .ok_or_else(|| "Clip no longer exists".into())
    }

    pub(super) fn repeat_linked(&mut self, id: ClipId, copies: u8) -> ActionResult {
        if !(1..=64).contains(&copies) {
            return Err("Choose 1–64 linked copies".into());
        }
        let (track, source) = self.link_target(id)?;
        let mut next = self.document().clone();
        let mut template = source.clone();
        if group(source)?.is_none() {
            let mut data = fields(source)?;
            data.insert(KEY.into(), json!({"version":1,"group":ClipId::new()}));
            template = write(template, data);
            rewrite(&mut next, |c| Ok((c.id() == id).then(|| template.clone())))?;
        }
        let mut start = template.start().get();
        for _ in 0..copies {
            start = start
                .checked_add(template.length().get())
                .ok_or("Repeat exceeds timeline")?;
            start
                .checked_add(template.length().get())
                .ok_or("Repeat exceeds timeline")?;
            let clip = template
                .clone()
                .with_id(ClipId::new())
                .with_start(Ticks(start))
                .map_err(|e| e.to_string())?;
            next =
                apply(&next, &EditCommand::AddClip { track, clip }).map_err(|e| e.to_string())?;
        }
        self.undo.push(
            if copies == 1 {
                "Linked copy"
            } else {
                "Repeat linked"
            },
            next,
        );
        self.after_document_change();
        Ok(None)
    }

    pub(super) fn unlink_clip(&mut self, id: ClipId) -> ActionResult {
        let (_, source) = self.link_target(id)?;
        let link = group(source)?.ok_or("Clip is not linked")?;
        let mut next = self.document().clone();
        let members: Vec<_> = next
            .tracks()
            .iter()
            .flat_map(|t| t.clips())
            .filter(|c| group(c) == Ok(Some(link)))
            .map(|c| c.id())
            .collect();
        rewrite(&mut next, |c| {
            if c.id() == id || (members.len() == 2 && members.contains(&c.id())) {
                return detached(c).map(Some);
            }
            Ok(None)
        })?;
        self.undo.push("Unlink clip", next);
        self.after_document_change();
        Ok(None)
    }

    /// Stage one new render and all linked instances as a single undo step.
    /// Pass `(previous full ticks, new full ticks)` and only the owned recipe
    /// field, or `None` for plain audio. The host checks the editor revision.
    ///
    /// # Errors
    /// A stale group, incompatible trim, fade, rate or media aborts the edit.
    pub fn replace_linked_source(
        &mut self,
        label: &str,
        id: ClipId,
        media: &MediaRef,
        recipe: Option<(&str, Value)>,
        (full, new_full): (Ticks, Ticks),
    ) -> Result<(), String> {
        let (_, source) = self.link_target(id)?;
        let link = group(source)?;
        let old_data = fields(source)?;
        if self
            .document()
            .media()
            .get(&source.media())
            .is_none_or(|m| m.native_rate() != media.native_rate())
        {
            return Err("Source sample rate changed".into());
        }
        let mut next = apply(
            self.document(),
            &EditCommand::AddMedia {
                media: media.clone(),
            },
        )
        .map_err(|e| e.to_string())?;
        rewrite(&mut next, |old| {
            if old.id() != id && (link.is_none() || group(old) != Ok(link)) {
                return Ok(None);
            }
            let mut data = fields(old)?;
            if old.media() != source.media() {
                return Err("Linked media changed. Unlink first.".into());
            }
            if let Some((key, value)) = &recipe {
                if !data.contains_key(*key) || data.get(*key) != old_data.get(*key) {
                    return Err("Linked pattern changed. Unlink first.".into());
                }
                data.insert((*key).into(), value.clone());
            }
            let length = if old.length() == full && old.source_offset() == Samples::ZERO {
                new_full
            } else if full == new_full {
                old.length()
            } else {
                return Err(
                    "Keep the same bar count for a trimmed clip or unlink it first.".into(),
                );
            };
            old.start()
                .get()
                .checked_add(length.get())
                .ok_or("Clip exceeds timeline")?;
            let clip = Clip::new(old.id(), media.id(), old.start(), length)
                .and_then(|c| c.with_source_offset(old.source_offset()))
                .and_then(|c| c.with_gain_db(old.gain_db()))
                .and_then(|c| c.with_fades(old.fade_in(), old.fade_out(), old.fade_shape()))
                .map_err(|e| e.to_string())?
                .with_color(old.color())
                .with_name(old.name());
            Ok(Some(write(clip, data)))
        })?;
        self.undo.push(label, next);
        self.after_document_change();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{FadeShape, Rgb, document::Blake3Hex};

    #[test]
    fn linked_rack_preserves_local_fields_and_rejects_partial_update() {
        const RACK: &str = "org.rizzdaw.rack";
        let (doc, track, id, _) = super::super::tests::one_clip_doc();
        let mut editor = DocumentController::new(doc);
        editor
            .apply(ModelAction::RepeatLinked {
                clip: id,
                copies: 1,
            })
            .unwrap();
        let peer = editor.document().tracks()[0].clips()[1].id();
        let mut doc = editor.document().clone();
        rewrite(&mut doc, |clip| {
            let mut data = fields(clip)?;
            data.insert(RACK.into(), json!({"swing":0}));
            data.insert("extra".into(), json!({"owner":clip.id()}));
            let mut local = clip.clone();
            if clip.id() == peer {
                local = local
                    .with_length(Ticks(3840))
                    .unwrap()
                    .with_source_offset(Samples(24000))
                    .unwrap()
                    .with_fades(Ticks(120), Ticks(480), FadeShape::Linear)
                    .unwrap()
                    .with_gain_db(Db::new(-6.).unwrap())
                    .unwrap()
                    .with_color(Some(Rgb::new(4, 5, 6)))
                    .with_name("Fill");
            }
            Ok(Some(write(local, data)))
        })
        .unwrap();
        let mut editor = DocumentController::new(doc.clone());
        let media = MediaRef::new(
            MediaId::new(),
            "drums.wav",
            Blake3Hex::new("b".repeat(64)).unwrap(),
            2,
            48000,
            384000,
        )
        .unwrap();
        let recipe = json!({"swing":20});
        let update = |e: &mut DocumentController, length| {
            e.replace_linked_source(
                "Update rack",
                id,
                &media,
                Some((RACK, recipe.clone())),
                (Ticks(15360), Ticks(length)),
            )
        };
        assert!(update(&mut editor, 7680).is_err());
        assert!(Arc::ptr_eq(editor.document(), &doc));
        assert_eq!(editor.undo_len(), 0);
        update(&mut editor, 15360).unwrap();
        let member = editor.document().track(track).unwrap().clip(peer).unwrap();
        assert_eq!(member.name(), "Fill");
        assert_eq!(member.color(), Some(Rgb::new(4, 5, 6)));
        assert_eq!(member.gain_db(), Db::new(-6.).unwrap());
        assert_eq!(member.source_offset(), Samples(24000));
        assert_eq!(
            (member.fade_in(), member.fade_out(), member.fade_shape()),
            (Ticks(120), Ticks(480), FadeShape::Linear)
        );
        for c in editor.document().tracks()[0].clips() {
            let data = fields(c).unwrap();
            assert_eq!(data["extra"]["owner"], json!(c.id()));
            assert_eq!(data[RACK], recipe);
            assert_eq!(c.media(), media.id());
        }
        editor.apply(ModelAction::Undo).unwrap();
        assert!(Arc::ptr_eq(editor.document(), &doc));
    }
}
