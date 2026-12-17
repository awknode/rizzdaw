//! Desktop B4 transitions with a real, main-only CLAP and a synchronous driver.
use super::*;
use crate::plugins::Plugins;
use rizz_core::Track;
use rizz_engine::mix::v2::{DeviceKey, Patch, Tap};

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

#[test]
#[ignore = "build the normal rizz-test-plugin first"]
fn key_transition_defers_transport_and_reports_refusal() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    // A nonexistent scanner prevents startup discovery of system plugins.
    let mut plugins = Plugins::new(
        dir.path().to_owned(),
        dir.path().join("no-scanner"),
        &[],
        None,
    )
    .unwrap();
    plugins.host = host_with_fixture(dir.path());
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
    for doc in [
        routed(alternate.id(), Tap::PreFader),
        routed(alternate.id(), Tap::PostFader),
    ] {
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
