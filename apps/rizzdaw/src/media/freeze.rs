//! Worker-side source rendering and atomic clip replacement. The original
//! backing stays in the pool for other clips, clipboard and undo snapshots.
use super::*;
use rizz_engine::freeze::{ensure_editable, has_pattern, render_native, store, thaw};
use rizz_ui::model::linked;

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
                let mut results = Vec::with_capacity(count);
                let mut remaining = 24_000_000;
                let mut linked = std::collections::HashMap::new();
                for clip in clips {
                    let mut render = || -> Result<Decoded, String> {
                        // A new backing must still be shared after unfreezing.
                        // Independent clips can have different instrument recipes
                        // even when they started with the same fallback audio.
                        let key = clip
                            .passthrough()
                            .as_json()
                            .filter(|s| s.contains(rizz_ui::model::linked::KEY))
                            .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
                            .map(|v| (clip.media(), v[pattern::KEY].to_string()));
                        if let Some(key) = &key
                            && let Some(file) = linked.get(key)
                        {
                            return Ok(reused(file));
                        }
                        let map = map(&snapshot, &clip)?;
                        let frames = render_native(&clip, &map, remaining)?;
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
                        let mut data: serde_json::Value = serde_json::from_str(
                            clip.passthrough()
                                .as_json()
                                .ok_or("Missing freeze recipe")?,
                        )
                        .map_err(|e| e.to_string())?;
                        file.media = rizz_persist::backing::rendered(
                            &file.media,
                            snapshot.tempo(),
                            data[pattern::KEY].take(),
                        )?;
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
        let mut clips = Vec::new();
        let mut changed = false;
        for c in track.clips() {
            let live = thaw(c, &map(doc, c)?)?;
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
