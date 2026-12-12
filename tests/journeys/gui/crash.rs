//! J-7: exercise T-22's actual save worker, autosave clock and startup modal.

use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use egui::Key;
use egui_kittest::kittest::Queryable;
use rizz_core::document::Blob;
use rizz_core::edit::{DeviceTarget, EditCommand};
use rizz_core::{DeviceId, DeviceKind, PluginInstanceId};
use rizz_persist::autosave::list_autosaves;
use rizz_persist::open_project;
use rizz_ui::model::{ModelAction, UiModel};
use rizzdaw::AppPaths;

use super::{ctrl, launch, select_low, session, settings, settle};
use crate::driver::{Case, case_root};
use crate::fixture::{BAR, Codec, Take, save};
use crate::recovery::temp_for;

const CHILD: &str = "RIZZ_T30_APP_WRITER";

fn writer(dir: &Path) {
    assert_eq!(
        dir.parent().unwrap().canonicalize().unwrap(),
        case_root().canonicalize().unwrap()
    );
    let mut h = launch(dir, Some(dir.join("MySong.rizz")));
    select_low(&mut h);
    h.key_press(Key::ArrowRight);
    h.run_steps(2);
    assert!(session(&h).is_dirty());
    h.state_mut().as_mut().unwrap().session.autosave().unwrap();
    settle(&mut h);
    h.key_press(Key::ArrowRight);
    h.run_steps(2);
    // No explicit second autosave: only the app clock may schedule it.
    thread::sleep(Duration::from_secs(30));
    h.step();
    settle(&mut h);
    let id = session(&h).document().meta().id;
    let root = AppPaths::under(dir.join("profile")).recovery();
    assert_eq!(list_autosaves(&root, id).unwrap().len(), 2);

    // Widen the write/verify window, without modifying the production
    // writer or adding a clock/fault hook to the app. Only the interrupted
    // version has this master device.
    let state: Vec<_> = (0..1024 * 1024).map(|i| (i % 251) as u8).collect();
    h.state_mut()
        .as_mut()
        .unwrap()
        .session
        .apply(ModelAction::Edit(EditCommand::AddDevice {
            target: DeviceTarget::Master,
            index: 0,
            id: DeviceId::new(),
            kind: DeviceKind::Clap {
                instance: PluginInstanceId::new(),
                plugin_id: "test.offline".into(),
                plugin_name: "Offline fixture".into(),
                state: Some(Blob::new(state)),
            },
        }))
        .unwrap();
    settle(&mut h);
    fs::write(dir.join("ready"), []).unwrap();
    ctrl(&mut h, Key::S);
    settle(&mut h);
    panic!("missed in-flight app save");
}

#[test]
fn j7_kill_and_restore() {
    if let Some(dir) = env::var_os(CHILD) {
        // Validate identity, but keep the parent's spelling for relative media
        // paths: current_dir can resolve symlinks and canonicalize can add a
        // Windows verbatim prefix.
        let dir = Path::new(&dir);
        assert_eq!(
            dir.canonicalize().unwrap(),
            env::current_dir().unwrap().canonicalize().unwrap()
        );
        return writer(dir);
    }
    let case = Case::new("GUI-J7");
    let take = Take::mixed(&case.dir);
    let song = case.song();
    save(&song, &take.doc, &take.ext);
    let original = fs::read(&song).unwrap();
    settings(&case, serde_json::json!({"autosave_seconds":30}));
    let mut child = Command::new(env::current_exe().unwrap())
        .current_dir(&case.dir)
        .args(["--exact", "gui::crash::j7_kill_and_restore", "--nocapture"])
        .env(CHILD, &case.dir)
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(75);
    let ready = case.dir.join("ready");
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            panic!("app exited before observed save: {status}");
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("no in-flight save observed");
        }
        if !ready.exists() {
            thread::sleep(Duration::from_millis(20));
        } else if temp_for(&song).is_some() {
            break;
        } else {
            thread::sleep(Duration::from_millis(1));
        }
    }
    child.kill().unwrap();
    let status = child.wait().unwrap();
    assert!(!status.success());
    eprintln!("interrupted RizzApp save: {status}");
    assert!(temp_for(&song).is_some());
    assert_eq!(fs::read(&song).unwrap(), original);
    let root = AppPaths::under(case.dir.join("profile")).recovery();
    let id = take.doc.meta().id;
    let entries = list_autosaves(&root, id).unwrap();
    assert_eq!(entries.len(), 2);
    let older = &entries[0];
    let newer = &entries[1];
    assert!(newer.saved_at.duration_since(older.saved_at).unwrap() >= Duration::from_secs(29));
    let start = |path: &Path| {
        case.info(path)["tracks"][0]["clips"][0]["start_ticks"]
            .as_i64()
            .unwrap()
    };
    assert_eq!(
        (start(&song), start(&older.path), start(&newer.path)),
        (960, 1200, 1440)
    );

    // The first app in this process, with only the crashed writer's disk
    // profile. Exercise the actual modal and follow the restored save path.
    let mut h = launch(&case.dir, None);
    assert_eq!(session(&h).recovery_path(), Some(newer.path.as_path()));
    h.get_by_label("Discard");
    h.get_by_label("Open folder");
    h.get_by_label("Restore").click();
    h.run_steps(3);
    settle(&mut h);
    let expected = open_project(&newer.path, &Codec).unwrap();
    let s = session(&h);
    assert!(s.is_dirty() && s.recovery_path().is_none());
    assert_eq!(s.document(), &expected.document);
    assert_eq!(s.peaks().media.len(), 2);
    assert_eq!(
        s.project_path().unwrap().canonicalize().unwrap(),
        song.canonicalize().unwrap()
    );
    ctrl(&mut h, Key::S);
    settle(&mut h);
    assert!(!session(&h).is_dirty());
    drop(h);
    assert!(list_autosaves(&root, id).unwrap().is_empty());
    let relaunched = launch(&case.dir, Some(song.clone()));
    assert!(session(&relaunched).recovery_path().is_none());
    assert_eq!(session(&relaunched).document(), &expected.document);
    assert_eq!(start(&song), 1440);
    case.render(&song, "recovered.wav", 512, BAR);
}
