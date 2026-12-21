use super::*;
use rizz_core::Ticks;

fn settle(s: &mut Session) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        s.tick().unwrap();
        if !s.busy() {
            return;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn write(path: &Path, value: i16) {
    let mut wav = hound::WavWriter::create(
        path,
        hound::WavSpec {
            sample_rate: 48000,
            channels: 1,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for _ in 0..96000 {
        wav.write_sample(value).unwrap();
    }
    wav.finalize().unwrap();
}

fn project(root: &Path) -> Session {
    let mut s = Session::new(&AppOptions {
        null_audio: true,
        paths: Some(AppPaths::under(root)),
        ..Default::default()
    })
    .unwrap();
    s.audio.pages.enabled = false;
    let path = root.join("source.wav");
    write(&path, 8192);
    s.apply(ModelAction::ImportFiles {
        paths: vec![path],
        track: None,
        at_ticks: 0,
    })
    .unwrap();
    settle(&mut s);
    let file = root.join("song.rizz");
    s.save_as(&file).unwrap();
    s.finish_save().unwrap();
    s.open(&file).unwrap();
    settle(&mut s);
    let id = s.document().tracks()[0].clips()[0].media();
    assert!(s.audio.cache.native(id).is_some());
    assert!(!s.audio.plan.as_ref().unwrap().has_paged_media());
    s.audio.pages.enabled = true;
    s
}

#[test]
fn paged_reopen_seek_undo_and_retire() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = project(root.path());
    let id = s.document().tracks()[0].clips()[0].media();
    s.open(root.path().join("song.rizz")).unwrap();
    settle(&mut s);
    assert!(s.audio.cache.native(id).is_none());
    assert!(s.paged_source(id).is_some());
    let plan = s.audio.plan.clone().unwrap();
    assert!(plan.has_paged_media());
    s.apply(ModelAction::Transport(TransportCmd::Seek(Ticks(1920))))
        .unwrap();
    s.apply(ModelAction::Transport(TransportCmd::Play)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        s.tick().unwrap();
        if s.audio.status().position_samples > 48000 && s.audio.master.peak_l > 0.1 {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(3));
    }
    s.apply(ModelAction::Edit(EditCommand::SetLoop {
        range: Some((Ticks::ZERO, Ticks(960))),
        enabled: true,
    }))
    .unwrap();
    settle(&mut s);
    s.apply(ModelAction::Undo).unwrap();
    settle(&mut s);
    assert!(s.audio.plan.as_ref().unwrap().has_paged_media());
    assert!(!Arc::ptr_eq(&plan, s.audio.plan.as_ref().unwrap()));
    assert!(s.audio.pages.workers() >= 2);
    drop(plan);
    while s.audio.pages.workers() > 1 {
        s.tick().unwrap();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(3));
    }
}

#[test]
fn paged_fallback_snapshot_survives_same_shape_replacement_after_hash() {
    use rizz_media::import::VerifiedSnapshot;
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let s = project(root.path());
    let media = s.document().media().values().next().unwrap();
    let path = root.path().join("source.wav");
    let len = path.metadata().unwrap().len();
    assert!(VerifiedSnapshot::capture(&path, media, len - 1).is_err());
    let snapshot = VerifiedSnapshot::capture(&path, media, len).unwrap();
    // Replace the bytes in place between verification and the first packet.
    // An open descriptor alone would still observe the new samples.
    write(&path, -8192);
    assert!(VerifiedSnapshot::capture(&path, media, len).is_err());
    let output = snapshot
        .import(rizz_media::ImportOptions {
            engine_rate: Some(44_100),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(output.path, path);
    assert_eq!(output.media_id, media.id());
    assert_eq!(&output.content_hash, media.content_hash());
    assert_eq!(output.native.channel(0)[48000], 0.25);
    let rendered = output.resampled.unwrap();
    assert_eq!(rendered.sample_rate(), 44_100);
    assert!(rendered.channel(0)[44100] > 0.24);
}

#[test]
fn paged_first_wrong_rate_fallback_checks_digest_before_decode() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = project(root.path());
    let id = s.document().tracks()[0].clips()[0].media();
    let path = root.path().join("source.wav");
    let mut wav = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            sample_rate: 44_100,
            channels: 1,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for _ in 0..144_000 {
        wav.write_sample(2048_i16).unwrap();
    }
    wav.finalize().unwrap();
    let digest = rizz_media::hash_file(&path).unwrap();
    // The resident importer writes peaks before returning its digest to
    // the caller. A post-decode rejection alone would leave this artifact.
    let peaks = rizz_media::peaks::peaks_path(&s.paths.local.join("cache/peaks"), &digest);
    s.open(root.path().join("song.rizz")).unwrap();
    for attempt in 0..2 {
        if attempt == 1 {
            let media = s.document().media()[&id].clone();
            s.media.locate(path.clone(), media, &s.audio);
        }
        settle(&mut s);
        assert_eq!(s.media.missing.pop(), Some(id));
        assert!(s.audio.cache.native(id).is_none());
        assert!(!s.media.loaded_paths.contains_key(&id));
        assert!(!peaks.exists());
    }

    // A matching digest does not make an understated native length valid.
    let bad = rizz_core::MediaRef::new(
        id,
        path.to_string_lossy(),
        rizz_media::to_hex(&digest),
        1,
        44_100,
        96_000,
    )
    .unwrap();
    let doc = (*crate::project::untitled())
        .clone()
        .with_media(Arc::new(bad));
    s.reset(Arc::new(doc), Extensions::default(), None, false, false)
        .unwrap();
    settle(&mut s);
    assert_eq!(s.media.missing.pop(), Some(id));
    assert!(s.audio.cache.native(id).is_none());
    assert!(!s.audio.cache.contains(id, 48_000));
}

#[test]
fn paged_reject_changed_then_locate_original() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = project(root.path());
    let id = s.document().tracks()[0].clips()[0].media();
    let original = root.path().join("moved.wav");
    let path = root.path().join("source.wav");
    std::fs::rename(&path, &original).unwrap();
    write(&path, 1024);
    s.open(root.path().join("song.rizz")).unwrap();
    settle(&mut s);
    assert_eq!(s.media.missing.pop(), Some(id));
    assert!(s.paged_source(id).is_none());
    let generation = s.paged_generation();
    let media = s.document().media()[&id].clone();
    s.media.locate(original.clone(), media, &s.audio);
    settle(&mut s);
    assert_ne!(generation, s.paged_generation());
    assert_eq!(s.media.located[&id], original);
    assert!(s.paged_source(id).is_some());
    assert!(s.audio.plan.as_ref().unwrap().has_paged_media());
}

#[test]
fn paged_starvation_reports_and_recovers_on_same_plan() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    // A rename of the WAV itself changes Unix ctime and requires a fresh
    // scan. Hide the directory to exercise transient I/O loss instead.
    let path = root.path().join("volume");
    std::fs::create_dir(&path).unwrap();
    let mut s = project(&path);
    s.open(path.join("song.rizz")).unwrap();
    settle(&mut s);
    let offline = root.path().join("offline");
    let plan = s.audio.plan.clone().unwrap();
    std::fs::rename(&path, &offline).unwrap();
    s.audio.transport(TransportCmd::Seek(Ticks(1200)));
    s.audio.transport(TransportCmd::Play);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        s.tick().unwrap();
        if plan.stream_stats().failed
            && plan.stream_stats().missing_frames > 0
            && s.notices
                .iter()
                .any(|n| n.contains("missing source frames"))
            && s.notices.iter().any(|n| n.contains("WAV read failed"))
        {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(3));
    }
    let before = plan.stream_stats();
    std::fs::rename(offline, path).unwrap();
    s.audio.transport(TransportCmd::Seek(Ticks(2400)));
    loop {
        s.tick().unwrap();
        if plan.stream_stats().recoveries > before.recoveries && s.audio.master.peak_l > 0.1 {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(3));
    }
    assert!(Arc::ptr_eq(&plan, s.audio.plan.as_ref().unwrap()));
}

#[test]
fn paged_full_budget_refuses_then_play_retries() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = project(root.path());
    s.open(root.path().join("song.rizz")).unwrap();
    settle(&mut s);
    let mut pins = Vec::new();
    for _ in 0..6 {
        pins.push(s.audio.plan.clone().unwrap());
        s.audio.rebuild = true;
        settle(&mut s);
    }
    let submitted = s.plan_submissions();
    s.audio.rebuild = true;
    s.audio.transport(TransportCmd::Play);
    assert!(s.tick().unwrap_err().contains("seven WAV readers"));
    assert_eq!(s.audio.pages.workers(), 7);
    assert_eq!(s.plan_submissions(), submitted);
    drop(pins);
    let deadline = Instant::now() + Duration::from_secs(5);
    while s.audio.pages.workers() > 1 {
        s.tick().unwrap();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(3));
    }
    s.audio.transport(TransportCmd::Play);
    settle(&mut s);
    assert_eq!(s.plan_submissions(), submitted + 1);
}

#[test]
fn paged_collect_rebinds_without_discarding_history() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = project(root.path());
    s.open(root.path().join("song.rizz")).unwrap();
    settle(&mut s);
    let id = s.document().tracks()[0].clips()[0].media();
    let generation = s.paged_generation();
    s.apply(ModelAction::Edit(EditCommand::SetLoop {
        range: Some((Ticks::ZERO, Ticks(960))),
        enabled: true,
    }))
    .unwrap();
    settle(&mut s);
    let atlas = s.peaks();
    s.save(SaveKind::Collect, root.path().join("copy.rizz"))
        .unwrap();
    settle(&mut s);
    assert_ne!(s.paged_generation(), generation);
    assert!(Arc::ptr_eq(&s.peaks(), &atlas));
    assert_ne!(
        s.paged_source(id).unwrap().path(),
        root.path().join("source.wav")
    );
    std::fs::remove_file(root.path().join("source.wav")).unwrap();
    s.apply(ModelAction::Undo).unwrap();
    settle(&mut s);
    assert!(s.audio.plan.as_ref().unwrap().has_paged_media());
}

#[test]
fn paged_short_fallback_coexists_with_long_wav() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = project(root.path());
    let path = root.path().join("short.wav");
    let mut wav = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            sample_rate: 48000,
            channels: 1,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for _ in 0..8192 {
        wav.write_sample(4096_i16).unwrap();
    }
    wav.finalize().unwrap();
    s.apply(ModelAction::ImportFiles {
        paths: vec![path],
        track: None,
        at_ticks: 0,
    })
    .unwrap();
    settle(&mut s);
    let file = root.path().join("mixed.rizz");
    s.save_as(&file).unwrap();
    s.finish_save().unwrap();
    s.open(&file).unwrap();
    settle(&mut s);
    let short = s.document().tracks()[1].clips()[0].media();
    assert!(s.paged_source(short).is_none());
    assert_eq!(s.audio.cache.native(short).unwrap().frames(), 8192);
    assert!(
        s.notices
            .iter()
            .any(|n| n.contains("resident audio (Short)"))
    );
    assert!(s.audio.plan.as_ref().unwrap().has_paged_media());
}

fn device_session(path: &Path) -> (Session, rizz_audio_io::fake::FakeBackend) {
    use rizz_audio_io::{
        AudioSettings,
        fake::{FakeBackend, FakeDevice},
    };
    let mut s = project(path);
    let fake = FakeBackend::new();
    fake.add_device(FakeDevice::new("test", "Test"));
    fake.set_default(Some("test"));
    s.audio =
        Audio::with_backend(Box::new(fake.clone()), false, &AudioSettings::default()).unwrap();
    s.audio.pages.enabled = true;
    s.open(path.join("song.rizz")).unwrap();
    settle(&mut s);
    (s, fake)
}

#[test]
fn paged_fallback_coalesces_slow_resample_and_rechecks_latest_rate() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let (mut s, fake) = device_session(root.path());
    let paged = s.document().tracks()[0].clips()[0].media();
    // Fresh drops stay resident, so both kinds of rate work are necessary.
    let path = root.path().join("resident.wav");
    write(&path, 4096);
    s.apply(ModelAction::ImportFiles {
        paths: vec![path],
        track: None,
        at_ticks: 0,
    })
    .unwrap();
    settle(&mut s);
    let resident = s.document().tracks()[1].clips()[0].media();
    s.audio.transport(TransportCmd::Seek(Ticks(960)));
    s.audio.transport(TransportCmd::Play);
    settle(&mut s);
    fake.render(250).unwrap();
    assert!(s.audio.status().playing);
    assert_eq!(s.audio.status().position_samples, 24_250);

    // Hold the resident job before slot publication. A second scheduling
    // pass would observe the empty slot and enqueue a duplicate instead of
    // hanging as it would if the worker were already inside get_or_resample.
    let (release, gate) = std::sync::mpsc::sync_channel(1);
    s.media.resample_gate = Some(gate);
    let switch = |s: &mut Session, rate| {
        s.audio
            .io
            .open(rizz_audio_io::AudioSettings {
                sample_rate: Some(rate),
                ..Default::default()
            })
            .unwrap();
        s.tick().unwrap();
    };
    switch(&mut s, 44_100);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !s
        .notices
        .iter()
        .any(|n| n.contains("resident audio (Resample)"))
    {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
        s.tick().unwrap();
    }
    assert_eq!(s.media.pending(), 1);
    assert!(s.audio.cache.contains(paged, 44_100));
    assert!(!s.audio.cache.contains(resident, 44_100));
    s.audio.transport(TransportCmd::Stop);
    s.tick().unwrap();
    for rate in [48_000, 44_100, 48_000] {
        switch(&mut s, rate);
        assert_eq!(s.media.pending(), 1);
        assert!(s.audio.plan.is_none());
    }
    release.send(()).unwrap();
    settle(&mut s);
    fake.render(256).unwrap();
    assert!(!s.audio.status().playing);
    // Stop returns to the start (tick 960), not the interrupted cursor
    // (tick 970), even when another driver replaces the silent one.
    assert_eq!(s.audio.status().position_samples, 24_000);
    assert!(s.audio.cache.contains(paged, 48_000));
    assert!(s.audio.cache.contains(resident, 48_000));
}

#[test]
fn paged_device_rate_switch_verifies_resident_and_keeps_ticks() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let (mut s, fake) = device_session(root.path());
    let atlas = s.peaks();
    let id = s.document().tracks()[0].clips()[0].media();
    assert!(s.paged_source(id).is_some());
    s.audio.transport(TransportCmd::Seek(Ticks(960)));
    settle(&mut s);
    fake.render(256).unwrap();
    assert_eq!(s.audio.status().position_samples, 24_000);
    s.audio
        .io
        .open(rizz_audio_io::AudioSettings {
            sample_rate: Some(44_100),
            ..Default::default()
        })
        .unwrap();
    settle(&mut s);
    fake.render(256).unwrap();
    assert_eq!(s.audio.status().position_samples, 22_050);
    assert!(s.audio.cache.contains(id, 44_100));
    assert!(s.paged_source(id).is_none());
    assert!(Arc::ptr_eq(&s.peaks(), &atlas));
    s.audio.transport(TransportCmd::Play);
    settle(&mut s);
    assert!(fake.render(512).unwrap().iter().any(|v| *v > 0.1));
}

#[test]
fn paged_rate_fallback_defers_resume_until_verified_and_rejects_replacement() {
    for changed in [false, true] {
        let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let (mut s, fake) = device_session(root.path());
        let id = s.document().tracks()[0].clips()[0].media();
        s.audio.transport(TransportCmd::Seek(Ticks(960)));
        s.audio.transport(TransportCmd::Play);
        settle(&mut s);
        fake.render(250).unwrap();
        assert_eq!(s.audio.status().position_samples, 24_250);
        if changed {
            write(&root.path().join("source.wav"), 4096);
        }
        s.audio
            .io
            .open(rizz_audio_io::AudioSettings {
                sample_rate: Some(44_100),
                ..Default::default()
            })
            .unwrap();
        s.tick().unwrap();
        assert!(s.audio.plan.is_none());
        assert!(!s.audio.status().playing);
        settle(&mut s);
        let output = fake.render(256).unwrap();
        if changed {
            assert!(s.media.missing.contains(&id));
            assert!(!s.audio.status().playing);
            assert!(!s.audio.cache.contains(id, 44_100));
            assert!(output.iter().all(|sample| *sample == 0.));
        } else {
            assert!(s.audio.status().playing);
            // 24,250 samples = 970 ticks. At 44.1 kHz that rounds to 22,280.
            assert_eq!(s.audio.status().position_samples, 22_280 + 256);
            assert!(output.iter().any(|v| *v > 0.1));
        }
    }
}

#[test]
fn paged_retry_all_nine_absolute_paths() {
    use rizz_core::{MediaId, MediaRef};
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = project(root.path());
    let good = root.path().join("source.wav");
    write(&root.path().join("bad.wav"), 1024);
    let hash = s
        .document()
        .media()
        .values()
        .next()
        .unwrap()
        .content_hash()
        .clone();
    let mut doc = (*crate::project::untitled()).clone();
    for _ in 0..9 {
        let media = MediaRef::new(
            MediaId::new(),
            good.to_string_lossy(),
            hash.clone(),
            1,
            48000,
            96000,
        )
        .unwrap()
        .with_path_relative(Some("bad.wav".into()));
        doc = doc.with_media(Arc::new(media));
    }
    s.reset(
        Arc::new(doc),
        Extensions::default(),
        Some(root.path().join("song.rizz")),
        false,
        false,
    )
    .unwrap();
    settle(&mut s);
    assert!(s.media.missing.is_empty());
    assert_eq!(s.media.loaded_paths.len(), 9);
    assert!(
        s.document()
            .media()
            .keys()
            .all(|&id| s.paged_source(id).unwrap().path() == good)
    );
}
