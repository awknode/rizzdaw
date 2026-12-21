//! Atomic verified save (R-FILE-02), including the fault-injection examples.
//! Fault tests need `--features fault-injection`.

mod common;

use std::sync::Arc;

use common::{TempDir, TestCodec, dir_entries, sample_document};
use rizz_persist::save::cleanup_temp_files;
use rizz_persist::{
    Extensions, SaveJob, SaveOptions, SaveStep, ThreadWorker, Worker, open_project, save_atomic,
    save_in_background,
};

fn write_old(dir: &TempDir) -> (std::path::PathBuf, Vec<u8>) {
    let target = dir.join("song.rizz");
    let old = sample_document().with_sample_rate_hint(22_050);
    save_atomic(
        &target,
        &old,
        &Extensions::default(),
        &TestCodec,
        &SaveOptions::default(),
    )
    .unwrap();
    let bytes = std::fs::read(&target).unwrap();
    (target, bytes)
}

#[test]
fn save_replaces_existing_file_and_leaves_no_temp() {
    let dir = TempDir::new("replace");
    let (target, old_bytes) = write_old(&dir);
    let doc = sample_document();
    let out = save_atomic(
        &target,
        &doc,
        &Extensions::default(),
        &TestCodec,
        &SaveOptions::default(),
    )
    .unwrap();
    assert_eq!(out.bytes, std::fs::metadata(&target).unwrap().len());
    assert_ne!(std::fs::read(&target).unwrap(), old_bytes);
    assert_eq!(*open_project(&target, &TestCodec).unwrap().document, doc);
    assert_eq!(dir_entries(dir.path()), vec!["song.rizz"]);
}

#[test]
fn guarded_save_excludes_competitors_and_releases_on_rejection() {
    use rizz_persist::save::save_atomic_guarded;

    let dir = TempDir::new("commit");
    let (target, old) = write_old(&dir);
    let doc = sample_document();
    let ext = Extensions::default();
    let options = SaveOptions::default();
    let err = save_atomic_guarded(&target, &doc, &ext, &TestCodec, &options, |_| {
        // Probe from a distinct open handle while the origin is being checked.
        #[cfg(unix)]
        assert!(matches!(
            std::fs::File::open(dir.path()).unwrap().try_lock(),
            Err(std::fs::TryLockError::WouldBlock)
        ));
        #[cfg(windows)]
        assert!(
            save_atomic_guarded(&target, &doc, &ext, &TestCodec, &options, |_| {
                panic!("second writer entered the commit window")
            })
            .is_err()
        );
        false
    })
    .unwrap_err();
    assert_eq!(err.step, SaveStep::Replace);
    assert_eq!(std::fs::read(&target).unwrap(), old);
    assert_eq!(dir_entries(dir.path()), vec!["song.rizz"]);

    let mut digest = None;
    save_atomic_guarded(&target, &doc, &ext, &TestCodec, &options, |hash| {
        digest = Some(hash);
        true
    })
    .unwrap();
    assert_eq!(
        digest.unwrap(),
        rizz_persist::paths::hash_file(&target).unwrap()
    );
    assert_eq!(dir_entries(dir.path()), vec!["song.rizz"]);
}

#[test]
fn missing_directory_fails_at_write_temp() {
    let dir = TempDir::new("nodir");
    let target = dir.join("no").join("such").join("song.rizz");
    let err = save_atomic(
        &target,
        &sample_document(),
        &Extensions::default(),
        &TestCodec,
        &SaveOptions::default(),
    )
    .unwrap_err();
    assert_eq!(err.step, SaveStep::WriteTemp);
    assert!(err.to_string().contains("step 3"), "{err}");
}

#[test]
fn background_save_on_caller_worker() {
    let dir = TempDir::new("bg");
    let target = dir.join("bg.rizz");
    let doc = Arc::new(sample_document());
    let job = SaveJob {
        path: target.clone(),
        document: Arc::clone(&doc),
        extensions: Arc::new(Extensions::default()),
        codec: Arc::new(TestCodec),
        options: SaveOptions::default(),
    };
    // A caller-provided worker: a closure that records it was used.
    let used = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let used2 = Arc::clone(&used);
    let worker = move |job: rizz_persist::save::Job| {
        used2.store(true, std::sync::atomic::Ordering::SeqCst);
        ThreadWorker.spawn(job);
    };
    let handle = save_in_background(&worker, job);
    assert!(Arc::ptr_eq(handle.document(), &doc));
    let outcome = handle.wait().unwrap();
    assert!(used.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(outcome.path, target);
    assert_eq!(*open_project(&target, &TestCodec).unwrap().document, *doc);
}

#[test]
fn cleanup_removes_stale_temps_only() {
    let dir = TempDir::new("stale");
    let (target, _) = write_old(&dir);
    std::fs::write(dir.join("song.rizz.tmp-deadbeef"), b"x").unwrap();
    std::fs::write(dir.join("other.rizz.tmp-1"), b"x").unwrap();
    let token = uuid::Uuid::new_v4().simple().to_string();
    let orphan = dir.join(format!("song.rizz.tmp-{token}"));
    let marker = dir.join(format!("song.rizz.rizz-write-{token}"));
    std::fs::write(&orphan, b"staged").unwrap();
    // Even a plausible UUID is not evidence of ownership.
    assert_eq!(cleanup_temp_files(&target).unwrap(), 0);
    std::fs::write(&marker, blake3::hash(b"staged").as_bytes()).unwrap();
    let active = std::fs::File::open(&marker).unwrap();
    active.try_lock().unwrap();
    assert_eq!(cleanup_temp_files(&target).unwrap(), 0);
    assert_eq!(std::fs::read(&orphan).unwrap(), b"staged");
    drop(active);
    std::fs::write(&orphan, b"not the owned file").unwrap();
    assert_eq!(cleanup_temp_files(&target).unwrap(), 0);
    std::fs::write(&orphan, b"staged").unwrap();
    assert_eq!(cleanup_temp_files(&target).unwrap(), 1);
    assert_eq!(
        dir_entries(dir.path()),
        vec!["other.rizz.tmp-1", "song.rizz", "song.rizz.tmp-deadbeef"]
    );
}

#[cfg(all(feature = "fault-injection", debug_assertions))]
mod faults {
    use super::*;
    use rizz_persist::{Fault, SaveErrorKind};

    fn save_with(target: &std::path::Path, fault: Fault) -> rizz_persist::SaveError {
        save_atomic(
            target,
            &sample_document(),
            &Extensions::default(),
            &TestCodec,
            &SaveOptions {
                fault: Some(fault),
                ..SaveOptions::default()
            },
        )
        .unwrap_err()
    }

    /// R-FILE-02 example 1: a fault after step 4 → the old file is
    /// byte-identical and no `.tmp-*` remains.
    #[test]
    fn fault_after_sync_keeps_old_file() {
        let dir = TempDir::new("fault4");
        let (target, old) = write_old(&dir);
        let err = save_with(&target, Fault::FailAfter(SaveStep::Sync));
        assert_eq!(err.step, SaveStep::Sync);
        assert_eq!(err.kind, SaveErrorKind::Injected);
        assert_eq!(err.cleanup_error, None);
        assert_eq!(std::fs::read(&target).unwrap(), old);
        assert_eq!(dir_entries(dir.path()), vec!["song.rizz"]);
    }

    /// R-FILE-02 example 2: a corrupted temp file → verification fails and
    /// the old file stays intact.
    #[test]
    fn corrupted_temp_fails_verification() {
        for offset in [0usize, 9, 13, 20, 50, 60, 100, usize::MAX] {
            let dir = TempDir::new("corrupt");
            let (target, old) = write_old(&dir);
            let err = save_with(&target, Fault::CorruptTemp(offset));
            assert_eq!(err.step, SaveStep::Verify, "offset {offset}: {err}");
            assert!(
                matches!(
                    err.kind,
                    SaveErrorKind::VerifyDecode(_) | SaveErrorKind::VerifyMismatch
                ),
                "{err:?}"
            );
            assert_eq!(std::fs::read(&target).unwrap(), old);
            assert_eq!(dir_entries(dir.path()), vec!["song.rizz"]);
        }
    }

    #[test]
    fn corrupted_json_temp_fails_verification() {
        let dir = TempDir::new("corruptjson");
        let target = dir.join("song.rizz.json");
        std::fs::write(&target, b"old").unwrap();
        // Flip a byte inside the title string: still valid JSON, different value
        // or invalid UTF-8; either way verification must fail.
        let text = String::from_utf8(
            rizz_persist::to_json_bytes(
                &sample_document(),
                &Extensions::default(),
                &TestCodec,
                true,
            )
            .unwrap(),
        )
        .unwrap();
        let offset = text.find("My Song").unwrap();
        let err = save_with(&target, Fault::CorruptTemp(offset));
        assert_eq!(err.step, SaveStep::Verify);
        assert_eq!(std::fs::read(&target).unwrap(), b"old");
        assert_eq!(dir_entries(dir.path()), vec!["song.rizz.json"]);
    }

    #[test]
    fn fault_at_every_step_is_named_and_harmless() {
        for step in [
            SaveStep::Serialize,
            SaveStep::Compress,
            SaveStep::WriteTemp,
            SaveStep::Sync,
            SaveStep::Verify,
        ] {
            let dir = TempDir::new("every");
            let (target, old) = write_old(&dir);
            let err = save_with(&target, Fault::FailAfter(step));
            assert_eq!(err.step, step);
            assert!(err.to_string().contains(&format!("step {}", step.number())));
            assert_eq!(std::fs::read(&target).unwrap(), old);
            assert_eq!(dir_entries(dir.path()), vec!["song.rizz"]);
        }
    }

    #[test]
    fn first_save_with_fault_creates_nothing() {
        let dir = TempDir::new("first");
        let target = dir.join("new.rizz");
        save_with(&target, Fault::FailAfter(SaveStep::Verify));
        assert!(dir_entries(dir.path()).is_empty());
    }
}
