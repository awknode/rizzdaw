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

fn fixture() -> (Staging, Session) {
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
    let mut s = Session::new(&AppOptions {
        null_audio: true,
        paths: Some(AppPaths::under(dir.path())),
        scanner: Some(bin.join(format!("rizzdaw-cli{EXE_SUFFIX}"))),
        ..Default::default()
    })
    .unwrap();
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
