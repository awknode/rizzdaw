//! Worker-side source rendering and atomic clip replacement. The original
//! backing stays in the pool for other clips, clipboard and undo snapshots.
use super::*;
use rizz_engine::freeze::{
    ensure_editable, ensure_linked_print, has_pattern, render_with_fx, store, thaw_with_fx,
};
use rizz_engine::midi_fx::Resolved;
use rizz_ui::model::linked;
pub(crate) mod forge;

fn group(clip: &Clip) -> Option<ClipId> {
    let text = clip
        .passthrough()
        .as_json()
        .filter(|s| s.contains(linked::KEY))?;
    let data: serde_json::Value = serde_json::from_str(text).ok()?;
    data[linked::KEY]["group"].as_str()?.parse().ok()
}

fn reused(media: &MediaRef) -> Decoded {
    Decoded {
        paged: None,
        media: media.clone(),
        bins: vec![],
        name: String::new(),
        warnings: vec![],
        generated: Unpublished(None),
    }
}

fn map(doc: &Document, clip: &Clip) -> Result<ConstantTempoMap, String> {
    let media = doc
        .media()
        .get(&clip.media())
        .ok_or("Missing media reference")?;
    ConstantTempoMap::new(doc.tempo(), media.native_rate()).map_err(|e| e.to_string())
}

// Validate each group before the first file write, including when the first
// print ends up matching the existing backing. Never split a link on thaw.
fn check_links(
    doc: &Document,
    track: TrackId,
    active: &std::collections::HashSet<ClipId>,
    fx: &Resolved,
) -> Result<(), String> {
    if active.is_empty() {
        return Ok(());
    }
    let mut groups = std::collections::BTreeMap::<ClipId, Vec<&Clip>>::new();
    for clip in doc.track(track).ok_or("Missing track")?.clips() {
        if let Some(id) = group(clip).filter(|id| active.contains(id)) {
            groups.entry(id).or_default().push(clip);
        }
    }
    for copies in groups.values().filter(|v| v.len() > 1) {
        let first = copies[0];
        let recipe = |clip: &Clip| -> Result<serde_json::Value, String> {
            let mut data: serde_json::Value = serde_json::from_str(
                clip.passthrough()
                    .as_json()
                    .ok_or("Missing linked recipe")?,
            )
            .map_err(|e| e.to_string())?;
            data.get_mut(pattern::KEY)
                .map(serde_json::Value::take)
                .ok_or_else(|| {
                    "Unlink MIDI copies from ordinary audio before freezing this track.".into()
                })
        };
        let original = recipe(first)?;
        for copy in &copies[1..] {
            if recipe(copy)? != original {
                return Err(
                    "Linked MIDI patterns differ. Unlink them before freezing this track.".into(),
                );
            }
        }
        ensure_linked_print(copies, &map(doc, first)?, fx)?;
    }
    Ok(())
}

impl Media {
    pub(crate) fn freeze_track(
        &mut self,
        doc: Arc<Document>,
        id: TrackId,
        folder: PathBuf,
        audio: &Audio,
    ) -> Result<(), String> {
        if self.importing() {
            return Err("Finish the pending import first".into());
        }
        let track = doc.track(id).ok_or("Select a MIDI track")?;
        ensure_editable(track)?;
        let fx = Resolved::read(&doc, track)?;
        let clips: Vec<_> = track
            .clips()
            .iter()
            .filter(|c| has_pattern(c))
            .cloned()
            .collect();
        let count = clips.len();
        if count == 0 {
            return Err("Select a track with native MIDI clips".into());
        }
        // Freezing only one side of a cross-track group could leave the
        // restored instances pointing at different media after a tempo edit.
        let groups: std::collections::HashSet<_> = clips.iter().filter_map(|c| group(c)).collect();
        if !groups.is_empty()
            && doc
                .tracks()
                .iter()
                .filter(|lane| lane.id() != id)
                .flat_map(|lane| lane.clips())
                .any(|c| group(c).is_some_and(|g| groups.contains(&g)))
        {
            return Err("Unlink MIDI copies on other tracks before freezing this track.".into());
        }
        let snapshot = doc.clone();
        let loaded = self.loaded_paths.clone();
        let cache = audio.cache.clone();
        let peaks = self.peaks.clone();
        let rate = audio.rate();
        let worker = thread::Builder::new()
            .name("freeze-track".into())
            .spawn(move || {
                if let Err(message) = check_links(&snapshot, id, &groups, &fx) {
                    return vec![Err((None, message))];
                }
                let mut results = Vec::with_capacity(count);
                let mut remaining = 24_000_000;
                let mut linked = std::collections::HashMap::new();
                for clip in clips {
                    let mut render = || -> Result<Decoded, String> {
                        let key = group(&clip);
                        if let Some(key) = &key
                            && let Some(file) = linked.get(key)
                        {
                            return Ok(reused(file));
                        }
                        let map = map(&snapshot, &clip)?;
                        let frames = render_with_fx(&clip, &map, remaining, &fx)?;
                        let cost = frames.len().max(
                            (frames.len() as u64 * u64::from(rate) / u64::from(map.sample_rate()))
                                as usize,
                        );
                        remaining = remaining
                            .checked_sub(cost)
                            .ok_or("Freeze too large. Split the track first.")?;
                        let folder = std::path::absolute(&folder).map_err(|e| e.to_string())?;
                        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
                        let path = folder.join(format!("Freeze {}.wav", uuid::Uuid::new_v4()));
                        crate::studio::write_print(&path, &frames, map.sample_rate())?;
                        let generated = Unpublished(Some(path.clone()));
                        drop(frames);
                        // Re-freezing unchanged MIDI must not grow the media pool.
                        // Compare both files, not just cached metadata: a WAV may
                        // have been replaced since opening the project.
                        if let Some(old) = snapshot.media().get(&clip.media())
                            && let Some(previous) = loaded.get(&clip.media())
                            && let Ok(hash) = rizz_media::hash_file(&path)
                            && &rizz_media::to_hex(&hash) == old.content_hash()
                            && rizz_media::hash_file(previous).is_ok_and(|h| h == hash)
                        {
                            if let Some(key) = key {
                                linked.insert(key, old.as_ref().clone());
                            }
                            return Ok(reused(old));
                        }
                        let options = ImportOptions {
                            media_id: None,
                            engine_rate: Some(rate),
                            peaks: Some(peaks.clone()),
                            cache: None,
                        };
                        let mut file = decode(&path, None, options, &cache)?;
                        file.generated = generated;
                        if let Some(key) = key {
                            linked.insert(key, file.media.clone());
                        }
                        Ok(file)
                    };
                    match render() {
                        Ok(file) => results.push(Ok(file)),
                        Err(e) => {
                            results.push(Err((None, e)));
                            break;
                        }
                    }
                }
                results
            })
            .map_err(|e| e.to_string())?;
        self.loading.push_back(Batch {
            drop: Some(DropAt::Freeze(doc, id)),
            locate: false,
            count,
            worker,
        });
        Ok(())
    }

    pub(crate) fn unfreeze_track(
        editor: &mut DocumentController,
        id: TrackId,
    ) -> Result<(), String> {
        let doc = editor.document();
        let track = doc.track(id).ok_or("Missing track")?;
        let fx = Resolved::read(doc, track)?;
        let mut clips = Vec::new();
        let mut changed = false;
        for c in track.clips() {
            let live = thaw_with_fx(c, &map(doc, c)?, &fx)?;
            changed |= live.is_some();
            clips.push(live.unwrap_or_else(|| (**c).clone()));
        }
        if !changed {
            return Err("Select a frozen track".into());
        }
        replace(editor, id, clips, &[], "Unfreeze Track")
    }
}

pub(super) fn finish(
    editor: &mut DocumentController,
    audio: &Audio,
    snapshot: &Arc<Document>,
    id: TrackId,
    results: Vec<DecodeResult>,
) -> Result<Vec<Decoded>, String> {
    let mut ready = vec![];
    let commit = || -> Result<(), String> {
        for result in results {
            ready.push(result.map_err(|(_, message)| message)?);
        }
        if !Arc::ptr_eq(editor.document(), snapshot) {
            return Err("Project changed while rendering. Freeze the track again.".into());
        }
        let track = snapshot.track(id).ok_or("Missing track")?;
        if forge::present(track) {
            let next = forge::toggle(snapshot, id)?;
            let label = if rizz_engine::freeze::is_frozen(track) {
                "Thaw Forge"
            } else {
                "Freeze Forge"
            };
            return editor.commit_routing(label, next);
        }
        let mut files = ready.iter();
        let mut clips = Vec::new();
        for c in track.clips() {
            clips.push(if has_pattern(c) {
                store(c, files.next().ok_or("Missing freeze audio")?.media.id())?
            } else {
                (**c).clone()
            });
        }
        replace(editor, id, clips, &ready, "Freeze Track")
    };
    let result = commit();
    ready.retain(|d| d.generated.0.is_some());
    if let Err(e) = result {
        for d in &ready {
            audio.cache.evict(d.media.id());
        }
        // Release the worker's unpublished files away from the UI thread.
        let _ = thread::Builder::new()
            .name("discard-freeze".into())
            .spawn(move || drop(ready));
        return Err(e);
    }
    Ok(ready)
}

// Reinsert in original order, including ties with ordinary audio. Stage all
// commands privately so any failure leaves history and selection untouched.
fn replace(
    editor: &mut DocumentController,
    track: TrackId,
    clips: Vec<Clip>,
    files: &[Decoded],
    label: &str,
) -> Result<(), String> {
    let mut next = editor.clone();
    next.apply(ModelAction::BeginGesture(label.into()))?;
    next.apply(ModelAction::Edit(EditCommand::DeleteClips {
        clips: clips.iter().map(Clip::id).collect(),
    }))?;
    for file in files.iter().filter(|d| d.generated.0.is_some()) {
        next.apply(ModelAction::Edit(EditCommand::AddMedia {
            media: file.media.clone(),
        }))?;
    }
    for clip in clips {
        next.apply(ModelAction::Edit(EditCommand::AddClip { track, clip }))?;
    }
    next.apply(ModelAction::EndGesture)?;
    next.apply(ModelAction::Select(editor.selection()))?;
    *editor = next;
    Ok(())
}
