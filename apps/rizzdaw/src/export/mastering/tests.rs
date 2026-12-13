use super::*;

fn tone(amplitude: f32, seconds: usize) -> Take {
    let samples = (0..48000 * seconds)
        .map(|i| {
            let v = amplitude * (std::f32::consts::TAU * (i % 48) as f32 / 48.).sin();
            [v, -v]
        })
        .collect();
    Take::measure(samples, 48000, &AtomicBool::default()).unwrap()
}

#[test]
fn lufs_windows_at_cursor_and_monitor_matching() {
    let a = tone(0.1, 3);
    assert!(a.at(0.399).momentary.is_none());
    assert!(a.at(2.999).short.is_none());
    for level in [
        a.at(0.4).momentary,
        a.at(3.).short,
        a.levels.integrated_lufs,
    ] {
        assert!((level.unwrap() + 20.).abs() < 0.1);
    }
    let b = tone(0.2, 1);
    let [x, y] = monitor(&a, Some(&b), 0., true);
    assert_eq!(x, 0.);
    assert!((y + 6.0206).abs() < 0.01);
    assert_eq!(monitor(&a, Some(&b), 0., false), [0., 0.]);
}

#[test]
fn peak_detects_intersample_overs_and_caps_loudness_gain() {
    let mut samples = vec![[0.; 2]; 48000];
    for (i, s) in samples.iter_mut().enumerate() {
        *s = [if i % 4 < 2 { 0.8 } else { -0.8 }; 2];
    }
    let a = Take::measure(samples, 48000, &AtomicBool::default()).unwrap();
    assert!(a.levels.sample_peak_dbfs.unwrap() < -1.9);
    assert!(a.peak.unwrap() > 1.0);
    let mut target = Target {
        mode: Mode::Peak,
        ..Default::default()
    };
    assert!(target.gain(&a).unwrap() < -2.);
    target.mode = Mode::Loudness;
    let mut quiet = tone(0.1, 1);
    assert!((target.gain(&quiet).unwrap() - 6.).abs() < 0.1);
    quiet.peak = Some(-3.);
    assert_eq!(target.gain(&quiet).unwrap(), 2.);
    let silence = Take::measure(vec![[0.; 2]; 100], 48000, &AtomicBool::default()).unwrap();
    assert!(target.gain(&silence).is_err());
    assert_eq!(Target::default().gain(&silence), Ok(0.));
}

#[test]
fn delivery_scales_once_dithers_preserves_source_and_refuses_replacement() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let a = tone(0.1, 1);
    let stop = AtomicBool::default();
    for pcm in [true, false] {
        let path = dir.path().join(format!("mix-{pcm}.wav"));
        let report = audio::publish(&path, &a, 6., pcm, &stop).unwrap();
        assert!((report.integrated_lufs.unwrap() + 14.).abs() < 0.1);
        assert_eq!(
            hound::WavReader::open(&path)
                .unwrap()
                .spec()
                .bits_per_sample,
            if pcm { 24 } else { 32 }
        );
        assert!(audio::publish(&path, &a, 0., pcm, &stop).is_err());
        let b = Take::read(&path, &stop).unwrap();
        assert!((b.samples[12][0] - 0.199526).abs() < 1e-6);
        assert_eq!(a.samples[12][0], 0.1);
        let frames = excerpt(&b, 0.5, 0.25, -6., 44100, &stop).unwrap();
        assert_eq!(frames.len(), 11025);
        assert!((frames[441 + 11][0] - 0.1).abs() < 0.001);
    }
    stop.store(true, Ordering::Relaxed);
    let cancelled = dir.path().join("cancelled.wav");
    assert!(audio::publish(&cancelled, &a, 0., true, &stop).is_err());
    assert!(!cancelled.exists());
}

#[test]
fn export_to_mastering_at_720p() {
    use crate::{AppOptions, AppPaths, export::ExportDialog};
    use egui_kittest::{Harness, kittest::Queryable};
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let session = Session::new(&AppOptions {
        null_audio: true,
        paths: Some(AppPaths::under(dir.path())),
        ..Default::default()
    })
    .unwrap();
    let mut dialog = ExportDialog::default();
    dialog.open(&session);
    dialog.path = "Mix.wav".into();
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            move |ui, dialog: &mut ExportDialog| dialog.show(ui.ctx(), &session),
            dialog,
        );
    h.run_steps(4);
    h.get_by_label("Mastering…").click();
    h.run_steps(4);
    h.get_by_label("Render preview");
    let workspace = h.state_mut().mastering.as_mut().unwrap();
    workspace.master = Some(Arc::new(tone(0.1, 3)));
    workspace.reference = Some(Arc::new(tone(0.2, 3)));
    workspace.cursor = 3.;
    h.run_steps(4);
    h.get_by_label("B · Reference").click();
    h.run_steps(3);
    h.get_by_label("B · SOURCE");
    h.get_by_label("Loudness").click();
    h.run_steps(3);
    assert!(h.state().mastering.as_ref().unwrap().target.mode == Mode::Loudness);
    for label in [
        "Integrated",
        "Short-term",
        "Momentary",
        "L/R correlation",
        "Export master",
    ] {
        let rect = h.get_by_label(label).rect();
        assert!(
            rect.bottom() < 720. && rect.right() < 1280. && rect.top() >= 0.,
            "{label}: {rect:?}"
        );
    }
    h.get_by_label("Back to export").click();
    h.run_steps(3);
    h.get_by_label("Start export");
    assert!(h.state().mastering.is_none());
}
