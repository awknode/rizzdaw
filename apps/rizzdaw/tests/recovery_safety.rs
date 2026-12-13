//! Real application sessions, isolated profile and null audio (T-41).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rizz_core::ProjectId;
use rizz_persist::autosave::list_autosaves;
use rizz_ui::model::{ModelAction, UiModel};
use rizzdaw::{AppOptions, AppPaths, SaveKind, Session};

struct Profile(PathBuf);

impl Profile {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("rizz-recovery-{}", ProjectId::new()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn session(&self) -> Session {
        Session::new(&AppOptions {
            null_audio: true,
            paths: Some(AppPaths::under(&self.0)),
            ..Default::default()
        })
        .unwrap()
    }

    fn project(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        let mut s = self.session();
        s.save_as(&path).unwrap();
        settle(&mut s).unwrap();
        path
    }

    fn files(&self, id: ProjectId) -> Vec<PathBuf> {
        list_autosaves(&AppPaths::under(&self.0).recovery(), id)
            .unwrap()
            .into_iter()
            .map(|e| e.path)
            .collect()
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn settle(s: &mut Session) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        s.tick()?;
        if !s.busy() {
            return Ok(());
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn autosave(s: &mut Session, tempo: f64) {
    s.apply(ModelAction::SetTempo(tempo)).unwrap();
    std::thread::sleep(Duration::from_millis(5));
    s.autosave().unwrap();
    settle(s).unwrap();
}

#[test]
fn scripted_start_can_defer_recover_or_discard() {
    use rizzdaw::RecoveryPolicy::*;
    let p = Profile::new();
    let song = p.project("song.rizz");
    let mut s = p.session();
    s.open(&song).unwrap();
    let id = s.document().meta().id;
    autosave(&mut s, 151.);
    drop(s);
    let start = |recovery| {
        Session::new(&AppOptions {
            recovery,
            project: Some(song.clone()),
            null_audio: true,
            paths: Some(AppPaths::under(&p.0)),
            ..Default::default()
        })
        .unwrap()
    };
    assert!(start(Ask).recovery_path().is_some());
    let deferred = start(Defer);
    assert!(deferred.recovery_path().is_none());
    assert_eq!(deferred.document().meta().id, id);
    assert_ne!(deferred.document().tempo().get(), 151.);
    drop(deferred);
    assert_eq!(start(Restore).document().tempo().get(), 151.);
    assert!(start(Ask).recovery_path().is_some());
    assert_eq!(start(Discard).document().meta().id, id);
    assert!(p.session().recovery_path().is_none());
}

#[test]
fn same_id_concurrent_editors_cannot_clean_or_discard_one_another() {
    let p = Profile::new();
    let song = p.project("song.rizz");
    let copy = p.0.join("copy.rizz");
    fs::copy(&song, &copy).unwrap();
    let original = fs::read(&song).unwrap();
    let mut a = p.session();
    let mut b = p.session();
    let mut clean = p.session();
    a.open(&song).unwrap();
    b.open(&copy).unwrap();
    clean.open(&song).unwrap();
    let id = a.document().meta().id;
    a.apply(ModelAction::SetTempo(130.)).unwrap();
    b.apply(ModelAction::SetTempo(140.)).unwrap();
    a.autosave().unwrap();
    b.autosave().unwrap();
    settle(&mut a).unwrap();
    settle(&mut b).unwrap();
    drop(clean);
    assert_eq!(p.files(id).len(), 2);
    assert!(p.session().recovery_path().is_none());
    drop(b);
    let mut prompt = p.session();
    assert!(prompt.recovery_path().is_some());
    prompt.discard_recovery().unwrap();
    assert_eq!(p.files(id).len(), 1);
    drop(a);
    let mut recovered = p.session();
    recovered.restore_recovery().unwrap();
    assert_eq!(recovered.doc().tempo_bpm, 130.);
    assert_eq!(recovered.save_target(), Some(song.as_path()));
    assert_eq!(fs::read(&song).unwrap(), original);
    assert_eq!(fs::read(&copy).unwrap(), original);
    drop(recovered);
    assert_eq!(p.files(id).len(), 1);
}

#[test]
fn corrupt_newest_and_misdirected_origin_recover_detached_until_saved() {
    let p = Profile::new();
    let song = p.project("song.rizz");
    let other = p.project("other.rizz");
    let mut s = p.session();
    s.open(&song).unwrap();
    autosave(&mut s, 135.);
    autosave(&mut s, 145.);
    let files = p.files(s.document().meta().id);
    drop(s);
    fs::write(&files[1], b"corrupt").unwrap();
    fs::write(
        files[0].parent().unwrap().join("origin.json"),
        serde_json::to_vec(&other).unwrap(),
    )
    .unwrap();
    let mut relaunched = p.session();
    assert_eq!(relaunched.recovery_path(), Some(files[0].as_path()));
    fs::copy(&other, &song).unwrap(); // origin changed while modal was visible
    let bytes = fs::read(&other).unwrap();
    relaunched.restore_recovery().unwrap();
    assert!(relaunched.is_dirty() && relaunched.save_target().is_none());
    assert_eq!(relaunched.doc().tempo_bpm, 135.);
    relaunched.save_as(p.0.join("missing/fail.rizz")).unwrap();
    assert!(settle(&mut relaunched).is_err());
    assert!(files[0].exists() && relaunched.is_dirty());
    relaunched.save_as(p.0.join("rescued.rizz")).unwrap();
    settle(&mut relaunched).unwrap();
    assert!(!files[0].exists() && files[1].exists());
    assert_eq!(fs::read(&song).unwrap(), bytes);
    assert_eq!(fs::read(&other).unwrap(), bytes);
}

#[test]
fn never_saved_restores_dirty_and_export_does_not_consume_offer() {
    let p = Profile::new();
    let mut s = p.session();
    autosave(&mut s, 123.);
    drop(s);
    let mut s = p.session();
    let offer = s.recovery_path().unwrap().to_owned();
    s.restore_recovery().unwrap();
    assert!(s.is_dirty() && s.project_path().is_none());
    s.save(SaveKind::Json, p.0.join("export.rizz.json"))
        .unwrap();
    settle(&mut s).unwrap();
    drop(s);
    assert_eq!(p.session().recovery_path(), Some(offer.as_path()));
}

#[test]
fn changed_original_after_restore_cannot_be_silently_overwritten() {
    let p = Profile::new();
    let song = p.project("song.rizz");
    let mut s = p.session();
    s.open(&song).unwrap();
    autosave(&mut s, 131.);
    drop(s);
    let mut s = p.session();
    s.restore_recovery().unwrap();
    assert_eq!(s.save_target(), Some(song.as_path()));
    fs::write(&song, b"replacement").unwrap();
    s.save_as(&song).unwrap();
    assert!(settle(&mut s).unwrap_err().contains("Save As"));
    assert!(s.is_dirty());
    assert_eq!(fs::read(song).unwrap(), b"replacement");
}

#[test]
fn sibling_save_before_autosave_detaches_even_when_the_uuid_matches() {
    let p = Profile::new();
    let song = p.project("shared.rizz");
    let mut a = p.session();
    let mut b = p.session();
    a.open(&song).unwrap();
    b.open(&song).unwrap();
    a.apply(ModelAction::SetTempo(133.)).unwrap();
    a.save_as(&song).unwrap();
    settle(&mut a).unwrap();
    let saved_a = fs::read(&song).unwrap();
    autosave(&mut b, 158.);
    b.save_as(&song).unwrap();
    assert!(settle(&mut b).unwrap_err().contains("Save As"));
    drop(b);
    drop(a);
    let mut recovered = p.session();
    recovered.restore_recovery().unwrap();
    assert_eq!(recovered.doc().tempo_bpm, 158.);
    assert!(recovered.save_target().is_none());
    assert_eq!(fs::read(song).unwrap(), saved_a);
}

#[test]
fn inaccessible_recovery_root_does_not_prevent_startup() {
    let p = Profile::new();
    fs::write(p.0.join("recovery"), b"not a directory").unwrap();
    assert!(p.session().recovery_path().is_none());
}

fn import(s: &mut Session, path: &Path) {
    let mut wav = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for _ in 0..24_000 {
        wav.write_sample(8192i16).unwrap();
    }
    wav.finalize().unwrap();
    s.apply(ModelAction::ImportFiles {
        paths: vec![path.to_owned()],
        track: None,
        at_ticks: 0,
    })
    .unwrap();
}

fn check_media(song: &Path, expected: &Path) {
    use rizz_persist::{
        NoCodec, open_project,
        paths::{MediaLocation, resolve_verified_media},
    };
    let loaded = open_project(song, &NoCodec).unwrap();
    let media = loaded.document.media().values().next().unwrap();
    assert_eq!(
        fs::canonicalize(media.path_absolute()).unwrap(),
        fs::canonicalize(expected).unwrap()
    );
    assert!(matches!(
        resolve_verified_media(media, Some(song)),
        Ok(MediaLocation::Relative(_))
    ));
}

#[test]
fn canonical_project_and_media_paths_survive_save_and_collect() {
    let p = Profile::new();
    let real = p.0.join("real");
    fs::create_dir(&real).unwrap();
    let alias = real.join("..").join("real");
    let mut s = p.session();
    import(&mut s, &alias.join("take.wav"));
    settle(&mut s).unwrap();
    let media = s.document().media().values().next().unwrap();
    assert_eq!(Path::new(media.path_absolute()), real.join("take.wav"));
    for (kind, file, rel) in [
        (SaveKind::Project, "song.rizz", "take.wav"),
        (SaveKind::Collect, "copy.rizz", "copy Media/take.wav"),
    ] {
        s.save(kind, alias.join(file)).unwrap();
        settle(&mut s).unwrap();
        assert_eq!(s.save_target().unwrap(), real.join(file));
        s.open(alias.join(file)).unwrap();
        settle(&mut s).unwrap();
        assert_eq!(s.project_path().unwrap(), real.join(file));
        let media = s.document().media().values().next().unwrap();
        assert_eq!(media.path_relative(), Some(rel));
        assert_eq!(Path::new(media.path_absolute()), real.join(rel));
        assert!(!media.path_absolute().starts_with(r"\\?\"));
    }
}

#[cfg(unix)]
#[test]
fn project_symlink_preserves_origin_guard_and_media_identity() {
    use std::os::unix::fs::symlink;
    let p = Profile::new();
    let dir = p.0.join("nested");
    fs::create_dir(&dir).unwrap();
    let alias = p.0.join("alias");
    symlink(&dir, &alias).unwrap();
    let mut s = p.session();
    import(&mut s, &alias.join("take.wav"));
    settle(&mut s).unwrap();
    let song = dir.join("song.rizz");
    s.save_as(alias.join("song.rizz")).unwrap();
    settle(&mut s).unwrap();
    assert_eq!(s.save_target().unwrap(), song);
    let link = p.0.join("link.rizz");
    symlink(&song, &link).unwrap();
    s.open(&link).unwrap();
    settle(&mut s).unwrap();
    assert_eq!(s.save_target().unwrap(), song);
    assert!(s.save(SaveKind::Json, &link).is_err());
    s.apply(ModelAction::SetTempo(150.)).unwrap();
    s.save_as(&link).unwrap();
    settle(&mut s).unwrap();
    assert!(link.is_symlink());
    check_media(&song, &dir.join("take.wav"));
    fs::write(&song, b"another editor").unwrap();
    s.save_as(&link).unwrap();
    assert!(settle(&mut s).unwrap_err().contains("original project"));
    assert_eq!(fs::read(&song).unwrap(), b"another editor");
}

#[test]
fn moved_audio_survives_changed_absolute_and_repeated_save_as() {
    let p = Profile::new();
    let old = p.0.join("old");
    let moved = p.0.join("moved");
    fs::create_dir(&old).unwrap();
    let mut s = p.session();
    import(&mut s, &old.join("take.wav"));
    settle(&mut s).unwrap();
    s.save_as(old.join("song.rizz")).unwrap();
    settle(&mut s).unwrap();
    drop(s);
    fs::rename(&old, &moved).unwrap();
    fs::create_dir(&old).unwrap();
    fs::write(old.join("take.wav"), b"unrelated").unwrap();
    let mut s = p.session();
    let song = moved.join("song.rizz");
    s.open(&song).unwrap();
    settle(&mut s).unwrap();
    assert_eq!(s.peaks().media.len(), 1);
    for target in [song, p.0.join("copy.rizz"), old.join("copy2.rizz")] {
        s.save_as(&target).unwrap();
        settle(&mut s).unwrap();
        check_media(&target, &moved.join("take.wav"));
    }
    assert_eq!(fs::read(old.join("take.wav")).unwrap(), b"unrelated");
}

#[test]
fn invalid_relative_falls_back_to_verified_absolute_on_playback_and_collect() {
    let p = Profile::new();
    let mut s = p.session();
    import(&mut s, &p.0.join("take.wav"));
    settle(&mut s).unwrap();
    let original = p.0.join("song.rizz");
    s.save_as(&original).unwrap();
    settle(&mut s).unwrap();
    drop(s);
    let moved = p.0.join("other");
    fs::create_dir(&moved).unwrap();
    fs::copy(original, moved.join("song.rizz")).unwrap();
    fs::write(moved.join("take.wav"), b"wrong").unwrap();
    let mut s = p.session();
    s.open(moved.join("song.rizz")).unwrap();
    settle(&mut s).unwrap();
    assert_eq!(s.peaks().media.len(), 1);
    let collected = moved.join("copy.rizz");
    s.save(SaveKind::Collect, &collected).unwrap();
    settle(&mut s).unwrap();
    check_media(&collected, &moved.join("copy Media/take.wav"));
    assert_eq!(fs::read(moved.join("take.wav")).unwrap(), b"wrong");
}

#[test]
fn changed_audio_collect_refuses_to_replace_existing_project_or_input() {
    let p = Profile::new();
    let target = p.project("existing.rizz");
    let old = fs::read(&target).unwrap();
    let source = p.0.join("take.wav");
    let mut s = p.session();
    import(&mut s, &source);
    settle(&mut s).unwrap();
    fs::write(&source, b"new audio").unwrap();
    s.save(SaveKind::Collect, &target).unwrap();
    let error = settle(&mut s).unwrap_err();
    assert!(error.contains("hash mismatch"), "{error}");
    assert_eq!(fs::read(target).unwrap(), old);
    assert!(s.is_dirty() && s.project_path().is_none());
    s.save_as(&source).unwrap();
    assert!(settle(&mut s).unwrap_err().contains("source audio"));
    assert_eq!(fs::read(source).unwrap(), b"new audio");
}

#[test]
fn collect_preserves_history_and_imports_while_rebasing_saved_links() {
    let p = Profile::new();
    let mut s = p.session();
    let old = p.0.join("original.wav");
    import(&mut s, &old);
    settle(&mut s).unwrap();
    s.apply(ModelAction::SetTempo(137.)).unwrap();
    let history = s.undo_len();
    let dest = p.0.join("album.rizz");
    s.save(SaveKind::Collect, &dest).unwrap();
    // Start an import before the app adopts the finished worker result.
    import(&mut s, &p.0.join("second.wav"));
    settle(&mut s).unwrap();
    assert!(s.is_dirty());
    assert_eq!(s.undo_len(), history + 1);
    assert_eq!(s.document().media().len(), 2);
    let copy = p.0.join("album Media/original.wav");
    check_media(&dest, &copy);
    fs::remove_file(old).unwrap();
    s.apply(ModelAction::Undo).unwrap();
    assert!(!s.is_dirty());
    s.apply(ModelAction::Undo).unwrap();
    assert_eq!(s.doc().tempo_bpm, 120.);
    s.apply(ModelAction::Redo).unwrap();
    assert_eq!(s.doc().tempo_bpm, 137.);
    s.save_as(&dest).unwrap();
    settle(&mut s).unwrap();
    check_media(&dest, &copy);
    s.apply(ModelAction::Redo).unwrap();
    assert_eq!(s.document().media().len(), 2);
    s.save_as(&dest).unwrap();
    settle(&mut s).unwrap();
    drop(s);
    let mut reopened = p.session();
    reopened.open(&dest).unwrap();
    settle(&mut reopened).unwrap();
    assert_eq!(reopened.peaks().media.len(), 2);
}
