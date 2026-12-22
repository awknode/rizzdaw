use super::*;
use crate::workspace_ui::{Host, Intent};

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

#[test]
fn prints_require_a_saved_project_and_never_replace_an_occupied_path() -> Result<()> {
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let path = folder.path().join("Test.rizz");
    assert!(print_dir(&path).is_err());
    fs::write(&path, b"project")?;
    let occupied = folder.path().join("Grain Prints");
    fs::write(&occupied, b"reserved")?;
    assert!(print_dir(&path).is_err());
    assert_eq!(fs::read(&occupied)?, b"reserved");
    fs::remove_file(&occupied)?;
    let dir = print_dir(&path)?;
    assert_eq!(dir, occupied.canonicalize()?);
    assert_eq!(print_dir(&path)?, dir);
    Ok(())
}

fn selected_project() -> Result<Studio> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/afterglow/Afterglow.rizz.json");
    let mut s = Studio::new(crate::Score::load(&path, true)?);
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
