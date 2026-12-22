//! Step the Studio device boundary. Arrangement jumps address resident PCM;
//! a musician's dry audition runs on the device clock until cancellation.
use super::{Attack, DocumentController, Patch, Source, grain_voice, inspect, score, voice};
use crate::controller::monitor::Input;
use anyhow::{Context, Result};
use rizz_audio_io::{
    AudioSettings, StreamCallbacks,
    fake::{FakeBackend, FakeDevice},
};
use rizz_engine::alloc_guard;

const RATE: u32 = 48_000;
const N: usize = 512;

fn device(ctl: &mut DocumentController) -> Result<StreamCallbacks> {
    ctl.set_loop(Some((512, 960)), true)?;
    let backend = FakeBackend::new();
    backend.add_device(FakeDevice::new("parts", "Native parts"));
    backend.set_default(Some("parts"));
    ctl.replace_output(
        Some(AudioSettings {
            sample_rate: Some(RATE),
            buffer_size: Some(N as u32),
            ..Default::default()
        }),
        Box::new(backend.clone()),
    )?;
    let cb = backend.callbacks().context("missing stepped device")?;
    assert!(alloc_guard::is_installed());
    assert_eq!(block(&cb), [0.; 2 * N]);
    ctl.seek(0)?;
    ctl.play()?;
    Ok(cb)
}

fn block(cb: &StreamCallbacks) -> [f32; 2 * N] {
    let mut out = [f32::NAN; 2 * N];
    alloc_guard::assert_no_alloc(|| cb.render(&mut out, 2));
    assert!(out.iter().all(|v| v.is_finite()));
    out
}

fn bow(ctl: &mut DocumentController) -> Result<(super::Instrument, &'static str)> {
    let doc = ctl.project().clone();
    let id = ctl.add_manifold_track(&doc)?;
    let doc = ctl.project().clone();
    let Source::Native(part) = inspect(&doc, id, true)? else {
        anyhow::bail!("missing Strings")
    };
    let preset = rizz_manifold_instrument::FACTORY_PRESETS
        .iter()
        .find(|p| p.name == "Glass Bow")
        .context("missing Glass Bow")?;
    let patch: Patch = serde_json::from_str(preset.state_json)?;
    ctl.apply_string_patch(&doc, id, part.instance(), patch.values, Attack::Bow)?;
    let Source::Native(part) = inspect(ctl.project(), id, true)? else {
        anyhow::bail!("missing Bow")
    };
    Ok((part, preset.state_json))
}

#[test]
fn printed_bow_and_grains_seek_and_wrap_match_linear_playback() -> Result<()> {
    for grains in [false, true] {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let path = DocumentController::create(&dir.path().join("Transport.rizz"))?;
        let mut ctl = DocumentController::open(path, true)?;
        ctl.set_tempo(120.)?;
        if grains {
            use grain_voice::{GrainVoice, print};
            let source = (0..4096)
                .flat_map(|i| {
                    let v = (i % 73) as f32 / 512.;
                    [v, -0.5 * v]
                })
                .collect();
            let mut cloud = GrainVoice::prepare(source, RATE, RATE)?;
            assert!(cloud.set_parameter(0, 80.) && cloud.set_parameter(1, 20.));
            let wav = print::write(
                cloud,
                RATE,
                &[print::Note {
                    start: 0,
                    end: 30_000,
                    pitch: 60,
                    velocity: 0.6,
                }],
                ctl.source(),
                ctl.project().meta().id,
            )?;
            let id = ctl.project().tracks()[0].id();
            ctl.import_audio(wav.import_path()?, id, 0)?;
        } else {
            let (part, _) = bow(&mut ctl)?;
            let doc = ctl.project().clone();
            ctl.replace_manifold_notes(
                &doc,
                part.owner,
                part.instance(),
                vec![score::Note {
                    occurrence: 1,
                    channel: 0,
                    key: 60,
                    velocity: 96,
                    start: 0,
                    duration: 1200,
                }],
            )?;
            let job = ctl
                .prepare_manifold_print(part.owner, part.instance(), 2160)?
                .render_native()?;
            ctl.commit_manifold_print(job)?;
        }
        let cb = device(&mut ctl)?;
        // At 120 BPM, 25 frames/tick: tick 512 is exactly 25 callbacks in.
        for _ in 0..25 {
            block(&cb);
        }
        let linear = block(&cb);
        assert!(linear.iter().any(|x| x.abs() > 1e-5));
        ctl.seek(512)?;
        assert_eq!(block(&cb), linear);
        ctl.seek(959)?;
        let wrapped = block(&cb);
        assert_eq!(&wrapped[50..], &linear[..2 * (N - 25)]);
        assert_eq!(ctl.telemetry().status.position_samples, 12_800 + 487);
        ctl.stop()?;
        block(&cb); // 240-frame transport fade finishes inside this block.
        assert_eq!(block(&cb), [0.; 2 * N]);
        let stopped = ctl.telemetry().status;
        assert!(!stopped.playing && !stopped.fault_reset);
        assert_eq!(stopped.position_samples, 23_975); // last rolling seek
        ctl.play()?;
        let restarted = block(&cb);
        assert_eq!(&restarted[2 * 240..], &wrapped[2 * 240..]);
    }
    Ok(())
}

#[test]
fn live_bow_keeps_bend_and_pedal_across_wrap_then_stop_clears_both() -> Result<()> {
    use rizz_manifold_instrument::{
        InstrumentEvent as Event, PrepareConfig, PreparedInstrument, TimedEvent,
    };
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let path = DocumentController::create(&dir.path().join("Bow cue.rizz"))?;
    let mut ctl = DocumentController::open(path, true)?;
    ctl.set_tempo(120.)?;
    let (part, patch) = bow(&mut ctl)?;
    // No score notes or backing: every audible sample is the unbound cue.
    let cb = device(&mut ctl)?;
    let track = ctl.project().track(part.owner).unwrap().clone();
    ctl.install_manifold_preview(voice::Audition::prepare(&part, RATE)?, &track)?;
    let mut reference = PreparedInstrument::prepare(PrepareConfig::new(RATE as f32, N))?;
    reference.apply_state(patch)?;
    let mut compare = |events: &[TimedEvent]| -> Result<f32> {
        let out = block(&cb);
        let (mut l, mut r) = ([0.; N], [0.; N]);
        reference.process_planar(events, [&mut l, &mut r])?;
        for (i, pair) in out.chunks_exact(2).enumerate() {
            assert_eq!(pair, [0.25 * l[i], 0.25 * r[i]], "cue frame {i}");
        }
        Ok(out.iter().map(|x| x.abs()).fold(0., f32::max))
    };
    let on = Input::NoteOn {
        sample: 0,
        channel: 0,
        note_id: 7,
        pitch: 60,
        velocity: 0.75,
    };
    let off = Input::NoteOff {
        sample: 0,
        channel: 0,
        note_id: 7,
        pitch: 60,
    };
    let attack = |occurrence_id| {
        TimedEvent::new(
            0,
            Event::BowNoteOn {
                occurrence_id,
                pitch_midi: 60.,
                velocity: 0.75,
            },
        )
    };
    let release = |occurrence_id| TimedEvent::new(0, Event::NoteOff { occurrence_id });
    ctl.monitor_input(on)?;
    compare(&[attack(1)])?;
    ctl.monitor_inputs(&[
        Input::Bend {
            sample: 0,
            value: 0.5,
        },
        Input::Sustain {
            sample: 0,
            on: true,
        },
        off,
    ])?;
    compare(&[
        TimedEvent::new(0, Event::PitchBend { semitones: 1. }),
        TimedEvent::new(0, Event::SustainPedal { down: true }),
        release(1),
    ])?;
    // Past the 80 ms release, only the pedal can still hold this voice.
    for _ in 0..8 {
        compare(&[])?;
    }
    ctl.seek(959)?;
    assert!(compare(&[])? > 1e-5);
    assert_eq!(ctl.telemetry().status.position_samples, 12_800 + 487);

    // Stop cancels the monitor immediately, even as the arrangement fades.
    // No bend-centre or pedal-up is sent before the next physical attack.
    ctl.stop()?;
    ctl.seek(0)?;
    assert_eq!(compare(&[TimedEvent::new(0, Event::Reset)])?, 0.);
    assert!(!ctl.telemetry().status.playing);
    ctl.monitor_input(on)?;
    // Make the oracle explicitly neutral rather than relying on both paths
    // sharing the same controller reset semantics.
    compare(&[
        TimedEvent::new(0, Event::PitchBend { semitones: 0. }),
        TimedEvent::new(0, Event::SustainPedal { down: false }),
        attack(2),
    ])?;
    assert!(compare(&[])? > 1e-5);
    ctl.monitor_input(off)?;
    compare(&[release(2)])?;
    for _ in 0..8 {
        compare(&[])?;
    }
    assert_eq!(compare(&[])?, 0.);
    Ok(())
}
