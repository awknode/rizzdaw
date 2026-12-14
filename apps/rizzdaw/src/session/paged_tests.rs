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
    s.save(SaveKind::Collect, root.path().join("copy.rizz"))
        .unwrap();
    settle(&mut s);
    assert_ne!(s.paged_generation(), generation);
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
