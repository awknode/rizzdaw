use super::*;
use egui_kittest::{Harness, kittest::Queryable};
use rizzdaw_cli::Staging;

fn profile(path: &Path) -> AppOptions {
    AppOptions {
        paths: Some(rizzdaw::AppPaths::under(path)),
        ..Default::default()
    }
}

#[test]
fn start_dialog_bypass_does_not_complete_tour() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let base = profile(dir.path());
    for opts in [
        AppOptions {
            project: Some("song.rizz".into()),
            ..base.clone()
        },
        AppOptions {
            null_audio: true,
            ..base.clone()
        },
        AppOptions {
            no_start_dialog: true,
            ..base.clone()
        },
        AppOptions {
            dev_gallery: true,
            ..base.clone()
        },
        AppOptions {
            recovery: RecoveryPolicy::Defer,
            ..base.clone()
        },
        AppOptions {
            recovery: RecoveryPolicy::Restore,
            ..base.clone()
        },
        AppOptions {
            recovery: RecoveryPolicy::Discard,
            ..base.clone()
        },
    ] {
        assert_eq!(Welcome::new(&opts, false).page, Page::Closed);
    }
    assert_eq!(Welcome::new(&base, true).page, Page::Closed);
    assert_eq!(Welcome::new(&base, false).page, Page::Choose);
}

fn desktop(path: &Path) -> Harness<'static, (Welcome, Option<RizzApp>)> {
    let path = path.to_owned();
    let mut w = Welcome::new(&profile(&path), false);
    w.cli = path.join("missing-cli");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 800.))
        .build_ui_state(
            move |ui, (w, app): &mut (Welcome, Option<RizzApp>)| {
                let app = app.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), &path).unwrap());
                w.show(ui.ctx(), app);
            },
            (w, None),
        );
    h.run_steps(5);
    h
}

#[test]
fn welcome_desktop_keyboard_and_modal_cancel_pending_work() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().to_owned();
    let welcome = Welcome::new(&profile(&path), false);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440., 900.))
        .build_ui_state(
            move |ui, (w, app): &mut (Welcome, Option<RizzApp>)| {
                let app = app.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), &path).unwrap());
                app.shell.arrange.skip_welcome = w.choosing();
                app.ui(ui);
                w.show(ui.ctx(), app);
            },
            (welcome, None),
        );
    h.run_steps(5);
    h.get_by_label("Start from a style").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().0.page, Page::Styles);
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::<AtomicBool>::default();
    h.state_mut().0.worker = Some(Job {
        rx,
        cancel: cancel.clone(),
    });
    h.state_mut().1.as_mut().unwrap().shell.show_shortcuts = true;
    h.run_steps(2);
    assert!(cancel.load(Ordering::Acquire));
    assert!(tx.send(Ok(Ready::Song("late.rizz".into()))).is_err());
    assert!(
        h.state()
            .1
            .as_ref()
            .unwrap()
            .session
            .project_path()
            .is_none()
    );
}

#[test]
fn switching_starters_expires_the_cache_and_retires_a_late_song() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = desktop(dir.path());
    h.get_by_label("Start from a style").click();
    h.run_steps(4);
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::<AtomicBool>::default();
    let w = &mut h.state_mut().0;
    std::fs::write(&w.cli, b"fixture").unwrap();
    w.cache = Some((stamp(&w.cli).unwrap(), vec![[0.; 2]; 100]));
    w.worker = Some(Job {
        rx,
        cancel: cancel.clone(),
    });
    h.run_steps(3);
    assert!(h.state().0.cache.is_some());
    h.get_by_label("Dubstep").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert!(cancel.load(Ordering::Acquire));
    assert!(tx.send(Ok(Ready::Song("late.rizz".into()))).is_err());
    let w = &h.state().0;
    assert_eq!(w.style, Starter::PressureLock);
    assert!(w.cache.is_none() && w.worker.is_none());
    h.get_by_label("F minor · 140 BPM · 64 bars");
    h.get_by_label("Preview 10 seconds");
    h.get_by_label("Create song");
    h.get_by_label("Glass Orchard").click();
    h.run_steps(4);
    assert_eq!(h.state().0.style, Starter::Orchard);
    assert!(
        h.state()
            .1
            .as_ref()
            .unwrap()
            .session
            .project_path()
            .is_none()
    );
}

#[test]
fn cancel_preparation_beats_a_song_ready_on_pointer_release() {
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = desktop(root.path());
    let epoch = h.state().1.as_ref().unwrap().session.studio_epoch();
    let demo = h
        .state()
        .0
        .demos
        .iter()
        .find(|(name, _)| *name == "Afterglow")
        .unwrap()
        .1
        .clone();
    let (tx, rx) = mpsc::channel();
    let w = &mut h.state_mut().0;
    w.page = Page::Styles;
    w.worker = Some(Job {
        rx,
        cancel: Arc::default(),
    });
    h.run_steps(5);
    let pos = h.get_by_label("Cancel preparation").rect().center();
    h.hover_at(pos);
    h.drag_at(pos);
    h.run_steps(2);
    tx.send(Ok(Ready::Song(demo))).unwrap();
    h.drop_at(pos);
    h.run_steps(4);
    let (w, app) = h.state();
    let session = &app.as_ref().unwrap().session;
    assert_eq!(session.studio_epoch(), epoch);
    assert!(session.project_path().is_none());
    assert_eq!(w.page, Page::Styles);
    assert!(w.worker.is_none() && w.message.is_empty());
}

#[test]
fn welcome_replaced_blank_project_discards_queued_result() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = desktop(dir.path());
    let (tx, rx) = mpsc::channel();
    tx.send(Ok(Ready::Song("stale.rizz".into()))).unwrap();
    let w = &mut h.state_mut().0;
    w.page = Page::Styles;
    w.epoch = Some(0);
    w.worker = Some(Job {
        rx,
        cancel: Arc::default(),
    });
    h.run_steps(2);
    assert_eq!(h.state().0.page, Page::Closed);
    assert!(h.state().0.message.is_empty());
    assert!(!h.state().0.preference.exists());
}

#[test]
fn missing_cli_and_tour_navigation_persist_only_when_finished() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = desktop(dir.path());
    h.get_by_label("Start from a style").click();
    h.run_steps(4);
    assert!(h.query_by_label("Create song").is_none());
    assert!(h.query_by_label("Preview 10 seconds").is_none());
    for label in ["Back", "Take the guided tour", "Next", "Previous"] {
        h.get_by_label(label).click();
        h.run_steps(5);
    }
    assert_eq!(h.state().0.page, Page::Tour(0));
    assert!(!h.state().0.preference.exists());
    h.get_by_label("Skip tour").click();
    h.run_steps(4);
    assert_eq!(Welcome::new(&profile(dir.path()), false).page, Page::Closed);
    welcome::replay(&h.ctx);
    h.run_steps(3);
    assert_eq!(h.state().0.page, Page::Tour(0));
}

#[test]
fn demo_picker_opens_real_project_and_cancellation_discards_late_song() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = desktop(dir.path());
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::<AtomicBool>::default();
    let w = &mut h.state_mut().0;
    w.worker = Some(Job {
        rx,
        cancel: cancel.clone(),
    });
    w.cancel();
    assert!(cancel.load(Ordering::Acquire));
    assert!(tx.send(Ok(Ready::Song("late.rizz".into()))).is_err());
    h.get_by_label("Open a demo").click();
    h.run_steps(4);
    h.get_by_label("Afterglow").click();
    h.run_steps(4);
    assert_eq!(h.state().0.page, Page::Tour(0), "{}", h.state().0.message);
    assert!(
        h.state()
            .1
            .as_ref()
            .unwrap()
            .session
            .project_path()
            .is_some()
    );
}

#[test]
fn demo_picker_opens_the_factory_mix_instead_of_its_starter() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = desktop(dir.path());
    h.get_by_label("Open a demo").click();
    h.run_steps(4);
    h.get_by_label("Signal Hill").click();
    h.run_steps(4);
    let (welcome, app) = h.state();
    assert_eq!(welcome.page, Page::Tour(0), "{}", welcome.message);
    assert!(
        app.as_ref()
            .unwrap()
            .session
            .project_path()
            .unwrap()
            .ends_with("Signal Hill - Full Mix.rizz.json")
    );
}

#[test]
#[ignore = "release companion: renders the full Pressure Lock project and a ten-second drop preview"]
fn pressure_lock_browser_plays_the_drop_and_removes_staging() {
    let cli = PathBuf::from(std::env::var_os("RIZZ_TEST_CLI").expect("set the release companion"));
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let root = dir.path().join("Style songs");
    let cancel = AtomicBool::new(false);
    let Ready::Preview(_, frames) =
        generate_style(&cli, &root, Starter::PressureLock, true, &cancel).unwrap()
    else {
        panic!("expected stereo preview")
    };
    assert_eq!(frames.len(), 480_000);
    assert_eq!(frames.last(), Some(&[0., 0.]));
    // Distinguish the full drop from the quiet intro or a silent source.
    let power: f64 = frames
        .iter()
        .flatten()
        .map(|&v| f64::from(v).powi(2))
        .sum::<f64>()
        / 960_000.;
    assert!(power > 0.01, "drop below -20 dBFS RMS: {power}");
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 0);
}

#[test]
fn real_companion_preview_creation_and_existing_target() {
    let Some(cli) = std::env::var_os("RIZZ_TEST_CLI").map(PathBuf::from) else {
        return;
    };
    assert!(cli.is_absolute() && cli.is_file(), "{}", cli.display());
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let root = dir.path().join("Style songs");
    let cancel = AtomicBool::new(false);
    let Ready::Preview(version, frames) =
        generate_style(&cli, &root, Starter::Orchard, true, &cancel).unwrap()
    else {
        panic!("expected stereo preview")
    };
    assert_eq!(frames.len(), 480_000);
    assert!(frames.iter().flatten().any(|v| v.abs() > 0.001));
    assert_eq!(frames.last(), Some(&[0., 0.]));
    let mut w = Welcome::new(&profile(dir.path()), false);
    w.cli = cli.clone();
    w.cache = Some((version, frames));
    w.invalidate();
    assert!(w.cache.is_some());
    w.cli = dir.path().join("other companion");
    std::fs::write(&w.cli, b"replacement").unwrap();
    w.invalidate();
    assert!(w.cache.is_none());
    let Ready::Song(path) = generate_style(&cli, &root, Starter::Orchard, false, &cancel).unwrap()
    else {
        panic!("expected project")
    };
    let before = std::fs::read(&path).unwrap();
    let mut app = RizzApp::null_audio(&egui::Context::default(), dir.path()).unwrap();
    app.session.open(&path).unwrap();
    assert!(!app.session.document().tracks().is_empty());
    assert_eq!(app.session.document().tempo().get(), 114.);
    assert_eq!(
        generate_at(
            &cli,
            path.parent().unwrap(),
            false,
            &cancel,
            version,
            Starter::Orchard
        )
        .unwrap_err(),
        "Style output already exists"
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn stereo_preview_is_bounded_fades_and_expires_with_companion() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut w = Welcome::new(&profile(dir.path()), false);
    w.cli = dir.path().join("companion");
    std::fs::write(&w.cli, b"one").unwrap();
    let version = stamp(&w.cli).unwrap();
    let path = dir.path().join("test.wav");
    let write = |n, level: f32| {
        let mut wav = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 2,
                sample_rate: 48000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for _ in 0..n {
            wav.write_sample(level).unwrap();
            wav.write_sample(-0.25f32).unwrap();
        }
        wav.finalize().unwrap();
    };
    write(480001, 1.5);
    let Ready::Preview(_, frames) = read_preview(&path, version, 0).unwrap() else {
        panic!()
    };
    assert_eq!(frames.len(), 480000);
    assert_eq!(frames[0], [1., -0.25]);
    assert_eq!(frames[479999], [0., 0.]);
    w.cache = Some((version, frames));
    w.invalidate();
    assert!(w.cache.is_some());
    std::fs::write(&w.cli, b"replacement").unwrap();
    w.invalidate();
    assert!(w.cache.is_none());
    write(48, 0.5);
    assert!(read_preview(&path, version, 0).is_err());
    write(480000, f32::NAN);
    assert!(read_preview(&path, version, 0).is_err());
    assert_eq!(
        generate_at(
            &w.cli,
            dir.path(),
            false,
            &AtomicBool::new(false),
            version,
            Starter::Orchard
        )
        .unwrap_err(),
        "Style output already exists"
    );
    assert_eq!(std::fs::read(w.cli).unwrap(), b"replacement");
}
