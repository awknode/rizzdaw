use std::fs;
use std::time::{Duration, Instant};

use super::*;
use rizz_audio_io::fake::{FakeBackend, FakeDevice};
use serde_json::{Value, json};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Result<Self> {
        let folder =
            std::env::temp_dir().join(format!("controller-{}", rizz_core::ProjectId::new()));
        fs::create_dir(&folder)?;
        let source = folder.join("song.rizz.json");
        let mut file: Value = serde_json::from_str(include_str!(
            "../../../../examples/afterglow/Afterglow.rizz.json"
        ))?;
        let project = &mut file["project"];
        project["media"] = json!([project["media"][0]]);
        project["tracks"] = json!([project["tracks"][0]]);
        project["extensions"]["test"] = json!("preserve");
        fs::write(
            folder.join("break.wav"),
            include_bytes!("../../../../examples/afterglow/break.wav"),
        )?;
        fs::write(&source, serde_json::to_vec(&file)?)?;
        Ok(Self(source))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.0.parent().unwrap());
    }
}

fn wait(controller: &mut Controller, check: impl Fn(&Telemetry) -> bool) -> Telemetry {
    let start = Instant::now();
    loop {
        let t = controller.telemetry();
        if check(&t) {
            return t;
        }
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "timeout: {:?}, {:?}",
            t.status,
            t.master
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn null_driver_renders_verified_media_and_applies_edits() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut ctl = Controller::open(&fixture.0, true)?;
    let track = ctl.project().tracks()[0].clone();
    let clip = &track.clips()[0];
    assert_eq!(ctl.native_audio(clip.media()).unwrap().frames(), 192_000);
    ctl.seek(960)?;
    let t = wait(&mut ctl, |t| t.position_ticks == 960);
    assert_eq!(t.status.position_samples, 24_000);
    assert!(t.null_audio);
    ctl.play()?;
    wait(&mut ctl, |t| {
        t.status.playing
            && t.position_ticks > 960
            && t.master.is_some_and(|m| m.peak_r > 0.01)
            && t.scope.iter().any(|s| s.abs() > 0.001)
    });
    ctl.set_pan(track.id(), -1.0)?;
    wait(&mut ctl, |t| {
        t.master
            .is_some_and(|m| m.peak_l > 0.01 && m.peak_r < 0.0001)
    });
    ctl.set_clip_gain(clip.id(), f32::NEG_INFINITY)?;
    wait(&mut ctl, |t| t.master.is_some_and(|m| m.peak_l == 0.0));
    assert!(ctl.undo()?);
    wait(&mut ctl, |t| t.master.is_some_and(|m| m.peak_l > 0.01));
    ctl.stop()?;
    wait(&mut ctl, |t| !t.status.playing && t.position_ticks == 960);
    Ok(())
}

#[test]
fn edits_history_and_verified_sibling_round_trip() -> Result<()> {
    let fixture = Fixture::new()?;
    let original = fs::read(&fixture.0)?;
    let mut ctl = Controller::open(&fixture.0, true)?;
    let before = ctl.project().clone();
    let track = before.tracks()[0].id();
    let clip = before.tracks()[0].clips()[0].id();
    assert!(ctl.set_volume(track, 7.0).is_err());
    assert!(ctl.set_pan(track, f32::NAN).is_err());
    assert!(ctl.set_clip_gain(clip, 25.0).is_err());
    assert!(ctl.seek(-1).is_err());
    assert!(!ctl.undo_stack().can_undo());
    ctl.begin_gesture("Volume");
    ctl.set_volume(track, -10.0)?;
    ctl.set_volume(track, -11.0)?;
    ctl.end_gesture();
    assert!(ctl.undo()?);
    assert!(Arc::ptr_eq(ctl.project(), &before));
    assert!(ctl.redo()?);
    ctl.set_pan(track, 0.25)?;
    ctl.set_clip_gain(clip, 1.0)?;
    let copy = ctl.save_copy()?;
    assert!(ctl.undo_stack().is_dirty());
    assert!(ctl.save_copy_to(&fixture.0).is_err());
    assert!(
        ctl.save_copy_to(fixture.0.with_file_name("../outside.rizz"))
            .is_err()
    );
    let bytes = fs::read(&copy)?;
    assert!(ctl.undo()?);
    assert!(ctl.save_copy_to(&copy).is_err());
    assert_eq!(fs::read(&copy)?, bytes);
    assert_eq!(fs::read(&fixture.0)?, original);
    let reopened = Controller::open(copy, true)?;
    let track = &reopened.project().tracks()[0];
    assert_eq!(track.volume_db().get(), -11.0);
    assert_eq!(track.pan(), 0.25);
    assert_eq!(track.clips()[0].gain_db().get(), 1.0);
    assert_eq!(reopened.project().passthrough(), before.passthrough());
    Ok(())
}

#[test]
fn equal_edits_preserve_redo_and_empty_steps_close_gestures() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut ctl = Controller::open(&fixture.0, true)?;
    let before = ctl.project().clone();
    let track = &before.tracks()[0];
    let clip = &track.clips()[0];
    ctl.begin_gesture("empty");
    assert!(!ctl.undo()?);
    assert!(!ctl.undo_stack().in_gesture());
    ctl.begin_gesture("gain");
    ctl.set_clip_gain(clip.id(), -120.0)?;
    assert!(!ctl.redo()?);
    assert!(!ctl.undo_stack().in_gesture());
    assert!(ctl.undo()?);
    ctl.set_clip_gain(clip.id(), clip.gain_db().get())?;
    ctl.set_volume(track.id(), track.volume_db().get())?;
    ctl.set_pan(track.id(), track.pan())?;
    assert!(Arc::ptr_eq(&before, ctl.project()));
    assert!(!ctl.undo_stack().is_dirty());
    assert!(ctl.redo()?);
    Ok(())
}

#[test]
fn rejects_frozen_and_below_floor_gain_even_on_equal_requests() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut file: Value = serde_json::from_slice(&fs::read(&fixture.0)?)?;
    let clip = &mut file["project"]["tracks"][0]["clips"][0];
    clip["gain_db"] = json!(-121.0);
    fs::write(&fixture.0, serde_json::to_vec(&file)?)?;
    let mut ctl = Controller::open(&fixture.0, true)?;
    let id = ctl.project().tracks()[0].clips()[0].id();
    assert!(ctl.set_clip_gain(id, -121.0).is_err());
    assert!(ctl.set_clip_gain(id, -120.1).is_err());
    assert!(!ctl.undo_stack().is_dirty());
    file["project"]["tracks"][0]["clips"][0]["gain_db"] = json!(0.0);
    file["project"]["tracks"][0]["clips"][0]["org.rizzdaw.freeze"] = json!({});
    fs::write(&fixture.0, serde_json::to_vec(&file)?)?;
    let mut frozen = Controller::open(&fixture.0, true)?;
    assert!(frozen.set_clip_gain(id, 0.0).is_err());
    assert!(frozen.set_clip_gain(id, -6.0).is_err());
    assert!(!frozen.undo_stack().is_dirty());
    Ok(())
}

#[test]
fn save_checks_external_media_before_marking_clean() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut ctl = Controller::open(&fixture.0, true)?;
    ctl.set_pan(ctl.project().tracks()[0].id(), 0.25)?;
    fs::write(fixture.0.with_file_name("break.wav"), b"changed")?;
    let new = fixture.0.with_file_name("new.rizz");
    assert!(ctl.save_as(&new).is_err());
    assert!(ctl.undo_stack().is_dirty());
    assert!(!new.exists());
    assert_eq!(ctl.source(), fixture.0);
    Ok(())
}

#[test]
fn output_change_keeps_history_and_recovers_after_loss() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut ctl = Controller::open(&fixture.0, true)?;
    let original = ctl.project().clone();
    ctl.set_pan(original.tracks()[0].id(), 0.25)?;
    let backend = FakeBackend::new();
    assert!(
        ctl.replace_output(Some(Default::default()), Box::new(backend.clone()))
            .is_err()
    );
    assert!(ctl.telemetry().null_audio);
    backend.add_device(FakeDevice::new("test", "Test"));
    backend.set_default(Some("test"));
    ctl.replace_output(Some(Default::default()), Box::new(backend.clone()))?;
    backend.render(256).unwrap();
    assert!(!ctl.telemetry().null_audio);
    backend.remove_device("test");
    assert!(ctl.telemetry().device_lost);
    ctl.configure_output(None)?;
    assert!(ctl.telemetry().null_audio);
    assert!(ctl.undo()?);
    assert_eq!(ctl.project(), &original);
    Ok(())
}

#[test]
fn rate_replacement_or_loss_blocks_edits_before_next_display_poll() -> Result<()> {
    let fixture = Fixture::new()?;
    for lost in [false, true] {
        let mut ctl = Controller::open(&fixture.0, true)?;
        let before = ctl.project().clone();
        let track = &before.tracks()[0];
        let backend = FakeBackend::new();
        backend.add_device(FakeDevice::new("test", "Test"));
        backend.set_default(Some("test"));
        ctl.audio = Audio::with_backend(
            &before,
            &fixture.0,
            false,
            &mut vec![],
            Box::new(backend.clone()),
        )?;
        backend.render(256).unwrap();
        if lost {
            backend.remove_device("test");
        } else {
            backend.set_device_rate("test", 44_100);
        }
        // No intervening telemetry call: the fast parameter path itself must poll.
        assert!(ctl.set_pan(track.id(), -1.0).is_err());
        assert!(backend.active_stream().is_none());
        assert!(ctl.set_pan(track.id(), track.pan()).is_err());
        assert!(ctl.set_volume(track.id(), -33.0).is_err());
        assert!(ctl.set_clip_gain(track.clips()[0].id(), -33.0).is_err());
        assert!(ctl.play().is_err());
        assert!(ctl.seek(960).is_err());
        let frame = ctl.telemetry();
        assert_eq!(frame.device_lost, lost);
        assert_eq!(frame.status.fault_reset, !lost);
        assert!(!frame.status.playing);
        assert!(frame.master.is_none());
        assert!(Arc::ptr_eq(ctl.project(), &before));
        assert!(!ctl.undo_stack().is_dirty());
    }
    Ok(())
}

#[test]
fn audio_fault_rejects_edits_and_preserves_history() -> Result<()> {
    let fixture = Fixture::new()?;
    for backend in [false, true] {
        let mut ctl = Controller::open(&fixture.0, true)?;
        let track = ctl.project().tracks()[0].id();
        ctl.set_volume(track, -23.0)?;
        ctl.set_pan(track, -1.0)?;
        assert!(ctl.undo()?);
        let before = ctl.project().clone();
        ctl.audio.inject_fault(backend);
        assert!(ctl.set_volume(track, -33.0).is_err());
        assert!(ctl.undo().is_err());
        assert!(ctl.redo().is_err());
        assert!(ctl.undo_stack().can_undo());
        assert!(ctl.undo_stack().can_redo());
        assert!(Arc::ptr_eq(ctl.project(), &before));
        assert!(ctl.telemetry().status.fault_reset);
    }
    Ok(())
}

#[test]
fn resident_budget_checks_aggregate_conversion_and_overflow_before_decode() -> Result<()> {
    let fixture = Fixture::new()?;
    let base = project::load(&fixture.0)?.document;
    let original = base.media().values().next().unwrap();
    let media = |id, frames, rate| {
        Arc::new(
            rizz_core::MediaRef::new(
                id,
                "unused.wav",
                original.content_hash().clone(),
                2,
                rate,
                frames,
            )
            .unwrap(),
        )
    };
    let doc = |frames, rate| {
        (*base)
            .clone()
            .with_media(media(original.id(), frames, rate))
    };
    // Two individually admissible stereo sources of 256 MiB each.
    let one = doc(32 << 20, 48_000);
    assert_eq!(project::snapshot_limit(&one, 48_000)?, 248 << 20);
    let both = one.with_media(media(MediaId::new(), 32 << 20, 48_000));
    assert!(project::snapshot_limit(&both, 48_000).is_err());
    // 96 MiB native + 192 MiB converted fits, but not the conversion workspace.
    let converted = doc(12 << 20, 24_000);
    assert!(project::snapshot_limit(&converted, 48_000).is_err());
    assert!(project::snapshot_limit(&doc(u64::MAX, 48_000), 48_000).is_err());
    assert!(project::snapshot_limit(&doc(u64::MAX, 44_100), 48_000).is_err());
    assert!(project::snapshot_limit(&doc(8, 1), 48_000).is_err());
    Ok(())
}

#[test]
fn snapshot_must_fit_after_pcm_reservation() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut file: Value = serde_json::from_slice(&fs::read(&fixture.0)?)?;
    // Leave four bytes for the verified WAV. Reject before reserving its
    // claimed native frames, even though the file is below the per-file cap.
    file["project"]["media"][0]["frames"] = json!((126 << 20) - 1);
    fs::write(&fixture.0, serde_json::to_vec(&file)?)?;
    let Err(err) = Controller::open(&fixture.0, true) else {
        panic!("accepted oversized snapshot")
    };
    assert!(format!("{err:#}").contains("snapshot budget"), "{err:#}");
    Ok(())
}

#[test]
fn demo_projects_fit_resident_budget() -> Result<()> {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/controller")
        .canonicalize()?
        .join("../../../../examples");
    for name in [
        "night-market/Night Market.rizz.json",
        "afterglow/Afterglow-Mix.rizz.json",
        "showcase/gravity/Gravity.rizz.json",
        "showcase/neon-cathedral/Neon Cathedral.rizz.json",
        "showcase/paper-lanterns/Paper Lanterns.rizz.json",
    ] {
        let source = examples.join(name);
        let doc = project::load(&source)?.document;
        let limit = project::snapshot_limit(&doc, 48_000).context(name)?;
        assert!(!doc.media().is_empty());
        for media in doc.media().values() {
            let path = source.with_file_name(media.path_relative().context("missing demo path")?);
            rizz_media::import::VerifiedSnapshot::capture(&path, media, limit).context(name)?;
        }
    }
    Ok(())
}

#[test]
fn refuses_plugins_and_wrong_media() -> Result<()> {
    let fixture = Fixture::new()?;
    fs::write(fixture.0.with_file_name("break.wav"), b"wrong")?;
    let Err(err) = Controller::open(&fixture.0, true) else {
        panic!("accepted changed media")
    };
    assert!(err.to_string().contains("hash mismatch"));
    let plugin = include_bytes!("../../../../tests/fixtures/projects/sample-v1.rizz");
    fs::write(&fixture.0, plugin)?;
    let Err(err) = Controller::open(&fixture.0, true) else {
        panic!("accepted plugin")
    };
    assert!(err.to_string().contains("External plugins"), "{err:#}");
    Ok(())
}
