use super::*;
use crate::{AppOptions, AppPaths, Session};
use rizz_core::{Db, FadeShape};
use std::time::{Duration, Instant};

fn tone() -> Vec<f32> {
    (0..48000)
        .map(|i| (std::f32::consts::TAU * 440. * i as f32 / 48000.).sin() * 0.5)
        .collect()
}

#[test]
fn duration_and_pitch_are_independent_and_channels_stay_linked() {
    let left = tone();
    let right = left.iter().map(|x| -x).collect();
    let source = DecodedBuffer::new(vec![left, right], 48000).unwrap();
    for (length, shift, hz) in [
        (24000, 0, 440.),
        (96000, 0, 440.),
        (48000, 12, 880.),
        (48000, -12, 220.),
        (72000, 7, 659.26),
    ] {
        let channels = render::process(&source, 0, 48000, length, shift).unwrap();
        assert_eq!(channels[0].len(), length);
        assert!(
            channels[0]
                .iter()
                .zip(&channels[1])
                .all(|(l, r)| (l + r).abs() < 1e-5)
        );
        let body = &channels[0][2400..length - 2400];
        let cycles = body.windows(2).filter(|w| w[0] <= 0. && w[1] > 0.).count();
        let frequency = cycles as f64 * 48000. / body.len() as f64;
        assert!(
            (frequency - hz).abs() < 3.,
            "{length}, {shift}: {frequency} Hz"
        );
        assert!(body.iter().map(|x| x * x).sum::<f32>() / body.len() as f32 > 0.10);
    }
}

fn settle(s: &mut Session) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while s.media.pending() > 0 || s.is_saving() {
        s.tick().unwrap();
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(3));
    }
}

fn fixture() -> (rizzdaw_cli::Staging, Session, Stretch) {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut session = Session::new(&AppOptions {
        null_audio: true,
        paths: Some(AppPaths::under(dir.path())),
        ..Default::default()
    })
    .unwrap();
    let path = dir.path().join("source.wav");
    let mut samples = vec![-0.75; 44100];
    samples[11025..33075].fill(0.375);
    write(fs::File::create_new(&path).unwrap(), 44100, &[samples]).unwrap();
    session
        .apply(ModelAction::ImportFiles {
            paths: vec![path],
            track: None,
            at_ticks: 960,
        })
        .unwrap();
    settle(&mut session);
    let track = session.document().tracks()[0].id();
    let media = session.document().tracks()[0].clips()[0].media();
    let id = ClipId::new();
    let clip = Clip::new(id, media, Ticks(960), Ticks(960))
        .unwrap()
        .with_source_offset(Samples(11025))
        .unwrap()
        .with_gain_db(Db::new(-6.).unwrap())
        .unwrap()
        .with_fades(Ticks(240), Ticks(720), FadeShape::Linear)
        .unwrap()
        .with_color(Some(Rgb::new(12, 34, 56)))
        .with_name("Trimmed")
        .with_passthrough(Passthrough::from_json(r#"{"future":1}"#));
    for clip in [clip.clone(), clip.with_id(ClipId::new())] {
        session
            .apply(ModelAction::Edit(EditCommand::AddClip { track, clip }))
            .unwrap();
    }
    (
        dir,
        session,
        Stretch {
            clip: id,
            percent: 150,
            semitones: 0,
        },
    )
}

#[test]
fn worker_replaces_only_trimmed_audio_in_one_undoable_persistent_edit() {
    let (dir, mut s, request) = fixture();
    let path = dir.path().join("source.wav");
    let source = fs::read(&path).unwrap();
    let before = s.document().clone();
    let history = s.undo_len();
    s.stretch(request).unwrap();
    assert!(s.stretch(request).is_err());
    assert_eq!(s.document(), &before);
    settle(&mut s);
    assert_eq!(s.undo_len(), history + 1);
    assert_eq!(s.undo_label().as_deref(), Some("Stretch & pitch"));
    let after = s.document().clone();
    let clips = after.tracks()[0].clips();
    let old = before.tracks()[0].clips();
    assert_eq!(clips[0], old[0]);
    assert_eq!(clips[2], old[2]);
    let clip = &clips[1];
    assert_eq!(clip.id(), request.clip);
    assert_eq!(clip.start(), Ticks(960));
    assert_eq!(clip.length(), Ticks(1440));
    assert_eq!(clip.source_offset(), Samples::ZERO);
    assert_eq!(clip.fade_in(), Ticks(360));
    assert_eq!(clip.fade_out(), Ticks(1080));
    assert_eq!(clip.fade_shape(), FadeShape::Linear);
    assert_eq!(clip.name(), "Trimmed");
    assert_eq!(clip.color(), old[1].color());
    assert_eq!(clip.gain_db().get(), -6.);
    assert_eq!(clip.passthrough(), old[1].passthrough());
    assert_eq!(after.media().len(), 2);
    assert_ne!(clip.media(), old[1].media());
    let native = s.audio.cache.native(clip.media()).unwrap();
    assert_eq!(native.sample_rate(), 44100);
    assert_eq!(native.frames(), 33075);
    assert!(native.channel(0).iter().all(|x| *x == 0.375));
    assert_eq!(fs::read(path).unwrap(), source);
    s.apply(ModelAction::Undo).unwrap();
    assert_eq!(s.document(), &before);
    s.apply(ModelAction::Redo).unwrap();
    assert_eq!(s.document(), &after);
    let project = dir.path().join("song.rizz");
    s.save_as(&project).unwrap();
    settle(&mut s);
    s.open(project).unwrap();
    settle(&mut s);
    assert_eq!(s.audio.cache.native(clip.media()).unwrap(), native);
    assert_eq!(s.document().tracks()[0].clips()[1].media(), clip.media());
}

#[test]
fn stale_and_failed_renders_leave_no_media_or_undo_entry() {
    let (_dir, mut s, request) = fixture();
    s.stretch(request).unwrap();
    s.apply(ModelAction::Edit(EditCommand::SetClipGain {
        clip: request.clip,
        gain_db: Db::UNITY,
    }))
    .unwrap();
    let changed = s.document().clone();
    let history = s.undo_len();
    settle(&mut s);
    assert_eq!(s.document(), &changed);
    assert_eq!(s.undo_len(), history);
    assert_eq!(s.media.loaded_paths.len(), 1);
    let folder = s.paths.local.join("Prints");
    fs::remove_dir(&folder).unwrap();
    fs::write(folder, "not a directory").unwrap();
    s.stretch(request).unwrap();
    settle(&mut s);
    assert_eq!(s.document(), &changed);
    assert_eq!(s.undo_len(), history);
    assert_eq!(s.media.loaded_paths.len(), 1);
}
