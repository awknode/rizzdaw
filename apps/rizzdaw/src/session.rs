//! Real stable-ID UI projection and document lifecycle.

use crate::audio::Audio;
use crate::media::Media;
use crate::plugins::{Capture, Plugins};
use crate::project::{self, Recovery, Saved, Settings, Snapshot};
use crate::{AppOptions, AppPaths, SaveKind};
use rizz_core::edit::{DeviceTarget, EditCommand};
use rizz_core::{BuiltinKind, DeviceId, DeviceKind, Document, PluginInstanceId};
use rizz_persist::autosave::RecoveryOffer;
use rizz_persist::{Extensions, FileFormat};
use rizz_ui::keymap::CommandId;
use rizz_ui::model::{
    ActionResult, Activity, Banner, DocView, DocumentController, EngineStatusSnapshot,
    MeterReading, ModelAction, PeakAtlas, Selection, TransportCmd, UiModel,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const STUDIO: &str = "org.rizzdaw.studio";

pub mod arrange;
mod freeze;
mod fx;
pub mod lanes;
pub mod library;
mod live_params;
mod mix;
pub mod rack;
pub mod stretch;
pub(crate) mod track_tone;

#[cfg(test)]
mod paged_tests;
#[cfg(test)]
mod studio_tests;

#[test]
fn beat_import_is_guarded_atomic_and_scoped_to_one_print() {
    use rizz_engine::rack::Rack;
    use serde_json::{Value, json};

    fn settle(s: &mut Session) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while s.media.pending() > 0 {
            s.tick().unwrap();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = Session::new(&AppOptions {
        null_audio: true,
        paths: Some(AppPaths::under(root.path())),
        ..Default::default()
    })
    .unwrap();
    let path = root.path().join("beat.wav");
    let mut wav = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            sample_rate: 48000,
            channels: 1,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for _ in 0..1024 {
        wav.write_sample(0_i16).unwrap();
    }
    wav.finalize().unwrap();
    let rack = Rack::preset("house").unwrap();
    let mut invalid = rack.clone();
    invalid.pads[0].sound = "private.wav".into();
    assert!(s.import_beat(path.clone(), 0, invalid).is_err());
    s.read_only = true;
    assert!(s.import_beat(path.clone(), 0, rack.clone()).is_err());
    s.read_only = false;
    s.waiting = Some((Instant::now(), Request::Edit(Box::new(ModelAction::Undo))));
    assert!(s.import_beat(path.clone(), 0, rack.clone()).is_err());
    s.waiting = None;
    assert_eq!(s.media.pending(), 0);
    s.apply(ModelAction::ImportFiles {
        paths: vec![path.clone()],
        track: None,
        at_ticks: 0,
    })
    .unwrap();
    s.import_beat(path.clone(), 960, rack.clone()).unwrap();
    settle(&mut s);
    assert_eq!(s.undo_len(), 2);
    let tracks = s.document().tracks();
    assert!(tracks[0].clips()[0].passthrough().as_json().is_none());
    let clip = &tracks[1].clips()[0];
    assert_eq!(clip.start().get(), 960);
    assert_eq!(s.selection().clips, [clip.id()]);
    assert_eq!(s.media.loaded_paths.get(&clip.media()), Some(&path));
    let extra: Value = serde_json::from_str(clip.passthrough().as_json().unwrap()).unwrap();
    assert_eq!(extra, json!({"org.rizzdaw.rack":rack}));
    assert!(s.studio_data().is_none());
    s.apply(ModelAction::Undo).unwrap();
    assert_eq!(s.document().tracks().len(), 1);
    assert_eq!(s.document().media().len(), 1);
    let project = root.path().join("song.rizz");
    s.save_as(&project).unwrap();
    s.finish_save().unwrap();
    std::fs::write(&path, b"replaced").unwrap();
    s.open(&project).unwrap();
    assert!(s.media.loaded_paths.is_empty());
    settle(&mut s);
    assert!(s.media.loaded_paths.is_empty());
}

enum Request {
    Save(SaveKind, PathBuf),
    Edit(Box<ModelAction>),
}

struct Saving {
    // The worker's snapshot can have fresher plugin runtime metadata; track
    // the editor Arc which produced it for clean/dirty and undo identity.
    editor: Arc<Document>,
    extensions: Arc<Extensions>,
    located: std::collections::BTreeMap<rizz_core::MediaId, PathBuf>,
    worker: JoinHandle<Result<Saved, String>>,
}

/// The real application model. Audio must be dropped before Plugins.
pub struct Session {
    pub(crate) audio: Audio,
    pub(crate) plugins: Plugins,
    library: library::Library,
    pub(crate) media: Media,
    stretch_panel: stretch::Panel,
    editor: DocumentController,
    extensions: Arc<Extensions>,
    saved_extensions: Arc<Extensions>,
    studio_epoch: u64,
    failed_rebuild: Option<u64>,
    lanes: lanes::Editor,
    last_forge: Option<lanes::ForgeId>,
    source: Option<PathBuf>,
    saved: Option<Arc<Document>>,
    read_only: bool,
    pub(crate) paths: AppPaths,
    pub(crate) settings: Settings,
    saving: Option<Saving>,
    waiting: Option<(Instant, Request)>,
    last_save: Instant,
    recovery: Vec<RecoveryOffer>,
    editor_recovery: Recovery,
    pub(crate) notices: Vec<String>,
    pub(crate) requests: Vec<ModelAction>,
}

impl Session {
    pub fn new(options: &AppOptions) -> Result<Self, String> {
        if options.isolated_clap_files.is_some()
            && (options.paths.is_none() || options.scanner.is_none())
        {
            return Err("Isolated scanning requires a private profile and scanner".into());
        }
        let paths = match &options.paths {
            Some(paths) => paths.clone(),
            None => AppPaths::system()?,
        };
        let settings = Settings::load(&paths);
        let scanner = options.scanner.clone().unwrap_or_else(|| {
            std::env::current_exe()
                .unwrap_or_default()
                .with_file_name(format!("rizzdaw-cli{}", std::env::consts::EXE_SUFFIX))
        });
        let plugins = Plugins::new(
            paths.local.join("plugins"),
            scanner,
            &settings.plugin_folders,
            options.isolated_clap_files.clone(),
        )?;
        let audio = Audio::new(options.null_audio, &settings.audio)?;
        let media = Media::new(paths.local.join("cache/peaks"));
        let doc = project::untitled();
        let mut notices = Vec::new();
        let recovery = paths.scan().unwrap_or_else(|e| {
            tracing::warn!("Could not scan recovery folder: {e}");
            notices.push(format!("Could not scan recovery folder: {e}"));
            Vec::new()
        });
        let editor_recovery = Recovery::new(&paths, doc.meta().id);
        let extensions = Arc::new(Extensions::default());
        let mut s = Self {
            audio,
            plugins,
            library: library::Library::default(),
            media,
            stretch_panel: Default::default(),
            editor: DocumentController::new(doc.clone()),
            saved_extensions: extensions.clone(),
            extensions,
            studio_epoch: 1,
            failed_rebuild: None,
            lanes: lanes::Editor::default(),
            last_forge: None,
            source: None,
            saved: Some(doc),
            read_only: false,
            paths,
            settings,
            saving: None,
            waiting: None,
            last_save: Instant::now(),
            recovery,
            editor_recovery,
            notices,
            requests: vec![],
        };
        use crate::RecoveryPolicy;
        match options.recovery {
            RecoveryPolicy::Ask => {}
            RecoveryPolicy::Defer => s.recovery.clear(),
            RecoveryPolicy::Restore if !s.recovery.is_empty() => {
                s.restore_recovery()?;
                return Ok(s);
            }
            RecoveryPolicy::Restore => {}
            RecoveryPolicy::Discard => {
                s.discard_recovery()?;
                s.recovery.clear(); // defer unrelated offers, never batch-delete
            }
        }
        if s.recovery.is_empty()
            && let Some(path) = &options.project
        {
            s.open(path)?;
        }
        Ok(s)
    }

    pub fn document(&self) -> &Arc<Document> {
        self.editor.document()
    }

    /// Changes on editor replacement, even when reopening the same project.
    /// Save As and Collect keep the current editor and epoch.
    pub fn studio_epoch(&self) -> u64 {
        self.studio_epoch
    }

    pub(crate) fn edit_generation(&self) -> Option<u64> {
        self.editor.edit_generation()
    }

    pub(crate) fn commit_forge_patch(
        &mut self,
        request: rizz_ui::vm::forge::Request,
        convert: bool,
    ) -> Result<crate::media::PatchTicket, String> {
        if self.read_only() || self.is_saving() || self.waiting_on_plugins() {
            return Err("Finish saving or open an editable project to edit Forge".into());
        }
        let path = self
            .project_path()
            .ok_or("Save the project before editing Forge")?
            .to_owned();
        self.media
            .print_forge_patch(&self.editor, &self.audio, path, request, convert)
    }

    pub(crate) fn paged_source(
        &self,
        id: rizz_core::MediaId,
    ) -> Option<rizz_media::stream::Source> {
        self.audio.pages.source(id)
    }

    pub(crate) fn paged_generation(&self) -> u64 {
        self.audio.pages.generation
    }

    pub(crate) fn link_rebuild_failed(&self, generation: Option<u64>) -> bool {
        generation.is_some() && generation == self.failed_rebuild
    }

    pub(crate) fn import_pattern(
        &mut self,
        edit: crate::studio::pattern::Edit,
    ) -> Result<crate::studio::pattern::Pending, String> {
        if self.read_only || self.waiting.is_some() || self.editor.undo_stack().in_gesture() {
            return Err("Cannot edit clips while the project is locked or being edited".into());
        }
        self.media
            .import_pattern(edit, self.paths.local.join("Prints"), &self.audio)
    }

    pub(crate) fn stretch(
        &mut self,
        request: rizz_ui::views::arrange::Stretch,
    ) -> Result<(), String> {
        if self.read_only
            || self.waiting.is_some()
            || self.is_saving()
            || self.editor.undo_stack().in_gesture()
        {
            return Err(
                "Finish editing or saving and use a writable project to stretch audio.".into(),
            );
        }
        self.stretch_request(request)
    }

    /// The host interprets and versions this opaque project payload.
    pub fn studio_data(&self) -> Option<&serde_json::Value> {
        self.extensions.extensions.get(STUDIO)
    }

    /// Replace the Studio draft without an arrangement edit or plan rebuild.
    /// A pending writer retains the exact data it started with.
    pub fn set_studio_data(&mut self, value: serde_json::Value) -> Result<(), String> {
        if self.read_only {
            return Err(rizz_persist::project::READ_ONLY_BANNER.into());
        }
        if self.studio_data() != Some(&value) {
            Arc::make_mut(&mut self.extensions)
                .extensions
                .insert(STUDIO.into(), value);
            self.reconcile_extensions();
        }
        Ok(())
    }

    // Compare on edits and save completion only. Restoring the saved value
    // (even during a write) makes the per-frame dirty check O(1) again.
    fn reconcile_extensions(&mut self) {
        if self.extensions == self.saved_extensions {
            self.extensions = self.saved_extensions.clone();
        }
    }
    pub fn undo_len(&self) -> usize {
        self.editor.undo_len()
    }
    pub fn project_path(&self) -> Option<&Path> {
        self.source.as_deref()
    }
    pub fn plan_submissions(&self) -> u64 {
        self.audio.submissions
    }
    pub fn device_latency(&self, device: DeviceId) -> Option<u32> {
        self.audio.plan.as_ref()?.device_latency(device)
    }
    pub fn read_only(&self) -> bool {
        self.read_only
    }
    pub fn recovery_path(&self) -> Option<&Path> {
        self.recovery
            .last()
            .map(|r| r.candidate().autosave.path.as_path())
    }
    pub fn host(&self) -> &rizz_plugin_clap::host_service::PluginHostService {
        &self.plugins.host
    }

    fn reset(
        &mut self,
        doc: Arc<Document>,
        mut ext: Extensions,
        source: Option<PathBuf>,
        recovered: bool,
        read_only: bool,
    ) -> Result<(), String> {
        // Take ownership before creating any undo history. Otherwise the
        // embedded CR-002 value would override later side-map writes.
        let doc = ext
            .detach_project_extension(doc, STUDIO)
            .map_err(|e| e.to_string())?;
        // Track patches live on the undoable CR-002 snapshots. A duplicate
        // legacy entry would resurrect a cleared patch on the next save.
        for data in ext.tracks.values_mut() {
            data.remove("org.rizzdaw.mix");
            data.remove(track_tone::KEY);
            data.remove(rizz_engine::mix::MusicRack::KEY);
            data.remove(rizz_engine::rack::macro_lanes::KEY);
        }
        // Snapshot-owned removals must survive a subsequent save.
        for data in ext.clips.values_mut() {
            data.remove(rizz_ui::model::linked::KEY);
            data.remove(arrange::CROSSFADE);
        }
        // Reached only after the open succeeded and the old editor passed
        // the save/discard guard. Save As never goes through this reset.
        self.editor_recovery.clear();
        self.editor_recovery = Recovery::new(&self.paths, doc.meta().id);
        self.waiting = None;
        self.audio.transport(TransportCmd::Stop);
        self.audio
            .transport(TransportCmd::Seek(rizz_core::Ticks::ZERO));
        self.plugins.load(&doc);
        self.library.clear_project();
        self.media.load(&doc, source.as_deref(), &mut self.audio);
        self.audio.clear_forge_paths();
        self.audio.rebuild = true;
        self.extensions = Arc::new(ext);
        self.saved_extensions = self.extensions.clone();
        self.studio_epoch += 1;
        self.last_forge = None;
        self.stretch_panel = Default::default();
        self.saved = (!recovered).then(|| doc.clone());
        self.editor = DocumentController::new(doc);
        self.source = source;
        self.read_only = read_only;
        self.last_save = Instant::now();
        Ok(())
    }

    pub fn open(&mut self, path: impl AsRef<Path>) -> Result<(), String> {
        if self.is_dirty() {
            return Err("Save or discard edits before opening another project".into());
        }
        self.open_confirmed(path.as_ref())
    }

    pub(crate) fn open_confirmed(&mut self, path: &Path) -> Result<(), String> {
        if self.is_saving() {
            return Err("Please wait for saving to finish".into());
        }
        let path = rizz_persist::paths::canonical_path(path)
            .map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
        let origin_hash = rizz_persist::paths::hash_file(&path)
            .map_err(|e| format!("Cannot verify {}: {e}", path.display()))?;
        let loaded = project::load(&path)?;
        self.settings.remember(&path);
        self.reset(
            loaded.document,
            loaded.extensions,
            Some(path),
            false,
            loaded.read_only,
        )?;
        self.editor_recovery.origin_hash = Some(origin_hash);
        Ok(())
    }

    /// Consume a verified snapshot in the same turn as the final revision
    /// check. A normal open here would reread the project in compatibility mode.
    pub(crate) fn poll_trusted_open(
        &mut self,
        pending: &project::trusted::Pending,
    ) -> Result<bool, String> {
        if self.waiting_on_plugins() || self.editor.undo_stack().in_gesture() {
            return Err("Finish editing before opening a trusted Forge project".into());
        }
        let Some(project::trusted::Verified {
            path,
            origin_hash,
            loaded,
        }) = pending.poll(self)?
        else {
            return Ok(false);
        };
        for warning in &loaded.warnings {
            tracing::warn!(?warning);
        }
        self.reset(
            loaded.document,
            loaded.extensions,
            Some(path.clone()),
            false,
            loaded.read_only,
        )?;
        self.editor_recovery.origin_hash = Some(origin_hash);
        self.settings.remember(&path);
        Ok(true)
    }

    pub(crate) fn new_confirmed(&mut self) -> Result<(), String> {
        if self.is_saving() {
            return Err("Please wait for saving to finish".into());
        }
        self.reset(
            project::untitled(),
            Extensions::default(),
            None,
            false,
            false,
        )
    }

    pub fn restore_recovery(&mut self) -> Result<(), String> {
        if self.is_dirty() || self.is_saving() {
            return Err("Save the current project first".into());
        }
        let r = self.recovery.last().ok_or("Nothing to recover")?;
        let (loaded, source) = r
            .restore(&project::DspCodec)
            .map_err(|e| format!("Cannot restore autosave: {e}"))?;
        if source.is_none() {
            self.notices
                .push("Recovered as an unsaved copy. Use Save As to choose a destination.".into());
        }
        for warning in &loaded.warnings {
            tracing::warn!(?warning);
        }
        self.reset(
            loaded.document,
            loaded.extensions,
            source,
            true,
            loaded.read_only,
        )?;
        self.editor_recovery.restored = self.recovery.pop();
        self.recovery.clear(); // other candidates remain on disk for next launch
        Ok(())
    }

    pub fn discard_recovery(&mut self) -> Result<(), String> {
        if let Some(r) = self.recovery.last() {
            r.discard().map_err(|e| e.to_string())?;
            self.recovery.pop();
        }
        Ok(())
    }

    /// Called only after the shell explicitly confirmed closing with Don't Save.
    pub(crate) fn discard_on_close(&mut self) {
        if self.is_dirty() && !self.is_saving() {
            self.editor_recovery.clear();
            self.editor_recovery.restored = None;
        }
    }

    pub fn save_as(&mut self, path: impl AsRef<Path>) -> Result<(), String> {
        self.save(SaveKind::Project, path)
    }

    pub fn autosave(&mut self) -> Result<(), String> {
        self.save(SaveKind::Autosave, self.paths.recovery())
    }

    pub fn save(&mut self, kind: SaveKind, path: impl AsRef<Path>) -> Result<(), String> {
        if self.read_only {
            return Err(rizz_persist::project::READ_ONLY_BANNER.into());
        }
        if self.is_saving() || self.media.importing() {
            return Err("Finish saving or importing first".into());
        }
        if kind == SaveKind::Collect && self.audio.pages.enabled && self.media.pending() > 0 {
            return Err("Finish verifying WAV files before collecting".into());
        }
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        // Retain an existing origin so the worker can detect replacement
        // by a symlink before checking the original generation.
        let path = if self.source.as_ref() == Some(&path) {
            path
        } else {
            rizz_persist::paths::canonical_path(&path).unwrap_or(path)
        };
        if kind == SaveKind::Json && self.source.as_ref() == Some(&path) {
            return Err("Export to a different file".into());
        }
        self.request(Request::Save(kind, path)).map(|_| ())
    }

    fn request(&mut self, request: Request) -> ActionResult {
        if self.waiting.is_some() {
            return Err("Wait for pending plugin edits to finish".into());
        }
        let now = Instant::now();
        // Collect editor notifications even for a command issued between frames.
        self.poll_plugins(now);
        self.plugins.reconcile(self.editor.document());
        self.try_request(request, now, now)
    }

    fn try_request(&mut self, request: Request, start: Instant, now: Instant) -> ActionResult {
        if now.saturating_duration_since(start) >= Duration::from_secs(10) {
            return Err(
                "Plugin changes still pending. Operation cancelled; check audio and retry.".into(),
            );
        }
        let mode = match request {
            Request::Save(..) => Capture::Save,
            Request::Edit(_) => Capture::Checkpoint,
        };
        let Some(doc) = self.plugins.capture(&mut self.editor, now, mode)? else {
            // Retry only from subsequent UI polls. Do not wait on an audio
            // callback, serialize a partial result, or execute the edit yet.
            self.waiting = Some((start, request));
            return Ok(None);
        };
        let (kind, path) = match request {
            Request::Edit(action) => return self.apply_editor(*action),
            Request::Save(kind, path) => (kind, path),
        };
        let mut locations = self.media.candidates.clone();
        locations.extend(self.media.located.clone());
        let snapshot = Snapshot {
            doc,
            ext: self.extensions.clone(),
            source: self.source.clone(),
            locations,
        };
        self.saving = Some(Saving {
            editor: self.document().clone(),
            extensions: self.extensions.clone(),
            located: self.media.located.clone(),
            worker: snapshot.spawn(
                kind,
                path,
                self.settings.policy(),
                self.editor_recovery.clone(),
            )?,
        });
        Ok(None)
    }

    pub fn is_saving(&self) -> bool {
        self.saving.is_some() || matches!(self.waiting, Some((_, Request::Save(..))))
    }

    /// Main-thread capture without committing an undo edit, marking anything
    /// saved or borrowing a processor from the live plan.
    pub(crate) fn export_snapshot(&self) -> Result<Snapshot, String> {
        if self.read_only {
            return Err(rizz_persist::project::READ_ONLY_BANNER.into());
        }
        if self.media.pending() > 0
            || self.is_saving()
            || self.waiting.is_some()
            || self.editor.undo_stack().in_gesture()
        {
            return Err("Finish editing, saving or importing before exporting.".into());
        }
        let mut locations = self.media.candidates.clone();
        locations.extend(self.media.located.clone());
        Ok(Snapshot {
            doc: Arc::new(self.plugins.capture_export(self.document())?),
            ext: self.extensions.clone(),
            source: self.source.clone(),
            locations,
        })
    }

    pub fn save_target(&self) -> Option<&Path> {
        self.source
            .as_deref()
            .filter(|p| FileFormat::from_path(p) == FileFormat::Rizz)
    }

    fn finish_save(&mut self) -> Result<(), String> {
        let Some(Saving {
            editor,
            extensions,
            worker,
            located,
        }) = self.saving.take()
        else {
            return Ok(());
        };
        let saved = worker.join().map_err(|_| "Save worker stopped")??;
        if saved.kind != SaveKind::Json {
            self.last_save = Instant::now();
        }
        if matches!(saved.kind, SaveKind::Project | SaveKind::Collect) {
            self.editor_recovery.restored = None;
            self.editor_recovery.origin_hash = saved.origin_hash;
            self.settings.remember(&saved.path);
            self.source = Some(saved.path.clone());
            debug_assert_eq!(editor.meta().id, saved.snapshot.meta().id);
            self.audio.save_forge_paths(&editor, &saved.snapshot);
            self.saved = Some(editor);
            self.saved_extensions = extensions;
            self.reconcile_extensions();
            // File locations are session metadata, keyed by stable ID. Keep
            // the live controller, plugins, history, clipboard and any
            // imports that started while the worker was copying files.
            let mut rebind = Vec::new();
            for (&id, media) in saved.snapshot.media() {
                self.media
                    .candidates
                    .insert(id, PathBuf::from(media.path_absolute()));
                if located.get(&id) == self.media.located.get(&id) {
                    self.media.located.remove(&id);
                    if saved.kind == SaveKind::Collect && self.paged_source(id).is_some() {
                        rebind.push(media.clone());
                    }
                }
            }
            self.media.rebind_collected(rebind, &self.audio);
        }
        if saved.kind != SaveKind::Autosave {
            let name = saved.path.file_name().unwrap_or_default().to_string_lossy();
            self.notices.push(format!("Saved {name}"));
        }
        Ok(())
    }

    fn poll_plugins(&mut self, now: Instant) {
        self.plugins.poll(now);
        if self.plugins.take_rebuild() {
            self.audio.rebuild = true;
            self.plugins.reconcile(self.editor.document());
        }
    }

    // A moved project can have a different recording at the relative link
    // and still have the correct absolute fallback. Let the regular import
    // worker verify that candidate once before asking the user to locate it.
    fn retry_absolute_media(&mut self, previous_missing: usize) {
        let mut retries = Vec::new();
        for id in self.media.missing.split_off(previous_missing) {
            let Some(media) = self.editor.document().media().get(&id).cloned() else {
                continue;
            };
            let absolute = Path::new(media.path_absolute());
            if self
                .media
                .candidates
                .get(&id)
                .is_some_and(|path| path != absolute)
                && absolute.is_file()
            {
                self.media.candidates.insert(id, absolute.to_owned());
                retries.push((absolute.to_owned(), media));
            } else {
                self.media.missing.push(id);
            }
        }
        self.media.locate_batch(retries, &self.audio);
    }

    pub(crate) fn begin_frame(&mut self) -> Result<(), String> {
        self.stretch_panel.begin_frame();
        let now = Instant::now();
        let changed = self.audio.poll(self.editor.document())?;
        self.audio
            .pages
            .poll(self.audio.plan.as_deref(), &mut self.notices);
        if changed {
            self.media.resample(self.editor.document(), &self.audio);
        }
        self.poll_plugins(now);
        self.editor.set_engine_status(self.audio.status());
        if self.saving.as_ref().is_some_and(|s| s.worker.is_finished()) {
            self.finish_save()?;
        }
        let previous_missing = self.media.missing.len();
        let generation = self.paged_generation();
        self.refresh_stretch();
        if self.media.pending() > 0 {
            self.audio.cancel_playback();
        }
        self.media.poll(&mut self.editor, &mut self.audio)?;
        let allow_forge = !self.read_only && !self.is_saving() && !self.waiting_on_plugins();
        if let Some((owner, slot, key)) = self.media.poll_forge(
            &mut self.editor,
            &mut self.audio,
            self.source.as_deref().filter(|_| allow_forge),
        ) {
            self.touch_forge_control(owner, slot, key);
        }
        if self.paged_generation() != generation
            && self
                .editor
                .document()
                .media()
                .keys()
                .any(|&id| self.paged_source(id).is_some())
        {
            self.notices.push("Paged WAV playback enabled. Consolidation, backing recording and resident previews require reopening without RIZZ_PAGED_PLAYBACK.".into());
        }
        if self.media.missing.len() > previous_missing {
            self.retry_absolute_media(previous_missing);
        }
        if changed || self.audio.pages.rate_pending || self.paged_generation() != generation {
            self.media
                .refresh_rate(self.editor.document(), &mut self.audio, changed);
        }
        self.notices.append(&mut self.plugins.warnings);
        self.notices.append(&mut self.media.notices);
        if let Some((start, request)) = self.waiting.take() {
            self.try_request(request, start, now)?;
        } else if !self.read_only && !self.plugins.pending() {
            self.plugins
                .capture(&mut self.editor, now, Capture::Quiet)?;
        }
        if !self.read_only
            && self.waiting.is_none()
            && !self.is_saving()
            && !self.media.importing()
            && !self.plugins.pending()
            && self
                .settings
                .policy()
                .is_due(self.is_dirty(), self.last_save.elapsed())
        {
            self.last_save = now;
            self.autosave()?;
        }
        Ok(())
    }

    pub(crate) fn end_frame(&mut self) -> Result<(), String> {
        self.audio.rebuild |= self.plugins.take_rebuild();
        let doc = self.editor.document();
        if self.audio.rebuild {
            self.plugins.reconcile(doc);
        }
        let transition = self.plugins.transition(doc);
        self.audio.playback_inputs(
            self.editor.edit_generation(),
            self.media.pending() > 0 || transition.is_some(),
        );
        self.audio
            .flush_project(
                transition.as_ref().unwrap_or(doc),
                &self.plugins.host,
                self.source.as_deref(),
            )
            .inspect_err(|_| self.failed_rebuild = self.editor.edit_generation())
    }

    pub fn tick(&mut self) -> Result<(), String> {
        self.begin_frame()?;
        self.end_frame()
    }

    pub fn busy(&self) -> bool {
        self.audio.pending()
            || self.waiting.is_some()
            || self.plugins.pending()
            || self.media.pending() > 0
            || self.is_saving()
    }

    pub(crate) fn poll_interval(&self) -> Duration {
        if self.busy() || self.plugins.active() {
            Duration::from_millis(16)
        } else {
            Duration::from_millis(500)
        }
    }

    pub(crate) fn waiting_on_plugins(&self) -> bool {
        self.waiting.is_some() || self.plugins.pending()
    }

    pub fn set_plugin_param(
        &mut self,
        id: PluginInstanceId,
        param: u32,
        value: f64,
    ) -> Result<(), String> {
        if self.read_only {
            return Err("Read-only project".into());
        }
        self.plugins.set_param(id, param, value)
    }

    /// Retry a missing or rejected plugin with the original document bytes.
    pub fn retry_plugin_restore(&mut self, id: PluginInstanceId) -> Result<(), String> {
        self.audio.rebuild = true;
        self.plugins.retry_restore(id, self.editor.document())
    }

    fn insert(&self, name: &str) -> Result<EditCommand, String> {
        let kind = match BuiltinKind::from_label(name)
            .filter(|&kind| !rizz_dsp::builtin_params(kind).is_empty())
        {
            Some(kind) => DeviceKind::Builtin(kind),
            None => {
                let plugin = self
                    .host()
                    .registry()
                    .plugins()
                    .iter()
                    .find(|p| p.name == name && p.is_effect && p.is_supported())
                    .ok_or("Plugin unavailable")?;
                DeviceKind::Clap {
                    plugin_id: plugin.id.clone(),
                    plugin_name: plugin.name.clone(),
                    instance: PluginInstanceId::new(),
                    state: None,
                }
            }
        };
        let (target, index) = match self
            .doc()
            .tracks
            .iter()
            .find(|t| Some(t.id) == self.selection().track)
        {
            Some(t) => (DeviceTarget::Track(t.id), t.devices.len()),
            None => (DeviceTarget::Master, self.doc().master_devices.len()),
        };
        Ok(EditCommand::AddDevice {
            target,
            index,
            id: DeviceId::new(),
            kind,
        })
    }
}

impl UiModel for Session {
    fn doc(&self) -> &DocView {
        self.editor.doc()
    }
    fn engine(&self) -> EngineStatusSnapshot {
        self.audio.status()
    }
    fn track_meter(&self, index: usize) -> MeterReading {
        self.doc()
            .tracks
            .get(index)
            .and_then(|t| self.audio.meters.get(&t.id))
            .copied()
            .unwrap_or_default()
    }
    fn master_meter(&self) -> MeterReading {
        self.audio.master
    }
    fn scope(&self, out: &mut Vec<f32>) {
        out.extend_from_slice(&self.audio.scope);
    }
    fn peaks(&self) -> Arc<PeakAtlas> {
        self.editor.peaks()
    }
    fn is_dirty(&self) -> bool {
        self.plugins.dirty()
            || !Arc::ptr_eq(&self.extensions, &self.saved_extensions)
            || (!self.read_only && !self.media.located.is_empty())
            || self.media.importing()
            || self
                .saved
                .as_ref()
                .is_none_or(|saved| !Arc::ptr_eq(saved, self.document()))
    }
    fn selection(&self) -> Selection {
        self.editor.selection()
    }
    fn is_linked(&self, id: rizz_core::ClipId) -> bool {
        self.editor.is_linked(id)
    }
    fn can_undo(&self) -> bool {
        self.plugins.dirty() || self.editor.can_undo()
    }
    fn can_redo(&self) -> bool {
        !self.plugins.dirty() && self.editor.can_redo()
    }
    fn undo_label(&self) -> Option<String> {
        if self.plugins.dirty() {
            Some("Plugin Change".into())
        } else {
            self.editor.undo_label()
        }
    }
    fn redo_label(&self) -> Option<String> {
        self.can_redo().then(|| self.editor.redo_label()).flatten()
    }
    fn has_clipboard(&self) -> bool {
        self.editor.has_clipboard()
    }
    fn banners(&self) -> Vec<Banner> {
        let mut banners: Vec<_> = self.audio.banner().into_iter().collect();
        if self.read_only {
            banners.push(Banner::ReadOnlyNewerVersion);
        }
        banners
    }
    fn activity(&self) -> Activity {
        Activity {
            saving: self.is_saving(),
            decoding: self.media.pending(),
        }
    }
    fn recent_files(&self) -> Vec<String> {
        self.settings
            .recent
            .iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect()
    }
    fn insertable_devices(&self) -> Vec<String> {
        let mut names = self.editor.insertable_devices();
        names.extend(
            self.host()
                .registry()
                .plugins()
                .iter()
                .filter(|p| p.is_effect && p.is_supported())
                .map(|p| p.name.clone()),
        );
        names
    }
    fn apply(&mut self, action: ModelAction) -> ActionResult {
        if let ModelAction::ImportBrowserAudio {
            path,
            track,
            at_ticks,
        } = action
        {
            return self.apply_with_source(
                ModelAction::ImportFiles {
                    paths: vec![(&path).into()],
                    track,
                    at_ticks,
                },
                crate::media::ImportSource::Browser(path),
            );
        }
        self.apply_with_source(action, crate::media::ImportSource::File)
    }
}

impl Session {
    /// Associate only this print with the recipe captured at render time.
    pub(crate) fn import_beat(
        &mut self,
        path: PathBuf,
        at_ticks: i64,
        rack: rizz_engine::rack::Rack,
    ) -> Result<(), String> {
        rack.validate()?;
        self.apply_with_source(
            ModelAction::ImportFiles {
                paths: vec![path],
                track: None,
                at_ticks,
            },
            crate::media::ImportSource::Beat(Box::new(rack)),
        )
        .map(|_| ())
    }

    pub(crate) fn import_passes(
        &mut self,
        paths: Vec<PathBuf>,
        track: Option<rizz_core::TrackId>,
        at_ticks: i64,
    ) -> Result<(), String> {
        if paths.is_empty() || paths.len() > 8 {
            return Err("Expected one to eight recorded passes".into());
        }
        self.apply_with_source(
            ModelAction::ImportFiles {
                paths,
                track,
                at_ticks,
            },
            crate::media::ImportSource::Take,
        )
        .map(|_| ())
    }

    pub(crate) fn import_take(
        &mut self,
        path: PathBuf,
        track: Option<rizz_core::TrackId>,
        at_ticks: i64,
    ) -> Result<(), String> {
        self.apply_with_source(
            ModelAction::ImportFiles {
                paths: vec![path],
                track,
                at_ticks,
            },
            crate::media::ImportSource::Take,
        )
        .map(|_| ())
    }

    fn apply_with_source(
        &mut self,
        action: ModelAction,
        source: crate::media::ImportSource,
    ) -> ActionResult {
        use ModelAction as A;
        let action = match action {
            A::Transport(TransportCmd::SetLoop(range, enabled)) => {
                A::Edit(EditCommand::SetLoop { range, enabled })
            }
            A::Transport(cmd) => {
                self.audio.transport(cmd);
                return Ok(None);
            }
            A::InsertDevice(name) => A::Edit(self.insert(&name)?),
            A::OpenRecent(_)
            | A::OpenBrowserSong(_)
            | A::Command(
                CommandId::NewProject
                | CommandId::OpenProject
                | CommandId::Save
                | CommandId::SaveAs
                | CommandId::ImportAudio,
            ) => {
                self.requests.push(action);
                return Ok(None);
            }
            other => other,
        };
        if self.read_only
            && !matches!(
                action,
                A::Select(_)
                    | A::CopySelection
                    | A::Command(CommandId::SelectAll | CommandId::Copy)
            )
        {
            return Err(rizz_persist::project::READ_ONLY_BANNER.into());
        }
        if self.waiting.is_some()
            && !matches!(action, A::Select(_) | A::CopySelection | A::EndGesture)
        {
            return Err("Wait for pending plugin edits to finish".into());
        }
        if let A::Command(CommandId::Consolidate) = action {
            self.audio.cancel_playback();
            self.media
                .consolidate(&self.editor, self.paths.local.join("Prints"), &self.audio)?;
            return Ok(None);
        }
        if let A::ImportFiles {
            paths,
            track,
            at_ticks,
        } = action
        {
            if let Some(track) = track.and_then(|id| self.document().track(id)) {
                rizz_engine::freeze::ensure_editable(track)?;
            }
            self.audio.cancel_playback();
            self.media
                .import(paths, track, at_ticks, source, &self.audio);
            return Ok(None);
        }
        if matches!(
            action,
            A::Undo
                | A::Redo
                | A::Command(CommandId::Undo | CommandId::Redo)
                | A::Edit(
                    EditCommand::RemoveDevice { .. }
                        | EditCommand::RemoveTrack { .. }
                        | EditCommand::SetPluginState { .. }
                )
        ) {
            return self.request(Request::Edit(Box::new(action)));
        }
        self.apply_editor(action)
    }
}

impl Session {
    /// Inspector edits use the same compiler path as individual clip edits,
    /// but can't partially apply or merge with another editor's drag.
    pub(crate) fn edit_clip_properties(&mut self, commands: &[EditCommand]) -> Result<(), String> {
        if self.read_only {
            return Err(rizz_persist::project::READ_ONLY_BANNER.into());
        }
        if self.waiting.is_some() || self.editor.undo_stack().in_gesture() {
            return Err("Finish the pending edit first".into());
        }
        if !commands.iter().all(|cmd| {
            matches!(
                cmd,
                EditCommand::MoveClip { .. }
                    | EditCommand::TrimClip { .. }
                    | EditCommand::SetClipGain { .. }
                    | EditCommand::SetFade { .. }
            )
        }) {
            return Err("Expected clip property edits".into());
        }
        for command in commands {
            self.check_frozen(&ModelAction::Edit(command.clone()))?;
        }
        self.editor
            .edit_batch(commands)
            .map_err(|e| e.to_string())?;
        self.audio.rebuild |= !commands.is_empty();
        Ok(())
    }

    fn apply_editor(&mut self, action: ModelAction) -> ActionResult {
        use ModelAction as A;
        self.check_frozen(&action)?;
        if let A::Edit(EditCommand::SetClipGain { clip, gain_db }) = &action {
            let track = self
                .document()
                .tracks()
                .iter()
                .find(|t| t.clip(*clip).is_some())
                .ok_or("Clip not found")?;
            let change = rizzdaw_cli::clip_gain::ClipGain::plan(track, *clip, *gain_db)?;
            if change.command().is_none() {
                return Ok(None);
            }
        }
        let old = self.document().clone();
        if let A::Edit(EditCommand::RemoveTrack { track }) = &action {
            self.check_mix_removal(*track)?;
        }
        if let A::Edit(EditCommand::AddDevice { kind, .. }) = &action {
            self.plugins.prepare_insert(kind)?;
        }
        if matches!(&action, A::Edit(_) | A::Undo | A::Redo) {
            self.audio.cancel_playback();
        }
        let result = mix::apply_edit(&mut self.editor, &action).inspect_err(|_| {
            // A rejected AddDevice must not leave an unreferenced instance.
            self.plugins.reconcile(&old);
        })?;
        if !Arc::ptr_eq(&old, self.document())
            && !matches!(action, A::Folder(_))
            && !matches!(action,A::Edit(ref cmd) if self.audio.fast_edit(cmd))
        {
            self.audio.rebuild = true;
            // Stop accepting edits for removed/replaced instances even if
            // another command arrives before this frame's plan submission.
            self.plugins.reconcile(self.editor.document());
        }
        Ok(result)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Err(e) = self.finish_save() {
            tracing::error!("{e}");
        }
        if !self.is_dirty() && !self.read_only {
            self.editor_recovery.clear();
        }
        if let Err(e) = self.settings.write(&self.paths) {
            tracing::error!("Cannot save settings: {e}");
        }
    }
}
