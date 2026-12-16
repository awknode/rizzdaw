//! Asynchronous project decode and ordered, transactional timeline drops.

mod bounce;
mod consolidate;
mod forge;
pub(crate) use forge::{PatchOutcome, PatchTicket};
pub(crate) mod freeze;
mod stems;
mod stream;
pub(crate) mod stretch;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use crate::audio::Audio;
use crate::studio::pattern;
use rizz_core::edit::EditCommand;
use rizz_core::time::{ConstantTempoMap, TimeMap};
use rizz_core::{
    Clip, ClipId, Document, MediaId, MediaRef, Passthrough, Rgb, Samples, Ticks, TrackId,
};
use rizz_engine::rack::Rack;
use rizz_media::{ImportOptions, MediaCache, PeakCache, import_blocking};
use rizz_persist::paths::{MediaLocation, resolve_media};
use rizz_ui::model::{DocumentController, ModelAction, PeakAtlas, PeakBin, Selection, UiModel};

struct Decoded {
    paged: Option<rizz_media::stream::Source>,
    media: MediaRef,
    bins: Vec<PeakBin>,
    name: String,
    warnings: Vec<String>,
    generated: Unpublished,
}

// Only for fresh, exclusively created WAVs. A failed decode, rejected
// transaction or editor reset can drop the worker's result without publishing.
struct Unpublished(Option<PathBuf>);

impl Drop for Unpublished {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn decode(
    path: &Path,
    existing: Option<&MediaRef>,
    options: ImportOptions,
    cache: &MediaCache,
) -> Result<Decoded, String> {
    let output = import_blocking(path, &options).map_err(|e| e.to_string())?;
    finish_decode(output, existing, cache, false)
}

fn finish_decode(
    output: rizz_media::ImportOutput,
    existing: Option<&MediaRef>,
    cache: &MediaCache,
    reuse_peaks: bool,
) -> Result<Decoded, String> {
    if existing.is_some_and(|m| m.content_hash() != &output.content_hash) {
        return Err("Content hash changed. Locate the original file.".into());
    }
    let media = output.media_ref().map_err(|e| e.to_string())?;
    let name = output
        .path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    // rizz-media's persisted pyramid starts at 64 frames. The GPU atlas
    // needs 16-frame bins *and* RMS, so refine from the native decoded audio.
    let native = &output.native;
    let mut bins = Vec::new();
    if !reuse_peaks {
        bins.reserve_exact(native.frames().div_ceil(PeakAtlas::BASE_SPP as usize));
        append_bins(&mut bins, native.frames(), native.num_channels(), |c| {
            &native.channels()[c]
        });
    }
    cache.insert_native(media.id(), output.native.clone());
    cache.insert(media.id(), output.resampled.unwrap_or(output.native));
    Ok(Decoded {
        media,
        name,
        bins,
        warnings: output.warnings.iter().map(ToString::to_string).collect(),
        generated: Unpublished(None),
        paged: None,
    })
}

fn append_bins<'a>(
    bins: &mut Vec<PeakBin>,
    frames: usize,
    channels: usize,
    channel: impl Fn(usize) -> &'a [f32],
) {
    let size = PeakAtlas::BASE_SPP as usize;
    for start in (0..frames).step_by(size) {
        let end = (start + size).min(frames);
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        let mut sum = 0.;
        for c in 0..channels {
            for &s in &channel(c)[start..end] {
                min = min.min(s);
                max = max.max(s);
                sum += s * s;
            }
        }
        bins.push([
            min,
            max,
            (sum / ((end - start) * channels) as f32).sqrt(),
            0.,
        ]);
    }
}

/// UI-side import intent, never inferred from a file name or persisted as a recipe.
pub(crate) enum ImportSource {
    File,
    Browser(String),
    Beat(Box<Rack>),
    Stems(Vec<Rack>, rizz_core::TempoBpm),
    Take,
}

enum DropAt {
    Audio {
        track: Option<TrackId>,
        at: i64,
        source: ImportSource,
    },
    Pattern(pattern::Edit, std::sync::mpsc::SyncSender<pattern::Outcome>),
    Stretch(stretch::Edit),
    Consolidate(Arc<consolidate::Plan>),
    Freeze(Arc<Document>, TrackId),
    Bounce(Arc<bounce::Plan>),
}

type Jobs = Vec<(PathBuf, Option<Arc<MediaRef>>)>;
type DecodeResult = Result<Decoded, (Option<MediaId>, String)>;

struct Batch {
    drop: Option<DropAt>,
    locate: bool,
    count: usize,
    worker: JoinHandle<Vec<DecodeResult>>,
}

pub(crate) struct Media {
    pub(crate) accepted_browser_audio: Vec<String>,
    peaks: Arc<PeakCache>,
    // The UI atlas is append-only. Path and engine-rate changes do not
    // invalidate a verified native waveform for the same project media ID.
    registered: std::collections::BTreeMap<MediaId, rizz_core::document::Blake3Hex>,
    // Shared across reopen, relative retries and subsequent Locate batches.
    fallback_bytes: Arc<std::sync::Mutex<u128>>,
    loading: VecDeque<Batch>,
    forge: Option<forge::Job>,
    #[cfg(test)]
    pub(crate) fail_after_forge_decode: Option<std::sync::mpsc::Sender<MediaId>>,
    // Keep after `loading`: final teardown must disconnect outstanding
    // publication senders before joining their file owners. Survives load().
    pub(crate) stretch_workers: stretch::Workers,
    resampling: Option<JoinHandle<Result<(), String>>>,
    resample_again: bool,
    #[cfg(test)]
    pub(crate) resample_gate: Option<std::sync::mpsc::Receiver<()>>,
    pub missing: Vec<MediaId>,
    pub notices: Vec<String>,
    pub located: std::collections::BTreeMap<MediaId, PathBuf>,
    // Preserve relative-first resolution across Save As. The source folder
    // can change while the playing buffers and the undo snapshots stay put.
    pub candidates: std::collections::BTreeMap<MediaId, PathBuf>,
    // Clip follow may use only paths that have successfully decoded and passed
    // the project's content hash check (including fresh imports and Locate).
    pub loaded_paths: std::collections::BTreeMap<MediaId, PathBuf>,
}

impl Media {
    #[cfg(test)]
    pub(crate) fn pattern_ready(&self) -> bool {
        self.loading
            .iter()
            .any(|b| matches!(b.drop, Some(DropAt::Pattern(..))) && b.worker.is_finished())
    }

    pub fn new(path: PathBuf) -> Self {
        Self {
            accepted_browser_audio: Vec::new(),
            peaks: Arc::new(PeakCache::new(path)),
            registered: Default::default(),
            fallback_bytes: Default::default(),
            loading: VecDeque::new(),
            forge: None,
            #[cfg(test)]
            fail_after_forge_decode: None,
            stretch_workers: Default::default(),
            resampling: None,
            resample_again: false,
            #[cfg(test)]
            resample_gate: None,
            missing: Vec::new(),
            notices: Vec::new(),
            located: Default::default(),
            candidates: Default::default(),
            loaded_paths: Default::default(),
        }
    }

    pub fn pending(&self) -> u32 {
        // A rejected stretch may still be removing its unpublished output.
        let retiring = self.stretch_workers.print.busy()
            && !self
                .loading
                .iter()
                .any(|b| matches!(b.drop, Some(DropAt::Stretch(_))));
        (usize::from(self.forge.is_some())
            + usize::from(self.resampling.is_some())
            + self.loading.iter().map(|b| b.count).sum::<usize>()
            + usize::from(retiring)) as u32
    }
    pub fn importing(&self) -> bool {
        self.forge.is_some() || self.loading.iter().any(|b| b.drop.is_some())
    }

    pub fn load(&mut self, doc: &Document, source: Option<&Path>, audio: &mut Audio) {
        // Retain the worker until its unpublished output has been reclaimed.
        if let Some(job) = &mut self.forge {
            job.cancel();
        }
        self.loading.clear();
        self.resampling = None;
        self.resample_again = false;
        self.missing.clear();
        self.located.clear();
        self.candidates.clear();
        self.loaded_paths.clear();
        self.registered.clear();
        self.fallback_bytes = Default::default();
        audio.cache = Arc::new(MediaCache::new());
        audio.pages.reset();
        let mut jobs = Vec::new();
        for m in doc.media().values() {
            match resolve_media(m, source) {
                MediaLocation::Relative(p) | MediaLocation::Absolute(p) => {
                    self.candidates.insert(m.id(), p.clone());
                    jobs.push((p, Some(m.clone())))
                }
                MediaLocation::Missing => self.missing.push(m.id()),
            }
        }
        self.spawn(jobs, None, audio);
    }

    pub fn locate(&mut self, file: PathBuf, media: Arc<MediaRef>, audio: &Audio) {
        if audio.pages.enabled && self.loading.iter().filter(|b| b.locate).count() >= 8 {
            self.notices
                .push("WAV verification queue full. Retry Locate after loading.".into());
            self.missing.push(media.id());
            return;
        }
        self.locate_batch(vec![(file, media)], audio);
    }

    // Automatic retries from one failed batch share one worker regardless
    // of how many wrong relative files were present in a moved project.
    pub fn locate_batch(&mut self, files: Vec<(PathBuf, Arc<MediaRef>)>, audio: &Audio) {
        if files.is_empty() {
            return;
        }
        self.spawn(
            files.into_iter().map(|(p, m)| (p, Some(m))).collect(),
            None,
            audio,
        );
        if let Some(batch) = self.loading.back_mut() {
            batch.locate = true;
        }
    }

    // Preserve the controller and current plan while verifying the new paths.
    // Unlike Locate, Collect has already committed them to the document.
    pub fn rebind_collected(&mut self, media: Vec<Arc<MediaRef>>, audio: &Audio) {
        let jobs = media
            .into_iter()
            .map(|m| (PathBuf::from(m.path_absolute()), Some(m)))
            .collect();
        self.spawn(jobs, None, audio);
    }

    pub fn import(
        &mut self,
        files: Vec<PathBuf>,
        track: Option<TrackId>,
        at: i64,
        source: ImportSource,
        audio: &Audio,
    ) {
        let track = track.filter(|_| files.len() == 1 || matches!(source, ImportSource::Take));
        self.spawn(
            files.into_iter().map(|p| (p, None)).collect(),
            Some(DropAt::Audio { track, at, source }),
            audio,
        );
    }

    pub fn import_pattern(
        &mut self,
        edit: pattern::Edit,
        folder: PathBuf,
        audio: &Audio,
    ) -> Result<pattern::Pending, String> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let snapshot = edit.clone();
        self.render_import(DropAt::Pattern(edit, tx), audio, move || {
            snapshot.render(folder)
        })?;
        Ok(rx)
    }

    fn render_import(
        &mut self,
        mut drop: DropAt,
        audio: &Audio,
        render: impl FnOnce() -> Result<PathBuf, String> + Send + 'static,
    ) -> Result<(), String> {
        if self.importing() {
            return Err("Finish the pending import first".into());
        }
        let options = ImportOptions {
            media_id: None,
            engine_rate: Some(audio.rate()),
            peaks: Some(self.peaks.clone()),
            cache: None,
        };
        let cache = audio.cache.clone();
        let produce = move || -> DecodeResult {
            render()
                .and_then(|path| {
                    let wav = Unpublished(Some(path.clone()));
                    let mut file = decode(&path, None, options, &cache)
                        .map_err(|e| format!("{}: {e}", path.display()))?;
                    file.generated = wav;
                    Ok(file)
                })
                .map_err(|e| (None, e))
        };
        let worker = if let DropAt::Stretch(edit) = &mut drop {
            // Batch consumes a completed JoinHandle. This one-shot relay carries
            // only the decoded result; the admitted worker retains the sole
            // deletion guard until commit, refusal, reset or shutdown.
            let (ready, result) = std::sync::mpsc::sync_channel(0);
            let (publish, decision) = std::sync::mpsc::sync_channel(1);
            edit.publish = Some(publish);
            self.stretch_workers
                .print
                .start("render-stretch", move |_| match produce() {
                    Ok(mut file) => {
                        let mut wav = std::mem::replace(&mut file.generated, Unpublished(None));
                        if ready.send(Ok(file)).is_ok() && decision.recv().is_ok() {
                            wav.0 = None;
                        }
                    }
                    Err(error) => {
                        let _ = ready.send(Err(error));
                    }
                })?;
            thread::Builder::new()
                .name("stretch-result".into())
                .spawn(move || {
                    vec![
                        result
                            .recv()
                            .unwrap_or_else(|_| Err((None, "Stretch worker stopped".into()))),
                    ]
                })
        } else {
            thread::Builder::new()
                .name("render-clip".into())
                .spawn(move || vec![produce()])
        }
        .map_err(|e| e.to_string())?;
        self.loading.push_back(Batch {
            drop: Some(drop),
            locate: false,
            count: 1,
            worker,
        });
        Ok(())
    }

    fn spawn(&mut self, jobs: Jobs, drop: Option<DropAt>, audio: &Audio) {
        let count = jobs.len();
        if count == 0 {
            return;
        }
        let rate = audio.rate();
        let peaks = self.peaks.clone();
        let cache = audio.cache.clone();
        let paged = audio.pages.enabled && drop.is_none();
        let reuse: std::collections::BTreeSet<_> = jobs
            .iter()
            .filter_map(|(_, media)| {
                let m = media.as_ref()?;
                (paged && self.registered.get(&m.id()) == Some(m.content_hash())).then_some(m.id())
            })
            .collect();
        let budget = Arc::downgrade(&self.fallback_bytes);
        let worker = thread::spawn(move || {
            jobs.into_iter()
                .take_while(|_| !paged || budget.strong_count() != 0)
                .map(|(path, media)| {
                    let id = media.as_ref().map(|m| m.id());
                    let path = rizz_persist::paths::canonical_path(&path)
                        .map_err(|e| (id, format!("{}: {e}", path.display())))?;
                    // Publish buffers only after identity verification. In particular
                    // a changed file must not be picked up by an unrelated edit.
                    let options = ImportOptions {
                        media_id: id,
                        engine_rate: Some(rate),
                        peaks: Some(peaks.clone()),
                        cache: None,
                    };
                    if paged && let Some(original) = media.as_deref() {
                        stream::reopen(
                            &path,
                            original,
                            options,
                            &cache,
                            &budget,
                            reuse.contains(&original.id()),
                        )
                    } else {
                        decode(&path, media.as_deref(), options, &cache)
                    }
                    .map_err(|e| (id, format!("{}: {e}", path.display())))
                })
                .collect()
        });
        self.loading.push_back(Batch {
            drop,
            locate: false,
            count,
            worker,
        });
    }

    pub fn resample(&mut self, doc: &Document, audio: &Audio) {
        // A fallback import may finish while the resident batch is still
        // running. Coalesce before touching any cache slot. Recheck the
        // latest document and device rate once, after the worker retires.
        if self.resampling.is_some() {
            self.resample_again = true;
            return;
        }
        let cache = audio.cache.clone();
        let rate = audio.rate();
        let ids: Vec<_> = doc
            .media()
            .keys()
            .copied()
            .filter(|&id| !cache.contains(id, rate) && cache.native(id).is_some())
            .collect();
        if !ids.is_empty() {
            #[cfg(test)]
            let gate = self.resample_gate.take();
            self.resampling = Some(thread::spawn(move || {
                #[cfg(test)]
                if let Some(gate) = gate {
                    let _ = gate.recv();
                }
                for id in ids {
                    // get_or_resample holds a slot mutex throughout sinc
                    // conversion. Build privately so other UI reads (e.g.
                    // compilation) can still see an unavailable slot.
                    let Some(native) = cache.native(id) else {
                        continue;
                    };
                    let ready = if native.sample_rate() == rate {
                        native.clone()
                    } else {
                        Arc::new(
                            rizz_media::resample_buffer(&native, rate)
                                .map_err(|e| e.to_string())?,
                        )
                    };
                    if cache
                        .native(id)
                        .is_some_and(|current| Arc::ptr_eq(&native, &current))
                    {
                        cache.insert(id, ready);
                    }
                }
                Ok(())
            }));
        }
    }

    // Called after publishing imports: a scan started before a device
    // replacement can itself complete at the old rate. Resolve one batch
    // from the latest verified paths, including Locate/Collect, and hold
    // the musical seek and Play until resident and paged work has settled.
    pub fn refresh_rate(&mut self, doc: &Document, audio: &mut Audio, changed: bool) {
        if !audio.pages.enabled {
            return;
        }
        let mismatch = audio.pages.wrong_rate(audio.rate());
        if mismatch && self.loading.is_empty() {
            let mut jobs = Vec::new();
            for (&id, media) in doc.media() {
                if let Some(source) = audio.pages.source(id).filter(|s| s.rate() != audio.rate()) {
                    jobs.push((source.path().to_owned(), Some(media.clone())));
                    // Do not retry a failed verification every frame. Normal
                    // hash failure handling offers Locate instead.
                    audio.pages.bind(id, None);
                }
            }
            if !jobs.is_empty() {
                self.notices.push(format!(
                    "Device rate changed · verifying and resampling {} WAVs for resident playback",
                    jobs.len()
                ));
                self.spawn(jobs, None, audio);
                audio.rebuild = true;
            }
        }
        if audio.pages.rate_pending && self.pending() == 0 && !self.missing.is_empty() {
            // Preserve the musical seek, but never auto-resume an incomplete
            // mix after a failed re-verification.
            audio.transport(rizz_ui::model::TransportCmd::Stop);
        }
        audio.pages.rate_pending =
            (changed || mismatch || audio.pages.rate_pending) && self.pending() > 0;
    }

    pub fn poll(
        &mut self,
        editor: &mut DocumentController,
        audio: &mut Audio,
    ) -> Result<(), String> {
        if self
            .resampling
            .as_ref()
            .is_some_and(JoinHandle::is_finished)
            && let Some(worker) = self.resampling.take()
        {
            let result = worker.join();
            if std::mem::take(&mut self.resample_again) {
                self.resample(editor.document(), audio);
            }
            result.map_err(|_| "Resampling worker stopped")??;
            audio.rebuild = true;
        }
        if editor.undo_stack().in_gesture() {
            return Ok(());
        }
        while self.loading.front().is_some_and(|b| b.worker.is_finished()) {
            let Some(batch) = self.loading.pop_front() else {
                break;
            };
            let mut results = batch.worker.join().map_err(|_| "Decode worker stopped")?;
            let reopen = batch.drop.is_none();
            let mut ready = vec![];
            if let Some(DropAt::Freeze(snapshot, id)) = batch.drop {
                match freeze::finish(editor, audio, &snapshot, id, results) {
                    Ok(files) => {
                        audio.rebuild = true;
                        self.notices.push(
                            if editor
                                .document()
                                .track(id)
                                .is_some_and(|t| rizz_engine::freeze::is_frozen(t))
                            {
                                "Track frozen · Unfreeze in Studio to edit"
                            } else {
                                "Forge source restored"
                            }
                            .into(),
                        );
                        ready = files;
                    }
                    Err(e) => self.notices.push(format!("Freeze cancelled · {e}")),
                }
            } else if let Some(DropAt::Pattern(edit, reply)) = batch.drop {
                let outcome = match results.pop() {
                    Some(Ok(file)) => {
                        let outcome = insert_pattern(editor, &edit, &file.media);
                        if outcome.is_ok() {
                            ready.push(file);
                        } else {
                            // This generated ID never entered the document or undo stack.
                            audio.cache.evict(file.media.id());
                        }
                        outcome
                    }
                    Some(Err((_, message))) => Err(message),
                    None => Err("No backing audio returned".into()),
                };
                let _ = reply.try_send(outcome);
            } else {
                for result in results {
                    match result {
                        Ok(d) => {
                            let commit = match &batch.drop {
                                Some(DropAt::Consolidate(plan)) => plan.commit(editor, &d.media),
                                Some(DropAt::Bounce(plan)) => plan.commit(editor, &d.media),
                                Some(DropAt::Stretch(edit)) => {
                                    edit.commit(editor, &d.media, audio.pages.generation)
                                }
                                _ => Ok(()),
                            };
                            if let Err(reason) = commit {
                                audio.cache.evict(d.media.id());
                                self.notices.push(reason);
                                continue;
                            }
                            ready.push(d);
                        }
                        Err((id, message)) => {
                            self.notices.push(message);
                            self.missing.extend(id);
                        }
                    }
                }
                if matches!(
                    &batch.drop,
                    Some(DropAt::Audio {
                        source: ImportSource::Take | ImportSource::Stems(..),
                        ..
                    })
                ) && ready.len() != batch.count
                {
                    for file in ready {
                        audio.cache.evict(file.media.id());
                    }
                    self.notices
                        .push("Group import cancelled · No tracks changed".into());
                    continue;
                }
                if let Some(DropAt::Audio { track, at, source }) = batch.drop
                    && !ready.is_empty()
                {
                    if let Err(error) = insert(editor, track, at, &ready, &source) {
                        for file in ready {
                            audio.cache.evict(file.media.id());
                        }
                        return Err(error);
                    }
                    if let ImportSource::Browser(path) = source {
                        self.accepted_browser_audio.push(path);
                    }
                }
            }
            // All paths reaching here are committed. Undo and redo now own
            // both the previous media and these new, immutable backing files.
            for d in ready {
                self.register(editor, audio, d, reopen, batch.locate);
            }
            self.resample(editor.document(), audio);
        }
        Ok(())
    }

    fn register(
        &mut self,
        editor: &mut DocumentController,
        audio: &mut Audio,
        mut d: Decoded,
        reopen: bool,
        locate: bool,
    ) {
        if reopen {
            audio.pages.bind(d.media.id(), d.paged.take());
        }
        d.generated.0 = None;
        self.notices.append(&mut d.warnings);
        self.loaded_paths
            .insert(d.media.id(), PathBuf::from(d.media.path_absolute()));
        if locate {
            self.located
                .insert(d.media.id(), PathBuf::from(d.media.path_absolute()));
        }
        if self.registered.get(&d.media.id()) != Some(d.media.content_hash()) {
            editor.add_peaks(
                d.media.id(),
                d.name,
                d.media.native_rate(),
                d.media.length_frames(),
                &d.bins,
            );
            self.registered
                .insert(d.media.id(), d.media.content_hash().clone());
        }
        audio.rebuild = true;
    }
}

fn add_track(next: &mut DocumentController, name: String) -> Result<TrackId, String> {
    let id = TrackId::new();
    let [r, g, b, _] = rizz_ui::theme::track_color(next.document().tracks().len()).to_array();
    next.edit(EditCommand::AddTrack {
        id,
        name,
        color: Rgb { r, g, b },
        index: None,
    })
    .map_err(|e| e.to_string())?;
    Ok(id)
}

fn insert_pattern(
    editor: &mut DocumentController,
    edit: &pattern::Edit,
    media: &MediaRef,
) -> pattern::Outcome {
    let mut next = editor.clone();
    let (track, id) = if let Some(updated) = edit.update(&mut next, media)? {
        updated
    } else {
        let (target, clip) = edit.new_clip(next.document(), media)?;
        let id = clip.id();
        next.apply(ModelAction::BeginGesture(edit.label().into()))?;
        let track = match target {
            Some(id) => id,
            None => add_track(&mut next, "MIDI · Synth".into())?,
        };
        next.edit(EditCommand::AddMedia {
            media: media.clone(),
        })
        .map_err(|e| e.to_string())?;
        next.edit(EditCommand::AddClip { track, clip })
            .map_err(|e| e.to_string())?;
        next.apply(ModelAction::EndGesture)?;
        (track, id)
    };
    next.apply(ModelAction::Select(Selection::single(id, track)))?;
    let committed = next
        .document()
        .track(track)
        .and_then(|t| t.clip(id))
        .ok_or("Missing clip")?
        .clone();
    *editor = next;
    Ok(pattern::Source(committed))
}

// Keep UUIDs on disk for safe recovery, and short, distinct names on the timeline.
fn take_name(editor: &DocumentController, target: Option<TrackId>) -> String {
    let prefix = if target.is_some() {
        "Overdub "
    } else {
        "Take "
    };
    let tracks = &editor.doc().tracks;
    let last = tracks
        .iter()
        .filter(|t| target.is_none_or(|id| t.id == id))
        .flat_map(|t| std::iter::once(&t.name).chain(t.clips.iter().map(|c| &c.name)))
        .filter_map(|s| s.strip_prefix(prefix)?.parse::<u32>().ok())
        .max()
        .unwrap_or_default();
    format!("{prefix}{}", u64::from(last) + 1)
}

fn insert(
    editor: &mut DocumentController,
    target: Option<TrackId>,
    at: i64,
    files: &[Decoded],
    source: &ImportSource,
) -> Result<(), String> {
    let mut next = editor.clone();
    let action = match source {
        ImportSource::Stems(racks, tempo) => {
            if *tempo != next.document().tempo() || racks.len() != files.len() {
                return Err("Tempo or pad count changed. Print stems again.".into());
            }
            "Print drum stems"
        }
        ImportSource::Take if files.len() > 1 => "Record take lanes",
        ImportSource::Take if target.is_some() => "Overdub",
        ImportSource::Take => "Record take",
        _ => "Import Audio",
    };
    next.apply(ModelAction::BeginGesture(action.into()))?;
    let mut selection = Selection::default();
    let mut destination = target;
    let mut pass_length = None;
    for (index, file) in files.iter().enumerate() {
        let media = &file.media;
        let label = matches!(source, ImportSource::Take).then(|| take_name(&next, target));
        let track = if let Some(id) = destination {
            rizz_engine::freeze::ensure_editable(
                next.document().track(id).ok_or("Missing track")?,
            )?;
            id
        } else {
            add_track(
                &mut next,
                label.clone().unwrap_or_else(|| file.name.clone()),
            )?
        };
        let map = ConstantTempoMap::new(next.document().tempo(), media.native_rate())
            .map_err(|e| e.to_string())?;
        let mut length = map
            .samples_to_ticks(Samples(media.length_frames() as i64))
            .max(Ticks(1));
        if matches!(source, ImportSource::Take) && files.len() > 1 {
            // Independent frame rounding can differ by one tick. Never attach
            // truncated passes to a group or create a partial edit.
            destination = Some(track);
            let group = *pass_length.get_or_insert(length);
            if group.get().abs_diff(length.get()) > 1 {
                return Err("Take lengths differ · WAV files retained".into());
            }
            length = group;
            selection.clips.clear();
        }
        let id = ClipId::new();
        let mut clip =
            Clip::new(id, media.id(), Ticks(at.max(0)), length).map_err(|e| e.to_string())?;
        if let Some(label) = label {
            clip = clip.with_name(label);
        }
        let recipe = match source {
            ImportSource::Beat(rack) => Some(rack.as_ref()),
            ImportSource::Stems(racks, _) => racks.get(index),
            _ => None,
        };
        if let Some(rack) = recipe {
            let data = serde_json::json!({"org.rizzdaw.rack": rack});
            clip = clip.with_passthrough(Passthrough::from_json(data.to_string()));
        }
        next.edit(EditCommand::AddMedia {
            media: media.clone(),
        })
        .map_err(|e| e.to_string())?;
        next.edit(EditCommand::AddClip { track, clip })
            .map_err(|e| e.to_string())?;
        selection.track.get_or_insert(track);
        selection.clips.push(id);
    }
    next.apply(ModelAction::EndGesture)?;
    next.apply(ModelAction::Select(selection))?;
    *editor = next;
    Ok(())
}
