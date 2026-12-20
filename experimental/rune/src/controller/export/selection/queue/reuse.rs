//! One worker-private copy of the most recently published selection. A hit
//! skips the graph and history pass. Neither cache data nor weak references
//! enter the output packet, and a replay gets its own cancellation handle.
use super::*;
use std::sync::Weak;

// 4 MiB stereo payload. Larger ranges retain the normal streaming path.
const LIMIT: usize = 524_288;
const MEDIA_LIMIT: usize = 1024;
type BufferRef = Option<Weak<rizz_media::DecodedBuffer>>;

struct Source {
    doc: Weak<Document>,
    media: Vec<(rizz_core::MediaId, BufferRef)>,
    first: usize,
    end: usize,
}

impl Source {
    fn capture(job: &Job) -> Option<Self> {
        let snap = &job.snapshot;
        if job.end - job.first > LIMIT
            || snap.doc.media().len() > MEDIA_LIMIT
            || !matches!(job.cut, edges::Cut::Taper)
        {
            return None;
        }
        let media = snap
            .doc
            .media()
            .keys()
            .map(|&id| {
                let buffer = snap.media.cache().get(id, snap.rate);
                (id, buffer.as_ref().map(Arc::downgrade))
            })
            .collect();
        Some(Self {
            doc: Arc::downgrade(&snap.doc),
            media,
            first: job.first,
            end: job.end,
        })
    }

    fn matches(&self, job: &Job) -> bool {
        let snap = &job.snapshot;
        self.first == job.first
            && self.end == job.end
            && self.doc.ptr_eq(&Arc::downgrade(&snap.doc))
            && self.media.iter().all(|(id, old)| {
                match (old, snap.media.cache().get(*id, snap.rate)) {
                    (None, None) => true,
                    (Some(a), Some(b)) => a.ptr_eq(&Arc::downgrade(&b)),
                    _ => false,
                }
            })
    }
}

pub(super) struct Last {
    source: Source,
    stream: player::Previous,
    cue: Cue,
}

fn copy(samples: &[Vec<f32>; 2], progress: &ExportProgress) -> Result<[Vec<f32>; 2]> {
    let mut out = [Vec::new(), Vec::new()];
    for (src, dst) in samples.iter().zip(&mut out) {
        dst.reserve_exact(src.len());
        for chunk in src.chunks(BLOCK) {
            progress.check()?;
            dst.extend_from_slice(chunk);
        }
    }
    Ok(out)
}

pub(super) fn render(
    last: &mut Option<Last>,
    ticket: &player::Ticket,
    job: Job,
    boundary: impl FnMut(usize),
) -> Result<Cue> {
    job.cancel.check()?;
    if let Some(entry) = last.as_mut()
        && matches!(job.cut, edges::Cut::Taper)
        && entry.stream.immediately_precedes(ticket)
        && entry
            .cue
            .progress
            .as_ref()
            .and_then(ExportProgress::completed_phases)
            .is_some()
        && entry.cue.revision == job.revision
        && entry.cue.plan == job.plan
        && entry.cue.rate == job.snapshot.rate
        && entry.source.matches(&job)
    {
        job.cancel.begin()?;
        let samples = copy(&entry.cue.samples, &job.cancel)?;
        job.cancel.flush()?;
        entry.stream = player::Previous::capture(ticket);
        entry.cue.progress = Some(job.cancel.clone());
        return Ok(Cue {
            samples,
            progress: Some(job.cancel),
            revision: entry.cue.revision,
            plan: entry.cue.plan,
            rate: entry.cue.rate,
        });
    }
    // Evict before allocating a replacement. A cancelled or refused result
    // never reaches Complete, so it cannot authorize a cache hit.
    *last = None;
    let source = Source::capture(&job);
    let progress = job.cancel.clone();
    let cue = job.render(boundary)?;
    if let Some(source) = source {
        let samples = copy(&cue.samples, &progress)?;
        *last = Some(Last {
            source,
            stream: player::Previous::capture(ticket),
            cue: Cue {
                samples,
                progress: Some(progress),
                revision: cue.revision,
                plan: cue.plan,
                rate: cue.rate,
            },
        });
    }
    Ok(cue)
}

#[test]
fn selected_mix_cue_cached_source_checks_decoded_identity_and_budget() -> Result<()> {
    let folder = super::super::super::tests::Folder::new()?;
    let file = DocumentController::create(&folder.0.join("Identity.rizz"))?;
    let mut ctl = DocumentController::open(file, true)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    let clip = ctl.project().track(id).unwrap().clips()[0].clone();
    ctl.insert_note(&clip, 240, 60, 120, 96)?;
    let clip = ctl.project().track(id).unwrap().clips()[0].clone();
    let mut job = Job::capture(
        &ctl,
        &clip,
        &[0],
        ExportProgress::default(),
        edges::Cut::Taper,
    )?;
    let rate = job.snapshot.rate;
    let buffer = || Arc::new(rizz_media::DecodedBuffer::new(vec![vec![0.; 32]], rate).unwrap());
    let original = buffer();
    let cache = job.snapshot.media.cache();
    cache.insert(clip.media(), original.clone());
    let source = Source::capture(&job).unwrap();
    assert!(source.matches(&job));
    cache.insert(clip.media(), buffer());
    assert!(!source.matches(&job));
    cache.insert(clip.media(), original);
    assert!(source.matches(&job));
    job.end = job.first + LIMIT;
    assert!(Source::capture(&job).is_some());
    job.end += 1;
    assert!(Source::capture(&job).is_none());
    Ok(())
}
