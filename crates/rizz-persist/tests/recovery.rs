//! Autosave and recovery discovery (R-FILE-03).

mod common;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::{TempDir, TestCodec, dir_entries, sample_document};
use rizz_persist::autosave::{clear_recovery, list_autosaves, recovery_dir, scan_recovery_root};
use rizz_persist::{
    AutosavePolicy, Extensions, SaveOptions, discover_recovery, open_project, save_atomic,
    write_autosave,
};

fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

#[test]
fn autosave_layout_and_retention() {
    let root = TempDir::new("recovery");
    let doc = sample_document();
    let pid = doc.meta().id;
    let policy = AutosavePolicy::default();
    let mut written = Vec::new();
    for i in 0..8u64 {
        let p = write_autosave(
            root.path(),
            &doc,
            &Extensions::default(),
            &TestCodec,
            &policy,
            at(1_796_983_200 + i * 120),
        )
        .unwrap();
        written.push(p);
    }
    // <root>/<project-uuid>/autosave-<utc>.rizz
    let dir = recovery_dir(root.path(), pid);
    assert_eq!(dir, root.join("5a5a0000-0000-4000-8000-000000000028"));
    assert_eq!(
        written[0].file_name().unwrap(),
        "autosave-20261211T100000000Z.rizz"
    );
    // Only the newest 5 are kept, and no temp files remain.
    assert_eq!(
        dir_entries(&dir),
        vec![
            "autosave-20261211T100600000Z.rizz",
            "autosave-20261211T100800000Z.rizz",
            "autosave-20261211T101000000Z.rizz",
            "autosave-20261211T101200000Z.rizz",
            "autosave-20261211T101400000Z.rizz",
        ]
    );
    // Autosaves are normal, verified projects.
    let loaded = open_project(written.last().unwrap(), &TestCodec).unwrap();
    assert_eq!(*loaded.document, doc);
}

#[test]
fn recovery_discovery() {
    let root = TempDir::new("discover");
    let projects = TempDir::new("projects");
    let doc = sample_document();
    let pid = doc.meta().id;
    let policy = AutosavePolicy::default();

    // No autosaves → nothing to recover.
    assert_eq!(discover_recovery(root.path(), pid, None).unwrap(), None);

    // Project saved "now"; an autosave from long ago is older → not offered.
    let project_file = projects.join("song.rizz");
    save_atomic(
        &project_file,
        &doc,
        &Extensions::default(),
        &TestCodec,
        &SaveOptions::default(),
    )
    .unwrap();
    let old = write_autosave(
        root.path(),
        &doc,
        &Extensions::default(),
        &TestCodec,
        &policy,
        at(1_000_000_000),
    )
    .unwrap();
    assert_eq!(
        discover_recovery(root.path(), pid, Some(&project_file)).unwrap(),
        None
    );
    // Never saved (or project file gone) → newest autosave is offered.
    let c = discover_recovery(root.path(), pid, None).unwrap().unwrap();
    assert_eq!(c.autosave.path, old);
    let c = discover_recovery(root.path(), pid, Some(&projects.join("missing.rizz")))
        .unwrap()
        .unwrap();
    assert_eq!(c.autosave.path, old);

    // An autosave newer than the project file → offered (newest one).
    let future = SystemTime::now() + Duration::from_secs(3600);
    let newer = write_autosave(
        root.path(),
        &doc,
        &Extensions::default(),
        &TestCodec,
        &policy,
        future,
    )
    .unwrap();
    let c = discover_recovery(root.path(), pid, Some(&project_file))
        .unwrap()
        .unwrap();
    assert_eq!(c.project, pid);
    assert_eq!(c.autosave.path, newer);

    // Launch-time scan finds the project folder; foreign entries are ignored.
    std::fs::create_dir_all(root.join("not-a-uuid")).unwrap();
    std::fs::write(recovery_dir(root.path(), pid).join("notes.txt"), b"x").unwrap();
    let all = scan_recovery_root(root.path()).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].autosave.path, newer);
    assert_eq!(list_autosaves(root.path(), pid).unwrap().len(), 2);

    // Clean exit deletes only recognized generations, never unrelated files.
    clear_recovery(root.path(), pid).unwrap();
    let notes = recovery_dir(root.path(), pid).join("notes.txt");
    assert_eq!(std::fs::read(&notes).unwrap(), b"x");
    assert_eq!(discover_recovery(root.path(), pid, None).unwrap(), None);
    std::fs::remove_file(notes).unwrap();
    clear_recovery(root.path(), pid).unwrap();
    assert!(!recovery_dir(root.path(), pid).exists());
    clear_recovery(root.path(), pid).unwrap(); // idempotent
}

/// Simulates "kill during an autosave loop": a stale temp file from an
/// interrupted autosave is ignored by discovery, which still offers the last
/// complete autosave.
#[test]
fn interrupted_autosave_is_ignored() {
    let root = TempDir::new("killed");
    let doc = sample_document();
    let pid = doc.meta().id;
    let good = write_autosave(
        root.path(),
        &doc,
        &Extensions::default(),
        &TestCodec,
        &AutosavePolicy::default(),
        at(1_796_983_200),
    )
    .unwrap();
    std::fs::write(
        recovery_dir(root.path(), pid)
            .join("autosave-20261211T100200000Z.rizz.tmp-0123456789abcdef"),
        b"partial",
    )
    .unwrap();
    let c = discover_recovery(root.path(), pid, None).unwrap().unwrap();
    assert_eq!(c.autosave.path, good);
    assert_eq!(
        *open_project(&c.autosave.path, &TestCodec).unwrap().document,
        doc
    );
}
