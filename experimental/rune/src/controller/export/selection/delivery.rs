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
