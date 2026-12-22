use super::*;
use std::path::PathBuf;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Result<Self> {
        let dir = std::env::temp_dir().join(format!("rune-prints-{}", MediaId::new()));
        fs::create_dir(&dir)?;
        Ok(Self(dir))
    }

    fn blank(&self, name: &str) -> Result<DocumentController> {
        let path = DocumentController::create(&self.0.join(name))?;
        DocumentController::open(path, true)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(any(unix, windows))]
#[test]
fn reprint_after_second_save_and_reopen_reuses_backup_audio_with_a_new_id() -> Result<()> {
    let folder = Folder::new()?;
    let mut ctl = folder.blank("Original.rizz")?;
    let beat = ctl.add_drum_track()?;
    let first = ctl.project().tracks()[1].clips()[0].media();
    let song = folder.0.join("Working.rizz");
    let mut target = ctl
        .save_as_verified(&song)?
        .context("Missing save target")?;
    let wav = PathBuf::from(ctl.project().media()[&first].path_absolute());
    let bytes = fs::read(&wav)?;
    ctl.set_drum_step(beat, 0, 0, 55)?;
    target.save(&mut ctl)?;
    drop((target, ctl));

    let mut reopened = DocumentController::open(&song, true)?;
    assert!(!reopened.project().media().contains_key(&first));
    reopened.set_drum_step(beat, 0, 0, 121)?;
    let next = reopened.project().tracks()[1].clips()[0].media();
    assert_ne!(next, first);
    assert_eq!(
        Path::new(reopened.project().media()[&next].path_absolute()),
        wav
    );
    let restored = folder.0.join("Restored.rizz");
    reopened.save_as(&restored)?;
    let collected = reopened.collect_copy(&folder.0)?;
    drop(reopened);

    let mut backup = None;
    let mut waves = 0;
    for entry in fs::read_dir(&folder.0)? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "wav") {
            waves += 1;
        } else if path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("Rune Backup ")
        {
            backup = Some(path);
        }
    }
    assert_eq!(waves, 0, "generated WAVs leaked into project root");
    let generated = wav.parent().unwrap();
    assert_eq!(generated.parent(), Some(folder.0.as_path()));
    assert_eq!(
        fs::read_dir(generated)?.count(),
        3,
        "two prints and their owner marker"
    );
    assert_eq!(fs::read(&wav)?, bytes);
    for (path, step) in [
        (backup.context("Missing backup")?, 121),
        (song, 55),
        (restored, 121),
    ] {
        let opened = DocumentController::open(path, true)?;
        assert_eq!(opened.drum_rack(beat)?.pads[0].steps[0], step);
    }
    let portable = DocumentController::open(&collected, true)?;
    let copy = Path::new(portable.project().media()[&next].path_absolute());
    assert!(copy.starts_with(collected.parent().unwrap()));
    assert_eq!(fs::read(copy)?, bytes);
    Ok(())
}

#[test]
fn same_length_collision_falls_back_and_publication_rechecks_the_candidate() -> Result<()> {
    let folder = Folder::new()?;
    let ctl = folder.blank("Beat.rizz")?;
    let pcm = [[0.25, -0.5]];
    let native = DecodedBuffer::new(vec![vec![0.25], vec![-0.5]], 48_000).unwrap();
    let print = || reference(&ctl, &pcm, 48_000, MediaId::new());
    let original = print()?;
    let owner = ctl.project().meta().id;
    publish(owner, &original, &native)?;
    let candidate = print()?;
    assert_eq!(candidate.path_absolute(), original.path_absolute());
    let other = folder.blank("Other.rizz")?;
    let unrelated = reference(&other, &pcm, 48_000, MediaId::new())?;
    assert_ne!(unrelated.path_absolute(), original.path_absolute());

    let mut changed = fs::read(original.path_absolute())?;
    changed[44] ^= 1;
    fs::write(original.path_absolute(), &changed)?;
    assert!(publish(owner, &candidate, &native).is_err());
    let fallback = print()?;
    assert_ne!(fallback.path_absolute(), original.path_absolute());
    publish(owner, &fallback, &native)?;
    assert_eq!(fs::read(original.path_absolute())?, changed);
    Ok(())
}

#[cfg(unix)]
#[test]
fn matching_audio_behind_a_symlink_is_not_a_print_destination() -> Result<()> {
    let folder = Folder::new()?;
    let ctl = folder.blank("Beat.rizz")?;
    let pcm = [[0.25, -0.5]];
    let print = || reference(&ctl, &pcm, 48_000, MediaId::new());
    let candidate = print()?;
    let external = folder.0.join("sample.wav");
    wave(fs::File::create_new(&external)?, 1, 48_000, pcm.into_iter())?;
    std::os::unix::fs::symlink(external, candidate.path_absolute())?;
    assert_ne!(print()?.path_absolute(), candidate.path_absolute());
    Ok(())
}
