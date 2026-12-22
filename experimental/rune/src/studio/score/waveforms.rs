//! The Arrange footer reads `Score::peaks.len()` directly. Exercise the same
//! projection on a warm edit and a cold load, with real verified WAVs.
use super::*;
use rizzdaw_cli::Staging;

fn import(song: &mut Score, amplitude: i16, start: i64) -> anyhow::Result<ClipId> {
    let path = song
        .ctl
        .source()
        .with_file_name(format!("tone-{amplitude}.wav"));
    let mut wav = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )?;
    for i in 0..12_000 {
        wav.write_sample(if i % 32 < 16 { amplitude } else { -amplitude })?;
    }
    wav.finalize()?;
    let track = song.doc().tracks()[0].id();
    song.ctl.import_audio(&path, track, start)
}

#[test]
fn gold_finch_first_note_preserves_three_audio_waveforms_across_reopen() -> anyhow::Result<()> {
    let dir = Staging::new(&std::env::temp_dir())?;
    let path = Controller::create(&dir.path().join("Arrangement.rizz"))?;
    let mut song = Score::load(&path, true)?;
    import(&mut song, 4096, 0)?;
    import(&mut song, 8192, 3840)?;
    import(&mut song, 16384, 7680)?;
    let forge = song.ctl.add_forge_track("Gold Finch")?;
    song.reindex();
    let starter = &song.doc().track(forge).unwrap().clips()[0];
    let fallback = starter.media();
    assert!(song.events(starter).is_empty());
    assert!(song.ctl.native_audio(fallback).is_some());
    assert_eq!(song.clips, 4);
    assert_eq!(song.peaks.len(), 3);
    assert!(!song.peaks.contains_key(&fallback));
    for (clip, level) in song.doc().tracks()[0]
        .clips()
        .iter()
        .zip([0.125, 0.25, 0.5])
    {
        let wave = &song.peaks[&clip.media()];
        assert_eq!(wave.frames(), 12_000);
        let (lo, hi) = wave.levels()[0].min_max(0, 0).unwrap();
        assert!((lo + level).abs() < 0.0001 && (hi - level).abs() < 0.0001);
    }
    let expected = song.peaks.clone();
    let empty = song.ctl.save_copy()?;
    drop(song);

    let mut song = Score::load(&empty, true)?;
    assert_eq!(song.peaks, expected);
    let clip = song.doc().track(forge).unwrap().clips()[0].clone();
    assert!(song.events(&clip).is_empty());
    song.ctl.insert_note(&clip, 0, 60, 240, 100)?;
    song.reindex();
    assert_eq!(song.peaks, expected);
    assert!(song.ctl.undo()?);
    song.reindex();
    assert_eq!(song.peaks, expected);
    assert!(song.events(&clip).is_empty());
    assert!(song.ctl.redo()?);
    song.reindex();
    assert_eq!(song.peaks, expected);
    let edited = song.ctl.save_copy()?;
    drop(song);

    let reopened = Score::load(&edited, true)?;
    let pattern = &reopened.doc().track(forge).unwrap().clips()[0];
    assert_eq!(pattern.media(), fallback);
    assert!(reopened.ctl.native_audio(fallback).is_some());
    assert_eq!(reopened.events(pattern).len(), 1);
    assert_eq!(reopened.events(pattern)[0].key, 60);
    assert_eq!(reopened.peaks, expected);
    Ok(())
}

#[test]
fn last_audio_reference_controls_count_and_undo_reuses_peaks() -> anyhow::Result<()> {
    let dir = Staging::new(&std::env::temp_dir())?;
    let path = Controller::create(&dir.path().join("Shared.rizz"))?;
    let mut song = Score::load(&path, true)?;
    let original = import(&mut song, 8192, 0)?;
    let copy = song.ctl.duplicate_clip(original)?;
    let rack = song.ctl.add_drum_track()?;
    song.ctl.clear_drum_steps(rack)?;
    song.reindex();
    let media = song.doc().tracks()[0].clips()[0].media();
    assert_eq!(song.peaks.len(), 1);
    let peaks = song.peaks[&media].clone();
    song.ctl.delete_clip(original)?;
    song.reindex();
    assert!(Arc::ptr_eq(&song.peaks[&media], &peaks));
    song.ctl.delete_clip(copy)?;
    song.reindex();
    assert!(song.peaks.is_empty());
    assert!(song.ctl.undo()?);
    song.reindex();
    assert!(Arc::ptr_eq(&song.peaks[&media], &peaks));
    assert!(song.ctl.redo()?);
    song.reindex();
    assert!(song.peaks.is_empty());
    assert!(Score::load(&song.ctl.save_copy()?, true)?.peaks.is_empty());
    Ok(())
}
