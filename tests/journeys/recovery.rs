//! J-7. Kill a separate OS process *inside* production save verification,
//! then start another process to discover recovery with no in-memory state.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rizz_core::Db;
use rizz_core::edit::{EditCommand, apply};
use rizz_persist::autosave::{
    autosave_file_name, clear_recovery, list_autosaves, recovery_dir, scan_recovery_root,
};
use rizz_persist::save::{cleanup_temp_files, temp_prefix};
use rizz_persist::{
    AutosavePolicy, ParamCodec, SaveOptions, discover_recovery, open_project, save_atomic,
    write_autosave,
};

use crate::driver::{Case, case_root, run};
use crate::fixture::{BAR, Codec, Take, save};

// Fixed clock so even filesystems with coarse mtime resolution can
// distinguish the saved version, six autosaves and the interrupted one.
fn time(n: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_735_689_600 + n * 120)
}

pub fn temp_for(target: &Path) -> Option<PathBuf> {
    let prefix = temp_prefix(target);
    fs::read_dir(target.parent().unwrap())
        .unwrap()
        .map(Result::unwrap)
        .find(|e| e.file_name().to_string_lossy().starts_with(&prefix))
        .map(|e| e.path())
}

// ParamCodec is consulted during both serialization and verification.
// Only in the latter case (R-FILE-02 step 5) does the synced temp exist.
// Block there instead of trying to win a race with rename on a fast disk.
struct PauseInVerify(PathBuf);

impl ParamCodec for PauseInVerify {
    fn choices(&self, ty: &str, key: &str) -> Option<&'static [&'static str]> {
        if temp_for(&self.0).is_some() {
            fs::write("verifying", []).unwrap();
            thread::sleep(Duration::from_secs(60));
            panic!("parent failed to terminate save process");
        }
        Codec.choices(ty, key)
    }
}

fn writer(mode: &str) {
    let song = Path::new("./MySong.rizz");
    let root = Path::new("recovery");
    let loaded = open_project(song, &Codec).unwrap();
    let mut doc = loaded.document;
    let ext = &loaded.extensions;
    let policy = AutosavePolicy::default();
    for n in 1..=7 {
        doc = apply(
            &doc,
            &EditCommand::SetMasterVolume {
                volume_db: Db::new(-(n as f32)).unwrap(),
            },
        )
        .unwrap();
        assert!(policy.is_due(true, Duration::from_secs(120)));
        if n < 7 {
            write_autosave(root, &doc, ext, &Codec, &policy, time(n)).unwrap();
        } else if mode == "save" {
            save_atomic(
                song,
                &doc,
                ext,
                &PauseInVerify(song.to_path_buf()),
                &SaveOptions::default(),
            )
            .unwrap();
        } else {
            let target = recovery_dir(root, doc.meta().id).join(autosave_file_name(time(n)));
            write_autosave(root, &doc, ext, &PauseInVerify(target), &policy, time(n)).unwrap();
        }
    }
    panic!("save replaced its target before the kill");
}

fn relaunch() {
    let song = Path::new("MySong.rizz");
    let root = Path::new("recovery");
    let original = open_project(song, &Codec).unwrap();
    let id = original.document.meta().id;
    let offer = discover_recovery(root, id, Some(song))
        .unwrap()
        .expect("no recovery offered");
    assert_eq!(offer.autosave.saved_at, time(6));
    assert_eq!(
        scan_recovery_root(root).unwrap(),
        std::slice::from_ref(&offer)
    );
    let recovered = open_project(&offer.autosave.path, &Codec).unwrap();
    assert_eq!(recovered.extensions, original.extensions);
    assert_eq!(recovered.document.master().volume_db().get(), -6.);
    save(
        Path::new("Recovered.rizz"),
        &recovered.document,
        &recovered.extensions,
    );
    assert!(
        discover_recovery(root, id, Some(Path::new("Recovered.rizz")))
            .unwrap()
            .is_none()
    );
    cleanup_temp_files(song).unwrap();
    clear_recovery(root, id).unwrap();
    assert!(!recovery_dir(root, id).exists());
}

fn subprocess(dir: &Path, mode: &str) -> Command {
    let mut cmd = Command::new(env::current_exe().unwrap());
    cmd.current_dir(dir)
        .args(["--exact", "recovery::j7_kill_mid_save", "--nocapture"])
        .env("RIZZ_J7_CHILD", mode);
    cmd
}

#[test]
fn j7_kill_mid_save() {
    if let Ok(role) = env::var("RIZZ_J7_CHILD") {
        // A stray environment variable must never turn a normal invocation
        // in some other working directory into a writer or cleanup pass.
        let dir = env::current_dir().unwrap().canonicalize().unwrap();
        assert_eq!(dir.parent().unwrap(), case_root().canonicalize().unwrap());
        return match role.as_str() {
            "relaunch" => relaunch(),
            "save" | "autosave" => writer(&role),
            _ => panic!("unexpected child role"),
        };
    }

    for mode in ["save", "autosave"] {
        let case = Case::new(&format!("J-7-{mode}"));
        let take = Take::mixed(&case.dir);
        let song = case.song();
        save(&song, &take.doc, &take.ext);
        fs::File::options()
            .write(true)
            .open(&song)
            .unwrap()
            .set_modified(time(0))
            .unwrap();
        let before = fs::read(&song).unwrap();
        let mut child = subprocess(&case.dir, mode).spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while !case.dir.join("verifying").exists() {
            if let Some(status) = child.try_wait().unwrap() {
                panic!("{mode} exited before verification: {status}");
            }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("{mode}: no verify marker");
            }
            thread::sleep(Duration::from_millis(5));
        }
        child.kill().unwrap();
        let status = child.wait().unwrap();
        assert!(!status.success(), "expected abrupt termination");
        #[cfg(unix)]
        assert!(status.code().is_none(), "expected a signal: {status}");
        eprintln!("interrupted {mode}: {status}");

        let id = take.doc.meta().id;
        let root = case.dir.join("recovery");
        let interrupted = if mode == "save" {
            song.clone()
        } else {
            recovery_dir(&root, id).join(autosave_file_name(time(7)))
        };
        let temp = temp_for(&interrupted).expect("kill must leave a real temp file");
        let staged = open_project(&temp, &Codec).unwrap();
        assert_eq!(staged.document.master().volume_db().get(), -7.);
        assert_eq!(
            fs::read(&song).unwrap(),
            before,
            "project changed mid-{mode}"
        );
        assert_eq!(case.info(&song)["master"]["volume_db"], 0.);
        let retained = list_autosaves(&root, id).unwrap();
        assert_eq!(retained.len(), 5);
        for (entry, n) in retained.iter().zip(2..=6) {
            assert_eq!(entry.saved_at, time(n));
            assert_eq!(case.info(&entry.path)["master"]["volume_db"], -(n as f64));
        }

        run(&mut subprocess(&case.dir, "relaunch"));
        assert!(!temp.exists(), "orphan temp retained after clean exit");
        let restored = case.dir.join("Recovered.rizz");
        assert_eq!(case.info(&restored)["master"]["volume_db"], -6.);
        let expected = apply(
            &take.doc,
            &EditCommand::SetMasterVolume {
                volume_db: Db::new(-6.).unwrap(),
            },
        )
        .unwrap();
        let loaded = open_project(&restored, &Codec).unwrap();
        assert_eq!(loaded.document, expected);
        assert_eq!(loaded.extensions, take.ext);
        case.render(&restored, "recovered.wav", 512, BAR);
    }
}
