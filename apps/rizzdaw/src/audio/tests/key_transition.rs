//! Desktop B4 transitions with a real, main-only CLAP and a synchronous driver.
use super::*;
use crate::plugins::Plugins;
use rizz_core::Track;
use rizz_engine::mix::v2::{DeviceKey, Patch, Tap};
use rizz_plugin_clap::host_service::{RemoveInstanceResult, RestoreOutcome};

// The fake callback is synchronous, but the collector drops retired plans
// independently. Do not drive another callback until the final submission.
fn finish_transition(audio: &mut Audio, plugins: &mut Plugins, doc: &Document, device: DeviceId) {
    let dry = audio.submissions;
    let deadline = Instant::now() + RESET_TIMEOUT;
    while audio.submissions == dry {
        assert!(Instant::now() < deadline, "checkout did not retire");
        audio.poll(doc).unwrap();
        plugins.poll(Instant::now());
        audio.flush_session(doc, plugins, None).unwrap();
        assert!(audio.plugin_key_refusal(device).is_none());
        if audio.submissions == dry {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    assert_eq!(audio.submissions, dry + 1);
    assert_eq!(
        audio.plan.as_ref().unwrap().device_available(device),
        Some(true)
    );
}

struct Fixture {
    fake: FakeBackend,
    audio: Audio,
    plugins: Plugins,
    instance: PluginInstanceId,
    device: DeviceId,
    ordinary: Document,
    keyed: Document,
    alternate: [Document; 2],
}

fn fixture(dir: &std::path::Path) -> Fixture {
    // A nonexistent scanner prevents startup discovery of system plugins.
    let mut plugins = Plugins::new(dir.to_owned(), dir.join("no-scanner"), &[], None).unwrap();
    plugins.host = host_with_fixture(dir);
    let instance = plugins.host.instantiate("org.rizzdaw.test-plugin").unwrap();
    plugins.host.set_param(instance, 1, 0.5).unwrap();
    let (fake, mut audio) = fake_audio();
    let wet = wet_doc(&audio, instance);
    // Routing v2 keys belong to track inserts. Move the fixture off Master
    // without changing its device or instance identity.
    let slot = wet.master().devices()[0].clone();
    let device = slot.id();
    let main = wet.tracks()[0].as_ref().clone().with_devices(vec![slot]);
    let source = Arc::new(Track::new(TrackId::new(), "Key A", Rgb::new(1, 2, 3)));
    let alternate = Arc::new(Track::new(TrackId::new(), "Key B", Rgb::new(3, 2, 1)));
    let base = wet
        .as_ref()
        .clone()
        .with_master(Arc::new(wet.master().as_ref().clone().with_devices(vec![])));
    let document = |track| {
        base.clone()
            .with_tracks(vec![Arc::new(track), source.clone(), alternate.clone()])
    };
    let ordinary = document(main.clone());
    let routed = |source, tap| {
        let patch = Patch {
            device_keys: vec![DeviceKey {
                device,
                source,
                tap,
            }],
            ..Default::default()
        };
        document(patch.apply(&main).unwrap())
    };
    let keyed = routed(source.id(), Tap::PreFader);
    plugins.remember_states(&ordinary);
    audio.flush_session(&ordinary, &mut plugins, None).unwrap();
    fake.render(512).unwrap();
    assert_eq!(plugins.host.checked_out_instances(), [instance]);
    assert!(audio.plugin_key_refusal(device).is_none());
    Fixture {
        fake,
        audio,
        plugins,
        instance,
        device,
        ordinary,
        keyed,
        alternate: [
            routed(alternate.id(), Tap::PreFader),
            routed(alternate.id(), Tap::PostFader),
        ],
    }
}

// Stop between RestartReady and the full compile. Remove only the host's
// instance, leaving the desktop's live slot and rebuild request intact.
fn lose_released_instance(f: &mut Fixture, adding_key: bool) {
    let Fixture {
        fake,
        audio,
        plugins,
        instance,
        device,
        ordinary,
        keyed,
        ..
    } = f;
    if !adding_key {
        audio.rebuild = true;
        audio.flush_session(keyed, plugins, None).unwrap();
        fake.render(512).unwrap();
        finish_transition(audio, plugins, keyed, *device);
        fake.render(512).unwrap();
        assert!(audio.plugin_key_refusal(*device).is_some());
    }
    let target = if adding_key { keyed } else { ordinary };
    audio.rebuild = true;
    audio.transport(TransportCmd::Seek(Ticks(960)));
    audio.transport(TransportCmd::Play);
    audio.flush_session(target, plugins, None).unwrap();
    assert!(plugins.pending());
    let dry = audio.plan.as_ref().unwrap();
    assert_eq!(dry.device_available(*device), None);
    assert_eq!(fake.render(512).unwrap(), vec![0.; 1024]);
    assert_eq!(audio.handle.installed_generation(), Some(dry.generation()));
    let deadline = Instant::now() + RESET_TIMEOUT;
    while plugins.pending() {
        assert!(Instant::now() < deadline, "RestartReady did not arrive");
        audio.poll(target).unwrap();
        plugins.poll(Instant::now());
        if plugins.pending() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    assert!(plugins.host.checked_out_instances().is_empty());
    assert!(!plugins.host.is_active(*instance));
    assert_eq!(
        plugins.host.remove_instance(*instance),
        RemoveInstanceResult::Removed
    );
    assert!(plugins.host.instance_plugin_id(*instance).is_none());
    assert!(!plugins.host.is_missing(*instance));
}

#[test]
#[ignore = "build the normal rizz-test-plugin first"]
fn key_transition_unknown_checkout_blocks_both_layouts_until_explicit_retry() {
    for adding_key in [true, false] {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let mut f = fixture(dir.path());
        lose_released_instance(&mut f, adding_key);
        let Fixture {
            fake,
            mut audio,
            mut plugins,
            instance,
            device,
            ordinary,
            keyed,
            ..
        } = f;
        let target = if adding_key { &keyed } else { &ordinary };
        let submitted = audio.submissions;
        let dry = audio.handle.installed_generation().unwrap();
        let error = audio.flush_session(target, &mut plugins, None).unwrap_err();
        assert!(
            error.contains(&format!("unknown plugin instance {instance}")),
            "{error}"
        );
        assert!(error.contains("press Play"), "{error}");
        assert!(audio.pending_transport.is_empty());
        assert_eq!(audio.submissions, submitted);
        assert!(audio.plugin_key_refusal(device).is_none());
        assert_eq!(fake.render(512).unwrap(), vec![0.; 1024]);
        assert!(!audio.status().playing);

        assert_eq!(
            plugins
                .host
                .restore_instance("org.rizzdaw.test-plugin", "Test", instance, None),
            RestoreOutcome::Restored
        );
        plugins.host.set_param(instance, 1, 0.5).unwrap();
        audio.poll(target).unwrap();
        plugins.poll(Instant::now());
        audio.flush_session(target, &mut plugins, None).unwrap();
        assert_eq!(audio.submissions, submitted);
        assert_eq!(audio.plan.as_ref().unwrap().generation(), dry);
        assert_eq!(fake.render(512).unwrap(), vec![0.; 1024]);
        assert_eq!(audio.handle.installed_generation(), Some(dry));
        assert!(!audio.status().playing);
        assert!(audio.plugin_key_refusal(device).is_none());

        audio.transport(TransportCmd::Play);
        finish_transition(&mut audio, &mut plugins, target, device);
        assert_eq!(plugins.host.checked_out_instances(), [instance]);
        let wet = fake.render(512).unwrap();
        assert!((wet[1023] - 0.5 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        assert!(audio.status().playing);
        assert_eq!(audio.status().position_samples, 512, "failed Seek replayed");
        assert_eq!(audio.plugin_key_refusal(device).is_some(), adding_key);
        drop(audio);
        plugins.poll(Instant::now());
        assert!(plugins.host.checked_out_instances().is_empty());
    }
}

#[test]
#[ignore = "build the normal rizz-test-plugin first"]
fn key_transition_preserved_missing_placeholder_passes_audio_without_refusal() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut f = fixture(dir.path());
    lose_released_instance(&mut f, true);
    let Fixture {
        fake,
        mut audio,
        mut plugins,
        instance,
        device,
        keyed,
        ..
    } = f;
    // Same plugin and instance IDs, but no installed module in the new cache.
    plugins.host = PluginHostService::new_with_clap(rizz_plugin::ScanCache::new());
    assert!(matches!(
        plugins.host.restore_instance(
            "org.rizzdaw.test-plugin",
            "Test",
            instance,
            Some(b"preserved")
        ),
        RestoreOutcome::Missing(_)
    ));
    assert!(plugins.host.is_missing(instance));
    let submitted = audio.submissions;
    audio.flush_session(&keyed, &mut plugins, None).unwrap();
    assert_eq!(audio.submissions, submitted + 1);
    let plan = audio.plan.as_ref().unwrap();
    assert_eq!(plan.device_available(device), Some(false));
    assert!(plan.device_key_refusal(device).is_none());
    let samples = fake.render(512).unwrap();
    assert_eq!(audio.handle.installed_generation(), Some(plan.generation()));
    assert!(audio.status().playing);
    assert_eq!(audio.status().position_samples, 24_512);
    assert!((samples[1023] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
    assert!(audio.plugin_key_refusal(device).is_none());
    assert!(plugins.host.checked_out_instances().is_empty());
}

#[test]
#[ignore = "build the normal rizz-test-plugin first"]
fn key_transition_defers_transport_and_reports_refusal() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let Fixture {
        fake,
        mut audio,
        mut plugins,
        instance,
        device,
        ordinary,
        keyed,
        alternate,
    } = fixture(dir.path());

    let before = audio.submissions;
    audio.rebuild = true;
    audio.transport(TransportCmd::Seek(Ticks(960)));
    audio.transport(TransportCmd::Play);
    audio.flush_session(&keyed, &mut plugins, None).unwrap();
    assert_eq!(audio.submissions, before + 1);
    let dry = audio.plan.as_ref().unwrap();
    assert_eq!(dry.device_available(device), None);
    assert!(audio.plugin_key_refusal(device).is_none());
    assert_eq!(fake.render(512).unwrap(), vec![0.; 1024]);
    assert_eq!(audio.handle.installed_generation(), Some(dry.generation()));
    assert!(!audio.status().playing);
    assert_eq!(audio.status().position_samples, 0);

    finish_transition(&mut audio, &mut plugins, &keyed, device);
    let submitted = audio.plan.as_ref().unwrap();
    assert!(submitted.device_key_refusal(device).is_some());
    assert_ne!(
        audio.handle.installed_generation(),
        Some(submitted.generation())
    );
    let check_wet = || {
        let samples = fake.render(512).unwrap();
        assert!((samples[1023] - 0.5 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
    };
    check_wet();
    assert!(audio.status().playing);
    assert_eq!(audio.status().position_samples, 24_512);
    let reason = audio
        .plugin_key_refusal(device)
        .expect("installed fallback")
        .to_owned();
    assert!(!reason.is_empty());

    // Change only the source, then only the tap. Neither requires a dry graph.
    for doc in alternate {
        let before = audio.submissions;
        audio.rebuild = true;
        audio.flush_session(&doc, &mut plugins, None).unwrap();
        assert_eq!(audio.submissions, before + 1);
        assert_eq!(
            audio.plan.as_ref().unwrap().device_available(device),
            Some(true)
        );
        assert!(audio.plugin_key_refusal(device).is_none());
        check_wet();
        assert_eq!(audio.plugin_key_refusal(device), Some(reason.as_str()));
        plugins.poll(Instant::now());
        assert_eq!(plugins.host.checked_out_instances(), [instance]);
    }

    // Removing even a refused key changes requested layout. The stale
    // warning must disappear immediately and stay absent after reactivation.
    let before = audio.submissions;
    let cursor = audio.status().position_samples;
    audio.rebuild = true;
    audio.flush_session(&ordinary, &mut plugins, None).unwrap();
    // Fade out the rolling processor before submitting the removal. No
    // callback should play a dry substitute during the layout negotiation.
    assert_eq!(audio.submissions, before);
    assert!(audio.plugin_key_refusal(device).is_none());
    fake.render(512).unwrap();
    assert!(!audio.status().playing);
    audio.flush_session(&ordinary, &mut plugins, None).unwrap();
    assert_eq!(audio.submissions, before + 1);
    assert!(audio.plugin_key_refusal(device).is_none());
    assert_eq!(audio.plan.as_ref().unwrap().device_available(device), None);
    assert_eq!(fake.render(512).unwrap(), vec![0.; 1024]);
    finish_transition(&mut audio, &mut plugins, &ordinary, device);
    check_wet();
    assert!(audio.status().playing);
    // Resume is quantized to a musical tick (25 samples at 120 BPM).
    assert!(audio.status().position_samples.abs_diff(cursor + 512) <= 13);
    assert_eq!(
        audio.handle.installed_generation(),
        Some(audio.plan.as_ref().unwrap().generation())
    );
    assert!(audio.plugin_key_refusal(device).is_none());
    drop(audio);
    plugins.poll(Instant::now());
    assert!(plugins.host.checked_out_instances().is_empty());
}

#[test]
#[ignore = "build the normal rizz-test-plugin first"]
fn key_transition_waits_for_submitted_play_and_stop_fade() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let Fixture {
        fake,
        mut audio,
        mut plugins,
        ordinary,
        keyed,
        device,
        ..
    } = fixture(dir.path());
    let before = audio.submissions;
    let original = audio.handle.installed_generation().unwrap();
    audio.transport(TransportCmd::Play);
    audio.flush_session(&ordinary, &mut plugins, None).unwrap();
    assert!(!audio.handle.transport_settled());
    assert!(!audio.status().playing);
    audio.rebuild = true;
    audio.flush_session(&keyed, &mut plugins, None).unwrap();
    assert_eq!(
        audio.submissions, before,
        "Play has not reached the callback"
    );
    let wet = 0.5 * std::f32::consts::FRAC_1_SQRT_2;
    assert!((fake.render(512).unwrap()[1023] - wet).abs() < 1e-6);
    assert!(audio.handle.transport_settled() && audio.status().playing);
    let cursor = audio.status().position_samples;

    audio.flush_session(&keyed, &mut plugins, None).unwrap();
    assert!(!audio.handle.transport_settled());
    assert_eq!(audio.submissions, before);
    // One short callback consumes Stop but cannot finish the 5 ms fade.
    let fade = fake.render(64).unwrap();
    assert!(fade[0] > fade[126] && fade[126] > 0. && fade[0] <= wet + 1e-6);
    assert!(!audio.handle.transport_settled());
    audio.flush_session(&keyed, &mut plugins, None).unwrap();
    assert_eq!(audio.submissions, before, "fade still owns the wet graph");
    fake.render(512).unwrap();
    assert!(audio.handle.transport_settled() && !audio.status().playing);
    assert_eq!(audio.handle.installed_generation(), Some(original));
    audio.flush_session(&keyed, &mut plugins, None).unwrap();
    assert_eq!(audio.submissions, before + 1);
    assert_eq!(audio.plan.as_ref().unwrap().device_available(device), None);
    assert_eq!(fake.render(512).unwrap(), vec![0.; 1024]);
    finish_transition(&mut audio, &mut plugins, &keyed, device);
    assert!((fake.render(512).unwrap()[1023] - wet).abs() < 1e-6);
    assert!(audio.status().playing);
    assert!(audio.status().position_samples.abs_diff(cursor + 512) <= 13);
    assert!(audio.plugin_key_refusal(device).is_some());
    drop(audio);
    plugins.poll(Instant::now());
    assert!(plugins.host.checked_out_instances().is_empty());
}

#[test]
#[ignore = "build the normal rizz-test-plugin first"]
fn key_transition_timeout_cancels_accepted_play_before_callback_returns() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let Fixture {
        fake,
        mut audio,
        mut plugins,
        ordinary,
        keyed,
        device,
        ..
    } = fixture(dir.path());
    let original = audio.handle.installed_generation().unwrap();
    audio.transport(TransportCmd::Play);
    audio.flush_session(&ordinary, &mut plugins, None).unwrap();
    assert!(!audio.handle.transport_settled());
    audio.rebuild = true;
    audio.flush_session(&keyed, &mut plugins, None).unwrap();
    audio.key_restart.as_mut().unwrap().started = Instant::now() - RESET_TIMEOUT;
    let error = audio.flush_session(&keyed, &mut plugins, None).unwrap_err();
    assert!(error.contains("press Play"), "{error}");
    for _ in 0..2 {
        assert_eq!(fake.render(512).unwrap(), vec![0.; 1024]);
        assert!(!audio.status().playing);
        assert_eq!(audio.status().position_samples, 0);
        assert_eq!(audio.handle.installed_generation(), Some(original));
        audio.flush_session(&keyed, &mut plugins, None).unwrap();
    }
    assert!(audio.handle.transport_settled());
    audio.transport(TransportCmd::Play);
    audio.flush_session(&keyed, &mut plugins, None).unwrap();
    assert_eq!(fake.render(512).unwrap(), vec![0.; 1024]);
    finish_transition(&mut audio, &mut plugins, &keyed, device);
    let wet = fake.render(512).unwrap();
    assert!((wet[1023] - 0.5 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
    assert!(audio.status().playing);
    assert!(audio.plugin_key_refusal(device).is_some());
    drop(audio);
    plugins.poll(Instant::now());
    assert!(plugins.host.checked_out_instances().is_empty());
}

#[test]
#[ignore = "build the normal rizz-test-plugin first"]
fn key_transition_timeout_retry_waits_for_dry_install_and_owner_release() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let Fixture {
        fake,
        mut audio,
        mut plugins,
        ordinary,
        keyed,
        instance,
        device,
        ..
    } = fixture(dir.path());

    // Begin with a real installed refusal so stale telemetry is observable.
    audio.rebuild = true;
    audio.flush_session(&keyed, &mut plugins, None).unwrap();
    fake.render(512).unwrap();
    finish_transition(&mut audio, &mut plugins, &keyed, device);
    fake.render(512).unwrap();
    assert!(audio.plugin_key_refusal(device).is_some());
    let owner = audio.plan.clone().unwrap();

    audio.rebuild = true;
    audio.transport(TransportCmd::Seek(Ticks(960)));
    audio.transport(TransportCmd::Play);
    audio.flush_session(&ordinary, &mut plugins, None).unwrap();
    let dry = audio.plan.as_ref().unwrap();
    assert_eq!(dry.device_available(device), None);
    let dry_generation = dry.generation();
    let submitted = audio.submissions;
    assert_eq!(
        audio.handle.installed_generation(),
        Some(owner.generation())
    );
    assert!(audio.plugin_key_refusal(device).is_none());

    // Expire only the restart deadline. No callback has consumed the dry plan.
    audio.key_restart.as_mut().unwrap().started = Instant::now() - RESET_TIMEOUT;
    let error = audio
        .flush_session(&ordinary, &mut plugins, None)
        .unwrap_err();
    assert!(error.contains("press Play"), "{error}");
    assert!(audio.pending_transport.is_empty());
    assert!(audio.plugin_key_refusal(device).is_none());
    audio.transport(TransportCmd::Play);
    audio.flush_session(&ordinary, &mut plugins, None).unwrap();
    assert_eq!(audio.submissions, submitted);
    assert!(audio.plugin_key_refusal(device).is_none());
    assert_eq!(fake.render(512).unwrap(), vec![0.; 1024]);
    assert_eq!(audio.handle.installed_generation(), Some(dry_generation));
    assert!(!audio.status().playing);

    // Even after the callback swaps graphs, the pin prevents checkout release.
    audio.poll(&ordinary).unwrap();
    plugins.poll(Instant::now());
    audio.flush_session(&ordinary, &mut plugins, None).unwrap();
    assert_eq!(plugins.host.checked_out_instances(), [instance]);
    assert!(audio.plugin_key_refusal(device).is_none());
    assert_eq!(fake.render(512).unwrap(), vec![0.; 1024]);
    assert!(!audio.status().playing);
    assert_eq!(audio.status().position_samples, 0);

    drop(owner);
    finish_transition(&mut audio, &mut plugins, &ordinary, device);
    let samples = fake.render(512).unwrap();
    assert_eq!(
        audio.handle.installed_generation(),
        Some(audio.plan.as_ref().unwrap().generation())
    );
    assert!(audio.status().playing);
    assert_eq!(
        audio.status().position_samples,
        512,
        "expired Seek replayed"
    );
    assert!((samples[1023] - 0.5 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
    assert!(audio.plugin_key_refusal(device).is_none());
    drop(audio);
    plugins.poll(Instant::now());
    assert!(plugins.host.checked_out_instances().is_empty());
}

#[test]
#[ignore = "build the normal rizz-test-plugin first"]
fn key_transition_user_stop_cancels_resume_and_undo_wins_before_release() {
    for undo in [false, true] {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let Fixture {
            fake,
            mut audio,
            mut plugins,
            ordinary,
            keyed,
            instance,
            device,
            ..
        } = fixture(dir.path());
        audio.transport(TransportCmd::Play);
        audio.flush_session(&ordinary, &mut plugins, None).unwrap();
        fake.render(512).unwrap();
        assert!(audio.status().playing);
        // Keep release deterministic even if the collector drains immediately.
        let owner = audio.plan.clone().unwrap();
        audio.rebuild = true;
        audio.flush_session(&keyed, &mut plugins, None).unwrap();
        fake.render(512).unwrap();
        assert!(!audio.status().playing);
        audio.flush_session(&keyed, &mut plugins, None).unwrap();
        assert_eq!(audio.plan.as_ref().unwrap().device_available(device), None);
        assert_eq!(fake.render(512).unwrap(), vec![0.; 1024]);
        assert!(audio.pending_transport.contains(&TransportCmd::Play));

        let latest = if undo {
            audio.rebuild = true;
            &ordinary
        } else {
            audio.transport(TransportCmd::Stop);
            &keyed
        };
        plugins.poll(Instant::now());
        audio.flush_session(latest, &mut plugins, None).unwrap();
        assert_eq!(plugins.host.checked_out_instances(), [instance]);
        assert_eq!(fake.render(512).unwrap(), vec![0.; 1024]);
        assert!(!audio.status().playing);
        drop(owner);
        finish_transition(&mut audio, &mut plugins, latest, device);
        let output = fake.render(512).unwrap();
        assert_eq!(
            audio.handle.installed_generation(),
            Some(audio.plan.as_ref().unwrap().generation())
        );
        assert_eq!(audio.status().playing, undo);
        assert_eq!(audio.plugin_key_refusal(device).is_some(), !undo);
        if undo {
            assert!((output[1023] - 0.5 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        } else {
            assert_eq!(output, vec![0.; 1024]);
            audio.flush_session(latest, &mut plugins, None).unwrap();
            assert_eq!(fake.render(512).unwrap(), vec![0.; 1024]);
            assert!(!audio.status().playing);
        }
        drop(audio);
        plugins.poll(Instant::now());
        assert!(plugins.host.checked_out_instances().is_empty());
    }
}
