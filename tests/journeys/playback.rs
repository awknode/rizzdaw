//! J-2/J-4/J-6. Drive Play and the real callback synchronously so we can
//! schedule control changes at known sample positions and capture PCM.

use std::fs;
use std::sync::Arc;

use rizz_core::Db;
use rizz_core::edit::{EditCommand, TrackMix};
use rizz_core::engine_api::{EngineCommandSink, MeterTarget, TransportCmd};
use rizz_engine::alloc_guard::{assert_no_alloc, is_installed};
use rizz_engine::{
    DspProcessorFactory, Engine, EngineConfig, EngineParts, MIX_PAN_SLOT, MIX_VOLUME_SLOT,
    NoPlugins, RenderPlan, compile,
};

use crate::driver::Case;
use crate::fixture::{BAR, Take, save};

fn start(take: &Take) -> (EngineParts, Arc<RenderPlan>) {
    assert!(is_installed());
    let cfg = EngineConfig::new(48_000, 256);
    let plan = Arc::new(
        compile(
            &take.doc,
            &take.media,
            &DspProcessorFactory,
            &NoPlugins,
            cfg,
        )
        .unwrap(),
    );
    assert!(plan.report().is_clean(), "{}", plan.report());
    let mut parts = Engine::create(cfg).unwrap();
    parts.handle.submit_plan(plan.clone()).unwrap();
    parts.handle.transport(TransportCmd::Play).unwrap();
    (parts, plan)
}

fn capture(engine: &mut Engine, frames: usize) -> Vec<f32> {
    let mut output = Vec::with_capacity(frames * 2);
    let (mut left, mut right) = ([0.; 256], [0.; 256]);
    for offset in (0..frames).step_by(256) {
        let n = (frames - offset).min(256);
        assert_no_alloc(|| engine.process_block(&mut [&mut left[..n], &mut right[..n]], n));
        for i in 0..n {
            output.extend([left[i], right[i]]);
        }
    }
    assert!(output.iter().all(|s| s.is_finite()));
    output
}

fn peaks(audio: &[f32]) -> [f32; 2] {
    let mut peak = [0_f32; 2];
    for (i, sample) in audio.iter().enumerate() {
        peak[i % 2] = peak[i % 2].max(sample.abs());
    }
    peak
}

#[test]
fn j2_mix_while_playing() {
    let case = Case::new("J-2");
    let mut take = Take::mixed(&case.dir);
    let low = &take.doc.tracks()[0];
    let track = low.id();
    let filter = low.devices()[0].id();
    let compressor = low.devices()[1].id();
    let (mut parts, plan) = start(&take);
    // Between 32k and 53k frames only the steady 220 Hz tone is active.
    let mut audio = capture(&mut parts.engine, 36_000);
    let before = peaks(&audio[32_000 * 2..]);
    assert!(
        before[0] > 2. * before[1] && before[1] > 0.005,
        "{before:?}"
    );
    assert!(parts.handle.status().snapshot().playing);
    while parts.handle.pop_meter().is_some() {}
    while parts.handle.pop_scope().is_some() {}

    // UI-side atomics change the sound without rebuilding the plan; the
    // corresponding edits remain the source of truth for the next save.
    let mix = plan.track_mix_params(track).unwrap();
    mix.set(MIX_VOLUME_SLOT, -3.);
    mix.set(MIX_PAN_SLOT, 0.5);
    for mix in [TrackMix::Volume(Db::new(-3.).unwrap()), TrackMix::Pan(0.5)] {
        take.edit(EditCommand::SetTrackMix { track, mix });
    }
    for (device, key, value) in [(filter, "freq_hz", 90.), (compressor, "threshold_db", -36.)] {
        let index = plan
            .device_param_descs(device)
            .unwrap()
            .iter()
            .position(|d| d.key == key)
            .unwrap();
        plan.device_params(device).unwrap().set(index, value);
        take.edit(EditCommand::SetParam {
            device,
            key: key.into(),
            value,
        });
    }
    audio.extend(capture(&mut parts.engine, 16_000));
    let after = peaks(&audio[48_000 * 2..]);
    assert!(after[1] > 2. * after[0] && after[0] > 0.001, "{after:?}");
    assert!(
        after[1] < before[0],
        "attenuation missing: {before:?} -> {after:?}"
    );
    // Bound single-sample jumps across the edit and throughout the ramps.
    // A 0.4 amplitude 220 Hz sine steps at most 0.0116 at 48 kHz; allow
    // headroom for the moving filter and pan. This isn't a listening test.
    for w in audio[35_900 * 2..].windows(3) {
        assert!((w[0] - w[2]).abs() < 0.02, "discontinuity: {w:?}");
    }
    let mut meters = Vec::new();
    while let Some(m) = parts.handle.pop_meter() {
        if m.peak_r > m.peak_l && m.rms_r > 0. {
            meters.push(m.target);
        }
    }
    assert!(meters.contains(&MeterTarget::Track(track)));
    assert!(meters.contains(&MeterTarget::Master));
    assert!(std::iter::from_fn(|| parts.handle.pop_scope()).any(|s| s.abs() > 0.005));
    assert_eq!(plan.device_nonfinite_count(filter), Some(0));
    assert_eq!(plan.device_nonfinite_count(compressor), Some(0));
    save(&case.song(), &take.doc, &take.ext);
    let info = case.info(&case.song());
    let low = &info["tracks"][0];
    assert_eq!(low["pan"], 0.5);
    assert_eq!(low["volume_db"], -3.);
    assert_eq!(low["devices"][0]["params"]["freq_hz"], 90.);
    assert_eq!(low["devices"][1]["params"]["threshold_db"], -36.);
}

#[test]
fn j4_ten_edits_undo_redo() {
    use rizz_core::edit::{apply, copy};
    use rizz_core::undo::UndoStack;
    use rizz_core::{ClipId, Document, Ticks};
    use rizz_engine::recompile;

    let case = Case::new("J-4");
    let take = Take::mixed(&case.dir);
    let (mut parts, mut plan) = start(&take);
    capture(&mut parts.engine, 32_000);
    let mut install = |doc: &Document| {
        plan = Arc::new(
            recompile(
                doc,
                &take.media,
                &DspProcessorFactory,
                &NoPlugins,
                plan.config(),
                &plan,
            )
            .unwrap(),
        );
        assert!(plan.report().is_clean(), "{}", plan.report());
        parts.handle.submit_plan(plan.clone()).unwrap();
        capture(&mut parts.engine, 256);
        assert_eq!(parts.retired.drain(), 1);
    };

    let low = &take.doc.tracks()[0];
    let high = &take.doc.tracks()[1];
    let originals = [low.clips()[0].id(), high.clips()[0].id()];
    let copies = [ClipId::new(), ClipId::new()];
    let mut history = UndoStack::new(take.doc.clone());
    let mut states = vec![take.doc.clone()];
    // A drag is one of the ten edits, not one per intermediate value.
    history.begin_gesture("Track Pan");
    for pan in [-0.25, 0., 0.25] {
        let cmd = EditCommand::SetTrackMix {
            track: low.id(),
            mix: TrackMix::Pan(pan),
        };
        history.push(cmd.label(), apply(history.current(), &cmd).unwrap());
    }
    history.end_gesture();
    states.push(history.current().clone());
    install(history.current());
    for cmd in [
        EditCommand::SetMasterVolume {
            volume_db: Db::new(-2.).unwrap(),
        },
        EditCommand::SetParam {
            device: low.devices()[0].id(),
            key: "freq_hz".into(),
            value: 800.,
        },
        EditCommand::SetLoop {
            range: Some((Ticks(0), Ticks(3840))),
            enabled: false,
        },
        EditCommand::PasteClips {
            track: high.id(),
            at: Ticks(3840),
            contents: copy(&take.doc, &originals).unwrap(),
            new_ids: copies.to_vec(),
        },
        EditCommand::DeleteClips {
            clips: originals.to_vec(),
        },
        EditCommand::duplicate(copies.to_vec()),
        EditCommand::split(copies[0], Ticks(4320)),
        EditCommand::SetClipGain {
            clip: copies[1],
            gain_db: Db::new(-3.).unwrap(),
        },
        EditCommand::MoveClip {
            clip: copies[1],
            dx: Ticks(120),
            to_track: Some(low.id()),
        },
    ] {
        history.push(cmd.label(), apply(history.current(), &cmd).unwrap());
        states.push(history.current().clone());
        install(history.current());
    }
    assert_eq!(history.undo_len(), 10);
    assert_eq!(history.undo_label(), Some("Move Clip"));
    for expected in states[..10].iter().rev() {
        let restored = history.undo().unwrap();
        assert!(Arc::ptr_eq(&restored, expected));
        install(&restored);
    }
    assert!(!history.can_undo() && !history.is_dirty());
    for expected in &states[1..=5] {
        let restored = history.redo().unwrap();
        assert!(Arc::ptr_eq(&restored, expected));
        install(&restored);
    }
    assert_eq!(history.redo_len(), 5);
    assert!(history.is_dirty());
    save(&case.song(), history.current(), &take.ext);
    let info = case.info(&case.song());
    assert_eq!(info["clip_count"], 4);
    assert_eq!(info["tracks"][0]["pan"], 0.25);
    let placed = &info["tracks"][1]["clips"];
    assert_eq!(placed[1]["start_ticks"], 3840);
    assert_eq!(placed[2]["start_ticks"], 5040);
    case.render(&case.song(), "redo-five.wav", 512, 168_000);

    let cmd = EditCommand::SetTrackMix {
        track: high.id(),
        mix: TrackMix::Mute(true),
    };
    history.push(cmd.label(), apply(history.current(), &cmd).unwrap());
    assert!(history.redo().is_none());
}

pub fn assert_pcm(actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len(), expected.len());
    for (i, (&got, &want)) in actual.iter().zip(expected).enumerate() {
        assert!((got - want).abs() <= 1e-6, "sample {i}: {got} vs {want}");
    }
}

#[test]
fn j6_render_matches_playback() {
    let case = Case::new("J-6");
    let take = Take::mixed(&case.dir);
    save(&case.song(), &take.doc, &take.ext);
    // The first beat is silent, so Play's 5 ms fade and the offline start
    // agree from sample zero. No alignment or gain correction is allowed.
    let (mut parts, _) = start(&take);
    let live = capture(&mut parts.engine, BAR);
    assert_eq!(parts.handle.status().snapshot().position_samples, 96_000);
    let reference = case.render(&case.song(), "512.wav", 512, BAR);
    assert_pcm(&reference, &live);
    for block in [64, 4096] {
        let wav = case.render(&case.song(), &format!("{block}.wav"), block, BAR);
        assert_pcm(&wav, &reference);
        assert_pcm(&wav, &live);
    }
    case.render(&case.song(), "repeat.wav", 512, BAR);
    assert!(
        fs::read(case.dir.join("512.wav")).unwrap()
            == fs::read(case.dir.join("repeat.wav")).unwrap(),
        "non-deterministic WAV"
    );
}
