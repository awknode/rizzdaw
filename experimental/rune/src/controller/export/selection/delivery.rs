//! Drive a real selection worker and two independent device renderers. The
//! control device never receives a preview packet or a monitor override.
use super::*;
use crate::controller::Audio;
use rizz_audio_io::fake::{FakeBackend, FakeDevice};
use rizz_core::engine_api::TransportCmd;
use rizz_engine::alloc_guard;

fn device() -> FakeBackend {
    let backend = FakeBackend::new();
    backend.add_device(FakeDevice::new("trial", "Trial"));
    backend.set_default(Some("trial"));
    backend
}

fn callback(backend: &FakeBackend) -> [f32; 1024] {
    let cb = backend.callbacks().expect("running trial device");
    let mut out = [f32::NAN; 1024];
    alloc_guard::assert_no_alloc(|| cb.render(&mut out, 2));
    assert!(out.iter().all(|x| x.is_finite()));
    out
}

#[test]
fn selected_mix_cue_rehearsal_rounds_both_edges_with_transport_loop_enabled() -> Result<()> {
    let folder = super::super::tests::Folder::new()?;
    let file = DocumentController::create(&folder.0.join("Loop clock.rizz"))?;
    let mut ctl = DocumentController::open(file, true)?;
    ctl.set_tempo(120.)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    let clip = ctl.project().track(id).unwrap().clips()[0].clone();
    ctl.insert_note(&clip, 0, 64, 960, 96)?;
    ctl.set_loop(Some((241, 462)), true)?;
    let doc = ctl.project().clone();
    let backend = device();
    ctl.audio = Audio::cue_trial(&doc, ctl.source(), backend.clone(), 44_100, None)?;
    assert_eq!(ctl.render_rate(), 44_100);
    let job = Job::rehearsal(&ctl, edges::Cut::Exact)?;
    // 44,100/1920 frames per tick. Rounding 221 ticks as a single
    // duration produces 5076 frames and drops the last sounding sample.
    assert_eq!((job.first, job.end), (5535, 10612));
    let cue = job.render(|_| {})?;
    let wav = ctl.export_wav_with(WavRange::Ticks(0, 960), WavDepth::Float32)?;
    let reference = rizz_media::decode_file(&wav)?.buffer;
    for (ch, samples) in cue.samples.iter().enumerate() {
        assert_eq!(samples.len(), 5077);
        assert!(samples.iter().any(|x| x.abs() > 1e-4));
        assert_eq!(samples.as_slice(), &reference.channel(ch)[5535..10612]);
    }
    assert!(Arc::ptr_eq(&doc, ctl.project()));
    assert!(ctl.project().loop_enabled());
    Ok(())
}

#[test]
fn selected_mix_cue_lead_matches_absolute_master_and_rejects_tempo_undo() -> Result<()> {
    let folder = super::super::tests::Folder::new()?;
    let file = DocumentController::create(&folder.0.join("Lead.rizz"))?;
    let mut ctl = DocumentController::open(file, true)?;
    ctl.set_tempo(120.)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    let clip = ctl.project().track(id).unwrap().clips()[0].clone();
    ctl.insert_note(&clip, 0, 64, 960, 96)?;
    ctl.set_loop(Some((241, 462)), false)?;
    let doc = ctl.project().clone();
    let trial = device();
    let (mut sender, bridge) = player::bridge();
    ctl.audio = Audio::cue_trial(&doc, ctl.source(), trial.clone(), 44_100, Some(bridge))?;
    sender.observe(&mut ctl);
    assert_eq!(callback(&trial), [0.; 1024]);
    let wav = ctl.export_wav_with(WavRange::Ticks(0, 960), WavDepth::Float32)?;
    let master = rizz_media::decode_file(&wav)?.buffer;
    // 5535 - 5513 = 22 but the first tick falls at frame 23.
    for (lead, start) in [(240, 23), (241, 0), (i64::MAX, 0)] {
        let job = Job::with_lead(&ctl, edges::Cut::Exact, lead)?;
        assert_eq!((job.first, job.end), (start, 10612));
        let cue = job.render(|_| {})?;
        for (ch, plane) in cue.samples.iter().enumerate() {
            assert_eq!(plane, &master.channel(ch)[start..10612]);
            assert!(plane[..5000].iter().any(|x| x.abs() > 1e-4));
        }
    }
    let (mut q, worker) = queue::Queue::start(&sender, |_| {})?;
    let late = q.press_lead(&sender, &ctl, 240)?;
    q.wait_ready();
    ctl.set_tempo(96.)?;
    assert_eq!(callback(&trial), [0.; 1024]);
    assert!(ctl.undo()?);
    assert_eq!(callback(&trial), [0.; 1024]);
    assert!(Arc::ptr_eq(&doc, ctl.project()));
    assert_eq!(q.poll(&mut sender, &ctl)?, Some(false));
    let _fresh = q.press_lead(&sender, &ctl, 240)?;
    q.wait_ready();
    late.release(&mut sender);
    assert!(q.press_lead(&sender, &ctl, -1).is_err());
    assert_eq!(q.poll(&mut sender, &ctl)?, Some(true));
    let mut expected = [0, 1].map(|ch| master.channel(ch)[23..10612].to_vec());
    edges::taper(&mut expected, 44_100);
    for block in 0..21 {
        for (i, frame) in callback(&trial).chunks_exact(2).enumerate() {
            for ch in 0..2 {
                assert_eq!(
                    frame[ch],
                    expected[ch].get(block * 512 + i).copied().unwrap_or(0.)
                );
            }
        }
    }
    assert!(sender.returned());
    drop(q);
    worker.join().unwrap();
    // The bare loop fits; the lead would exceed the shared cue limit.
    ctl.set_loop(Some((70000, 70240)), false)?;
    assert!(Job::rehearsal(&ctl, edges::Cut::Exact).is_ok());
    assert!(Job::with_lead(&ctl, edges::Cut::Exact, 70000).is_err());
    Ok(())
}

#[test]
fn selected_mix_cue_postroll_includes_next_attack_and_keys_cache_by_compensated_end() -> Result<()>
{
    use rizz_core::{BuiltinKind, edit::DeviceTarget};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let folder = super::super::tests::Folder::new()?;
    let path = DocumentController::create(&folder.0.join("After release.rizz"))?;
    let mut ctl = DocumentController::open(path, true)?;
    ctl.set_tempo(120.)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    let clip = ctl.project().track(id).unwrap().clips()[0].clone();
    ctl.insert_note(&clip, 462, 67, 480, 105)?;
    let shaper = ctl.insert_builtin(DeviceTarget::Master, 0, BuiltinKind::Shaper)?;
    ctl.set_builtin_param(DeviceTarget::Master, shaper, "mix", 0.)?;
    ctl.set_loop(Some((241, 462)), true)?;
    let doc = ctl.project().clone();
    let depth = ctl.undo_stack().undo_len();
    let trial = device();
    let (mut sender, bridge) = player::bridge();
    ctl.audio = Audio::cue_trial(&doc, ctl.source(), trial.clone(), 48_000, Some(bridge))?;
    sender.observe(&mut ctl);
    assert_eq!(callback(&trial), [0.; 1024]);
    let wav = ctl.export_wav_with(WavRange::Ticks(0, 960), WavDepth::Float32)?;
    let master = rizz_media::decode_file(&wav)?.buffer;
    // 120 compensated frames, 25 per tick. An enabled loop must not wrap
    // to the silent first pass when the post-roll crosses the right edge.
    let bare = Job::rehearsal(&ctl, edges::Cut::Exact)?.render(|_| {})?;
    assert!(bare.samples.iter().flatten().all(|&v| v == 0.));
    let extended = Job::with_context(&ctl, edges::Cut::Exact, 1, 120)?.render(|_| {})?;
    for (ch, plane) in extended.samples.iter().enumerate() {
        assert_eq!(plane, &master.channel(ch)[6120..14670]);
        assert!(plane[..5550].iter().all(|&v| v == 0.));
        assert!(plane[5550..].iter().any(|v| v.abs() > 1e-4));
    }
    let blocks = Arc::new(AtomicUsize::new(0));
    let count = blocks.clone();
    let (mut q, worker) = queue::Queue::worker(
        &sender,
        move |_| {
            count.fetch_add(1, Ordering::Relaxed);
        },
        true,
    )?;
    for (post, end, hit) in [(120, 14670, false), (120, 14670, true), (121, 14695, false)] {
        let _press = q.press_context(&sender, &ctl, 1, post)?;
        q.wait_ready();
        assert_eq!(blocks.swap(0, Ordering::Relaxed) == 0, hit);
        for invalid in [-1, i64::MAX, 61440] {
            assert!(q.press_context(&sender, &ctl, 1, invalid).is_err());
        }
        assert_eq!(q.poll(&mut sender, &ctl)?, Some(true));
        let mut expected = [0, 1].map(|ch| master.channel(ch)[6120..end].to_vec());
        // One tick of lead is 25 frames, even though this fixture happens
        // to be silent throughout that margin. The release has room for 5 ms.
        edges::apply(&mut expected, [25, 240]);
        for block in 0..expected[0].len().div_ceil(512) {
            for (i, frame) in callback(&trial).chunks_exact(2).enumerate() {
                for ch in 0..2 {
                    assert_eq!(
                        frame[ch],
                        expected[ch].get(block * 512 + i).copied().unwrap_or(0.)
                    );
                }
            }
        }
        assert!(sender.returned());
    }
    drop(q);
    worker.join().unwrap();
    assert_eq!(ctl.undo_stack().undo_len(), depth);
    assert!(Arc::ptr_eq(&doc, ctl.project()));
    Ok(())
}

#[test]
fn selected_mix_cue_context_origin_clamp_reuses_only_equivalent_pickups() -> Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let folder = super::super::tests::Folder::new()?;
    let path = DocumentController::create(&folder.0.join("Pickup.rizz"))?;
    let mut ctl = DocumentController::open(path, true)?;
    ctl.set_tempo(120.)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    let clip = ctl.project().track(id).unwrap().clips()[0].clone();
    ctl.insert_note(&clip, 0, 64, 960, 112)?;
    ctl.set_loop(Some((8, 144)), true)?;
    let doc = ctl.project().clone();
    let backend = device();
    let (mut sender, bridge) = player::bridge();
    ctl.audio = Audio::cue_trial(&doc, ctl.source(), backend.clone(), 44_100, Some(bridge))?;
    sender.observe(&mut ctl);
    assert_eq!(callback(&backend), [0.; 1024]);
    let wav = ctl.export_wav_with(WavRange::Ticks(0, 960), WavDepth::Float32)?;
    let master = rizz_media::decode_file(&wav)?.buffer;
    let blocks = Arc::new(AtomicUsize::new(0));
    let count = blocks.clone();
    let (mut queue, worker) = queue::Queue::worker(
        &sender,
        move |_| {
            count.fetch_add(1, Ordering::Relaxed);
        },
        true,
    )?;
    // Absolute ticks 8, 144 and 145 round to 184, 3308 and 3330 frames.
    // Here a one-tick release is 22 frames, not the standalone 23.
    for (lead, start, hit) in [
        (8, 0, false),
        (i64::MAX, 0, true),
        (7, 23, false),
        (9, 0, false),
        (8, 0, true),
    ] {
        let _press = queue.press_context(&sender, &ctl, lead, 1)?;
        queue.wait_ready();
        assert_eq!(blocks.swap(0, Ordering::Relaxed) == 0, hit);
        assert_eq!(queue.poll(&mut sender, &ctl)?, Some(true));
        let mut expected = [0, 1].map(|ch| master.channel(ch)[start..3330].to_vec());
        edges::apply(&mut expected, [184 - start, 22]);
        for (ch, plane) in expected.iter().enumerate() {
            let raw = master.channel(ch);
            assert_ne!(plane[..184 - start], raw[start..184]);
            assert_eq!(plane[184 - start..3308 - start], raw[184..3308]);
            assert_ne!(plane[3308 - start..], raw[3308..3330]);
        }
        for block in 0..7 {
            for (i, frame) in callback(&backend).chunks_exact(2).enumerate() {
                for ch in 0..2 {
                    assert_eq!(
                        frame[ch],
                        expected[ch].get(block * 512 + i).copied().unwrap_or(0.)
                    );
                }
            }
        }
        assert!(sender.returned());
    }
    drop(queue);
    worker.join().unwrap();
    assert!(Arc::ptr_eq(&doc, ctl.project()));
    Ok(())
}

#[test]
fn selected_mix_cue_context_replays_nonzero_margins_without_reusing_selection_fades() -> Result<()>
{
    use rizz_core::{BuiltinKind, edit::DeviceTarget};
    use std::sync::atomic::{AtomicUsize, Ordering};

    assert!(alloc_guard::is_installed());
    let folder = super::super::tests::Folder::new()?;
    let path = DocumentController::create(&folder.0.join("Audible margins.rizz"))?;
    let mut ctl = DocumentController::open(path, true)?;
    ctl.set_tempo(120.)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    // The held lower voice is already audible on both sides of the short
    // selection. Both requests will render exactly ticks [240, 360).
    for (start, key, duration) in [(0, 60, 960), (240, 67, 120)] {
        let clip = ctl.project().track(id).unwrap().clips()[0].clone();
        ctl.insert_note(&clip, start, key, duration, 96)?;
    }
    let shaper = ctl.insert_builtin(DeviceTarget::Master, 0, BuiltinKind::Shaper)?;
    ctl.set_builtin_param(DeviceTarget::Master, shaper, "mix", 0.)?;
    ctl.set_loop(Some((241, 358)), false)?;
    let doc = ctl.project().clone();
    let clip = doc.track(id).unwrap().clips()[0].clone();
    let depth = ctl.undo_stack().undo_len();
    let trial = device();
    let (mut sender, bridge) = player::bridge();
    ctl.audio = Audio::cue_trial(&doc, ctl.source(), trial.clone(), 48_000, Some(bridge))?;
    sender.observe(&mut ctl);
    assert_eq!(callback(&trial), [0.; 1024]);
    assert_eq!(ctl.note_span(&clip, &[1])?.frames, 6000..9000);
    let wav = ctl.export_wav_with(WavRange::Ticks(0, 960), WavDepth::Float32)?;
    let master = rizz_media::decode_file(&wav)?.buffer;
    // 120 frames of Shaper compensation. Require signal at both ends so
    // a wrong fade cannot pass by multiplying a run of zeroes.
    let raw = [0, 1].map(|ch| &master.channel(ch)[6120..9120]);
    for plane in raw {
        for margin in [&plane[1..25], &plane[2950..2999]] {
            assert!(margin.iter().any(|v| v.abs() > 1e-5));
        }
    }
    let blocks = Arc::new(AtomicUsize::new(0));
    let count = blocks.clone();
    let (mut q, worker) = queue::Queue::worker(
        &sender,
        move |_| {
            count.fetch_add(1, Ordering::Relaxed);
        },
        true,
    )?;
    for (context, hit) in [
        (true, false),
        (true, true),
        (false, false),
        (false, true),
        (true, false),
    ] {
        let _press = if context {
            q.press_context(&sender, &ctl, 1, 2)?
        } else {
            q.press(&sender, &ctl, &clip, &[1])?
        };
        q.wait_ready();
        assert_eq!(blocks.swap(0, Ordering::Relaxed) == 0, hit);
        assert_eq!(q.poll(&mut sender, &ctl)?, Some(true));
        let (attack, release) = if context { (25, 50) } else { (240, 240) };
        // Independent f64 cubic oracle. The interior and final 72 silent
        // frames of the sixth callback must be exact, not merely close.
        for block in 0..6 {
            for (i, frame) in callback(&trial).chunks_exact(2).enumerate() {
                let at = 512 * block + i;
                for ch in 0..2 {
                    if at >= 3000 {
                        assert_eq!(frame[ch], 0.);
                    } else if (attack..3000 - release).contains(&at) {
                        assert_eq!(frame[ch], raw[ch][at]);
                    } else {
                        let t = if at < attack {
                            at as f64 / attack as f64
                        } else {
                            (2999 - at) as f64 / release as f64
                        };
                        let expected = f64::from(raw[ch][at]) * (3. * t * t - 2. * t * t * t);
                        assert!(
                            (f64::from(frame[ch]) - expected).abs() < 3e-7,
                            "{context} {at} {ch}"
                        );
                    }
                }
            }
        }
        assert!(sender.returned());
    }
    drop(q);
    worker.join().unwrap();
    assert_eq!(ctl.undo_stack().undo_len(), depth);
    assert!(Arc::ptr_eq(&doc, ctl.project()));
    Ok(())
}

#[test]
fn selected_mix_cue_rehearsal_preserves_history_and_revokes_after_loop_undo() -> Result<()> {
    use rizz_core::{BuiltinKind, edit::DeviceTarget};
    assert!(alloc_guard::is_installed());
    let folder = super::super::tests::Folder::new()?;
    let file = DocumentController::create(&folder.0.join("Rehearsal.rizz"))?;
    let mut ctl = DocumentController::open(file, true)?;
    ctl.set_tempo(120.)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    for (tick, key) in [(0, 48), (462, 72)] {
        let source = ctl.project().track(id).unwrap().clips()[0].clone();
        ctl.insert_note(&source, tick, key, 960, 100)?;
    }
    let shaper = ctl.insert_builtin(DeviceTarget::Master, 0, BuiltinKind::Shaper)?;
    ctl.set_builtin_param(DeviceTarget::Master, shaper, "mix", 0.)?;
    ctl.set_loop(None, false)?;
    assert!(Job::rehearsal(&ctl, edges::Cut::Exact).is_err());
    ctl.set_loop(Some((241, 462)), false)?;
    let doc = ctl.project().clone();
    let trial = device();
    let (mut sender, bridge) = player::bridge();
    ctl.audio = Audio::cue_trial(&doc, ctl.source(), trial.clone(), 48_000, Some(bridge))?;
    sender.observe(&mut ctl);
    assert_eq!(callback(&trial), [0.; 1024]);
    let depth = ctl.undo_stack().undo_len();
    // No attacks inside the loop. A fresh seek instead of rendering from
    // song start would lose the bass. Both edges include 120 frames of PDC.
    let wav = ctl.export_wav_with(WavRange::Ticks(0, 960), WavDepth::Float32)?;
    let full = rizz_media::decode_file(&wav)?.buffer;
    let mut expected = Job::rehearsal(&ctl, edges::Cut::Exact)?
        .render(|_| {})?
        .samples;
    for (ch, plane) in expected.iter().enumerate() {
        assert_eq!(plane, &full.channel(ch)[6145..11670]);
        assert!(plane.iter().any(|v| v.abs() > 1e-4));
    }
    edges::taper(&mut expected, 48_000);
    let (mut q, worker) = queue::Queue::start(&sender, |_| {})?;
    q.blur(&sender);
    assert!(q.press_loop(&sender, &ctl).is_err());
    q.refocus(&sender);
    let stale = q.press_loop(&sender, &ctl)?;
    q.wait_ready();
    ctl.set_loop(Some((240, 480)), true)?;
    assert_eq!(callback(&trial), [0.; 1024]);
    assert!(ctl.undo()?);
    assert_eq!(callback(&trial), [0.; 1024]);
    assert!(Arc::ptr_eq(&doc, ctl.project()));
    assert_eq!(q.poll(&mut sender, &ctl)?, Some(false));
    let _fresh = q.press_loop(&sender, &ctl)?;
    q.wait_ready();
    stale.release(&mut sender);
    assert_eq!(q.poll(&mut sender, &ctl)?, Some(true));
    for block in 0..11 {
        let actual = callback(&trial);
        for (i, frame) in actual.chunks_exact(2).enumerate() {
            for ch in 0..2 {
                assert_eq!(
                    frame[ch],
                    expected[ch].get(block * 512 + i).copied().unwrap_or(0.)
                );
            }
        }
    }
    assert!(sender.returned());
    assert_eq!(ctl.undo_stack().undo_len(), depth);
    assert!(Arc::ptr_eq(&doc, ctl.project()));
    drop(q);
    worker.join().unwrap();
    Ok(())
}

#[test]
fn selected_mix_cue_blur_refocus_cannot_resume_a_displaced_release() -> Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    assert!(alloc_guard::is_installed());
    let folder = super::super::tests::Folder::new()?;
    let path = DocumentController::create(&folder.0.join("Refocus.rizz"))?;
    let mut ctl = DocumentController::open(path, true)?;
    ctl.set_tempo(120.)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    let source = ctl.project().track(id).unwrap().clips()[0].clone();
    ctl.insert_note(&source, 0, 60, 960, 96)?;
    ctl.set_loop(Some((240, 360)), false)?;
    let doc = ctl.project().clone();
    let trial = device();
    let (mut sender, bridge) = player::bridge();
    ctl.audio = Audio::cue_trial(&doc, ctl.source(), trial.clone(), 48_000, Some(bridge))?;
    sender.observe(&mut ctl);
    assert_eq!(callback(&trial), [0.; 1024]);
    let blocks = Arc::new(AtomicUsize::new(0));
    let counter = blocks.clone();
    let (mut q, worker) = queue::Queue::worker(
        &sender,
        move |_| {
            counter.fetch_add(1, Ordering::Relaxed);
        },
        true,
    )?;

    let first = q.press_loop(&sender, &ctl)?;
    q.wait_ready();
    assert_eq!(q.poll(&mut sender, &ctl)?, Some(true));
    let attack = callback(&trial);
    assert!(attack.iter().any(|v| v.abs() > 1e-5));
    first.release(&mut sender);
    let mut prefix = [0.0_f32; 122];
    let cb = trial.callbacks().unwrap();
    alloc_guard::assert_no_alloc(|| cb.render(&mut prefix, 2));
    assert!(prefix.iter().any(|v| v.abs() > 1e-5));

    // This replacement gets a complete cached result but not publication
    // credit. Revoke it and refocus before *any* further callback runs.
    assert!(blocks.swap(0, Ordering::Relaxed) > 0);
    let displaced = q.press_loop(&sender, &ctl)?;
    q.wait_ready();
    assert_eq!(blocks.load(Ordering::Relaxed), 0);
    assert_eq!(q.poll(&mut sender, &ctl)?, None);
    q.blur(&sender);
    assert!(displaced.progress.cancelled());
    q.refocus(&sender);
    let fresh = q.press_loop(&sender, &ctl)?;
    q.wait_ready();
    assert!(blocks.load(Ordering::Relaxed) > 0);
    assert_eq!(q.poll(&mut sender, &ctl)?, None);
    assert_eq!(callback(&trial), [0.; 1024]);
    assert_eq!(q.poll(&mut sender, &ctl)?, Some(true));
    displaced.release(&mut sender);
    assert_eq!(callback(&trial), attack);
    assert!(!sender.returned());
    fresh.release(&mut sender);
    let release = callback(&trial);
    assert_eq!(release[..122], prefix);
    assert!(release[480..].iter().all(|&v| v == 0.));
    assert!(sender.returned());
    assert!(!sender.returned());
    drop(q);
    worker.join().unwrap();
    assert!(Arc::ptr_eq(&doc, ctl.project()));
    Ok(())
}

#[test]
fn selected_mix_cue_blur_revokes_inflight_replacement_and_audible_release() -> Result<()> {
    use std::{sync::mpsc::sync_channel, time::Duration};
    assert!(alloc_guard::is_installed());
    let folder = super::super::tests::Folder::new()?;
    let file = DocumentController::create(&folder.0.join("Focus.rizz"))?;
    let mut ctl = DocumentController::open(file, true)?;
    ctl.set_tempo(120.)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    let clip = |c: &DocumentController| c.project().track(id).unwrap().clips()[0].clone();
    ctl.insert_note(&clip(&ctl), 0, 60, 960, 96)?;
    let source = clip(&ctl);
    let doc = ctl.project().clone();
    let trial = device();
    let (mut sender, bridge) = player::bridge();
    ctl.audio = Audio::cue_trial(&doc, ctl.source(), trial.clone(), 48_000, Some(bridge))?;
    sender.observe(&mut ctl);
    assert_eq!(callback(&trial), [0.; 1024]);

    let timeout = Duration::from_secs(30);
    let (started, entered) = sync_channel(1);
    let (resume, gate) = sync_channel(1);
    let mut first = true;
    let (mut q, worker) = queue::Queue::worker(
        &sender,
        move |_| {
            if std::mem::take(&mut first) {
                started.send(()).unwrap();
                gate.recv_timeout(timeout).unwrap();
            }
        },
        true,
    )?;
    let rendering = q.request(&sender, &ctl, &source, &[0])?;
    entered.recv_timeout(timeout)?;
    q.blur(&sender);
    assert!(rendering.cancelled());
    assert!(q.press(&sender, &ctl, &source, &[0]).is_err());
    q.refocus(&sender);
    let pending = q.request(&sender, &ctl, &source, &[0])?;
    q.blur(&sender);
    assert!(pending.cancelled());
    resume.send(())?;
    q.refocus(&sender);
    let stale = q.press(&sender, &ctl, &source, &[0])?;
    q.wait_ready();
    assert_eq!(q.poll(&mut sender, &ctl)?, Some(true));
    // Already published but no attack yet. Blur must not grant a second
    // credit, even if a new request finishes before the renderer returns.
    q.blur(&sender);
    q.refocus(&sender);
    let waiting = q.request(&sender, &ctl, &source, &[0])?;
    q.wait_ready();
    assert_eq!(q.poll(&mut sender, &ctl)?, None);
    q.blur(&sender);
    assert!(waiting.cancelled());
    assert_eq!(callback(&trial), [0.; 1024]);
    assert_eq!(q.poll(&mut sender, &ctl)?, None);
    q.refocus(&sender);
    let held = q.press(&sender, &ctl, &source, &[0])?;
    q.wait_ready();
    assert_eq!(q.poll(&mut sender, &ctl)?, Some(true));
    stale.release(&mut sender);
    let attack = callback(&trial);
    assert!(attack.iter().any(|x| x.abs() > 1e-5));
    held.release(&mut sender);
    let cb = trial.callbacks().unwrap();
    let mut prefix = [0_f32; 128];
    alloc_guard::assert_no_alloc(|| cb.render(&mut prefix, 2));
    assert!(prefix.iter().any(|&x| x.abs() > 1e-5));
    // A session switch 64 frames into the 240-frame release supersedes
    // the fade. A new window's first attack must be independent of it.
    q.blur(&sender);
    assert_eq!(callback(&trial), [0.; 1024]);
    assert!(sender.returned());
    let next = device();
    let (mut fresh, bridge) = player::bridge();
    ctl.audio = Audio::cue_trial(&doc, ctl.source(), next.clone(), 48_000, Some(bridge))?;
    fresh.observe(&mut ctl);
    assert!(q.replace(&sender, &fresh));
    q.refocus(&sender);
    assert!(q.request(&fresh, &ctl, &source, &[0]).is_err());
    q.refocus(&fresh);
    assert_eq!(callback(&next), [0.; 1024]);
    q.request(&fresh, &ctl, &source, &[0])?;
    q.wait_ready();
    assert_eq!(q.poll(&mut fresh, &ctl)?, Some(true));
    assert_eq!(callback(&next), attack);
    q.blur(&fresh);
    assert_eq!(callback(&next), [0.; 1024]);
    assert!(fresh.returned());
    drop(q);
    worker.join().unwrap();
    Ok(())
}

#[test]
fn selected_mix_cue_blur_from_old_device_cannot_take_new_credit() -> Result<()> {
    assert!(alloc_guard::is_installed());
    let folder = super::super::tests::Folder::new()?;
    let file = DocumentController::create(&folder.0.join("Reattach.rizz"))?;
    let mut ctl = DocumentController::open(file, true)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    let clip = |c: &DocumentController| c.project().track(id).unwrap().clips()[0].clone();
    ctl.insert_note(&clip(&ctl), 0, 60, 960, 96)?;
    let source = clip(&ctl);
    let doc = ctl.project().clone();
    let first = device();
    let (mut old, bridge) = player::bridge();
    ctl.audio = Audio::cue_trial(&doc, ctl.source(), first.clone(), 48_000, Some(bridge))?;
    old.observe(&mut ctl);
    assert_eq!(callback(&first), [0.; 1024]);
    let (mut q, worker) = queue::Queue::worker(&old, |_| {}, true)?;
    let key = q.press(&old, &ctl, &source, &[0])?;
    q.wait_ready();
    assert_eq!(q.poll(&mut old, &ctl)?, Some(true));
    let attack = callback(&first);
    assert!(attack.iter().any(|x| x.abs() > 1e-5));

    let second = device();
    let (mut next, bridge) = player::bridge();
    let audio = Audio::cue_trial(&doc, ctl.source(), second.clone(), 48_000, Some(bridge))?;
    // Keep the old callback alive and deliberately withhold its retirement.
    let previous = std::mem::replace(&mut ctl.audio, audio);
    next.observe(&mut ctl);
    assert_eq!(callback(&second), [0.; 1024]);
    assert!(q.replace(&old, &next));
    assert!(!q.replace(&old, &next));
    q.refocus(&old);
    assert!(q.press(&next, &ctl, &source, &[0]).is_err());
    q.refocus(&next);
    let pending = q.request(&next, &ctl, &source, &[0])?;
    q.wait_ready();
    q.blur(&old);
    assert!(q.press(&old, &ctl, &source, &[0]).is_err());
    assert_eq!(q.poll(&mut old, &ctl)?, None);
    assert!(!pending.cancelled());
    assert_eq!(q.poll(&mut next, &ctl)?, Some(true));
    // Both first key presses had the same request number. A delayed key-up
    // or blur must neither release the new attack nor disable the editor.
    key.release(&mut next);
    q.blur(&old);
    assert_eq!(callback(&second), attack);
    let replay = q.request(&next, &ctl, &source, &[0])?;
    q.wait_ready();
    assert_eq!(callback(&first), [0.; 1024]);
    assert_eq!(q.poll(&mut old, &ctl)?, None);
    assert!(old.returned());
    assert_eq!(q.poll(&mut next, &ctl)?, None);
    assert!(!replay.cancelled());
    assert_eq!(callback(&second), [0.; 1024]);
    assert_eq!(q.poll(&mut next, &ctl)?, Some(true));
    drop(previous);
    drop(q);
    assert_eq!(callback(&second), [0.; 1024]);
    assert!(next.returned());
    worker.join().unwrap();
    Ok(())
}

#[test]
fn selected_mix_cue_press_releases_waiting_and_audible_replays() -> Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    assert!(alloc_guard::is_installed());
    let folder = super::super::tests::Folder::new()?;
    let file = DocumentController::create(&folder.0.join("Hold.rizz"))?;
    let mut ctl = DocumentController::open(file, true)?;
    ctl.set_tempo(120.)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    let clip = |c: &DocumentController| c.project().track(id).unwrap().clips()[0].clone();
    ctl.insert_note(&clip(&ctl), 0, 60, 960, 96)?;
    let source = clip(&ctl);
    let doc = ctl.project().clone();
    let trial = device();
    let (mut sender, bridge) = player::bridge();
    ctl.audio = Audio::cue_trial(&doc, ctl.source(), trial.clone(), 48_000, Some(bridge))?;
    sender.observe(&mut ctl);
    assert_eq!(callback(&trial), [0.; 1024]);
    let blocks = Arc::new(AtomicUsize::new(0));
    let counter = blocks.clone();
    let (mut q, worker) = queue::Queue::worker(
        &sender,
        move |_| {
            counter.fetch_add(1, Ordering::Relaxed);
        },
        true,
    )?;
    let old = q.press(&sender, &ctl, &source, &[0])?;
    q.wait_ready();
    assert!(blocks.swap(0, Ordering::Relaxed) > 0);
    assert_eq!(q.poll(&mut sender, &ctl)?, Some(true));
    let first = callback(&trial);
    let second = callback(&trial);
    assert!(first.iter().any(|x| x.abs() > 1e-5));
    assert!(second[..480].iter().any(|x| x.abs() > 1e-5));
    let waiting = q.press(&sender, &ctl, &source, &[0])?;
    q.wait_ready();
    assert_eq!(blocks.load(Ordering::Relaxed), 0);
    assert_eq!(q.poll(&mut sender, &ctl)?, None);
    waiting.release(&mut sender);
    assert_eq!(q.poll(&mut sender, &ctl)?, Some(false));
    assert!(!sender.has_credit());
    assert_eq!(callback(&trial), [0.; 1024]);
    assert!(sender.returned());

    // The cancelled cache hit cannot authorize the next generation. A late
    // key-up from the old packet must not shorten its replacement either.
    let held = q.press(&sender, &ctl, &source, &[0])?;
    q.wait_ready();
    assert!(blocks.swap(0, Ordering::Relaxed) > 0);
    assert_eq!(q.poll(&mut sender, &ctl)?, Some(true));
    old.release(&mut sender);
    assert_eq!(callback(&trial), first);
    held.release(&mut sender);
    let release = callback(&trial);
    for (frame, gain) in [(0, 1.), (60, 0.84375), (120, 0.5), (180, 0.15625)] {
        for ch in 0..2 {
            let i = frame * 2 + ch;
            assert_eq!(release[i], second[i] * gain);
        }
    }
    assert!(release[480..].iter().all(|&x| x == 0.));
    assert!(sender.returned());
    let queued = q.press(&sender, &ctl, &source, &[0])?;
    q.wait_ready();
    assert_eq!(blocks.load(Ordering::Relaxed), 0);
    assert_eq!(q.poll(&mut sender, &ctl)?, Some(true));
    queued.release(&mut sender);
    assert_eq!(callback(&trial), [0.; 1024]);
    assert!(sender.returned());
    drop(q);
    worker.join().unwrap();
    Ok(())
}

#[test]
fn selected_mix_cue_cached_lead_keys_the_audible_frames_and_tempo_revision() -> Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let folder = super::super::tests::Folder::new()?;
    let file = DocumentController::create(&folder.0.join("Replay lead.rizz"))?;
    let mut ctl = DocumentController::open(file, true)?;
    ctl.set_tempo(120.)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    let clip = ctl.project().track(id).unwrap().clips()[0].clone();
    ctl.insert_note(&clip, 0, 60, 960, 107)?;
    ctl.set_loop(Some((241, 462)), false)?;
    let doc = ctl.project().clone();
    let trial = device();
    let (mut sender, bridge) = player::bridge();
    ctl.audio = Audio::cue_trial(&doc, ctl.source(), trial.clone(), 44_100, Some(bridge))?;
    sender.observe(&mut ctl);
    assert_eq!(callback(&trial), [0.; 1024]);
    let wav = ctl.export_wav_with(WavRange::Ticks(0, 960), WavDepth::Float32)?;
    let master = rizz_media::decode_file(&wav)?.buffer;
    let blocks = Arc::new(AtomicUsize::new(0));
    let counter = blocks.clone();
    let (mut q, worker) = queue::Queue::worker(
        &sender,
        move |_| {
            counter.fetch_add(1, Ordering::Relaxed);
        },
        true,
    )?;
    let mut hear = |ctl: &DocumentController, lead, start: usize, hit| -> Result<()> {
        let _press = match lead {
            None => q.press_loop(&sender, ctl)?,
            Some(ticks) => q.press_lead(&sender, ctl, ticks)?,
        };
        q.wait_ready();
        assert_eq!(blocks.swap(0, Ordering::Relaxed) == 0, hit, "lead {lead:?}");
        assert_eq!(q.poll(&mut sender, ctl)?, Some(true));
        let mut expected = [0, 1].map(|ch| master.channel(ch)[start..10612].to_vec());
        edges::taper(&mut expected, 44_100);
        for block in 0..expected[0].len().div_ceil(512) {
            for (i, frame) in callback(&trial).chunks_exact(2).enumerate() {
                for ch in 0..2 {
                    assert_eq!(
                        frame[ch],
                        expected[ch].get(block * 512 + i).copied().unwrap_or(0.)
                    );
                }
            }
        }
        assert!(sender.returned());
        Ok(())
    };
    hear(&ctl, None, 5535, false)?;
    hear(&ctl, Some(0), 5535, true)?;
    hear(&ctl, Some(240), 23, false)?;
    hear(&ctl, Some(240), 23, true)?;
    hear(&ctl, Some(241), 0, false)?;
    // Distinct requested leads, same clamped range. No second graph pass.
    hear(&ctl, Some(960), 0, true)?;
    ctl.set_tempo(96.)?;
    assert_eq!(callback(&trial), [0.; 1024]);
    assert!(ctl.undo()?);
    assert_eq!(callback(&trial), [0.; 1024]);
    assert!(Arc::ptr_eq(&doc, ctl.project()));
    hear(&ctl, Some(960), 0, false)?;
    hear(&ctl, Some(241), 0, true)?;
    drop(q);
    worker.join().unwrap();
    Ok(())
}

#[test]
fn selected_mix_cue_cached_retrigger_preserves_pcm_and_invalidates_on_transport() -> Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    assert!(alloc_guard::is_installed());
    let folder = super::super::tests::Folder::new()?;
    let file = DocumentController::create(&folder.0.join("Replay.rizz"))?;
    let mut ctl = DocumentController::open(file, true)?;
    ctl.set_tempo(120.)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    let clip = |c: &DocumentController| c.project().track(id).unwrap().clips()[0].clone();
    ctl.insert_note(&clip(&ctl), 960, 60, 120, 107)?;
    ctl.insert_note(&clip(&ctl), 1920, 64, 120, 102)?;
    let source = clip(&ctl);
    let doc = ctl.project().clone();
    let trial = device();
    let (mut sender, bridge) = player::bridge();
    ctl.audio = Audio::cue_trial(&doc, ctl.source(), trial.clone(), 48_000, Some(bridge))?;
    sender.observe(&mut ctl);
    assert_eq!(callback(&trial), [0.; 1024]);
    let blocks = Arc::new(AtomicUsize::new(0));
    let counter = blocks.clone();
    let (mut q, worker) = queue::Queue::worker(
        &sender,
        move |_| {
            counter.fetch_add(1, Ordering::Relaxed);
        },
        true,
    )?;
    let mut hear = |ctl: &DocumentController, index, hit| -> Result<Vec<f32>> {
        let progress = q.request(&sender, ctl, &source, &[index])?;
        q.wait_ready();
        assert_eq!(blocks.swap(0, Ordering::Relaxed) == 0, hit);
        assert_eq!(q.poll(&mut sender, ctl)?, Some(true));
        assert!(progress.completed_phases().is_some());
        let pcm: Vec<_> = (0..6).flat_map(|_| callback(&trial)).collect();
        assert!(pcm[..6000].iter().any(|x| x.abs() > 1e-5));
        assert!(pcm[6000..].iter().all(|&x| x == 0.));
        assert!(sender.returned());
        Ok(pcm)
    };
    let first = hear(&ctl, 0, false)?;
    assert_eq!(hear(&ctl, 0, true)?, first);
    assert_eq!(hear(&ctl, 0, true)?, first);
    ctl.seek(0)?;
    assert_eq!(callback(&trial), [0.; 1024]);
    assert_eq!(hear(&ctl, 0, false)?, first);
    ctl.set_pan(id, 0.25)?;
    assert!(ctl.undo()?);
    assert!(Arc::ptr_eq(&doc, ctl.project()));
    assert_eq!(hear(&ctl, 0, false)?, first);
    assert_ne!(hear(&ctl, 1, false)?, first);
    assert_eq!(hear(&ctl, 0, false)?, first);
    drop(q);
    worker.join().unwrap();
    Ok(())
}

#[test]
fn selected_mix_cue_queue_replaces_an_audible_packet_on_the_next_credit() -> Result<()> {
    use rizz_core::{BuiltinKind, edit::DeviceTarget};
    assert!(alloc_guard::is_installed());
    let folder = super::super::tests::Folder::new()?;
    let file = DocumentController::create(&folder.0.join("Replacement.rizz"))?;
    let mut ctl = DocumentController::open(file, true)?;
    ctl.set_tempo(120.)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    let clip = |c: &DocumentController| c.project().track(id).unwrap().clips()[0].clone();
    for (start, key, duration) in [(0, 48, 1440), (241, 64, 360), (721, 67, 194)] {
        ctl.insert_note(&clip(&ctl), start, key, duration, 96)?;
    }
    let shaper = ctl.insert_builtin(DeviceTarget::Master, 0, BuiltinKind::Shaper)?;
    ctl.set_builtin_param(DeviceTarget::Master, shaper, "mix", 0.)?;
    let doc = ctl.project().clone();
    let source = clip(&ctl);
    let (mut sender, bridge) = player::bridge();
    let trial = device();
    ctl.audio = Audio::cue_trial(&doc, ctl.source(), trial.clone(), 48_000, Some(bridge))?;
    sender.observe(&mut ctl);
    assert_eq!(callback(&trial), [0.; 1024]);
    let rendered = ctl.export_wav_with(WavRange::Ticks(0, 960), WavDepth::Float32)?;
    let reference = rizz_media::decode_file(&rendered)?.buffer;
    let (mut queue, worker) = queue::Queue::start(&sender, |_| {})?;
    queue.request(&sender, &ctl, &source, &[0])?;
    queue.wait_ready();
    assert_eq!(queue.poll(&mut sender, &ctl)?, Some(true));
    assert!(callback(&trial).iter().any(|x| x.abs() > 1e-5));
    // The old cue is still in the renderer. Even a fully prepared
    // replacement must not consume a second credit or displace its owner.
    let skipped = queue.request(&sender, &ctl, &source, &[1])?;
    queue.wait_ready();
    assert_eq!(queue.poll(&mut sender, &ctl)?, None);
    let latest = queue.request(&sender, &ctl, &source, &[2, 1])?;
    assert!(skipped.cancelled());
    queue.wait_ready();
    assert_eq!(queue.poll(&mut sender, &ctl)?, None);
    assert_eq!(callback(&trial), [0.; 1024]);
    assert_eq!(queue.poll(&mut sender, &ctl)?, Some(true));
    assert!(!latest.cancel());
    // Compare the entire compensated master, including linked cuts and
    // the silent remainder of the last callback. No seek or retrigger.
    for at in (0..16850).step_by(512) {
        let block = callback(&trial);
        for (i, actual) in block.into_iter().enumerate() {
            let frame = at + i / 2;
            let expected = if frame < 16850 {
                let distance = frame.min(16849 - frame);
                let t = distance.min(240) as f32 / 240.;
                let gain = t * t * (3. - 2. * t);
                reference.channel(i % 2)[6145 + frame] * gain
            } else {
                0.
            };
            assert_eq!(actual, expected, "frame={frame} channel={}", i % 2);
        }
    }
    assert!(sender.returned());
    assert_eq!(callback(&trial), [0.; 1024]);
    // Replace the whole device and sender. Its epoch can match the old
    // one, but its publication authority must not.
    let stale = queue.request(&sender, &ctl, &source, &[1])?;
    queue.wait_ready();
    let replacement = device();
    let (mut next, bridge) = player::bridge();
    ctl.audio = Audio::cue_trial(
        &doc,
        ctl.source(),
        replacement.clone(),
        48_000,
        Some(bridge),
    )?;
    next.observe(&mut ctl);
    assert_eq!(callback(&replacement), [0.; 1024]);
    assert_eq!(queue.poll(&mut next, &ctl)?, None);
    assert!(!stale.cancelled());
    assert!(queue.replace(&sender, &next));
    assert!(stale.cancelled());
    queue.refocus(&next);
    assert_eq!(callback(&replacement), [0.; 1024]);
    queue.request(&next, &ctl, &source, &[1])?;
    queue.wait_ready();
    assert_eq!(queue.poll(&mut next, &ctl)?, Some(true));
    assert!(callback(&replacement).iter().any(|x| x.abs() > 1e-5));
    assert!(Arc::ptr_eq(&doc, ctl.project()));
    drop(queue);
    worker.join().unwrap();
    Ok(())
}

#[test]
fn selected_mix_cue_worker_to_device_keeps_ticket_and_audible_stop() -> Result<()> {
    assert!(alloc_guard::is_installed());
    let folder = super::super::tests::Folder::new()?;
    for (rate, fade) in [(44_100, 221usize), (48_000, 240)] {
        let file = DocumentController::create(&folder.0.join(format!("Device-{rate}.rizz")))?;
        let mut ctl = DocumentController::open(file, true)?;
        ctl.set_tempo(120.)?;
        let id = ctl.add_forge_track("Gold Finch")?;
        let source = ctl.project().track(id).unwrap().clips()[0].clone();
        ctl.insert_note(&source, 0, 60, 1920, 112)?;
        let doc = ctl.project().clone();
        let source = doc.track(id).unwrap().clips()[0].clone();
        let (mut sender, bridge) = player::bridge();
        let trial = device();
        let control = device();
        ctl.audio = Audio::cue_trial(&doc, ctl.source(), trial.clone(), rate, Some(bridge))?;
        sender.observe(&mut ctl);
        let mut reference = Audio::cue_trial(&doc, ctl.source(), control.clone(), rate, None)?;
        for backend in [&trial, &control] {
            let (_, format, playing) = backend.active_stream().unwrap();
            assert!(playing);
            assert_eq!(
                (format.sample_rate, format.buffer_size, format.channels),
                (rate, 512, 2)
            );
        }
        assert_eq!(ctl.render_rate(), rate);
        assert_eq!(callback(&trial), [0.; 1024]);
        assert_eq!(callback(&control), [0.; 1024]);

        // Edit and Undo while the result is outstanding. Matching the same
        // document Arc again does not authorize relabeling the old packet.
        let ticket = sender.request(&ctl);
        let worker = prepare(&ctl, &source, &[0], ExportProgress::default())?;
        ctl.set_pan(id, 0.25)?;
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&doc, ctl.project()));
        assert!(!sender.publish(&ctl, ticket, worker.join().unwrap()?));
        assert_eq!(callback(&trial), [0.; 1024]);

        let render = |sender: &player::Sender, ctl: &DocumentController| -> Result<_> {
            let ticket = sender.request(ctl);
            let cue = prepare(ctl, &source, &[0], ExportProgress::default())?
                .join()
                .unwrap()?;
            assert_eq!(cue.rate, rate);
            assert_eq!(cue.samples[0].len(), rate as usize);
            Ok((ticket, cue))
        };
        // A fast fader edit changes the document without submitting a new
        // graph. The history observer must also revoke already published PCM.
        let (ticket, cue) = render(&sender, &ctl)?;
        let plan = ctl.audio.plan.generation();
        assert!(sender.publish(&ctl, ticket, cue));
        ctl.set_volume(id, -6.)?;
        assert_eq!(plan, ctl.audio.plan.generation());
        assert_eq!(callback(&trial), [0.; 1024]);
        assert!(sender.returned());
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&doc, ctl.project()));
        assert_eq!(callback(&trial), [0.; 1024]);

        // A real command can arrive even before publication. Processing
        // it must also revoke the outstanding (not yet queued) ticket.
        let (ticket, cue) = render(&sender, &ctl)?;
        ctl.seek(0)?;
        assert_eq!(callback(&trial), [0.; 1024]);
        assert!(!sender.publish(&ctl, ticket, cue));
        assert!(!sender.returned());
        // A stopped seek, an idempotent stop, and a play/stop pair can all
        // leave zero played frames. Each must revoke pending delivery.
        for action in 0..3 {
            let (ticket, cue) = render(&sender, &ctl)?;
            assert!(sender.publish(&ctl, ticket, cue));
            match action {
                0 => ctl.seek(0)?,
                1 => ctl.stop()?,
                _ => {
                    ctl.play()?;
                    ctl.stop()?;
                }
            }
            assert_eq!(callback(&trial), [0.; 1024]);
            assert!(sender.returned());
        }
        let (ticket, cue) = render(&sender, &ctl)?;
        let first: [f32; 1024] = std::array::from_fn(|i| cue.samples[i % 2][i / 2]);
        assert!(first.iter().any(|x| x.abs() > 1e-5));
        assert!(sender.publish(&ctl, ticket, cue));
        assert_eq!(callback(&trial), first);
        ctl.play()?;
        reference.send(TransportCmd::Play)?;
        for _ in 0..8 {
            assert_eq!(callback(&trial), callback(&control));
        }
        assert!(sender.returned());
        let (ticket, cue) = render(&sender, &ctl)?;
        assert!(sender.publish(&ctl, ticket, cue));
        ctl.stop()?;
        reference.send(TransportCmd::Stop)?;
        let expected = callback(&control);
        assert!(expected[..2 * fade].iter().any(|x| *x > 1e-5));
        assert!(expected[..2 * fade].iter().any(|x| *x < -1e-5));
        // The last ramp sample reaches zero, not the one before it.
        assert!(
            expected[2 * (fade - 2)..2 * (fade - 1)]
                .iter()
                .any(|&x| x != 0.)
        );
        assert!(expected[2 * (fade - 1)..].iter().all(|&x| x == 0.));
        assert_eq!(callback(&trial), expected);
        assert!(sender.returned());
        assert_eq!(callback(&trial), [0.; 1024]);
    }
    Ok(())
}
