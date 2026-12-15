//! A verified print and its lane bank become editable together. Keep the
//! worker alive across reset so a late receipt can't race another render.
use super::*;
use rizz_core::Track;
use rizz_engine::{DspProcessorFactory, forge_node::lanes::Lanes};
use rizzdaw_cli::forge::ProjectForge;

type Output = Result<(Arc<Track>, Decoded), String>;

pub(super) struct Job {
    original: Arc<Document>,
    generation: u64,
    project: PathBuf,
    cancelled: bool,
    worker: JoinHandle<Output>,
}

impl Job {
    pub(super) fn cancel(&mut self) {
        self.cancelled = true;
    }
}

impl Media {
    pub(crate) fn print_forge_lanes(
        &mut self,
        editor: &DocumentController,
        audio: &Audio,
        project: PathBuf,
        owner: TrackId,
        lanes: Lanes,
    ) -> Result<(), String> {
        if self.pending() != 0 || editor.undo_stack().in_gesture() {
            return Err("Finish the current media operation or edit first".into());
        }
        let generation = editor.edit_generation().ok_or("No edit generation")?;
        let doc = editor.document().clone();
        let path = project.clone();
        let peaks = self.peaks.clone();
        let cache = audio.cache.clone();
        let rate = audio.rate();
        let worker = thread::Builder::new()
            .name("forge-automation".into())
            .spawn(move || {
                let dsp = DspProcessorFactory::new();
                let host = ProjectForge::new(&path, &rizz_persist::NoCodec, &dsp);
                let result = host
                    .automate(&doc, owner, &lanes)
                    .map_err(|e| e.to_string())?;
                let track = result.track(owner).ok_or("Missing rendered track")?;
                let [wrapper] = track.clips() else {
                    return Err("Missing printed score".into());
                };
                let media = result
                    .media()
                    .get(&wrapper.media())
                    .ok_or("Missing rendered media")?;
                let path = PathBuf::from(media.path_absolute());
                let pending = Unpublished(Some(path.clone()));
                let options = ImportOptions {
                    media_id: Some(media.id()),
                    engine_rate: Some(rate),
                    peaks: Some(peaks),
                    cache: None,
                };
                let mut decoded = decode(&path, Some(media), options, &cache)?;
                decoded.generated = pending;
                // Retain the print's verified relative path for Save As and Collect.
                decoded.media = (**media).clone();
                Ok((track.clone(), decoded))
            })
            .map_err(|e| e.to_string())?;
        self.forge = Some(Job {
            original: editor.document().clone(),
            generation,
            project,
            cancelled: false,
            worker,
        });
        Ok(())
    }

    pub(crate) fn poll_forge(
        &mut self,
        editor: &mut DocumentController,
        audio: &mut Audio,
        project: Option<&Path>,
    ) {
        let Some(job) = self.forge.as_mut() else {
            return;
        };
        job.cancelled |= project != Some(job.project.as_path())
            || editor.edit_generation() != Some(job.generation)
            || !Arc::ptr_eq(editor.document(), &job.original);
        if !job.worker.is_finished() || editor.undo_stack().in_gesture() {
            return;
        }
        let Some(job) = self.forge.take() else { return };
        let result = job
            .worker
            .join()
            .unwrap_or_else(|_| Err("Forge worker stopped".into()));
        let (track, file) = match result {
            Ok(pair) => pair,
            Err(e) => {
                if !job.cancelled {
                    self.notices.push(format!("Forge edit cancelled · {e}"));
                }
                return;
            }
        };
        let commit = if job.cancelled {
            Err("Project changed during Forge render".into())
        } else {
            editor.replace_forge_print(
                &job.original,
                job.generation,
                &track,
                &file.media,
                "Edit Forge Automation",
            )
        };
        if let Err(e) = commit {
            audio.cache.evict(file.media.id());
            self.notices.push(e);
            return;
        }
        self.register(editor, audio, file, false, false);
        self.resample(editor.document(), audio);
    }
}
