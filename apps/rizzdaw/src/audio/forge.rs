//! One verifier per desktop session, outside the callback and UI. Only a
//! modeled slot can start a job; ordinary and opaque projects use the WAV.
use rizz_core::{DeviceId, Document, TrackId};
use rizz_engine::{DspProcessorFactory, forge_node::Patch};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc,
};

pub(super) type Patches = HashMap<DeviceId, (TrackId, Patch)>;

struct Job {
    doc: Document,
    source: PathBuf,
    result: mpsc::Receiver<Patches>,
}

#[derive(Default)]
pub(super) struct Verifier {
    job: Option<Job>,
}

impl Verifier {
    /// Never queue a second disk scan behind an obsolete edit. Retain the
    /// receiver until its worker exits, discard stale results and then
    /// verify the most recent document and project-relative media base.
    pub(super) fn poll(&mut self, doc: &Document, project: Option<&Path>) -> Option<Patches> {
        let Some(project) = project.filter(|_| {
            doc.tracks()
                .iter()
                .any(|t| t.native_instrument().is_some_and(|s| s.enabled))
        }) else {
            // A non-native replacement must never wait for the old job.
            if let Some(job) = self.job.as_mut() {
                job.source.clear();
                if !matches!(job.result.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                    self.job = None;
                }
            }
            return Some(Patches::new());
        };
        if let Some(job) = &self.job {
            let result = match job.result.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => Patches::new(),
                Ok(result) => result,
            };
            let current = job.source == project && job.doc == *doc;
            self.job = None;
            if current {
                return Some(result);
            }
        }
        let input = doc.clone();
        let path = project.to_owned();
        let (tx, result) = mpsc::sync_channel(1);
        let worker = std::thread::Builder::new()
            .name("forge-playback".into())
            .spawn(move || {
                let dsp = DspProcessorFactory::new();
                let host =
                    rizzdaw_cli::forge::ProjectForge::new(&path, &rizz_persist::NoCodec, &dsp);
                let mut verified = Patches::new();
                for track in input.tracks() {
                    if let Some(slot) = track.native_instrument().filter(|s| s.enabled)
                        && let Ok(Some(patch)) = host.verify(&input, track, slot)
                    {
                        verified.insert(slot.id, (track.id(), patch));
                    }
                }
                let _ = tx.send(verified);
            });
        if worker.is_err() {
            return Some(Patches::new());
        }
        self.job = Some(Job {
            doc: doc.clone(),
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
    let (fake, mut audio) = super::tests::fake_audio();
    let host = PluginHostService::new_with_clap(rizz_plugin::ScanCache::new());
    audio.poll(&live).unwrap();
    audio.transport(super::TransportCmd::Play);
    audio.flush_project(&live, &host, Some(&path)).unwrap();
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
}
