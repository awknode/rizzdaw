//! T-39: real child scan, in-tree CLAP library, null output and verified writers.
use rizz_core::document::Blob;
use rizz_core::edit::{DeviceTarget, EditCommand as E};
use rizz_core::{DeviceId, DeviceKind, PluginInstanceId};
use rizz_persist::{Extensions, NoCodec, SaveOptions, open_project, save_atomic};
use rizz_ui::model::{ModelAction as A, UiModel};
use rizzdaw::{AppOptions, AppPaths, SaveKind, Session, WavOptions};
use rizzdaw_cli::Staging;
use std::env::consts::{DLL_PREFIX, DLL_SUFFIX, EXE_SUFFIX};
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

const NAME: &str = "RizzDAW Test Plugin";

fn profile() -> (Staging, AppOptions) {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let bin = Path::new(env!("CARGO_BIN_EXE_rizzdaw")).parent().unwrap();
    fs::copy(
        bin.join(format!("{DLL_PREFIX}rizz_test_plugin{DLL_SUFFIX}")),
        dir.path().join("fixture.clap"),
    )
    .unwrap();
    fs::write(
        dir.path().join("settings.json"),
        serde_json::to_vec(&serde_json::json!({"plugin_folders":[dir.path()]})).unwrap(),
    )
    .unwrap();
    let options = AppOptions {
        null_audio: true,
        paths: Some(AppPaths::under(dir.path())),
        scanner: Some(bin.join(format!("rizzdaw-cli{EXE_SUFFIX}"))),
        ..Default::default()
    };
    (dir, options)
}

fn fixture() -> (Staging, Session) {
    let (dir, options) = profile();
    let mut s = Session::new(&options).unwrap();
    settle(&mut s);
    assert!(s.insertable_devices().iter().any(|name| name == NAME));
    (dir, s)
}

fn settle(s: &mut Session) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        s.tick().unwrap();
        if !s.busy() && !s.host().scan_running() {
            return;
        }
        assert!(Instant::now() < deadline, "session did not settle");
        std::thread::sleep(Duration::from_millis(4));
    }
}

fn insert(s: &mut Session, bypass: bool) -> (DeviceId, PluginInstanceId) {
    s.apply(A::InsertDevice(NAME.into())).unwrap();
    let slot = &s.document().master().devices()[0];
    let device = slot.id();
    let DeviceKind::Clap { instance, .. } = *slot.kind() else {
        panic!("expected a CLAP insert");
    };
    if bypass {
        // Never submit an enabled plan: the callback cannot consume events.
        s.apply(A::Edit(E::SetDeviceEnabled {
            device,
            enabled: false,
        }))
        .unwrap();
    }
    settle(s);
    assert_eq!(s.host().checked_out_instances(), [instance]);
    (device, instance)
}

fn gain(s: &Session, id: PluginInstanceId) -> f64 {
    s.host().generic_params(id).unwrap()[0].value.unwrap()
}

#[test]
#[ignore = "build rizzdaw-cli and rizz-test-plugin first"]
fn immediate_save_stopped_then_undo_and_save_refresh_preserves_redo() {
    let (dir, mut s) = fixture();
    let (_, id) = insert(&mut s, false);
    let path = dir.path().join("immediate.rizz");
    assert!(!s.engine().playing);
    s.set_plugin_param(id, 1, 0.5).unwrap();
    s.save_as(&path).unwrap();
    settle(&mut s);
    assert_eq!(s.undo_len(), 2);
    assert!(!s.is_dirty());
    s.open(&path).unwrap();
    settle(&mut s);
    assert_eq!(gain(&s, id), 0.5);

    // A newer edit, after snapshot capture but before writer completion.
    s.save_as(&path).unwrap();
    s.set_plugin_param(id, 1, 0.25).unwrap();
    settle(&mut s);
    assert!(s.is_dirty());
    s.apply(A::Undo).unwrap();
    settle(&mut s);
    assert_eq!(gain(&s, id), 0.5);
    assert!(!s.is_dirty());
    assert!(s.can_redo());
    let before = s.document().clone();
    std::thread::sleep(Duration::from_millis(40)); // runtime counter advances
    s.save_as(&path).unwrap();
    settle(&mut s);
    assert!(std::sync::Arc::ptr_eq(&before, s.document()));
    assert!(s.can_redo());
    s.apply(A::Redo).unwrap();
    settle(&mut s);
    assert_eq!(gain(&s, id), 0.25);
}

#[test]
#[ignore = "build rizzdaw-cli and rizz-test-plugin first"]
fn bypass_overflow_and_edit_during_retirement_are_saved_together() {
    let (dir, mut s) = fixture();
    let (device, id) = insert(&mut s, true);
    let path = dir.path().join("bypass.rizz");
    s.save_as(&path).unwrap();
    settle(&mut s);
    let before = fs::read(&path).unwrap();
    let plans = s.plan_submissions();
    let entries = s.undo_len();
    for _ in 0..1025 {
        s.set_plugin_param(id, 1, 0.75).unwrap();
    }
    s.set_plugin_param(id, 2, 64.).unwrap();
    assert_eq!(gain(&s, id), 1.);
    let output = dir.path().join("early.wav");
    assert!(s.export_wav(&output, WavOptions::default()).is_err());
    assert!(!output.exists());
    s.save_as(&path).unwrap();
    assert!(s.is_saving() && s.is_dirty());
    assert_eq!(fs::read(&path).unwrap(), before);
    let mut shell = rizz_ui::RizzUi::new(&egui::Context::default());
    assert!(!shell.request_close(&s));
    assert!(s.open(&path).is_err());
    s.set_plugin_param(id, 1, 0.125).unwrap();
    settle(&mut s);
    assert!(!s.is_dirty());
    assert_eq!(s.undo_len(), entries + 1);
    assert!(s.plan_submissions() >= plans + 2);
    assert_eq!(s.device_latency(device), Some(64));
    s.open(&path).unwrap();
    settle(&mut s);
    assert!(!s.document().master().devices()[0].enabled());
    assert_eq!(s.device_latency(device), Some(64));
    assert_eq!(gain(&s, id), 0.125);
}

#[test]
#[ignore = "build rizzdaw-cli and rizz-test-plugin first"]
fn immediate_remove_checkpoints_even_bypassed_edits_for_undo() {
    let (_dir, mut s) = fixture();
    let (device, id) = insert(&mut s, true);
    let entries = s.undo_len();
    s.set_plugin_param(id, 1, 0.375).unwrap();
    s.apply(A::Edit(E::RemoveDevice { device })).unwrap();
    assert!(s.busy() && s.is_dirty());
    settle(&mut s);
    assert!(s.document().master().devices().is_empty());
    assert!(s.host().checked_out_instances().is_empty());
    assert_eq!(s.undo_len(), entries + 2);
    s.apply(A::Undo).unwrap();
    settle(&mut s);
    assert_eq!(gain(&s, id), 0.375);
    s.apply(A::Undo).unwrap();
    settle(&mut s);
    assert_eq!(gain(&s, id), 1.);
}

#[test]
#[ignore = "build rizzdaw-cli and rizz-test-plugin first"]
fn remove_during_overflow_preserves_last_edit_through_undo_and_reopen() {
    let (dir, mut s) = fixture();
    let (device, id) = insert(&mut s, true);
    for _ in 0..1025 {
        s.set_plugin_param(id, 1, 0.75).unwrap();
    }
    s.apply(A::Edit(E::RemoveDevice { device })).unwrap();
    // A final slider update can arrive while retirement is in flight.
    s.set_plugin_param(id, 1, 0.125).unwrap();
    settle(&mut s);
    assert!(s.document().master().devices().is_empty());
    s.apply(A::Undo).unwrap();
    settle(&mut s);
    assert_eq!(gain(&s, id), 0.125);
    let path = dir.path().join("restored.rizz");
    s.save_as(&path).unwrap();
    settle(&mut s);
    s.open(&path).unwrap();
    settle(&mut s);
    assert_eq!(gain(&s, id), 0.125);
    assert!(!s.document().master().devices()[0].enabled());
}

#[test]
#[ignore = "build rizzdaw-cli and rizz-test-plugin first"]
fn autosave_and_quiet_capture_retire_bypassed_edits_without_marking_saved() {
    let (dir, mut s) = fixture();
    let (_, id) = insert(&mut s, true);
    s.save_as(dir.path().join("initial.rizz")).unwrap();
    settle(&mut s);
    s.set_plugin_param(id, 1, 0.75).unwrap();
    s.autosave().unwrap();
    assert!(s.is_saving());
    settle(&mut s);
    assert!(s.is_dirty());
    let autosaves = rizz_persist::autosave::list_autosaves(
        &dir.path().join("recovery"),
        s.document().meta().id,
    )
    .unwrap();
    assert_eq!(autosaves.len(), 1);
    let saved = open_project(&autosaves[0].path, &NoCodec).unwrap();
    assert_eq!(
        saved.document.master().devices(),
        s.document().master().devices()
    );
    assert_eq!(gain(&s, id), 0.75);
    let entries = s.undo_len();
    s.set_plugin_param(id, 1, 0.25).unwrap();
    std::thread::sleep(Duration::from_millis(520));
    settle(&mut s);
    assert_eq!(gain(&s, id), 0.25);
    assert_eq!(s.undo_len(), entries + 1);
    s.apply(A::Undo).unwrap();
    settle(&mut s);
    assert_eq!(gain(&s, id), 0.75);
}

#[test]
#[ignore = "build rizzdaw-cli and rizz-test-plugin first"]
fn paused_generic_slider_drag_is_a_single_edit() {
    use egui_kittest::{
        Harness,
        kittest::{NodeT, Queryable},
    };
    use rizz_ui::app_shell::layout::DockTab;
    use rizzdaw::RizzApp;

    let (dir, options) = profile();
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
    settle(&mut app.session);
    let (_, id) = insert(&mut app.session, true);
    app.session.save_as(dir.path().join("drag.rizz")).unwrap();
    settle(&mut app.session);
    assert!(!app.session.is_dirty());
    app.shell.layout.dock_tab = DockTab::Devices;
    let entries = app.session.undo_len();
    h.run_steps(3);
    h.get_by_label("Plugin controls").click();
    h.run_steps(4);
    let slider = h
        .query_all_by_label("Gain")
        .find(|node| node.accesskit_node().role() == egui::Role::Slider)
        .expect("generic gain slider")
        .rect();
    let start = slider.left_center() + egui::vec2(slider.width() * 0.2, 0.);
    let end = slider.right_center() - egui::vec2(slider.width() * 0.2, 0.);
    h.hover_at(start);
    h.step();
    h.drag_at(start);
    h.step();
    assert!(h.state().as_ref().unwrap().session.is_dirty());
    std::thread::sleep(Duration::from_millis(520));
    h.run_steps(3);
    let s = &mut h.state_mut().as_mut().unwrap().session;
    settle(s);
    assert_eq!(s.undo_len(), entries);
    h.hover_at(end);
    h.step();
    h.drop_at(end);
    h.run_steps(3);
    let s = &mut h.state_mut().as_mut().unwrap().session;
    settle(s);
    assert_eq!(s.undo_len(), entries + 1);
    assert!(gain(s, id) > 1.);
    s.apply(A::Undo).unwrap();
    settle(s);
    assert_eq!(gain(s, id), 1.);
}

#[test]
#[ignore = "build rizzdaw-cli and rizz-test-plugin first"]
fn rejected_restore_remains_offline_and_byte_exact_even_after_retry() {
    let (dir, mut s) = fixture();
    let original = dir.path().join("original.rizz");
    let id = PluginInstanceId::new();
    let invalid = b"incompatible\0\xff";
    let doc = rizz_core::edit::apply(
        s.document(),
        &E::AddDevice {
            target: DeviceTarget::Master,
            index: 0,
            id: DeviceId::new(),
            kind: DeviceKind::Clap {
                plugin_id: "org.rizzdaw.test-plugin".into(),
                plugin_name: NAME.into(),
                instance: id,
                state: Some(Blob::new(invalid.to_vec())),
            },
        },
    )
    .unwrap();
    save_atomic(
        &original,
        &doc,
        &Extensions::default(),
        &NoCodec,
        &SaveOptions::default(),
    )
    .unwrap();
    s.open(&original).unwrap();
    settle(&mut s);
    assert!(s.host().is_missing(id));
    assert!(s.retry_plugin_restore(id).is_err());
    settle(&mut s);
    assert!(s.host().is_missing(id));
    assert!(s.host().checked_out_instances().is_empty());
    assert!(!s.is_dirty());
    assert!(s.set_plugin_param(id, 1, 0.5).is_err());
    assert!(
        s.export_wav(dir.path().join("bad.wav"), WavOptions::default())
            .is_err()
    );

    s.apply(A::SetTempo(144.)).unwrap();
    for (kind, file) in [
        (SaveKind::Json, "copy.rizz.json"),
        (SaveKind::Project, "copy.rizz"),
        (SaveKind::Collect, "collected.rizz"),
    ] {
        let path = dir.path().join(file);
        s.save(kind, &path).unwrap();
        settle(&mut s);
        let saved = open_project(&path, &NoCodec).unwrap();
        assert_eq!(saved.document.tempo().get(), 144.);
        assert_eq!(saved.document.master().devices(), doc.master().devices());
    }
    s.open(dir.path().join("copy.rizz")).unwrap();
    settle(&mut s);
    assert!(s.host().is_missing(id));
    assert_eq!(s.host().capture_state(id).unwrap().unwrap(), invalid);
}
