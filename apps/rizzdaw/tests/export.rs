//! T-35: real null-audio session, CLI subprocess and synthetic media.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_kittest::{Harness, kittest::Queryable};
use rizz_core::edit::EditCommand;
use rizz_core::{DeviceKind, ProjectId, Ticks};
use rizz_ui::model::{ModelAction, Selection, TransportCmd, UiModel};
use rizzdaw::{AppOptions, AppPaths, RizzApp, Session, WavExport, WavOptions};

struct Case(PathBuf);

impl Case {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("rizz export {}", ProjectId::new()));
        fs::create_dir(&dir).unwrap();
        let mut wav = hound::WavWriter::create(
            dir.join("source.wav"),
            hound::WavSpec {
                channels: 1,
                sample_rate: 48_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for _ in 0..48_000 {
            wav.write_sample(8192i16).unwrap();
        }
        wav.finalize().unwrap();
        Self(dir)
    }

    fn options(&self) -> AppOptions {
        AppOptions {
            null_audio: true,
            paths: Some(AppPaths::under(&self.0)),
            scanner: Some(bin().join(format!("rizzdaw-cli{}", std::env::consts::EXE_SUFFIX))),
            ..Default::default()
        }
    }

    fn import(&self, session: &mut Session, at_ticks: i64) {
        session
            .apply(ModelAction::ImportFiles {
                paths: vec![self.0.join("source.wav")],
                track: None,
                at_ticks,
            })
            .unwrap();
        settle(session);
    }

    fn clean(&self) {
        for file in fs::read_dir(&self.0).unwrap() {
            assert!(
                !file
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".rizz-export-")
            );
        }
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn bin() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_rizzdaw")).parent().unwrap()
}

fn until(mut done: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(15);
    while !done() {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(4));
    }
}

fn settle(session: &mut Session) {
    until(|| {
        session.tick().unwrap();
        !session.busy() && !session.host().scan_running()
    });
}

fn finish(session: &mut Session, job: &mut WavExport) -> Result<(), String> {
    let mut result = None;
    until(|| {
        session.tick().unwrap();
        result = job.poll();
        result.is_some()
    });
    result.unwrap().map(|_| ())
}

#[test]
#[ignore = "build rizzdaw-cli and rizz-test-plugin beside the app first"]
fn unsaved_master_clap_gain_and_move_render_while_live_plan_keeps_playing() {
    use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
    let case = Case::new();
    fs::copy(
        bin().join(format!("{DLL_PREFIX}rizz_test_plugin{DLL_SUFFIX}")),
        case.0.join("gain.clap"),
    )
    .unwrap();
    fs::write(
        case.0.join("settings.json"),
        serde_json::to_vec(&serde_json::json!({"plugin_folders":[case.0]})).unwrap(),
    )
    .unwrap();
    let mut s = Session::new(&case.options()).unwrap();
    case.import(&mut s, 0);
    let project = case.0.join("dry.rizz");
    s.save_as(&project).unwrap();
    settle(&mut s);
    let original = fs::read(&project).unwrap();
    let clip = s.doc().tracks[0].clips[0].id;
    s.apply(ModelAction::Edit(EditCommand::MoveClip {
        clip,
        dx: Ticks(960),
        to_track: None,
    }))
    .unwrap();
    s.apply(ModelAction::Select(Selection::default())).unwrap();
    s.apply(ModelAction::InsertDevice("RizzDAW Test Plugin".into()))
        .unwrap();
    settle(&mut s);
    let DeviceKind::Clap {
        instance,
        state: None,
        ..
    } = *s.document().master().devices()[0].kind()
    else {
        panic!("expected a new master insert")
    };
    s.apply(ModelAction::Transport(TransportCmd::Play)).unwrap();
    s.set_plugin_param(instance, 1, 0.5).unwrap();
    until(|| {
        s.tick().unwrap();
        s.host().generic_params(instance).unwrap()[0].value == Some(0.5) && s.engine().playing
    });
    // No saved blob yet: the first export must capture directly from CLAP.
    assert!(matches!(
        s.document().master().devices()[0].kind(),
        DeviceKind::Clap { state: None, .. }
    ));
    let position = s.engine().position_samples;
    let plans = s.plan_submissions();
    let mut reference = None;
    for (i, block) in [64, 512, 4096, 512].into_iter().enumerate() {
        let path = case.0.join(format!("wet-{i}.wav"));
        let before = s.document().clone();
        let undo = s.undo_len();
        let mut job = s
            .export_wav(
                &path,
                WavOptions {
                    block,
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(Arc::ptr_eq(&before, s.document()));
        assert_eq!(s.undo_len(), undo);
        finish(&mut s, &mut job).unwrap();
        assert_eq!(job.percent(), 100);
        let mut reader = hound::WavReader::open(&path).unwrap();
        assert_eq!(reader.duration(), 72_000);
        for (index, sample) in reader.samples::<f32>().enumerate() {
            let expected = if index / 2 < 24_000 {
                0.
            } else {
                0.25 * 0.5 * std::f32::consts::FRAC_1_SQRT_2
            };
            assert!((sample.unwrap() - expected).abs() <= 1e-6, "sample {index}");
        }
        if block == 512 {
            let bytes = fs::read(path).unwrap();
            assert!(
                reference
                    .replace(bytes.clone())
                    .is_none_or(|first| first == bytes)
            );
        }
        assert_eq!(s.host().checked_out_instances(), [instance]);
        assert_eq!(s.plan_submissions(), plans);
        assert!(s.engine().playing && s.is_dirty());
    }
    assert!(s.engine().position_samples > position);
    assert_eq!(fs::read(&project).unwrap(), original);
    case.clean();
}

#[test]
#[ignore = "build rizzdaw-cli beside the app first"]
fn dialog_exports_resampled_pcm24_and_reports_a_collision() {
    let case = Case::new();
    let options = case.options();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440., 900.))
        .build_ui_state(
            move |ui, app: &mut Option<RizzApp>| {
                app.get_or_insert_with(|| RizzApp::new(ui.ctx(), options.clone()).unwrap())
                    .ui(ui);
            },
            None,
        );
    let app = h.state_mut().as_mut().unwrap();
    case.import(&mut app.session, 0);
    app.session.save_as(case.0.join("Mix.rizz")).unwrap();
    settle(&mut app.session);
    app.open_wav_export();
    h.run_steps(3);
    for label in ["44100 Hz", "4096", "PCM24 · TPDF dither", "Start export"] {
        h.get_by_label(label).click();
        h.run_steps(2);
    }
    let path = case.0.join("Mix.wav");
    // Publishing replaces the progress bar with a taller, recentered summary.
    // kittest queues pointer coordinates, so target the settled button.
    let mut previous = None;
    until(|| {
        h.step();
        let current = h.query_by_label("Start export").map(|node| node.rect());
        let stable = current.is_some() && current == previous;
        previous = current;
        stable
    });
    let reader = hound::WavReader::open(&path).unwrap();
    assert_eq!(reader.duration(), 44_100);
    assert_eq!(reader.spec().sample_rate, 44_100);
    assert_eq!(reader.spec().bits_per_sample, 24);
    assert_eq!(reader.spec().sample_format, hound::SampleFormat::Int);
    let saved = fs::read(&path).unwrap();
    h.get_by_label("Start export").click();
    until(|| {
        h.step();
        h.query_by_label("Export failed: Destination already exists. Choose a new WAV filename.")
            .is_some()
    });
    assert!(fs::read(&path).unwrap() == saved);
    assert!(!h.state().as_ref().unwrap().session.is_dirty());
    case.clean();
}

#[test]
#[ignore = "build rizzdaw-cli beside the app first"]
fn cancel_during_render_and_reap_on_drop() {
    let case = Case::new();
    let mut session = Session::new(&case.options()).unwrap();
    case.import(&mut session, 384_000);
    let output = case.0.join("cancel.wav");
    let mut job = session.export_wav(&output, WavOptions::default()).unwrap();
    until(|| {
        session.tick().unwrap();
        assert!(job.poll().is_none());
        job.percent() > 0
    });
    assert!(!output.exists());
    assert!(job.cancel());
    assert!(finish(&mut session, &mut job).is_err());
    assert!(!output.exists());
    case.clean();
    drop(session.export_wav(&output, WavOptions::default()).unwrap());
    assert!(!output.exists());
    case.clean();
}

#[test]
fn export_rejects_missing_cli_and_missing_plugin_without_publishing() {
    use rizz_core::edit::DeviceTarget;
    use rizz_core::{DeviceId, PluginInstanceId};
    let case = Case::new();
    let mut options = case.options();
    options.scanner = Some(case.0.join("absent-cli"));
    let mut session = Session::new(&options).unwrap();
    case.import(&mut session, 0);
    let output = case.0.join("failure.wav");
    let mut job = session.export_wav(&output, WavOptions::default()).unwrap();
    assert!(
        finish(&mut session, &mut job)
            .unwrap_err()
            .contains("Cannot start")
    );
    session
        .apply(ModelAction::Edit(EditCommand::AddDevice {
            target: DeviceTarget::Master,
            index: 0,
            id: DeviceId::new(),
            kind: DeviceKind::Clap {
                plugin_id: "absent".into(),
                plugin_name: "Absent".into(),
                instance: PluginInstanceId::new(),
                state: None,
            },
        }))
        .unwrap();
    settle(&mut session);
    assert!(
        matches!(session.export_wav(&output, WavOptions::default()), Err(e) if e.contains("CLAP plugin absent"))
    );
    assert!(!output.exists());
    case.clean();
}
