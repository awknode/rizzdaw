use super::*;
use crate::workspace_ui::{Host, Intent};
use std::fs;

#[test]
fn phrase_preserves_rests_and_rounds_absolute_beat_edges() -> Result<()> {
    let phrase = notes("- 60 64 - 67", 48_000, 120.)?;
    assert_eq!(
        phrase
            .iter()
            .map(|n| (n.pitch, n.start, n.end))
            .collect::<Vec<_>>(),
        [
            (60, 24_000, 48_000),
            (64, 48_000, 72_000),
            (67, 96_000, 120_000)
        ]
    );
    let uneven = notes("36 84 60", 44_100, 123.)?;
    assert_eq!(uneven[2].end, 64_537);
    for rejected in ["", "- -", "60 x 62", "35", "85", "440", "0"] {
        assert!(notes(rejected, 48_000, 120.).is_err());
    }
    assert!(notes(&"60 ".repeat(60), 48_000, 120.).is_ok());
    assert!(notes(&"60 ".repeat(61), 48_000, 120.).is_err());
    assert!(notes(&"60 ".repeat(65), 48_000, 180.).is_err());
    Ok(())
}

fn selected_project() -> Result<Studio> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/afterglow/Afterglow.rizz.json");
    mount(crate::Score::load(&path, true)?)
}

fn mount(song: crate::Score) -> Result<Studio> {
    let mut s = Studio::new(song);
    s.switch(crate::Page::Arrange);
    s.layout = Default::default();
    s.select_clip(0, 0);
    workspace::open(&mut s);
    s.emit(Intent::ActivateTab {
        tab: workspace::Panel::Grains.key().into(),
    });
    assert!(workspace::mounted(&s, workspace::Panel::Grains));
    let reference = s.grain_panel.revision;
    start(&mut s, reference, false)?;
    start(&mut s, reference, true)?;
    assert!(!s.grain_panel.instrument.busy());
    project::request(&mut s);
    let until = Instant::now() + Duration::from_secs(15);
    while s.grain_panel.loader.waiting() {
        project::poll(&mut s);
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(s)
}

fn print_fixture(root: &Path) -> Result<Studio> {
    let path = crate::Controller::create(&root.join("Song.rizz"))?;
    let mut song = crate::Score::load(&path, true)?;
    let source = root.join("Source.wav");
    let mut wav = hound::WavWriter::create(
        &source,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )?;
    for _ in 0..48_000 {
        wav.write_sample(2048_i16)?;
    }
    wav.finalize()?;
    let track = song.doc().tracks()[0].id();
    song.ctl.import_audio(&source, track, 0)?;
    song.reindex();
    let mut s = mount(song)?;
    s.grain_panel.instrument.phrase.text = "60".into();
    Ok(s)
}

fn print_job(s: &mut Studio) -> Result<Job> {
    let revision = s.grain_panel.revision;
    start(s, revision, true)?;
    s.grain_panel
        .instrument
        .job
        .take()
        .context("Missing print job")
}

#[test]
fn fresh_studio_tap_sounds_about_50_ms_into_the_gate() -> Result<()> {
    // The constant crop isolates onset from silence in the source. Use the
    // actual keys worker so a panel override of the pack density is covered.
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let mut s = print_fixture(folder.path())?;
    let revision = s.grain_panel.revision;
    start(&mut s, revision, false)?;
    let job = s.grain_panel.instrument.job.take().unwrap();
    let Output::Prepared(mut voice) = job.handle.join().unwrap()? else {
        anyhow::bail!("Expected a prepared keys voice");
    };
    let rate = f64::from(job.stamp.rate);
    let frames = (GATE.as_secs_f64() * rate).round() as usize;
    let (mut left, mut right) = (vec![0.; frames], vec![0.; frames]);
    voice.note_on(60, VELOCITY);
    voice.render(&mut left, &mut right);
    let first = left
        .iter()
        .position(|&x| x.abs() > 1e-6)
        .context("Silent until key release")?;
    let ms = first as f64 * 1000. / rate;
    assert!((49.0..=51.0).contains(&ms), "First signal at {ms} ms");
    Ok(())
}

#[test]
fn printed_wav_imports_from_family_folder_at_captured_playhead() -> Result<()> {
    use rizzdaw_rune::controller::BrowserImportPoll;
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let mut s = print_fixture(folder.path())?;
    let legacy = folder.path().join("Grain Prints");
    fs::write(&legacy, b"reserved")?;
    let before = s.song.doc().clone();
    s.position = 1920;
    let job = print_job(&mut s)?;
    s.position = 7680;
    finish(&mut s, job)?;
    let until = Instant::now() + Duration::from_secs(15);
    let done = loop {
        match s.song.ctl.poll_browser_import() {
            BrowserImportPoll::Running => {
                assert!(Instant::now() < until);
                std::thread::sleep(Duration::from_millis(5));
            }
            BrowserImportPoll::Finished(result) => break result.map_err(anyhow::Error::msg)?,
            BrowserImportPoll::None => anyhow::bail!("No import: {}", s.notice),
        }
    };
    assert!(done.created_track);
    let clip = s
        .song
        .doc()
        .track(done.track)
        .unwrap()
        .clip(done.clip)
        .unwrap();
    assert_eq!(clip.start().get(), 1920);
    let media = &s.song.doc().media()[&clip.media()];
    let rel = media.path_relative().unwrap();
    assert!(rel.starts_with(&format!("Rune Media {}/Grain ", before.meta().id)));
    assert_eq!(done.path, folder.path().join(rel).canonicalize()?);
    assert_eq!(fs::read(legacy)?, b"reserved");
    assert!(s.song.ctl.undo()?);
    assert!(std::sync::Arc::ptr_eq(s.song.doc(), &before));
    assert!(done.path.is_file());
    Ok(())
}

#[test]
fn stale_print_discloses_kept_wav_and_skips_import() -> Result<()> {
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let mut s = print_fixture(folder.path())?;
    let job = print_job(&mut s)?;
    super::super::interrupt(&mut s);
    finish(&mut s, job)?;
    assert!(s.notice.contains("Rune Media") && s.notice.contains("target changed, import skipped"));
    assert!(!s.song.ctl.browser_import_active());
    let dir = folder
        .path()
        .join(format!("Rune Media {}", s.song.doc().meta().id));
    assert_eq!(fs::read_dir(dir)?.count(), 2); // owner and completed print
    Ok(())
}

#[test]
fn replaced_output_between_worker_and_handoff_never_starts_browser_import() -> Result<()> {
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let mut s = print_fixture(folder.path())?;
    let job = print_job(&mut s)?;
    let until = Instant::now() + Duration::from_secs(15);
    while !job.handle.is_finished() {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
    let dir = folder
        .path()
        .join(format!("Rune Media {}", s.song.doc().meta().id));
    let output = fs::read_dir(dir)?
        .filter_map(|item| item.ok().map(|e| e.path()))
        .find(|p| p.extension().is_some_and(|ext| ext == "wav"))
        .context("Missing published grain WAV")?;
    fs::rename(&output, folder.path().join("Moved.wav"))?;
    fs::copy(folder.path().join("Source.wav"), &output)?;
    assert!(
        finish(&mut s, job)
            .unwrap_err()
            .to_string()
            .contains("import skipped")
    );
    assert!(!s.song.ctl.browser_import_active());
    assert_eq!(
        fs::read(output)?,
        fs::read(folder.path().join("Source.wav"))?
    );
    Ok(())
}

#[test]
fn replaced_source_after_crop_selection_cannot_print_or_import() -> Result<()> {
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let mut s = print_fixture(folder.path())?;
    fs::write(folder.path().join("Source.wav"), b"replaced")?;
    let job = print_job(&mut s)?;
    assert!(finish(&mut s, job).is_err());
    assert!(!s.song.ctl.browser_import_active());
    assert!(
        !folder
            .path()
            .join(format!("Rune Media {}", s.song.doc().meta().id))
            .exists()
    );
    Ok(())
}

#[test]
fn reference_is_inert_and_superseded_preparation_never_installs() -> Result<()> {
    let mut s = selected_project()?;
    let revision = s.grain_panel.revision;
    assert!(!s.grain_panel.instrument.busy());
    start(&mut s, revision, false)?;
    let first = s
        .grain_panel
        .instrument
        .job
        .as_ref()
        .unwrap()
        .handle
        .thread()
        .id();
    start(&mut s, revision, false)?;
    let mut job = s.grain_panel.instrument.job.take().unwrap();
    assert_eq!(first, job.handle.thread().id());
    assert!(job.stamp.current(&s));
    job.stamp.rate += 1;
    assert!(!job.stamp.current(&s));
    job.stamp.rate -= 1;
    let original = s.session_id;
    s.session_id = rizz_core::ProjectId::new();
    assert!(!job.stamp.current(&s));
    s.session_id = original;
    assert!(job.stamp.current(&s));
    super::super::interrupt(&mut s);
    assert!(!job.stamp.current(&s));
    finish(&mut s, job)?;
    assert!(s.grain_panel.instrument.ready.is_none());
    assert!(s.grain_panel.instrument.gate.is_none());
    Ok(())
}

#[test]
fn preparation_is_silent_and_a_tap_expires_without_key_up() -> Result<()> {
    let mut s = selected_project()?;
    let revision = s.grain_panel.revision;
    start(&mut s, revision, false)?;
    let job = s.grain_panel.instrument.job.take().unwrap();
    finish(&mut s, job)?;
    assert!(ready(&s));
    assert!(s.grain_panel.instrument.gate.is_none());
    play(&mut s, revision, 60)?;
    let (pitch, deadline) = s.grain_panel.instrument.gate.as_mut().unwrap();
    assert_eq!(*pitch, 60);
    *deadline = Instant::now();
    let mut rt = rune::Runtime::new(s, crate::view, (1440., 900.), rune::Env::new(true, 1.));
    rt.update(|s, tx| {
        poll(s, tx);
    });
    assert!(rt.state.grain_panel.instrument.gate.is_none());
    assert!(ready(&rt.state));
    play(&mut rt.state, revision, 67)?;
    rt.state.select_clip(0, 1);
    project::poll(&mut rt.state);
    assert!(rt.state.grain_panel.instrument.ready.is_none());
    assert!(rt.state.grain_panel.instrument.gate.is_none());
    Ok(())
}
