use super::*;
use crate::Score;
use std::{path::Path, sync::Arc};

fn neighboring_wav(path: &Path) -> anyhow::Result<()> {
    let mut wav = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )?;
    for i in 0..44_100 {
        wav.write_sample(if i % 100 < 50 { 4096_i16 } else { -4096 })?;
    }
    wav.finalize()?;
    Ok(())
}

#[test]
fn neighboring_wav_and_pattern_prints_are_not_capture_sources() -> anyhow::Result<()> {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let path = Controller::create(&dir.path().join("Song.rizz"))?;
    neighboring_wav(&dir.path().join("Source.wav"))?;
    let mut ctl = Controller::open(path, true)?;
    ctl.add_forge_track("Gold Finch")?;
    let rack = ctl.add_drum_track()?;
    ctl.clear_drum_steps(rack)?;
    let mut s = Studio::new(Score::load(&ctl.save_copy()?, true)?);
    let before = s.song.doc().clone();
    let selection = (s.track, s.clip);
    capture_audio(&mut s);
    assert_eq!((s.track, s.clip), selection);
    assert!(!mounted(&s, Panel::Audio));
    assert!(s.notice.contains("no usable audio clip") && s.notice.contains("Import"));
    assert!(Arc::ptr_eq(&before, s.song.doc()));
    Ok(())
}

#[test]
fn saved_import_opens_real_waveform_without_a_forge_track() -> anyhow::Result<()> {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let path = Controller::create(&dir.path().join("Song.rizz"))?;
    let wav = dir.path().join("Source.wav");
    neighboring_wav(&wav)?;
    let mut ctl = Controller::open(path, true)?;
    let track = ctl.project().tracks()[0].id();
    ctl.import_audio(&wav, track, 3840)?;
    let first = ctl.import_audio(&wav, track, 0)?;
    let mut s = Studio::new(Score::load(&ctl.save_copy()?, true)?);
    s.select_clip(0, 1);
    s.layout.float_editor = true;
    s.layout.bottom_open = false;
    let before = s.song.doc().clone();
    capture_audio(&mut s);
    assert!(mounted(&s, Panel::Audio));
    assert_eq!(before.tracks()[s.track].clips()[s.clip].id(), first);
    assert!(Arc::ptr_eq(&before, s.song.doc()));
    assert!(!s.song.ctl.undo_stack().is_dirty());
    let mut rt = rune::Runtime::new(s, crate::view, (1600., 960.), rune::Env::new(true, 1.));
    rt.frame(0.);
    rt.settle_all();
    assert!(rt.find("audio-wave").is_some());
    assert!(rt.find("audio-unavailable").is_none());
    Ok(())
}
