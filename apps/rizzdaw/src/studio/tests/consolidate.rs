use super::*;
use rizz_ui::model::Selection;

fn group(s: &mut Session, ids: &[ClipId]) {
    let track = s
        .document()
        .tracks()
        .iter()
        .find(|t| t.clip(ids[0]).is_some())
        .unwrap()
        .id();
    s.apply(ModelAction::Select(Selection {
        track: Some(track),
        clips: ids.to_vec(),
    }))
    .unwrap();
}

fn run(s: &mut Session) -> Result<(), String> {
    s.apply(ModelAction::Command(CommandId::Consolidate))
        .map(|_| ())
}

#[test]
fn trimmed_midi_with_gap_reopens_in_roll_and_undo_restores_both_clips() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    settle(&mut s, &mut studio);
    studio.switch(Some(Tab::Midi));
    note(&mut studio, 60);
    studio.submit_midi(&mut s, false).unwrap();
    settle(&mut s, &mut studio);
    let first = s.selection().clips[0];
    let second = ClipId::new();
    s.apply(ModelAction::Edit(EditCommand::DuplicateClips {
        clips: vec![first],
        new_ids: vec![second],
    }))
    .unwrap();
    s.apply(ModelAction::Edit(EditCommand::TrimClip {
        clip: first,
        edge: TrimEdge::End,
        delta: Ticks(-2880),
    }))
    .unwrap();
    s.apply(ModelAction::Edit(EditCommand::TrimClip {
        clip: second,
        edge: TrimEdge::Start,
        delta: Ticks(480),
    }))
    .unwrap();
    group(&mut s, &[second, first]);
    let before = s.document().clone();
    let undo = s.undo_len();
    run(&mut s).unwrap();
    assert!(run(&mut s).is_err());
    settle(&mut s, &mut studio);
    assert_eq!(s.undo_len(), undo + 1, "{:?}", s.notices);
    assert_eq!(s.undo_label().as_deref(), Some("Consolidate clips"));
    assert_eq!(s.selection().clips.len(), 1);
    let merged = clip(&s, s.selection().clips[0]);
    assert_eq!((merged.start(), merged.length()), (Ticks(0), Ticks(7680)));
    assert_eq!(
        s.document()
            .track(s.selection().track.unwrap())
            .unwrap()
            .clips()
            .len(),
        1
    );
    studio.follow_clip(&mut s);
    assert!(studio.can_update(&s));
    assert_eq!(
        studio.midi.notes(),
        [(0, 960, 60, 112), (4320, 960, 60, 112)]
    );
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(s.document(), &before));
    s.apply(ModelAction::Redo).unwrap();
    let path = case.0.join("joined.rizz");
    s.save_as(&path).unwrap();
    settle(&mut s, &mut studio);
    s.open(&path).unwrap();
    settle(&mut s, &mut studio);
    select(&mut s, merged.id());
    studio.follow_clip(&mut s);
    assert!(studio.can_update(&s));
    assert_eq!(
        studio.midi.notes(),
        [(0, 960, 60, 112), (4320, 960, 60, 112)]
    );
}

#[test]
fn split_held_note_rejoins_once_and_incompatible_selections_do_nothing() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    settle(&mut s, &mut studio);
    studio.switch(Some(Tab::Midi));
    note(&mut studio, 61);
    studio.submit_midi(&mut s, false).unwrap();
    settle(&mut s, &mut studio);
    assert!(run(&mut s).is_err());
    let first = s.selection().clips[0];
    let track = s.selection().track.unwrap();
    let second = ClipId::new();
    s.apply(ModelAction::Edit(EditCommand::SplitClip {
        clip: first,
        at: Ticks(960),
        new_id: second,
    }))
    .unwrap();
    let extra = ClipId::new();
    let tail = Clip::new(extra, clip(&s, first).media(), Ticks(3840), Ticks(960)).unwrap();
    s.apply(ModelAction::Edit(EditCommand::AddClip {
        track,
        clip: tail,
    }))
    .unwrap();
    let original = s.document().clone();
    group(&mut s, &[first, extra]);
    assert!(run(&mut s).unwrap_err().contains("unselected"));
    group(&mut s, &[second, extra]);
    assert!(run(&mut s).unwrap_err().contains("compatible"));
    assert!(Arc::ptr_eq(s.document(), &original));
    assert!(!s.media.importing());
    group(&mut s, &[first, second]);
    run(&mut s).unwrap();
    settle(&mut s, &mut studio);
    studio.follow_clip(&mut s);
    assert!(studio.can_update(&s));
    assert_eq!(studio.midi.notes(), [(0, 1440, 61, 112)]);
    assert!(s.document().track(track).unwrap().clip(extra).is_some());
}

#[test]
fn audio_print_is_dry_stereo_with_silence_and_cancel_is_atomic() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    settle(&mut s, &mut studio);
    let rate = s.engine().sample_rate;
    let path = case.0.join("source.wav");
    std::fs::create_dir_all(&case.0).unwrap();
    let mut frames = vec![[0.25, -0.5]; rate as usize / 2];
    frames[rate as usize / 4..].fill([-0.75, 0.125]);
    write_print(&path, &frames, rate).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    s.apply(ModelAction::ImportFiles {
        paths: vec![path.clone()],
        track: None,
        at_ticks: 960,
    })
    .unwrap();
    settle(&mut s, &mut studio);
    let first = clip(&s, s.selection().clips[0]);
    let track = s.selection().track.unwrap();
    let second = ClipId::new();
    let tail = Clip::new(second, first.media(), Ticks(2400), Ticks(480))
        .unwrap()
        .with_source_offset(Samples(i64::from(rate / 4)))
        .unwrap();
    s.apply(ModelAction::Edit(EditCommand::AddClip {
        track,
        clip: tail,
    }))
    .unwrap();
    group(&mut s, &[second, first.id()]);
    let before = s.document().clone();
    run(&mut s).unwrap();
    select(&mut s, second);
    settle(&mut s, &mut studio);
    assert!(Arc::ptr_eq(s.document(), &before));
    assert_eq!(s.selection().clips, [second]);
    group(&mut s, &[first.id(), second]);
    run(&mut s).unwrap();
    settle(&mut s, &mut studio);
    assert_eq!(s.selection().clips.len(), 1, "{:?}", s.notices);
    let merged = clip(&s, s.selection().clips[0]);
    assert_eq!((merged.start(), merged.length()), (Ticks(960), Ticks(1920)));
    assert_ne!(merged.media(), first.media());
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    let out = s.audio.cache.get(merged.media(), rate).unwrap();
    assert_eq!(out.frames(), rate as usize);
    for (i, expected) in [
        (0, [0.25, -0.5]),
        (rate / 2, [0., 0.]),
        (3 * rate / 4, [-0.75, 0.125]),
    ] {
        for (ch, value) in expected.into_iter().enumerate() {
            assert!((out.channel(ch)[i as usize] - value).abs() < 1e-6);
        }
    }
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(s.document(), &before));
}
