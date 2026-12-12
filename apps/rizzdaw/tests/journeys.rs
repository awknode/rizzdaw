//! T-22: real app, real audio thread, isolated profile, synthetic audio only.
use egui_kittest::Harness;
use rizz_core::document::Blob;
use rizz_core::edit::{DeviceTarget, EditCommand as E, TrimEdge};
use rizz_core::{DeviceId, DeviceKind, PluginInstanceId, ProjectId, Ticks};
use rizz_ui::model::{ModelAction as A, UiModel};
use rizzdaw::{AppOptions, AppPaths, RizzApp, SaveKind, Session};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Profile(PathBuf);
impl Profile {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("rizz-test-{}", ProjectId::new()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn options(&self) -> AppOptions {
        AppOptions {
            null_audio: true,
            paths: Some(AppPaths::under(&self.0)),
            ..Default::default()
        }
    }
    fn session(&self) -> Session {
        Session::new(&self.options()).unwrap()
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn wait(s: &mut Session) {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        s.tick().unwrap();
        if !s.busy() {
            break;
        }
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(4));
    }
}
fn wav(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    let mut w = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for _ in 0..48000 {
        w.write_sample(8192i16).unwrap();
    }
    w.finalize().unwrap();
    path
}

#[test]
fn arrange_play_save_reopen() {
    let p = Profile::new();
    let profile = p.0.clone();
    let paths = vec![wav(&p.0, "one.wav"), wav(&p.0, "two.wav")];
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440., 900.))
        .build_ui_state(
            move |ui, s: &mut Option<RizzApp>| {
                s.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), &profile).unwrap())
                    .ui(ui);
            },
            None,
        );
    let s = &mut h.state_mut().as_mut().unwrap().session;
    let path = paths[0].with_extension("rizz");
    s.apply(A::ImportFiles {
        paths,
        track: None,
        at_ticks: 0,
    })
    .unwrap();
    wait(s);
    assert_eq!(s.doc().tracks.len(), 2);
    assert_eq!(s.undo_len(), 1);
    let clip = s.doc().tracks[0].clips[0].id;
    s.apply(A::Edit(E::MoveClip {
        clip,
        dx: Ticks(960),
        to_track: None,
    }))
    .unwrap();
    s.apply(A::Edit(E::TrimClip {
        clip,
        edge: TrimEdge::End,
        delta: Ticks(-240),
    }))
    .unwrap();
    s.apply(A::InsertDevice("Filter".into())).unwrap();
    assert_eq!(s.doc().tracks[0].clips[0].length, 1680);
    h.key_press(egui::Key::Space);
    h.run_steps(3);
    std::thread::sleep(Duration::from_millis(80));
    h.run_steps(1);
    let s = &mut h.state_mut().as_mut().unwrap().session;
    assert!(s.engine().playing);
    assert!(s.engine().position_samples > 0);
    s.save_as(&path).unwrap();
    wait(s);
    assert!(!s.is_dirty());
    // The GPU atlas is indexed in decode order, not part of project identity.
    let expected = rizz_persist::paths::with_relative_paths(s.document(), &path);
    drop(h);
    let mut reopened = p.session();
    reopened.open(&path).unwrap();
    wait(&mut reopened);
    assert_eq!(reopened.document().as_ref(), &expected);
    for track in &reopened.doc().tracks {
        let i = track.clips[0].media.unwrap();
        assert_eq!(reopened.peaks().media[i].name, track.name);
    }
}

#[test]
fn undo_gestures_and_in_flight_save() {
    let p = Profile::new();
    let mut s = p.session();
    let start = s.document().clone();
    s.apply(A::BeginGesture("Tempo".into())).unwrap();
    for bpm in 121..131 {
        s.apply(A::SetTempo(f64::from(bpm))).unwrap();
    }
    s.apply(A::EndGesture).unwrap();
    wait(&mut s);
    assert_eq!(s.undo_len(), 1);
    assert_eq!(s.plan_submissions(), 1);
    s.save_as(p.0.join("song.rizz")).unwrap();
    s.apply(A::SetTempo(100.)).unwrap();
    wait(&mut s);
    assert!(s.is_dirty());
    s.apply(A::Undo).unwrap();
    assert!(!s.is_dirty());
    s.apply(A::Undo).unwrap();
    assert!(Arc::ptr_eq(&start, s.document()));
}

#[test]
fn recovery_preserves_extensions_and_missing_plugin_through_all_writers() {
    use rizz_persist::{Extensions, NoCodec, open_project, project::to_json_value};
    let p = Profile::new();
    let original = p.0.join("test.rizz");
    let mut s = p.session();
    s.apply(A::Edit(E::AddDevice {
        target: DeviceTarget::Master,
        index: 0,
        id: DeviceId::new(),
        kind: DeviceKind::Clap {
            plugin_id: "example.missing".into(),
            plugin_name: "Missing Example".into(),
            instance: PluginInstanceId::new(),
            state: Some(Blob::new(vec![1, 3, 5, 7])),
        },
    }))
    .unwrap();
    let mut json = to_json_value(s.document(), &Extensions::default(), &NoCodec).unwrap();
    json["custom_root"] = serde_json::json!([1, true]);
    json["project"]["master"]["future_field"] = serde_json::json!(42);
    std::fs::write(&original, serde_json::to_vec(&json).unwrap()).unwrap();
    drop(s);
    let check = |path: &Path| {
        let loaded = open_project(path, &NoCodec).unwrap();
        let output = to_json_value(&loaded.document, &loaded.extensions, &NoCodec).unwrap();
        assert_eq!(output["custom_root"], json["custom_root"]);
        assert_eq!(output["project"]["master"]["future_field"], 42);
        let DeviceKind::Clap {
            state: Some(blob), ..
        } = loaded.document.master().devices()[0].kind()
        else {
            panic!()
        };
        assert_eq!(blob.as_bytes(), &[1, 3, 5, 7]);
    };
    let mut s = p.session();
    s.open(&original).unwrap();
    wait(&mut s);
    s.apply(A::SetTempo(144.)).unwrap();
    std::thread::sleep(Duration::from_millis(10));
    s.autosave().unwrap();
    wait(&mut s);
    drop(s);
    let mut s = p.session();
    check(s.recovery_path().unwrap());
    s.restore_recovery().unwrap();
    assert!(s.is_dirty());
    assert_eq!(s.doc().tempo_bpm, 144.);
    for (kind, name) in [
        (SaveKind::Json, "copy.rizz.json"),
        (SaveKind::Project, "other.rizz"),
        (SaveKind::Collect, "gather.rizz"),
    ] {
        let path = p.0.join(name);
        s.save(kind, &path).unwrap();
        wait(&mut s);
        check(&path);
    }
    drop(s);
    assert!(p.session().recovery_path().is_none());
}
