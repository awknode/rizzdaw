//! R-FILE-03: multiple editors, interrupted generation publication and recovery.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::{TempDir, TestCodec, sample_document};
use rizz_core::{Document, ProjectId, ProjectMeta};
use rizz_persist::autosave::{
    RecoverySession, autosave_file_name, clear_recovery, list_autosaves, recovery_dir,
    scan_recovery,
};
use rizz_persist::{AutosavePolicy, Extensions, SaveOptions, save_atomic};

fn time(i: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_796_983_200 + i * 120)
}

fn save(path: &Path, doc: &Document) {
    save_atomic(
        path,
        doc,
        &Extensions::default(),
        &TestCodec,
        &SaveOptions::default(),
    )
    .unwrap();
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(time(0))
        .unwrap();
}

fn write(session: &RecoverySession, n: u64, source: Option<&Path>) -> PathBuf {
    session
        .write_autosave(
            &sample_document().with_sample_rate_hint(48_000 + n as u32),
            &Extensions::default(),
            &TestCodec,
            &AutosavePolicy::default(),
            time(n),
            source,
        )
        .unwrap()
}

#[test]
fn two_editors_same_timestamp_retention_clean_exit_and_discard_are_scoped() {
    let root = TempDir::new("owners");
    let project = sample_document().meta().id;
    let a = RecoverySession::new(root.path(), project);
    let b = RecoverySession::new(root.path(), project);
    let only = write(&a, 1, None);
    let original = fs::read(&only).unwrap();
    b.clear().unwrap(); // B never wrote an autosave
    assert_eq!(fs::read(&only).unwrap(), original);
    assert_ne!(write(&b, 1, None), only);
    for i in 2..=7 {
        write(&b, i, None);
    }
    assert_eq!(list_autosaves(root.path(), project).unwrap().len(), 6);
    assert!(scan_recovery(root.path(), &TestCodec).unwrap().is_empty());
    clear_recovery(root.path(), project).unwrap(); // old caller cannot delete a managed generation
    drop(b);
    let offers = scan_recovery(root.path(), &TestCodec).unwrap();
    assert_eq!(offers.len(), 1);
    assert_eq!(offers[0].candidate().autosave.saved_at, time(7));
    let (loaded, source) = offers[0].restore(&TestCodec).unwrap();
    assert_eq!(source, None);
    assert_eq!(loaded.document.sample_rate_hint(), 48_007);
    offers[0].discard().unwrap();
    assert_eq!(list_autosaves(root.path(), project).unwrap().len(), 1);
    assert_eq!(fs::read(&only).unwrap(), original);
    a.clear().unwrap();
    assert!(!recovery_dir(root.path(), project).exists());
}

#[test]
fn same_id_copies_and_save_as_keep_generation_origins_after_interruption() {
    let root = TempDir::new("copies");
    let doc = sample_document();
    let project = doc.meta().id;
    let a = root.join("A.rizz");
    let b = root.join("B.rizz");
    save(&a, &doc);
    save(&b, &doc.clone().with_sample_rate_hint(22_050));
    let originals = [fs::read(&a).unwrap(), fs::read(&b).unwrap()];
    let writer = RecoverySession::new(root.path(), project);
    let first = write(&writer, 1, Some(&a));
    let second = write(&writer, 2, Some(&b));
    drop(writer);
    let dir = recovery_dir(root.path(), project);
    // A legacy origin and a sidecar left between sync and rename cannot
    // change attribution or hide a committed generation.
    fs::write(dir.join("origin.json"), serde_json::to_vec(&a).unwrap()).unwrap();
    let orphan = dir
        .join(autosave_file_name(time(3)))
        .with_extension("origin.json");
    fs::copy(first.with_extension("origin.json"), &orphan).unwrap();
    let writer = RecoverySession::new(root.path(), project);
    assert_ne!(
        write(&writer, 3, None).with_extension("origin.json"),
        orphan
    );
    writer.clear().unwrap();
    let offers = scan_recovery(root.path(), &TestCodec).unwrap();
    assert_eq!(offers.len(), 2);
    for (offer, (path, source)) in offers.iter().zip([(&second, &b), (&first, &a)]) {
        assert_eq!(offer.candidate().autosave.path, *path);
        assert_eq!(offer.restore(&TestCodec).unwrap().1.as_ref(), Some(source));
    }
    offers[0].discard().unwrap();
    assert_eq!(scan_recovery(root.path(), &TestCodec).unwrap().len(), 1);
    assert!(first.exists() && orphan.exists());
    assert_eq!([fs::read(&a).unwrap(), fs::read(&b).unwrap()], originals);
}

fn other_project() -> Document {
    Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Other",
        "2026-12-11T10:00:00Z",
        "0.1.0",
    ))
}

#[test]
fn newest_corrupt_or_wrong_uuid_does_not_hide_a_valid_autosave() {
    let root = TempDir::new("damaged");
    let project = sample_document().meta().id;
    let dir = recovery_dir(root.path(), project);
    let writer = RecoverySession::new(root.path(), project);
    let good = write(&writer, 1, None);
    let bad = write(&writer, 2, None);
    drop(writer);
    fs::write(&bad, b"RIZZPROJbroken").unwrap();
    let other = other_project();
    save(&dir.join(autosave_file_name(time(3))), &other);
    fs::write(root.join(other.meta().id.to_string()), b"not a folder").unwrap();
    fs::create_dir(dir.join(autosave_file_name(time(4)))).unwrap();
    let offers = scan_recovery(root.path(), &TestCodec).unwrap();
    assert_eq!(offers.len(), 1);
    assert_eq!(offers[0].candidate().autosave.path, good);
    // Reusing the path while the dialog is visible invalidates both actions.
    save(&good, &other);
    let bytes = fs::read(&good).unwrap();
    assert!(offers[0].restore(&TestCodec).is_err());
    assert!(offers[0].discard().is_err());
    assert_eq!(fs::read(good).unwrap(), bytes);
    assert_eq!(fs::read(bad).unwrap(), b"RIZZPROJbroken");
}

#[test]
fn changed_missing_or_unreadable_origin_recovers_as_copy_even_after_scan() {
    let root = TempDir::new("stale");
    let doc = sample_document();
    let path = root.join("Song.rizz");
    save(&path, &doc);
    let writer = RecoverySession::new(root.path(), doc.meta().id);
    write(&writer, 1, Some(&path));
    drop(writer);
    let offer = scan_recovery(root.path(), &TestCodec)
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(offer.restore(&TestCodec).unwrap().1.as_ref(), Some(&path));
    for replacement in [other_project(), doc.with_sample_rate_hint(88_200)] {
        save(&path, &replacement);
        let original = fs::read(&path).unwrap();
        assert!(offer.restore(&TestCodec).unwrap().1.is_none());
        assert_eq!(fs::read(&path).unwrap(), original);
    }
    fs::remove_file(&path).unwrap();
    assert!(offer.restore(&TestCodec).unwrap().1.is_none());
    fs::create_dir(&path).unwrap();
    let detached = scan_recovery(root.path(), &TestCodec)
        .unwrap()
        .pop()
        .unwrap();
    assert!(detached.restore(&TestCodec).unwrap().1.is_none());
    detached.discard().unwrap();
    assert!(path.is_dir());
}

#[test]
fn old_generations_hidden_only_for_a_verified_newer_source() {
    let root = TempDir::new("mtime");
    let doc = sample_document();
    let path = root.join("Song.rizz");
    save(&path, &doc);
    let writer = RecoverySession::new(root.path(), doc.meta().id);
    write(&writer, 1, Some(&path));
    drop(writer);
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(time(2))
        .unwrap();
    assert!(scan_recovery(root.path(), &TestCodec).unwrap().is_empty());
    save(&path, &other_project());
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(time(2))
        .unwrap();
    let offers = scan_recovery(root.path(), &TestCodec).unwrap();
    assert_eq!(offers.len(), 1);
    assert!(offers[0].restore(&TestCodec).unwrap().1.is_none());
}
