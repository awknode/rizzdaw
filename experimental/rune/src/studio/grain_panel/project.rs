//! Explicit project source requests. Keep one worker and only the latest
//! selection waiting behind it. Publish bins, never retain decoded PCM.
use super::{Capture, CloudModel, Origin, Studio};
use crate::visuals::StereoPeaks;
use rizz_core::{ClipId, Document, MediaId, ProjectId, TrackId};
use std::{path::PathBuf, sync::Arc, thread::JoinHandle};

// The verified source reader itself has no instrument dependencies. Reuse
// that exact implementation in workspace-only builds as well.
#[cfg(not(feature = "manifold-experimental"))]
#[path = "../../controller/manifold/granular.rs"]
mod granular;
#[cfg(not(feature = "manifold-experimental"))]
use granular::GrainSource;
#[cfg(feature = "manifold-experimental")]
use rizzdaw_rune::controller::manifold::granular::GrainSource;

const BUDGET: u64 = 256 * 1024 * 1024;
const COLUMNS: usize = 480;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone)]
pub(super) struct Selection {
    session: ProjectId,
    revision: u64,
    track: TrackId,
    clip: ClipId,
    media: MediaId,
    path: PathBuf,
}

impl Selection {
    fn read(s: &Studio) -> Option<Self> {
        let track = s.song.doc().tracks().get(s.track)?;
        let clip = track.clips().get(s.clip)?;
        Some(Self {
            session: s.session_id,
            revision: s.song.ctl.document_revision(),
            track: track.id(),
            clip: clip.id(),
            media: clip.media(),
            path: s.song.ctl.source().to_owned(),
        })
    }

    pub(super) fn current(&self, s: &Studio) -> bool {
        self.session == s.session_id
            && self.revision == s.song.ctl.document_revision()
            && self.path == s.song.ctl.source()
            && s.song.doc().tracks().get(s.track).is_some_and(|track| {
                track.id() == self.track
                    && track
                        .clips()
                        .get(s.clip)
                        .is_some_and(|clip| clip.id() == self.clip && clip.media() == self.media)
            })
    }
}

#[derive(Default)]
pub(super) struct Loader {
    requested: Option<Selection>,
    job: Option<(u64, JoinHandle<Result<Capture>>)>,
    message: Option<&'static str>,
}

impl Loader {
    pub(super) fn waiting(&self) -> bool {
        self.requested.is_some()
    }

    pub(super) fn cancel(&mut self) {
        self.requested = None;
        self.message = None;
    }

    pub(super) fn status(&self) -> &'static str {
        if self.waiting() {
            "Verifying selected clip…"
        } else {
            self.message
                .unwrap_or("Choose an audio clip in Arrange, then load Selected clip.")
        }
    }
}

pub(crate) fn request(s: &mut Studio) {
    super::interrupt(s);
    s.grain_panel.capture = None;
    s.grain_panel.loader.requested = Selection::read(s);
}

fn spawn(s: &Studio, selection: Selection, revision: u64) -> Result<JoinHandle<Result<Capture>>> {
    // Same native pre-gain clip bounds as the sampler. The resident cache
    // provides bounds only; read_stereo revalidates the actual media bytes.
    let (_, range) = s
        .song
        .ctl
        .sampler_region(selection.clip)
        .map_err(|_| "Choose an available audio clip of at least 16 native frames.")?;
    let doc = s.song.doc().clone();
    let media = doc
        .media()
        .get(&selection.media)
        .ok_or("Clip media is missing.")?;
    let source = GrainSource::new(media, range.start as u64..range.end as u64)
        .map_err(|_| "Choose mono or stereo audio trimmed to at most 1,440,000 native frames.")?;
    std::thread::Builder::new()
        .name("grain-clip".into())
        .spawn(move || decode(doc, selection, source, revision))
        .map_err(|_| "Could not start the clip worker.")
}

fn decode(
    doc: Arc<Document>,
    selection: Selection,
    source: GrainSource,
    revision: u64,
) -> Result<Capture> {
    let clip = doc
        .track(selection.track)
        .and_then(|t| t.clip(selection.clip))
        .filter(|clip| clip.media() == source.media_id())
        .ok_or("Clip source changed.")?;
    if rizz_engine::freeze::has_pattern(clip) {
        return Err("Select an audio clip rather than a MIDI pattern.");
    }
    let pcm = source.read_stereo(&doc, &selection.path, BUDGET).map_err(
        |_| "Could not verify clip audio within the preview budget. Check the source media.",
    )?;
    let index = StereoPeaks::build(pcm).ok_or("Invalid clip audio.")?;
    let region = source.region();
    let frames = index.frames();
    if frames as u64 != region.end - region.start {
        return Err("Clip source length changed.");
    }
    let peaks = index
        .columns(0..frames, COLUMNS)
        .map(|p| p.combined())
        .collect();
    let original = CloudModel {
        key: format!("clip-{}-{revision}", selection.clip),
        peaks,
        crop_start: 0.,
        crop_end: 1.,
        position: 0.5,
        spray: 0.,
        voices: Vec::new(),
        frame_count: frames as u64,
        data_revision: revision,
    };
    Ok(Capture {
        hints: None,
        preview: original.clone(),
        original,
        sample_rate: source.rate(),
        origin: Origin::Clip {
            selection,
            name: clip.name().chars().take(48).collect(),
            first: region.start,
        },
    })
}

pub(super) fn poll(s: &mut Studio) -> bool {
    let state = &s.grain_panel;
    if state.capture.as_ref().is_some_and(|c| !c.current(s))
        || state
            .loader
            .requested
            .as_ref()
            .is_some_and(|sel| !sel.current(s))
    {
        super::interrupt(s);
        s.grain_panel.capture = None;
        s.grain_panel.loader.message = Some("Selection changed. Load Selected clip again.");
        return true;
    }
    let Some(selection) = &state.loader.requested else {
        return false;
    };
    let revision = state.revision;
    if let Some((_, job)) = &state.loader.job {
        if !job.is_finished() {
            return false;
        }
        let Some((token, job)) = s.grain_panel.loader.job.take() else {
            return false;
        };
        if token != revision {
            return false;
        }
        s.grain_panel.loader.requested = None;
        match job.join().unwrap_or(Err("Clip worker stopped.")) {
            Ok(c) if c.current(s) => s.grain_panel.capture = Some(c),
            Ok(_) => s.grain_panel.loader.message = Some("Clip source changed."),
            Err(msg) => s.grain_panel.loader.message = Some(msg),
        }
        return true;
    }
    match spawn(s, selection.clone(), revision) {
        Ok(job) => {
            s.grain_panel.loader.job = Some((revision, job));
            false
        }
        Err(msg) => {
            s.grain_panel.loader.requested = None;
            s.grain_panel.loader.message = Some(msg);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_ui::cloud::{self, CloudHost, CloudIntent};
    use std::{
        path::Path,
        time::{Duration, Instant},
    };

    fn fixture() -> anyhow::Result<Studio> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let mut s = Studio::new(crate::Score::load(&path, true)?);
        s.select_clip(0, 0);
        super::super::load(&mut s);
        Ok(s)
    }

    fn settle(s: &mut Studio) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while s.grain_panel.loader.waiting() {
            poll(s);
            assert!(Instant::now() < deadline, "clip worker timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn verified_clip_matches_native_pcm_and_never_inherits_reference_grains() -> anyhow::Result<()>
    {
        let mut s = fixture()?;
        let before = s.song.doc().clone();
        let history = s.song.ctl.undo_stack().undo_len();
        let clip = &before.tracks()[0].clips()[0];
        let (native, range) = s.song.ctl.sampler_region(clip.id())?;
        request(&mut s);
        assert!(s.cloud_model("f19").is_none());
        settle(&mut s);
        let m = &s.grain_panel.capture.as_ref().unwrap().preview;
        assert!(m.voices.is_empty());
        assert_eq!(m.frame_count, range.len() as u64);
        assert_eq!(m.peaks.len(), 480);
        let actual = native
            .channels()
            .iter()
            .flat_map(|ch| ch[range.clone()].iter())
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &v| {
                (lo.min(v), hi.max(v))
            });
        let shown = m
            .peaks
            .iter()
            .copied()
            .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
            .unwrap();
        assert_eq!(shown, actual);
        let key = m.key.clone();
        let frames = m.frame_count as f32;
        s.emit_cloud(CloudIntent::SetCrop {
            cloud: key.clone(),
            start: 127. / frames,
            end: 137. / frames,
            gesture_id: 1,
        });
        assert_eq!(
            cloud::crop_frames(s.cloud_model(&key).unwrap()),
            Some((127., 10.))
        );
        s.emit_cloud(CloudIntent::SetCrop {
            cloud: key.clone(),
            start: 127. / frames,
            end: 128. / frames,
            gesture_id: 2,
        });
        assert_eq!(
            cloud::crop_frames(s.cloud_model(&key).unwrap()),
            Some((127., 10.))
        );
        super::super::reset(&mut s);
        assert!(s.cloud_model(&key).unwrap().voices.is_empty());
        s.select_clip(0, 1);
        assert!(
            s.cloud_model(&key).is_none(),
            "selection is guarded even before the next poll"
        );
        assert!(poll(&mut s));
        super::super::load(&mut s);
        assert_eq!(s.cloud_model("f19").unwrap().voices.len(), 9);
        assert!(Arc::ptr_eq(&before, s.song.doc()));
        assert_eq!(history, s.song.ctl.undo_stack().undo_len());
        Ok(())
    }

    #[test]
    fn hidden_and_superseded_requests_cannot_publish() -> anyhow::Result<()> {
        let mut s = fixture()?;
        request(&mut s);
        super::super::interrupt(&mut s);
        assert!(!poll(&mut s));
        assert!(s.grain_panel.loader.job.is_none());
        request(&mut s);
        poll(&mut s);
        let first = s.grain_panel.loader.job.as_ref().unwrap().0;
        s.select_clip(0, 1);
        request(&mut s);
        assert_eq!(s.grain_panel.loader.job.as_ref().unwrap().0, first);
        settle(&mut s);
        let c = s.grain_panel.capture.as_ref().unwrap();
        assert!(c.current(&s));
        assert_ne!(c.preview.data_revision, first);
        assert!(c.preview.voices.is_empty());
        Ok(())
    }
}
