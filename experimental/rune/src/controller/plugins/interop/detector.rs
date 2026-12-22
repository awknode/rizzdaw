// Run only this ignored test. The child gets the production bus policy, a
// private build of our detector-only factory and no hardware audio.
use super::*;
use rizz_core::ConstantTempoMap;
use rizz_engine::{
    automation::{Lane, Lanes, Parameter, Point, Shape},
    mix::v2::{DeviceKey, Patch, Tap},
};
use std::process::Command;

const CLASSES: [(&str, &str, usize); 2] = [
    ("Key Mono", "vst3:52495a5a465854524255535300000013", 1),
    ("Key Stereo", "vst3:52495a5a465854524255535300000014", 2),
];

fn detector_cache(root: &Path) -> Result<ScanCache> {
    // No installed-effect variables, shared target, external scanner cache or
    // prebuilt module. Only stage the output of this specific locked build.
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-support/rizz-vst3-fixture")
        .canonicalize()
        .context("Include test-support/rizz-vst3-fixture in the checkout")?;
    let target = root.join("build");
    let status = Command::new(env!("CARGO"))
        .current_dir(source)
        .args(["build", "--locked", "--offline", "--lib", "--target-dir"])
        .arg(&target)
        .env("RIZZ_VST3_DETECTORS", "1")
        .env_remove("RIZZ_VST3_LAYOUTS")
        .status()?;
    ensure!(status.success(), "Detector fixture build failed: {status}");
    let arch = env::consts::ARCH;
    let (lib, native) = if cfg!(windows) {
        let arch = if arch == "aarch64" { "arm64" } else { arch };
        ("rizz_vst3_fixture.dll", format!("{arch}-win/Fixture.vst3"))
    } else {
        (
            "librizz_vst3_fixture.so",
            format!("{arch}-linux/Fixture.so"),
        )
    };
    let built = target.join("debug").join(lib);
    let module = root.join("Fixture.vst3/Contents").join(native);
    fs::create_dir_all(module.parent().unwrap())?;
    ensure!(
        fs::symlink_metadata(&built)?.is_file(),
        "Expected fixture artifact"
    );
    fs::copy(&built, &module)?;
    assert_eq!(
        rizz_persist::paths::hash_file(&built)?,
        rizz_persist::paths::hash_file(&module)?
    );
    let key = FileKey::from_file(&module)?;
    let plugins = rizz_plugin_clap::scan_one(&module)?;
    assert_eq!(key, FileKey::from_file(&module)?);
    assert_eq!(plugins.len(), CLASSES.len());
    for (name, id, _) in CLASSES {
        let effect = plugins
            .iter()
            .find(|p| p.id == id)
            .context("Missing detector class")?;
        assert_eq!(effect.name, name);
        assert!(effect.is_effect && !effect.is_instrument && effect.is_supported());
    }
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key,
        status: EntryStatus::Ok { plugins },
    });
    Ok(cache)
}

fn signal(ctl: &mut Controller, track: TrackId, amplitude: f32) -> Result<()> {
    let path = ctl.source().with_file_name(format!("{track}.wav"));
    let rate = ctl.render_rate();
    let mut wav = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 2,
            sample_rate: rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )?;
    for _ in 0..rate {
        wav.write_sample(amplitude)?;
        wav.write_sample(0f32)?;
    }
    wav.finalize()?;
    ctl.import_audio(&path, track, 0)?;
    ctl.set_pan(track, -1.)
}

// Only the owner is audible. The muted sources supply [0.5, 0] or [0.375, 0]
// pre-fader and silence post-fader. Mono sees the average; stereo takes
// the larger magnitude. Sample well inside each automated gain plateau.
fn verify_export(ctl: &Controller, multiplier: f32) -> Result<()> {
    let mut wav = hound::WavReader::open(ctl.export_wav()?)?;
    assert_eq!(wav.spec().sample_rate, ctl.render_rate());
    assert_eq!(wav.spec().channels, 2);
    let map = ConstantTempoMap::new(ctl.project().tempo(), ctl.render_rate())?;
    for (tick, gain) in [(240, 0.5), (720, 0.25)] {
        let frame = u32::try_from(map.ticks_to_samples(Ticks(tick)).get())?;
        wav.seek(frame)?;
        let mut samples = wav.samples::<f32>();
        for _ in 0..32 {
            let left = samples.next().context("Missing rendered frame")??;
            let right = samples.next().context("Missing right channel")??;
            let expected = 0.25 * gain * multiplier;
            assert!(
                (left - expected).abs() < 1e-6,
                "tick {tick}: {left} != {expected}"
            );
            assert_eq!(right, 0.);
        }
    }
    Ok(())
}

// Hold back callbacks to reproduce an unacknowledged editor value when the
// restart arrives. Only the in-tree detector and a stepped driver run here.
fn queued_restart(session: &Controller, device: DeviceId, plugin: &str) -> Result<()> {
    use rizz_audio_io::{
        AudioSettings,
        fake::{FakeBackend, FakeDevice},
    };
    use std::time::{Duration, Instant};

    let mut ctl = Controller::open_preserving(&session.save_copy()?, true)?;
    let driver = FakeBackend::new();
    driver.add_device(FakeDevice::new("step", "Detector restart"));
    driver.set_default(Some("step"));
    ctl.replace_output(Some(AudioSettings::default()), Box::new(driver.clone()))?;
    ctl.adopt_scan(session.plugin_cache().clone());
    ctl.activate_effect(device)?;
    ctl.play()?;
    driver.render(256).context("Missing device")?;
    let before = ctl.project().clone();
    let (instance, original) = binding(&before, device, plugin)?;
    let target = DeviceTarget::Track(before.tracks()[0].id());
    let revision = ctl.document_revision();
    ctl.set_effect_param(target, device, 1, 0.375)?;
    let rack = &mut ctl.audio.plugins;
    rack.restart.insert(instance);
    rack.dirty
        .insert(instance, Instant::now() - Duration::from_secs(1));
    assert!(ctl.commit_plugin_changes().is_err());
    assert!(ctl.poll_plugins().is_some());
    assert_eq!(ctl.audio.plan.device_available(device), None);
    assert!(ctl.plugin_live(instance) && ctl.plugin_changes_pending());
    assert!(ctl.audio.plugins.keep_hosted.is_empty());
    assert!(ctl.save_copy().is_err());
    driver.render(256).context("Missing transition callback")?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while ctl.audio.plan.device_available(device) != Some(true) {
        let message = ctl.poll_plugins();
        ensure!(
            Instant::now() < deadline,
            "Restart did not resume: {message:?}"
        );
        std::thread::yield_now();
    }
    assert_eq!(
        ctl.audio.plugins.host.keyed_activation(instance),
        Some(true)
    );
    assert!(ctl.plugin_changes_pending());
    assert_eq!(ctl.document_revision(), revision);
    assert!(Arc::ptr_eq(ctl.project(), &before));
    driver.render(256).context("Missing resumed callback")?;
    ctl.commit_plugin_changes()?;
    assert!(!ctl.plugin_changes_pending());
    let (same, captured) = binding(ctl.project(), device, plugin)?;
    assert_eq!(same, instance);
    assert_ne!(captured, original);
    let mut saved = Controller::open_preserving(&ctl.save_copy()?, true)?;
    saved.adopt_scan(session.plugin_cache().clone());
    saved.activate_effect(device)?;
    assert_eq!(read_control(&saved, instance, 1, false)?, 0.375);
    Ok(())
}

fn journey(root: &Path, cache: &ScanCache, plugin: &str, width: usize) -> Result<()> {
    let path = Controller::create(&root.join(format!("Detector-{width}.rizz")))?;
    let mut ctl = Controller::open(&path, true)?;
    let owner = ctl.project().tracks()[0].id();
    let source = ctl.add_track("Detector input")?;
    signal(&mut ctl, owner, 0.25)?;
    signal(&mut ctl, source, 0.5)?;
    ctl.set_mute(source, true)?;
    ctl.adopt_scan(cache.clone());
    let device = ctl.add_effect(DeviceTarget::Track(owner), plugin)?;
    settle(&mut ctl)?;
    let (instance, _) = binding(ctl.project(), device, plugin)?;
    let target = (owner, device, instance);
    let route = |ctl: &mut Controller, input, tap| {
        ctl.set_effect_key(ctl.document_revision(), owner, device, instance, input, tap)
    };
    let active = |ctl: &mut Controller, keyed| -> Result<()> {
        settle(ctl)?;
        assert_eq!(ctl.effect_key_width(instance), Some(width));
        assert_eq!(
            ctl.audio.plugins.host.keyed_activation(instance),
            Some(keyed)
        );
        Ok(())
    };
    active(&mut ctl, false)?;
    let stale = ctl.document_revision();
    assert!(route(&mut ctl, Some(owner), Tap::PreFader).is_err());
    assert_eq!(ctl.document_revision(), stale);
    route(&mut ctl, Some(source), Tap::PreFader)?;
    active(&mut ctl, true)?;
    queued_restart(&ctl, device, plugin)?;
    assert!(
        ctl.set_effect_key(stale, owner, device, instance, None, Tap::PreFader)
            .is_err()
    );

    let lane = Lane {
        device,
        parameter: Parameter::Plugin {
            plugin_id: plugin.into(),
            id: 1,
        },
        points: vec![
            Point {
                tick: 0,
                value: 0.5,
                shape: Shape::Step,
            },
            Point {
                tick: 480,
                value: 0.25,
                shape: Shape::Step,
            },
        ],
    };
    for &point in &lane.points {
        let doc = ctl.project().clone();
        let gain = ctl
            .plugin_automation_params(target)?
            .into_iter()
            .find(|p| p.info.id == 1)
            .context("Missing automatable Gain")?;
        ctl.edit_plugin_automation(
            &doc,
            ctl.document_revision(),
            target,
            &gain,
            None,
            Some(point),
        )?;
        active(&mut ctl, true)?;
    }
    let check = |ctl: &Controller, tap: Option<Tap>| -> Result<()> {
        let track = ctl.project().track(owner).context("Missing owner")?;
        let patch = Patch::read(track).map_err(anyhow::Error::msg)?;
        let expected: Vec<_> = tap
            .into_iter()
            .map(|tap| DeviceKey {
                device,
                source,
                tap,
            })
            .collect();
        assert_eq!(patch.device_keys, expected);
        let bank = Lanes::read(track).map_err(anyhow::Error::msg)?;
        assert_eq!(bank.lanes.as_slice(), std::slice::from_ref(&lane));
        assert_eq!(binding(ctl.project(), device, plugin)?.0, instance);
        Ok(())
    };
    let attenuation = if width == 1 { 0.75 } else { 0.5 };
    route(&mut ctl, Some(source), Tap::PostFader)?;
    active(&mut ctl, true)?;
    check(&ctl, Some(Tap::PostFader))?;
    verify_export(&ctl, 1.)?;
    assert!(ctl.undo()?);
    active(&mut ctl, true)?;
    check(&ctl, Some(Tap::PreFader))?;
    verify_export(&ctl, attenuation)?;
    let saved = ctl.save_copy()?;
    drop(ctl);

    // Reopening a saved route gives no permission to execute native code.
    // Removing the edge is a valid repair even without the module or scan.
    let mut ctl = Controller::open_preserving(&saved, true)?;
    let offline = ctl.project().clone();
    let original = binding(&offline, device, plugin)?;
    let revision = ctl.document_revision();
    check(&ctl, Some(Tap::PreFader))?;
    assert_eq!(ctl.offline_inserts(), 1);
    assert!(ctl.activate_effect(device).is_err());
    assert!(ctl.export_wav().is_err());
    assert!(ctl.plugin_automation_params(target).is_err());
    assert!(route(&mut ctl, Some(source), Tap::PostFader).is_err());
    assert!(Arc::ptr_eq(&offline, ctl.project()));
    route(&mut ctl, None, Tap::PreFader)?;
    check(&ctl, None)?;
    assert_eq!(binding(ctl.project(), device, plugin)?, original);
    let repaired = Controller::open_preserving(&ctl.save_copy()?, true)?;
    check(&repaired, None)?;
    assert_eq!(binding(repaired.project(), device, plugin)?, original);
    assert_eq!(repaired.offline_inserts(), 1);
    drop(repaired);
    assert!(ctl.undo()?);
    assert!(Arc::ptr_eq(&offline, ctl.project()));
    assert!(
        ctl.set_effect_key(revision, owner, device, instance, None, Tap::PreFader)
            .is_err()
    );
    ctl.adopt_scan(cache.clone());
    assert!(!ctl.plugin_live(instance));
    ctl.activate_effect(device)?;
    active(&mut ctl, true)?;
    check(&ctl, Some(Tap::PreFader))?;
    let gain = ctl
        .plugin_automation_params(target)?
        .into_iter()
        .find(|p| p.info.id == 1)
        .context("Missing restored Gain")?;
    assert_eq!(ctl.plugin_automation_lane(target, &gain)?, lane);
    verify_export(&ctl, attenuation)?;

    // Cross the processor retirement barrier in both directions.
    route(&mut ctl, None, Tap::PreFader)?;
    active(&mut ctl, false)?;
    check(&ctl, None)?;
    verify_export(&ctl, 1.)?;
    assert!(ctl.undo()?);
    active(&mut ctl, true)?;
    check(&ctl, Some(Tap::PreFader))?;
    verify_export(&ctl, attenuation)?;

    // Two eligible inputs with identical labels. Replacing the source keeps
    // the physical bus, so the running processor must never go offline.
    let other = ctl.add_track("Detector input")?;
    signal(&mut ctl, other, 0.375)?;
    ctl.set_mute(other, true)?;
    active(&mut ctl, true)?;
    let before = ctl.project().clone();
    let rev = ctl.document_revision();
    ctl.adopt_scan(ScanCache::new());
    assert!(route(&mut ctl, Some(other), Tap::PreFader).is_err());
    assert!(Arc::ptr_eq(ctl.project(), &before));
    assert_eq!(ctl.document_revision(), rev);
    ctl.adopt_scan(cache.clone());
    route(&mut ctl, Some(other), Tap::PreFader)?;
    let replaced = ctl.project().clone();
    let multiplier = if width == 1 { 0.8125 } else { 0.625 };
    let replacement = |ctl: &Controller| -> Result<()> {
        let track = ctl.project().track(owner).context("Missing owner")?;
        assert_eq!(
            Patch::read(track).map_err(anyhow::Error::msg)?.device_keys,
            [DeviceKey {
                device,
                source: other,
                tap: Tap::PreFader
            }]
        );
        assert_eq!(
            Lanes::read(track)
                .map_err(anyhow::Error::msg)?
                .lanes
                .as_slice(),
            std::slice::from_ref(&lane)
        );
        assert_eq!(binding(ctl.project(), device, plugin)?.0, instance);
        Ok(())
    };
    assert!(ctl.plugin_live(instance));
    replacement(&ctl)?;
    verify_export(&ctl, multiplier)?;
    assert!(ctl.undo()?);
    assert!(ctl.plugin_live(instance));
    assert!(Arc::ptr_eq(ctl.project(), &before));
    check(&ctl, Some(Tap::PreFader))?;
    assert!(
        ctl.set_effect_key(rev, owner, device, instance, Some(other), Tap::PreFader)
            .is_err()
    );
    verify_export(&ctl, attenuation)?;
    assert!(ctl.redo()?);
    assert!(ctl.plugin_live(instance));
    assert!(Arc::ptr_eq(ctl.project(), &replaced));
    replacement(&ctl)?;
    verify_export(&ctl, multiplier)?;

    // Undo before polling retirement. An empty scan at rebind time leaves
    // the latest saved edge offline. Restoring the cache is not consent.
    route(&mut ctl, None, Tap::PreFader)?;
    assert!(!ctl.plugin_live(instance));
    ctl.adopt_scan(ScanCache::new());
    assert!(ctl.undo()?);
    let latest = ctl.document_revision();
    let started = std::time::Instant::now();
    while ctl.needs_plugin_poll() {
        let message = ctl.poll_plugins();
        ensure!(
            started.elapsed().as_secs() < 4,
            "Retirement pending: {message:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(ctl.document_revision(), latest);
    assert_eq!(ctl.offline_inserts(), 1);
    replacement(&ctl)?;
    assert!(ctl.export_wav().is_err());
    let offline = Controller::open_preserving(&ctl.save_copy()?, true)?;
    replacement(&offline)?;
    assert_eq!(offline.offline_inserts(), 1);
    ctl.adopt_scan(cache.clone());
    assert!(ctl.redo()?);
    check(&ctl, None)?;
    assert!(ctl.undo()?);
    replacement(&ctl)?;
    assert!(!ctl.plugin_live(instance));
    ctl.activate_effect(device)?;
    active(&mut ctl, true)?;
    verify_export(&ctl, multiplier)
}

#[test]
#[ignore = "builds and runs only the in-tree Rust VST3 detector fixture"]
fn synthetic_detector_journey() -> Result<()> {
    const CHILD: &str = "RIZZ_RUNE_DETECTOR_CHILD";
    let test = concat!(module_path!(), "::synthetic_detector_journey")
        .split_once("::")
        .unwrap()
        .1;
    if env::var(CHILD).as_deref() != Ok(test) {
        let status = Command::new(env::current_exe()?)
            .args(["--ignored", "--exact", test, "--nocapture"])
            .env(CHILD, test)
            .env_remove("RIZZ_MAIN_ONLY")
            .status()?;
        ensure!(status.success(), "Detector child failed: {status}");
        return Ok(());
    }
    let path = env::temp_dir().join(format!("rune-detector-{}", Id::new()));
    fs::create_dir(&path)?;
    let root = Dir(path);
    let cache = detector_cache(&root.0)?;
    for (name, plugin, width) in CLASSES {
        journey(&root.0, &cache, plugin, width).context(name)?;
    }
    Ok(())
}
