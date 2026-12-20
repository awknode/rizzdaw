//! Worker trial for bounded selection audition. A cue is the actual mix
//! between two scheduled sample edges, including history and downstream
//! compensation. Do not run a second transport or change the rehearsal loop.
use super::*;
use rizz_core::Clip;

struct Cue {
    revision: u64,
    plan: u64,
    samples: [Vec<f32>; 2],
}

impl Cue {
    fn current(&self, ctl: &DocumentController) -> bool {
        self.revision == ctl.document_revision() && self.plan == ctl.audio.plan.generation()
    }
}

fn prepare(
    ctl: &DocumentController,
    clip: &Arc<Clip>,
    group: &[usize],
    cancel: ExportProgress,
) -> Result<JoinHandle<Result<Cue>>> {
    ensure!(
        !ctl.plugins_active() && ctl.offline_inserts() == 0,
        "External inserts require owner-thread rendering"
    );
    let span = ctl.note_span(clip, group)?;
    let first = usize::try_from(span.frames.start)?;
    let end = usize::try_from(span.frames.end)?;
    let length = end.checked_sub(first).context("Invalid scheduled range")?;
    // Bound memory independently of the amount of history. Never truncate
    // either the cue or its preroll to satisfy the budget.
    ensure!(
        length > 0 && length <= 1_536_000 && end <= 28_800_000,
        "Selection or its history is too long"
    );
    let revision = ctl.document_revision();
    let plan = ctl.audio.plan.generation();
    let snapshot = ctl.wav_snapshot();
    thread::Builder::new()
        .name("rune-cue".into())
        .spawn(move || {
            cancel.check()?;
            let compiled = snapshot.plan(None)?;
            let delay = compiled.output_latency();
            let from = first.checked_add(delay).context("Cue onset overflow")?;
            let to = end.checked_add(delay).context("Cue release overflow")?;
            ensure!(to <= 28_800_000, "Compensated cue exceeds preroll budget");
            let mut renderer = OfflineRenderer::new(compiled.clone(), BLOCK)?;
            let mut samples = [Vec::with_capacity(length), Vec::with_capacity(length)];
            let mut scratch = [[0.; BLOCK]; 2];
            for at in (0..to).step_by(BLOCK) {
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
            Ok(Cue {
                revision,
                plan,
                samples,
            })
        })
        .context("Starting selection worker")
}

#[test]
fn selected_mix_cue_matches_compensated_master_and_rejects_undo() -> Result<()> {
    use rizz_core::{BuiltinKind, edit::DeviceTarget};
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
    let cue = prepare(&ctl, &clip, &[2, 1], ExportProgress::default())?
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
