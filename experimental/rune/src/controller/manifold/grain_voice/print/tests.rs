use super::*;
use std::{io::Write, path::PathBuf};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Result<Self> {
        let path = std::env::temp_dir().join(format!("grain-print-{}", MediaId::new()));
        fs::create_dir(&path)?;
        let folder = Self(rizz_persist::paths::canonical_path(&path)?);
        fs::write(folder.project(), b"saved project")?;
        Ok(folder)
    }

    fn project(&self) -> PathBuf {
        self.0.join("Project.rizz")
    }

    fn media(&self, owner: ProjectId) -> PathBuf {
        self.0.join(format!("Rune Media {owner}"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const RATE: u32 = 48_000;
const NOTE: Note = Note {
    start: 13,
    end: 2021,
    pitch: 60,
    velocity: 1.,
};

fn voice(level: f32) -> Result<GrainVoice> {
    let mut v = GrainVoice::prepare([level, -level / 2.].repeat(128), RATE, RATE)?;
    // Ten-ms rectangular grains at 100 Hz, unity pitch, no scatter.
    for (id, value) in [(0, 10.), (1, 100.), (2, 0.), (4, 0.), (7, 4.)] {
        assert!(v.set_parameter(id, value));
    }
    Ok(v)
}

#[test]
fn exact_stereo_phrase_matches_direct_unsliced_performance() -> Result<()> {
    let folder = Folder::new()?;
    // Unsorted input. Release the original key before the two simultaneous
    // attacks; the last will be heard first, then the earlier held key.
    let notes = [
        Note {
            start: 2021,
            end: 5103,
            pitch: 66,
            velocity: 0.25,
        },
        NOTE,
        Note {
            start: 2021,
            end: 3507,
            pitch: 60,
            velocity: 0.75,
        },
    ];
    let owner = ProjectId::new();
    let path = write(voice(0.5)?, RATE, &notes, &folder.project(), owner)?
        .import_path()?
        .to_owned();
    let repeat = write(voice(0.5)?, RATE, &notes, &folder.project(), owner)?
        .import_path()?
        .to_owned();
    assert_ne!(path, repeat);
    assert_eq!(path.parent(), Some(folder.media(owner).as_path()));
    assert_eq!(repeat.parent(), path.parent());
    assert_eq!(fs::read(&path)?, fs::read(&repeat)?);
    assert_eq!(fs::read_dir(&folder.0)?.count(), 2); // project and owner folder
    assert_eq!(fs::read_dir(folder.media(owner))?.count(), 3); // marker and two WAVs
    let mut wav = hound::WavReader::open(path)?;
    let spec = wav.spec();
    assert_eq!(spec.sample_format, hound::SampleFormat::Float);
    assert_eq!(
        (spec.channels, spec.bits_per_sample, spec.sample_rate),
        (2, 32, RATE)
    );
    assert_eq!(wav.duration(), 5103 + 3840);
    let mut v = voice(0.5)?;
    let (mut l, mut r) = (vec![0.; 8943], vec![0.; 8943]);
    v.note_on(60, 1.);
    v.render(&mut l[13..2021], &mut r[13..2021]);
    v.note_off(60);
    v.note_on(66, 0.25);
    v.note_on(60, 0.75);
    v.render(&mut l[2021..3507], &mut r[2021..3507]);
    v.note_off(60);
    v.render(&mut l[3507..5103], &mut r[3507..5103]);
    v.note_off(66);
    v.render(&mut l[5103..], &mut r[5103..]);
    assert_eq!((l[492], r[492]), (0.25, -0.125));
    assert!(l[..492].iter().all(|&v| v == 0.));
    assert!(l[5103] > 0. && l[8942] == 0.);
    let pcm: Vec<f32> = wav.samples().collect::<hound::Result<_>>()?;
    for (i, frame) in pcm.chunks_exact(2).enumerate() {
        assert_eq!(frame, [l[i], r[i]], "frame {i}");
    }
    Ok(())
}

#[test]
fn invalid_windows_or_notes_fail_before_render() {
    let limit = 30 * u64::from(RATE);
    assert!(schedule(RATE, &[Note { end: limit, ..NOTE }]).is_ok());
    assert!(schedule(RATE, &[]).is_err());
    assert!(schedule(RATE, &[NOTE; 4097]).is_err());
    assert!(schedule(u32::MAX, &[NOTE]).is_err());
    for bad in [
        Note {
            end: limit + 1,
            ..NOTE
        },
        Note {
            end: u64::MAX,
            ..NOTE
        },
        Note {
            start: 2021,
            ..NOTE
        },
        Note { pitch: 128, ..NOTE },
        Note {
            velocity: f32::NAN,
            ..NOTE
        },
        Note {
            velocity: f32::INFINITY,
            ..NOTE
        },
        Note {
            velocity: 1.1,
            ..NOTE
        },
        Note {
            velocity: 0.,
            ..NOTE
        },
    ] {
        assert!(schedule(RATE, &[bad]).is_err());
    }
}

#[test]
fn silent_clipped_and_mismatched_prints_leave_no_audio_or_scratch() -> Result<()> {
    let folder = Folder::new()?;
    let owner = ProjectId::new();
    let project = folder.project();
    for level in [0., 3.] {
        assert!(write(voice(level)?, RATE, &[NOTE], &project, owner).is_err());
    }
    assert!(write(voice(0.1)?, 44_100, &[NOTE], &project, owner).is_err());
    assert_eq!(fs::read_dir(folder.media(owner))?.count(), 1);
    Ok(())
}

#[test]
fn occupied_public_name_is_never_replaced() -> Result<()> {
    let folder = Folder::new()?;
    let owner = ProjectId::new();
    let mut dest = Destination::new(&folder.project(), owner, "Grain collision-0.wav")?;
    let existing = folder.media(owner).join("Grain collision-0.wav");
    fs::write(&existing, b"existing audio")?;
    let (stage, mut writer) = dest.scratch()?;
    writer.write_all(b"new audio")?;
    drop(writer);
    publish(&stage, &mut dest, "collision")?;
    let path = PathBuf::from(dest.absolute()?);
    drop(stage);
    assert_ne!(path, existing);
    assert_eq!(fs::read(existing)?, b"existing audio");
    assert_eq!(fs::read(path)?, b"new audio");
    assert_eq!(fs::read_dir(folder.media(owner))?.count(), 3);
    Ok(())
}

#[test]
fn missing_project_and_occupied_family_directory_fail_closed() -> Result<()> {
    let folder = Folder::new()?;
    let owner = ProjectId::new();
    assert!(
        write(
            voice(0.5)?,
            RATE,
            &[NOTE],
            &folder.0.join("Absent.rizz"),
            owner
        )
        .is_err()
    );
    let occupied = folder.media(owner);
    fs::write(&occupied, b"reserved")?;
    assert!(write(voice(0.5)?, RATE, &[NOTE], &folder.project(), owner).is_err());
    assert_eq!(fs::read(occupied)?, b"reserved");
    Ok(())
}

#[cfg(unix)]
#[test]
fn redirected_folder_and_swapped_print_are_rejected_even_with_identical_bytes() -> Result<()> {
    use std::os::unix::fs::symlink;
    let folder = Folder::new()?;
    let owner = ProjectId::new();
    let dir = folder.media(owner);
    let external = Folder::new()?;
    symlink(&external.0, &dir)?;
    assert!(write(voice(0.5)?, RATE, &[NOTE], &folder.project(), owner).is_err());
    assert_eq!(fs::read_dir(&external.0)?.count(), 1);
    fs::remove_file(&dir)?;
    let printed = write(voice(0.5)?, RATE, &[NOTE], &folder.project(), owner)?;
    let path = printed.import_path()?.to_owned();
    let original = external.0.join("Original.wav");
    fs::rename(&path, &original)?;
    fs::copy(&original, &path)?;
    assert!(printed.import_path().is_err());
    fs::remove_file(&path)?;
    symlink(&original, &path)?;
    assert!(printed.import_path().is_err());
    drop(printed);
    assert!(path.is_symlink());
    assert!(original.is_file());
    Ok(())
}
