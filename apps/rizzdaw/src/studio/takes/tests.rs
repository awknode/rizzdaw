use super::*;
use rizz_ui::model::ModelAction;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn setup() -> (rizzdaw_cli::Staging, Session, Studio) {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut session = Session::new(&crate::AppOptions {
        paths: Some(crate::AppPaths::under(dir.path())),
        null_audio: true,
        ..Default::default()
    })
    .unwrap();
    let mut studio = Studio::default();
    settle(&mut session, &mut studio);
    (dir, session, studio)
}

fn settle(session: &mut Session, studio: &mut Studio) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        session.tick().unwrap();
        studio.poll(session);
        if !session.busy() && !studio.busy() {
            return;
        }
        assert!(Instant::now() < deadline, "{}", studio.status);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wav(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    let mut writer = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for _ in 0..48000 {
        writer.write_sample(0.1f32).unwrap();
    }
    writer.finalize().unwrap();
    path
}

#[test]
fn cursor_take_then_overdub_keeps_original_and_undo_restores_both_snapshots() {
    let (dir, mut s, mut studio) = setup();
    let tracks = s.doc().tracks.len();
    let history = s.undo_len();
    studio.arm_take(&mut s, None);
    let ready = studio.take_view(&s).unwrap();
    assert_eq!(ready.phase, "Ready");
    assert!(ready.peaks.is_empty());
    assert_eq!(ready.target.track, None);
    assert_eq!(s.undo_len(), history);
    studio.latch_take(&s, ready.target);
    studio.finished(
        &mut s,
        Ok((wav(dir.path(), "original.wav"), ready.target.at)),
        true,
    );
    settle(&mut s, &mut studio);
    assert_eq!(s.doc().tracks.len(), tracks + 1);
    let original = s.doc().tracks[tracks].clips[0].id;
    assert_eq!(s.doc().tracks[tracks].name, "Take 1");
    assert_eq!(s.doc().tracks[tracks].clips[0].name, "Take 1");
    let target = TakeTarget {
        track: Some(s.doc().tracks[tracks].id),
        at: 480,
    };
    studio.arm_take(&mut s, Some(target));
    assert_eq!(studio.take_target(&s), target);
    studio.latch_take(&s, target);
    studio.arm_take(&mut s, None);
    studio.switch(None);
    studio.reset_take();
    assert_eq!(studio.take_view(&s).unwrap().target, target);
    // Writer's offset-adjusted tick, rather than the request or current cursor.
    studio.finished(&mut s, Ok((wav(dir.path(), "overdub.wav"), 420)), true);
    let importing = studio.take_view(&s).unwrap();
    assert_eq!(importing.phase, "Importing");
    assert_eq!(importing.target.at, 420);
    settle(&mut s, &mut studio);
    assert!(studio.take_view(&s).is_none());
    assert_eq!(s.doc().tracks.len(), tracks + 1);
    let clips = &s.doc().tracks[tracks].clips;
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[0].id, original);
    assert_eq!(clips[1].start, 420);
    assert_eq!(clips[1].name, "Overdub 1");
    assert_eq!(s.undo_len(), history + 2);
    s.apply(ModelAction::Undo).unwrap();
    settle(&mut s, &mut studio);
    assert_eq!(s.doc().tracks[tracks].clips.len(), 1);
    assert_eq!(s.doc().tracks[tracks].clips[0].id, original);
    s.apply(ModelAction::Undo).unwrap();
    settle(&mut s, &mut studio);
    assert_eq!(s.doc().tracks.len(), tracks);
}

#[test]
fn multi_pass_stacks_all_complete_lanes_and_review_never_inherits_an_overdub() {
    let (dir, mut s, mut studio) = setup();
    let first = wav(dir.path(), "Take-1.wav");
    let last = wav(dir.path(), "Take-2.wav");
    studio.arm_take(&mut s, None);
    studio.latch_take(&s, studio.take_target(&s));
    studio.recorder.simulate_passes(&first);
    let tracks = s.doc().tracks.len();
    settle(&mut s, &mut studio);
    assert_eq!(studio.last_take, Some(last));
    assert_eq!(s.doc().tracks.len(), tracks + 1);
    let lanes = &s.doc().tracks[tracks].clips;
    assert_eq!(lanes.len(), 2);
    assert_ne!(lanes[0].media_id, lanes[1].media_id);
    assert_eq!(lanes[0].start, lanes[1].start);
    assert_eq!(s.selection().clips, vec![lanes[1].id]);
    s.apply(ModelAction::Undo).unwrap();
    assert_eq!(s.doc().tracks.len(), tracks);
    s.apply(ModelAction::Redo).unwrap();
    let target = TakeTarget {
        track: Some(s.doc().tracks[tracks].id),
        at: 960,
    };
    studio.arm_take(&mut s, Some(target));
    studio.finished(&mut s, Ok((first, 0)), true);
    settle(&mut s, &mut studio);
    assert_eq!(s.doc().tracks.len(), tracks + 2);
    assert_eq!(s.doc().tracks[tracks].clips.len(), 2);
    assert_eq!(s.doc().tracks[tracks + 1].clips[0].start, 0);
}

#[test]
fn close_cancel_missing_lane_and_replacement_never_redirect() {
    let (dir, mut s, mut studio) = setup();
    let path = wav(dir.path(), "safe.wav");
    studio.finished(&mut s, Ok((path.clone(), 0)), true);
    settle(&mut s, &mut studio);
    let target = TakeTarget {
        track: s.selection().track,
        at: 960,
    };
    assert!(target.track.is_some());
    studio.arm_take(&mut s, Some(target));
    studio.switch(None);
    assert!(studio.take_view(&s).is_none());
    studio.switch(Some(Tab::Record));
    assert_eq!(studio.take_target(&s).track, None);
    studio.arm_take(&mut s, Some(target));
    studio.latch_take(&s, target);
    studio.finished(&mut s, Err::<(PathBuf, i64), _>("Canceled".into()), true);
    assert_eq!(studio.last_take, Some(path.clone()));
    assert_eq!(studio.take_target(&s).track, None);
    studio.arm_take(&mut s, Some(target));
    studio.latch_take(&s, target);
    s.apply(ModelAction::Undo).unwrap();
    assert!(studio.take_view(&s).is_none());
    studio.finished(&mut s, Ok((path.clone(), 960)), true);
    assert!(!s.media.importing());
    assert!(path.is_file());
    studio.arm_take(&mut s, None);
    studio.latch_take(&s, studio.take_target(&s));
    s.new_confirmed().unwrap();
    assert!(studio.take_view(&s).is_none());
    studio.finished(&mut s, Ok((path.clone(), 0)), true);
    settle(&mut s, &mut studio);
    assert!(path.is_file());
    assert!(studio.last_take.is_none());
    assert_eq!(s.undo_len(), 0);
}
