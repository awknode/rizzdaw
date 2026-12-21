//! One verifier per desktop session, outside the callback and UI. Only a
//! modeled slot can start a job; ordinary and opaque projects use the WAV.
use rizz_core::{DeviceId, Document, MediaId, MediaRef, TrackId};
use rizz_engine::{DspProcessorFactory, forge_node::Patch};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Weak, mpsc},
};

pub(super) type Patches = HashMap<DeviceId, (TrackId, Patch)>;

struct Job {
    doc: Arc<Document>,
    source: PathBuf,
    result: mpsc::Receiver<Patches>,
}

#[derive(Default)]
pub(super) struct Verifier {
    job: Option<Job>,
    saved: HashMap<MediaId, SavedLink>,
    // Keep only the completion handle after cancellation. No obsolete
    // document or patch map remains pinned by an idle UI session.
    worker: Option<std::thread::JoinHandle<()>>,
}

struct SavedLink {
    original: Weak<MediaRef>,
    saved: Arc<MediaRef>,
}

impl super::Audio {
    pub(crate) fn clear_forge_paths(&mut self) {
        self.forge.job = None;
        self.cancel_playback();
        self.forge.saved.clear();
    }

    pub(crate) fn save_forge_paths(&mut self, editor: &Document, saved: &Document) {
        self.forge.job = None;
        self.rebase_native_playback();
        // A saved wrapper can be absent after Undo and reachable by Redo.
        // Don't pin its history entry or retain links from discarded edits.
        self.forge
            .saved
            .retain(|_, link| link.original.strong_count() != 0);
        for (&id, media) in saved.media() {
            let Some(original) = editor.media().get(&id) else {
                continue;
            };
            if original.content_hash() == media.content_hash()
                && (original.path_absolute() != media.path_absolute()
                    || original.path_relative() != media.path_relative())
            {
                self.forge.saved.insert(
                    id,
                    SavedLink {
                        original: Arc::downgrade(original),
                        saved: media.clone(),
                    },
                );
            } else {
                self.forge.saved.remove(&id);
            }
        }
    }

    pub(crate) fn forge_input(&self, doc: &Arc<Document>) -> Arc<Document> {
        self.forge.relocated(doc).unwrap_or_else(|| doc.clone())
    }
}

impl Verifier {
    // Keep the original snapshot as the revision/cancellation token. Rebase
    // only the worker's copy, including a frozen wrapper about to be thawed.
    // ProjectForge still checks the actual bytes and score on the worker.
    fn relocated(&self, doc: &Document) -> Option<Arc<Document>> {
        let mut result = None;
        for track in doc.tracks() {
            let [clip] = track.clips() else { continue };
            let id = clip.media();
            let (Some(link), Some(current)) = (self.saved.get(&id), doc.media().get(&id)) else {
                continue;
            };
            let saved = &link.saved;
            if current.content_hash() == saved.content_hash()
                && link.original.as_ptr() == Arc::as_ptr(current)
            {
                let media = (**current)
                    .clone()
                    .with_path_absolute(saved.path_absolute())
                    .with_path_relative(saved.path_relative().map(str::to_owned));
                result = Some(
                    result
                        .unwrap_or_else(|| doc.clone())
                        .with_media(Arc::new(media)),
                );
            }
        }
        result.map(Arc::new)
    }

    /// Never queue a second disk scan behind an obsolete edit. Retain the
    /// worker handle until it exits, discard stale results and then
    /// verify the most recent document and project-relative media base.
    pub(super) fn poll(&mut self, doc: &Document, project: Option<&Path>) -> Option<Patches> {
        let project = project.filter(|_| {
            doc.tracks()
                .iter()
                .any(|t| t.native_instrument().is_some_and(|s| s.enabled))
        });
        // Invalidate on first divergence, even if undo returns to an equal
        // document before the worker finishes. Dropping the receiver also
        // releases any result that raced the cancellation.
        if self
            .job
            .as_ref()
            .is_some_and(|job| Some(job.source.as_path()) != project || job.doc.as_ref() != doc)
        {
            self.job = None;
        }
        let Some(project) = project else {
            return Some(Patches::new());
        };
        if self.worker.as_ref().is_some_and(|w| !w.is_finished()) {
            return None;
        }
        self.worker = None;
        if let Some(job) = self.job.take() {
            return Some(job.result.try_recv().unwrap_or_default());
        }
        let snapshot = Arc::new(doc.clone());
        let input = snapshot.clone();
        let relocated = self.relocated(doc);
        let path = project.to_owned();
        let (tx, result) = mpsc::sync_channel(1);
        let worker = std::thread::Builder::new()
            .name("forge-playback".into())
            .spawn(move || {
                let dsp = DspProcessorFactory::new();
                let host =
                    rizzdaw_cli::forge::ProjectForge::new(&path, &rizz_persist::NoCodec, &dsp);
                let mut verified = Patches::new();
                let source = relocated.as_deref().unwrap_or(&input);
                for track in source.tracks() {
                    // A replaced or dropped session cannot interrupt a file
                    // read, but must not start another after that read ends.
                    if Arc::strong_count(&input) == 1 {
                        return;
                    }
                    if let Some(slot) = track.native_instrument().filter(|s| s.enabled)
                        && let Ok(Some(patch)) = host.verify(source, track, slot)
                    {
                        verified.insert(slot.id, (track.id(), patch));
                    }
                }
                let _ = tx.send(verified);
            });
        let Ok(worker) = worker else {
            return Some(Patches::new());
        };
        self.worker = Some(worker);
        self.job = Some(Job {
            doc: snapshot,
            source: project.to_owned(),
            result,
        });
        None
    }
}

#[cfg(test)]
#[test]
fn forge_desktop_rejects_stale_job_and_plays_verified_source_without_decoded_media() {
    use rizz_core::{
        Clip, ClipId, MediaId, MediaRef, NativeInstrumentSlot, Passthrough, Rgb, Ticks, Track,
        document::Blake3Hex,
    };
    use rizz_engine::alloc_guard;
    use rizz_plugin_clap::host_service::PluginHostService;
    use serde_json::json;
    use std::time::{Duration, Instant};
    let staging = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let path = staging.path().join("Playback.rizz");
    let id = TrackId::new();
    let device = DeviceId::new();
    let media = MediaId::new();
    let file = MediaRef::new(
        media,
        "source.wav",
        Blake3Hex::new("ab".repeat(32)).unwrap(),
        1,
        48000,
        96000,
    )
    .unwrap();
    let pattern = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{"version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":[{"start":0,"duration":480,"key":48,"velocity":100}]}}});
    let clip = Clip::new(ClipId::new(), media, Ticks(0), Ticks(3840))
        .unwrap()
        .with_passthrough(Passthrough::from_json(pattern.to_string()));
    let track = Track::new(id, "Forge", Rgb::new(10, 20, 30)).with_clip(clip.into());
    let doc = (*crate::project::untitled())
        .clone()
        .with_media(file.into())
        .with_tracks(vec![track.into()]);
    let dsp = DspProcessorFactory::new();
    let worker = rizzdaw_cli::forge::ProjectForge::new(&path, &rizz_persist::NoCodec, &dsp);
    let slot = NativeInstrumentSlot {
        id: device,
        enabled: true,
        patch_json: json!({"version":1,"set":{"osc1.table":"Basic"}}).to_string(),
    };
    let live = worker.convert(&doc, id, slot.clone(), 48000).unwrap();
    let mut modified = slot;
    modified.patch_json = json!({"version":1,"set":{"osc1.table":"Coil Jaw"}}).to_string();
    let edited = live.clone().with_tracks(vec![
        live.tracks()[0]
            .as_ref()
            .clone()
            .with_native_instrument(Some(modified))
            .into(),
    ]);
    let mut verifier = Verifier::default();
    assert!(verifier.poll(&live, Some(&path)).is_none());
    let first = Arc::downgrade(&verifier.job.as_ref().unwrap().doc);
    assert!(verifier.poll(&edited, Some(&path)).is_none());
    assert!(verifier.poll(&live, Some(&path)).is_none());
    assert!(verifier.poll(&doc, None).unwrap().is_empty());
    assert!(verifier.job.is_none());
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(patches) = verifier.poll(&edited, Some(&path)) {
            assert!(
                patches.is_empty(),
                "a changed slot admitted the previous job"
            );
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert!(first.upgrade().is_none());
    let (fake, mut audio) = super::tests::fake_audio();
    let host = PluginHostService::new_with_clap(rizz_plugin::ScanCache::new());
    audio.poll(&live).unwrap();
    audio.transport(super::TransportCmd::Play);
    audio.flush_project(&live, &host, Some(&path)).unwrap();
    assert!(audio.plan.is_none());
    // Editing while the first rebuild waits must retain Play but discard
    // the old patch. Restore the original before the next callback.
    audio.flush_project(&edited, &host, Some(&path)).unwrap();
    assert!(audio.plan.is_none());
    let deadline = Instant::now() + Duration::from_secs(15);
    while audio.plan.is_none() {
        assert!(Instant::now() < deadline);
        audio.flush_project(&live, &host, Some(&path)).unwrap();
        std::thread::yield_now();
    }
    assert_eq!(
        audio.plan.as_ref().unwrap().device_available(device),
        Some(true)
    );
    let mut out = [0f32; 2048];
    let callback = fake.callbacks().unwrap();
    alloc_guard::assert_no_alloc(|| callback.render(&mut out, 2));
    assert!(out.iter().all(|s| s.is_finite()) && out.iter().any(|s| s.abs() > 0.001));
    let reference = out;
    let backing = &live.media()[&live.tracks()[0].clips()[0].media()];
    let wav = path.with_file_name(backing.path_relative().unwrap());
    // A valid resident compatibility copy remains usable after the disk
    // source changes. Neither missing nor substituted bytes authorize DSP.
    for missing in [true, false] {
        let (fake, mut audio) = super::tests::fake_audio();
        if missing {
            rizz_media::import_blocking(
                &wav,
                &rizz_media::ImportOptions {
                    media_id: Some(backing.id()),
                    engine_rate: Some(48000),
                    peaks: None,
                    cache: Some(audio.cache.clone()),
                },
            )
            .unwrap();
            std::fs::rename(&wav, wav.with_extension("offline")).unwrap();
        } else {
            std::fs::write(&wav, b"wrong content").unwrap();
        }
        audio.poll(&live).unwrap();
        audio.transport(super::TransportCmd::Play);
        let deadline = Instant::now() + Duration::from_secs(15);
        while audio.plan.is_none() {
            assert!(Instant::now() < deadline);
            audio.flush_project(&live, &host, Some(&path)).unwrap();
            std::thread::yield_now();
        }
        assert_eq!(audio.plan.as_ref().unwrap().device_available(device), None);
        let cb = fake.callbacks().unwrap();
        alloc_guard::assert_no_alloc(|| cb.render(&mut out, 2));
        if missing {
            assert_eq!(
                out.iter()
                    .zip(reference)
                    .position(|(x, y)| x.to_bits() != y.to_bits()),
                None
            );
        } else {
            assert!(out.iter().all(|x| *x == 0.));
        }
    }
}
