//! Worker trial for bounded selection audition. A cue is the actual mix
//! between two scheduled sample edges, including history and downstream
//! compensation. Do not run a second transport or change the rehearsal loop.
use super::*;
use rizz_core::Clip;
mod delivery;
mod edges;
pub(in crate::controller) mod player;
mod queue;

const MAX_CUE_FRAMES: usize = 1_536_000;

struct Cue {
    // Only the editor may commit a worker result. Removed before enqueue.
    progress: Option<ExportProgress>,
    revision: u64,
    plan: u64,
    rate: u32,
    samples: [Vec<f32>; 2],
}

impl Cue {
    fn current(&self, ctl: &DocumentController) -> bool {
        self.revision == ctl.document_revision()
            && self.plan == ctl.audio.plan.generation()
            && self.rate == ctl.render_rate()
    }
}

fn prepare(
    ctl: &DocumentController,
    clip: &Arc<Clip>,
    group: &[usize],
    cancel: ExportProgress,
) -> Result<JoinHandle<Result<Cue>>> {
    prepare_with_edges(ctl, clip, group, cancel, edges::Cut::Exact)
}

fn prepare_with_edges(
    ctl: &DocumentController,
    clip: &Arc<Clip>,
    group: &[usize],
    cancel: ExportProgress,
    cut: edges::Cut,
) -> Result<JoinHandle<Result<Cue>>> {
    let job = Job::capture(ctl, clip, group, cancel, cut)?;
    thread::Builder::new()
        .name("rune-cue".into())
        .spawn(move || job.render(|_| {}))
        .context("Starting selection worker")
}

// A self-contained job can be replaced before compilation. The streaming
// device and document controller stay with the editor.
struct Job {
    snapshot: Snapshot,
    fades: [usize; 2],
    first: usize,
    end: usize,
    plan: u64,
    revision: u64,
    cancel: ExportProgress,
    cut: edges::Cut,
}

impl Job {
    fn capture(
        ctl: &DocumentController,
        clip: &Arc<Clip>,
        group: &[usize],
        cancel: ExportProgress,
        cut: edges::Cut,
    ) -> Result<Self> {
        Self::window(ctl, ctl.note_span(clip, group)?.frames, cancel, cut)
    }

    // A rehearsal window is one linear pass over the stored interval, even
    // when transport looping is off. Round absolute endpoints independently.
    fn rehearsal(ctl: &DocumentController, cut: edges::Cut) -> Result<Self> {
        Self::with_lead(ctl, cut, 0)
    }

    // Audible lead is musical time, distinct from hidden graph warm-up.
    // Subtract before mapping to frames; a rounded duration can start a
    // sample early. The stored loop and its exclusive end are untouched.
    fn with_lead(ctl: &DocumentController, cut: edges::Cut, lead_ticks: i64) -> Result<Self> {
        Self::with_context(ctl, cut, lead_ticks, 0)
    }

    // Post-roll auditions the following mix, including new attacks. It is
    // distinct from draining a stopped graph. Refuse unrepresentable ends
    // before capturing a snapshot or replacing an existing worker ticket.
    fn with_context(
        ctl: &DocumentController,
        cut: edges::Cut,
        lead_ticks: i64,
        post_ticks: i64,
    ) -> Result<Self> {
        ensure!(lead_ticks >= 0, "Negative rehearsal lead");
        ensure!(post_ticks >= 0, "Negative rehearsal post-roll");
        let (a, b) = WavRange::Loop.bounds(ctl.project())?;
        let start = Ticks((a.get() - lead_ticks).max(0));
        let end = Ticks(
            b.get()
                .checked_add(post_ticks)
                .context("Rehearsal end overflow")?,
        );
        let map = &ctl.audio.map;
        let frames = map.ticks_to_samples(start).get()..map.ticks_to_samples(end).get();
        let mut job = Self::window(ctl, frames, ExportProgress::default(), cut)?;
        let left = usize::try_from(map.ticks_to_samples(a).get())?;
        let right = usize::try_from(map.ticks_to_samples(b).get())?;
        ensure!(
            job.first <= left && left < right && right <= job.end,
            "Invalid rehearsal context"
        );
        job.fades = edges::spans(
            job.end - job.first,
            job.snapshot.rate,
            [left - job.first, job.end - right],
        );
        Ok(job)
    }

    fn window(
        ctl: &DocumentController,
        frames: Range<i64>,
        cancel: ExportProgress,
        cut: edges::Cut,
    ) -> Result<Self> {
        ensure!(
            !ctl.plugins_active() && ctl.offline_inserts() == 0,
            "External inserts require owner-thread rendering"
        );
        let first = usize::try_from(frames.start)?;
        let end = usize::try_from(frames.end)?;
        let length = end.checked_sub(first).context("Invalid scheduled range")?;
        // Bound memory independently of the amount of history. Never truncate
        // either the cue or its preroll to satisfy the budget.
        ensure!(
            length > 0 && length <= MAX_CUE_FRAMES && end <= 28_800_000,
            "Selection or its history is too long"
        );
        let revision = ctl.document_revision();
        let plan = ctl.audio.plan.generation();
        let snapshot = ctl.wav_snapshot();
        Ok(Self {
            fades: edges::spans(length, snapshot.rate, [0, 0]),
            snapshot,
            first,
            end,
            plan,
            revision,
            cancel,
            cut,
        })
    }

    fn render(self, mut boundary: impl FnMut(usize)) -> Result<Cue> {
        let Self {
            snapshot,
            fades,
            first,
            end,
            plan,
            revision,
            cancel,
            cut,
        } = self;
        let rate = snapshot.rate;
        let length = end - first;
        cancel.begin()?;
        let compiled = snapshot.plan(None)?;
        cancel.check()?;
        let delay = compiled.output_latency();
        let from = first.checked_add(delay).context("Cue onset overflow")?;
        let to = end.checked_add(delay).context("Cue release overflow")?;
        ensure!(to <= 28_800_000, "Compensated cue exceeds preroll budget");
        let mut renderer = OfflineRenderer::new(compiled.clone(), BLOCK)?;
        let mut samples = [Vec::with_capacity(length), Vec::with_capacity(length)];
        let mut scratch = [[0.; BLOCK]; 2];
        for at in (0..to).step_by(BLOCK) {
            boundary(at);
            cancel.check()?;
            let n = BLOCK.min(to - at);
            let [l, r] = &mut scratch;
            renderer.render_into(&mut l[..n], &mut r[..n]);
            let engine = renderer.engine_mut();
            ensure!(
                !engine.is_faulted() && engine.position_samples() == (at + n) as i64,
                "Offline audition interrupted"
            );
            if at + n > from {
                for (dst, src) in samples.iter_mut().zip(&scratch) {
                    dst.extend_from_slice(&src[from.saturating_sub(at)..n]);
                }
            }
        }
        snapshot.check_devices(&compiled)?;
        cancel.check()?;
        ensure!(
            samples.iter().all(|ch| ch.len() == length),
            "Incomplete audition"
        );
        if matches!(cut, edges::Cut::Taper) {
            edges::apply(&mut samples, fades);
        }
        cancel.flush()?;
        Ok(Cue {
            progress: Some(cancel),
            revision,
            plan,
            rate,
            samples,
        })
    }
}

#[test]
fn selected_mix_cue_matches_compensated_master_and_rejects_undo() -> Result<()> {
    use rizz_core::{BuiltinKind, edit::DeviceTarget};
    assert!(rizz_engine::alloc_guard::is_installed());
    let folder = super::tests::Folder::new()?;
    let path = DocumentController::create(&folder.0.join("Cue.rizz"))?;
    let mut ctl = DocumentController::open(path, true)?;
    ctl.set_tempo(120.)?;
    assert_eq!(ctl.render_rate(), 48_000);
    let id = ctl.add_forge_track("Gold Finch")?;
    let source = |ctl: &DocumentController| ctl.project().track(id).unwrap().clips()[0].clone();
    // A longer note begins before the selected pair and rings under both.
    for (at, key, duration) in [(0, 48, 1440), (241, 64, 360), (721, 67, 194)] {
        ctl.insert_note(&source(&ctl), at, key, duration, 96)?;
    }
    let shaper = ctl.insert_builtin(DeviceTarget::Master, 0, BuiltinKind::Shaper)?;
    ctl.set_builtin_param(DeviceTarget::Master, shaper, "mix", 0.)?;
    ctl.set_loop(Some((60, 120)), true)?;
    let original = ctl.project().clone();
    let depth = ctl.undo_stack().undo_len();
    let clip = source(&ctl);
    let (mut port, mut output) = player::pair();
    let stream = player::Stream::capture(&ctl, 17);
    let ticket = port.request(stream);
    let published = ExportProgress::default();
    let cue = prepare(&ctl, &clip, &[2, 1], published.clone())?
        .join()
        .unwrap()?;
    assert!(cue.current(&ctl));
    assert!(Arc::ptr_eq(&original, ctl.project()));
    assert_eq!(ctl.undo_stack().undo_len(), depth);
    // 25 frames/tick, 120 frames of Shaper delay. Both ends are inside
    // 512-frame blocks. A seek without history loses the bass note.
    let wav = ctl.export_wav_with(WavRange::Ticks(0, 960), WavDepth::Float32)?;
    let reference = rizz_media::decode_file(&wav)?.buffer;
    for (channel, plane) in cue.samples.iter().enumerate() {
        assert!(plane.iter().any(|x| x.abs() > 1e-4));
        assert_eq!(plane.as_slice(), &reference.channel(channel)[6145..22995]);
    }
    assert!(port.publish(ticket, cue, stream));
    assert!(!published.cancel());
    let mut offset = 0;
    for frames in [1, 257, 31, 192, 193, 194, 89].into_iter().cycle() {
        let mut block = [[f32::NAN; 257]; 2];
        let [left, right] = &mut block;
        let copied = rizz_engine::alloc_guard::assert_no_alloc(|| {
            output.render(stream, true, &mut left[..frames], &mut right[..frames])
        });
        assert_eq!(copied, frames.min(16_850 - offset));
        for (ch, plane) in block.iter().enumerate() {
            let first = 6145 + offset;
            assert_eq!(
                &plane[..copied],
                &reference.channel(ch)[first..first + copied]
            );
            assert!(plane[copied..frames].iter().all(|&x| x == 0.));
            assert!(plane[frames..].iter().all(|x| x.is_nan()));
        }
        offset += copied;
        if offset == 16_850 {
            break;
        }
    }
    let cue = port.collect().expect("complete cue returned to owner");
    let ticket = port.request(stream);
    let delayed = ExportProgress::default();
    let tapered = prepare_with_edges(&ctl, &clip, &[2, 1], delayed.clone(), edges::Cut::Taper)?
        .join()
        .unwrap()?;
    for (exact, preview) in cue.samples.iter().zip(&tapered.samples) {
        assert_eq!(preview.len(), 16_850);
        assert_eq!((preview[0], preview[16_849]), (0., 0.));
        assert_eq!(&preview[240..16_610], &exact[240..16_610]);
        assert_eq!(preview[120], exact[120] * 0.5);
        assert_eq!(preview[16_729], exact[16_729] * 0.5);
    }
    // The worker has finished, but the editor has not published yet.
    assert!(delayed.cancel());
    assert!(!port.publish(ticket, tapered, stream));
    let mut untouched = [[0.75; 32]; 2];
    let [l, r] = &mut untouched;
    assert_eq!(output.render(stream, true, l, r), 0);
    assert_eq!(untouched, [[0.75; 32]; 2]);
    assert!(Arc::ptr_eq(&original, ctl.project()));
    assert_eq!(ctl.undo_stack().undo_len(), depth);
    let cancel = ExportProgress::default();
    assert!(cancel.cancel());
    assert!(prepare(&ctl, &clip, &[1], cancel)?.join().unwrap().is_err());
    ctl.set_pan(id, 0.25)?;
    assert_eq!(cue.plan, ctl.audio.plan.generation());
    assert!(!cue.current(&ctl), "fast mix edit must expire the cue");
    assert!(ctl.undo()?);
    assert!(Arc::ptr_eq(&original, ctl.project()));
    assert!(!cue.current(&ctl));
    Ok(())
}
