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

#[derive(Debug)]
struct AudioDrop(PathBuf);
impl egui::DroppedFile for AudioDrop {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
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
    let path = paths[0].with_extension("rizz");
    h.run_steps(2);
    h.hover_at(h.state().as_ref().unwrap().shell.last_central_rect.center());
    h.step();
    h.input_mut().dropped_files = paths
        .into_iter()
        .map(|path| Arc::new(AudioDrop(path)) as Arc<dyn egui::DroppedFile + Send + Sync>)
        .collect();
    h.step();
    let s = &mut h.state_mut().as_mut().unwrap().session;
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
    // The shell's guarded Save must resume New only after verification.
    use egui_kittest::kittest::Queryable;
    s.apply(A::SetTempo(129.)).unwrap();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
    h.run_steps(2);
    h.get_by_label("Save").click();
    h.run_steps(3);
    let deadline = Instant::now() + Duration::from_secs(4);
    while !h.state().as_ref().unwrap().session.doc().tracks.is_empty() {
        assert!(Instant::now() < deadline);
        h.step();
    }
    drop(h);
    let mut reopened = p.session();
    reopened.open(&path).unwrap();
    wait(&mut reopened);
    assert_eq!(reopened.document().tempo().get(), 129.);
    assert_eq!(reopened.document().tracks(), expected.tracks());
    assert_eq!(reopened.document().media(), expected.media());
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

/// Run after `cargo build -p rizz-test-plugin -p rizzdaw-cli`.
#[test]
#[ignore = "requires prebuilt CLAP fixture and scanner CLI beside the GUI"]
fn clap_restart_save_and_retire() {
    let profile = Profile::new();
    let bin = Path::new(env!("CARGO_BIN_EXE_rizzdaw")).parent().unwrap();
    let dll = bin.join(format!(
        "{}rizz_test_plugin{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    ));
    let plugin = profile.0.join("fixture.clap");
    std::fs::copy(dll, &plugin).unwrap();
    std::fs::write(
        profile.0.join("settings.json"),
        serde_json::to_vec(&serde_json::json!({"plugin_folders":[profile.0]})).unwrap(),
    )
    .unwrap();
    let mut options = profile.options();
    options.scanner = Some(bin.join(format!("rizzdaw-cli{}", std::env::consts::EXE_SUFFIX)));
    let mut s = Session::new(&options).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while s.host().scan_running() {
        assert!(Instant::now() < deadline);
        s.tick().unwrap();
        std::thread::sleep(Duration::from_millis(10));
    }
    s.apply(A::InsertDevice("RizzDAW Test Plugin".into()))
        .unwrap();
    wait(&mut s);
    let slot = &s.document().master().devices()[0];
    let device = slot.id();
    let DeviceKind::Clap { instance, .. } = *slot.kind() else {
        panic!()
    };
    assert_eq!(s.host().checked_out_instances(), vec![instance]);
    let start = s.plan_submissions();
    s.set_plugin_param(instance, 1, 0.5).unwrap();
    s.set_plugin_param(instance, 2, 64.).unwrap();
    while s.device_latency(device) != Some(64) {
        assert!(Instant::now() < deadline);
        s.tick().unwrap();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(s.plan_submissions() >= start + 2);
    assert_eq!(s.undo_len(), 1);
    std::thread::sleep(Duration::from_millis(520));
    wait(&mut s);
    assert_eq!(s.undo_len(), 2);
    let path = profile.0.join("state.rizz");
    s.save_as(&path).unwrap();
    wait(&mut s);
    drop(s);
    let mut s = Session::new(&options).unwrap();
    s.open(path).unwrap();
    wait(&mut s);
    assert_eq!(s.device_latency(device), Some(64));
    assert_eq!(
        s.host().generic_params(instance).unwrap()[0].value,
        Some(0.5)
    );
    s.apply(A::Edit(E::RemoveDevice { device })).unwrap();
    wait(&mut s);
    assert!(s.host().checked_out_instances().is_empty());
    s.apply(A::Undo).unwrap();
    wait(&mut s);
    assert_eq!(s.device_latency(device), Some(64));
}

// Parent watches the *real* T-12 temporary file, rather than relying on a
// time estimate for when serialization is likely to be in progress.
#[test]
fn kill_during_save_and_recover() {
    const CHILD: &str = "RIZZ_T22_KILL_PROFILE";
    if let Some(dir) = std::env::var_os(CHILD) {
        let dir = PathBuf::from(dir);
        let mut s = Session::new(&AppOptions {
            null_audio: true,
            paths: Some(AppPaths::under(&dir)),
            ..Default::default()
        })
        .unwrap();
        let path = dir.join("song.rizz");
        s.save_as(&path).unwrap();
        wait(&mut s);
        s.apply(A::SetTempo(143.)).unwrap();
        std::thread::sleep(Duration::from_millis(10));
        s.autosave().unwrap();
        wait(&mut s);
        let bytes: Vec<u8> = (0..512 * 1024).map(|i| (i % 211) as u8).collect();
        s.apply(A::Edit(E::AddDevice {
            target: DeviceTarget::Master,
            index: 0,
            id: DeviceId::new(),
            kind: DeviceKind::Clap {
                instance: PluginInstanceId::new(),
                plugin_id: "test.unavailable".into(),
                plugin_name: "Unavailable".into(),
                state: Some(Blob::new(bytes)),
            },
        }))
        .unwrap();
        std::fs::write(dir.join("ready"), b"").unwrap();
        s.save_as(path).unwrap();
        wait(&mut s);
        panic!("parent did not kill during verified save");
    }
    let profile = Profile::new();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "kill_during_save_and_recover"])
        .env(CHILD, &profile.0)
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let ready = profile.0.join("ready");
    loop {
        if ready.exists()
            && std::fs::read_dir(&profile.0).unwrap().flatten().any(|f| {
                f.file_name()
                    .to_string_lossy()
                    .starts_with("song.rizz.tmp-")
            })
        {
            break;
        }
        if Instant::now() >= deadline || child.try_wait().unwrap().is_some() {
            let _ = child.kill();
            let _ = child.wait();
            panic!("did not observe in-flight write");
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
    let original =
        rizz_persist::open_project(&profile.0.join("song.rizz"), &rizz_persist::NoCodec).unwrap();
    assert_eq!(original.document.tempo().get(), 120.);
    let mut relaunched = profile.session();
    assert!(relaunched.recovery_path().is_some());
    relaunched.restore_recovery().unwrap();
    assert_eq!(relaunched.doc().tempo_bpm, 143.);
    assert!(relaunched.is_dirty());
}
