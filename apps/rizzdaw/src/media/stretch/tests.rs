use super::*;
use crate::{AppOptions, AppPaths, Session};
use rizz_core::{Db, FadeShape};
use rizz_ui::views::arrange::Stretch;
use std::time::{Duration, Instant};

mod native_range;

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
    // Cancellation can precede directory creation. Start with an empty
    // directory so remove_dir below always checks for orphaned output.
    let folder = s.paths.local.join("Prints");
    fs::create_dir_all(&folder).unwrap();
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
    fs::remove_dir(&folder).unwrap();
    fs::write(folder, "not a directory").unwrap();
    s.stretch(request).unwrap();
    settle(&mut s);
    assert_eq!(s.document(), &changed);
    assert_eq!(s.undo_len(), history);
    assert_eq!(s.media.loaded_paths.len(), 1);
}

#[test]
fn advanced_print_matches_preview_audio_and_undo_restores_original() {
    use rizz_media::stretch::{Marker, Mode};
    let (_dir, mut s, request) = fixture();
    let before = s.document().clone();
    let original = &before.tracks()[0].clips()[1];
    let edit = Edit::new(
        &before,
        request.clip,
        96. / before.tempo().get(),
        Transform {
            semitones: 1,
            cents: -25,
            reverse: true,
            mode: Mode::Beats,
            markers: vec![Marker {
                source: 500,
                destination: 400,
            }],
        },
    )
    .unwrap();
    let source = Native::Resident(s.audio.cache.native(original.media()).unwrap());
    let preview = edit.audio(&source, &|| true).unwrap();
    assert_eq!(preview[0].len(), 17640);
    let generation = s.paged_generation();
    s.media
        .print_stretch(
            edit,
            source,
            generation,
            s.paths.local.join("Prints"),
            &s.audio,
        )
        .unwrap();
    settle(&mut s);
    let printed = &s.document().tracks()[0].clips()[1];
    assert_eq!(printed.length(), Ticks(768));
    assert_eq!(printed.passthrough(), original.passthrough());
    assert_eq!(
        s.audio.cache.native(printed.media()).unwrap().channel(0),
        preview[0].as_slice()
    );
    s.apply(ModelAction::Undo).unwrap();
    assert_eq!(s.document(), &before);
}

#[test]
fn protected_payloads_are_rejected_even_when_the_version_is_unknown() {
    let (_dir, mut s, _) = fixture();
    let track = s.document().tracks()[0].id();
    let old = s.document().tracks()[0].clips()[1].clone();
    for key in [
        "org.rizzdaw.pattern",
        "org.rizzdaw.rack",
        "org.rizzdaw.comp.v1",
        "org.rizzdaw.crossfade.v1",
        rizz_ui::model::linked::KEY,
    ] {
        let id = ClipId::new();
        let data = serde_json::json!({(key): {"version": 999}});
        let clip = (*old)
            .clone()
            .with_id(id)
            .with_passthrough(Passthrough::from_json(data.to_string()));
        s.apply(ModelAction::Edit(EditCommand::AddClip { track, clip }))
            .unwrap();
        assert!(Edit::new(s.document(), id, 1.25, Transform::default()).is_err());
    }
}

fn scan_source(dir: &rizzdaw_cli::Staging) -> Native {
    use rizz_media::stream::{Selection, scan};
    let path = dir.path().join("source.wav");
    let Selection::Paged { source, .. } = scan(&path, 44_100, None, |_| true).unwrap() else {
        panic!("expected a verified paged source");
    };
    Native::Paged(source)
}

#[test]
fn paged_print_without_native_cache_matches_preview_and_is_undoable() {
    let (dir, mut s, request) = fixture();
    let before = s.document().clone();
    let id = before.tracks()[0].clips()[1].media();
    let edit = Edit::new(
        &before,
        request.clip,
        1.5,
        Transform {
            reverse: true,
            ..Default::default()
        },
    )
    .unwrap();
    let expected = edit
        .audio(
            &Native::Resident(s.audio.cache.native(id).unwrap()),
            &|| true,
        )
        .unwrap();
    s.audio.cache.evict(id);
    let source = scan_source(&dir);
    assert_eq!(edit.audio(&source, &|| true).unwrap(), expected);
    let generation = s.paged_generation();
    s.media
        .print_stretch(
            edit,
            source,
            generation,
            dir.path().join("Prints"),
            &s.audio,
        )
        .unwrap();
    settle(&mut s);
    let after = s.document().clone();
    let printed = &after.tracks()[0].clips()[1];
    assert_ne!(printed.media(), id);
    assert_eq!(printed.source_offset(), Samples::ZERO);
    assert_eq!(
        s.audio.cache.native(printed.media()).unwrap().channel(0),
        expected[0]
    );
    assert!(s.audio.cache.native(id).is_none());
    s.apply(ModelAction::Undo).unwrap();
    assert_eq!(s.document(), &before);
    s.apply(ModelAction::Redo).unwrap();
    assert_eq!(s.document(), &after);

    let project = dir.path().join("collected.rizz");
    s.save(crate::SaveKind::Collect, &project).unwrap();
    settle(&mut s);
    fs::remove_file(dir.path().join("source.wav")).unwrap();
    fs::remove_dir_all(dir.path().join("Prints")).unwrap();
    s.open(project).unwrap();
    settle(&mut s);
    assert!(s.media.missing.is_empty());
    assert_eq!(s.document().tracks()[0].clips()[1].media(), printed.media());
    assert_eq!(
        s.audio.cache.native(printed.media()).unwrap().channel(0),
        expected[0]
    );
    assert!(s.audio.cache.native(id).is_some());
}

#[test]
fn stale_generation_or_stop_rejects_even_a_finished_print() {
    for stop in [false, true] {
        let (dir, mut s, request) = fixture();
        let before = s.document().clone();
        let history = s.undo_len();
        let folder = dir.path().join("Prints");
        let edit = Edit::new(&before, request.clip, 1.5, Transform::default()).unwrap();
        let generation = s.paged_generation();
        s.media
            .print_stretch(
                edit,
                scan_source(&dir),
                generation,
                folder.clone(),
                &s.audio,
            )
            .unwrap();
        let worker = &s.media.loading.front().unwrap().worker;
        let deadline = Instant::now() + Duration::from_secs(10);
        while !worker.is_finished() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        if stop {
            s.media.stop_stretch();
        } else {
            s.media.refresh_stretch(&before, generation.wrapping_add(1));
        }
        // No tick: a gesture or an earlier verification batch can keep the
        // result queued indefinitely. Cancellation must release its owner now.
        let deadline = Instant::now() + Duration::from_secs(10);
        while s.media.stretch_workers.print.busy() {
            assert!(
                Instant::now() < deadline,
                "cancelled worker still waiting for publication"
            );
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(s.media.loading.len(), 1);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        settle(&mut s);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        assert_eq!(s.document(), &before);
        assert_eq!(s.undo_len(), history);
    }
}

#[test]
fn shared_reader_invalidation_after_render_prevents_commit() {
    use rizz_media::stream::{Error, PagePool};
    let (dir, mut s, request) = fixture();
    let before = s.document().clone();
    let mut editor = DocumentController::new(before.clone());
    let Native::Paged(source) = scan_source(&dir) else {
        unreachable!()
    };
    let edit = Edit::new(&before, request.clip, 1.5, Transform::default()).unwrap();
    let folder = dir.path().join("Prints");
    let generation = s.paged_generation();
    s.media
        .print_stretch(
            edit,
            Native::Paged(source.clone()),
            generation,
            folder.clone(),
            &s.audio,
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !s.media.loading.front().unwrap().worker.is_finished() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    // A different pool observes the changed binding after the print worker's
    // last successful read. No generation change or UI refresh intervenes.
    let (mut pool, _reader) = PagePool::new(1, 1).unwrap();
    fs::File::options()
        .write(true)
        .open(source.path())
        .unwrap()
        .set_len(0)
        .unwrap();
    assert!(matches!(pool.request(&source, 0), Err(Error::Changed)));
    assert_eq!(s.paged_generation(), generation);
    s.media.poll(&mut editor, &mut s.audio).unwrap();
    assert!(s.media.loading.is_empty());
    assert_eq!(editor.document(), &before);
    assert_eq!(editor.undo_len(), 0);
    assert_eq!(s.media.loaded_paths.len(), 1);
    settle(&mut s);
    assert_eq!(fs::read_dir(folder).unwrap().count(), 0);
}

#[test]
fn tempo_change_during_paged_render_leaves_only_the_tempo_edit() {
    let (dir, mut s, request) = fixture();
    let edit = Edit::new(s.document(), request.clip, 1.5, Transform::default()).unwrap();
    let generation = s.paged_generation();
    s.media
        .print_stretch(
            edit,
            scan_source(&dir),
            generation,
            dir.path().join("Prints"),
            &s.audio,
        )
        .unwrap();
    s.apply(ModelAction::SetTempo(132.)).unwrap();
    let changed = s.document().clone();
    let history = s.undo_len();
    settle(&mut s);
    assert_eq!(s.document(), &changed);
    assert_eq!(s.undo_len(), history);
    assert_eq!(s.media.loaded_paths.len(), 1);
}

#[test]
fn earlier_binding_in_same_poll_invalidates_ready_print() {
    let (dir, mut s, request) = fixture();
    let before = s.document().clone();
    let history = s.undo_len();
    let id = before.tracks()[0].clips()[1].media();
    let Native::Paged(source) = scan_source(&dir) else {
        unreachable!()
    };
    // A previously paged binding changes even if the reopen must resample.
    s.audio.pages.enabled = true;
    s.audio.pages.bind(id, Some(source));
    let generation = s.paged_generation();
    let media = before.media()[&id].clone();
    s.media.rebind_collected(vec![media], &s.audio);
    let edit = Edit::new(&before, request.clip, 1.5, Transform::default()).unwrap();
    let folder = dir.path().join("Prints");
    s.media
        .print_stretch(
            edit,
            scan_source(&dir),
            generation,
            folder.clone(),
            &s.audio,
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while s.media.loading.iter().any(|b| !b.worker.is_finished()) {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(s.media.loading.len(), 2);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    assert_eq!(s.paged_generation(), generation);
    s.tick().unwrap();
    assert_ne!(s.paged_generation(), generation);
    assert!(s.media.loading.is_empty());
    assert_eq!(s.document(), &before);
    assert_eq!(s.undo_len(), history);
    settle(&mut s);
    assert_eq!(fs::read_dir(folder).unwrap().count(), 0);
}

#[test]
fn reset_keeps_blocked_workers_charged_until_they_exit() {
    let (dir, mut s, request) = fixture();
    let project = dir.path().join("reset.rizz");
    s.save_as(&project).unwrap();
    settle(&mut s);
    let (release_print, wait_print) = std::sync::mpsc::channel();
    let (release_listen, wait_listen) = std::sync::mpsc::channel();
    let edit = Edit::new(s.document(), request.clip, 1.5, Transform::default()).unwrap();
    s.media
        .render_import(DropAt::Stretch(edit), &s.audio, move || {
            let _ = wait_print.recv_timeout(Duration::from_secs(10));
            Err("cancelled test render".into())
        })
        .unwrap();
    s.media
        .stretch_workers
        .listen
        .start("held-listen", move |_| {
            let _ = wait_listen.recv_timeout(Duration::from_secs(10));
            Ok(None)
        })
        .unwrap();
    assert!(s.open(&project).unwrap_err().contains("Save or discard"));
    s.open_confirmed(&project).unwrap();
    assert!(
        s.media
            .stretch_workers
            .listen
            .start("second-listen", |_| Ok(None))
            .is_err()
    );
    let edit = Edit::new(s.document(), request.clip, 1.5, Transform::default()).unwrap();
    assert!(
        s.media
            .render_import(DropAt::Stretch(edit), &s.audio, || Err(
                "unexpected render".into()
            ))
            .is_err()
    );
    release_print.send(()).unwrap();
    release_listen.send(()).unwrap();
    settle(&mut s);
    let deadline = Instant::now() + Duration::from_secs(10);
    while s.media.stretch_workers.listen.busy() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(2));
    }
    s.media
        .stretch_workers
        .listen
        .start("next-listen", |_| Ok(None))
        .unwrap();
    s.stretch(request).unwrap();
    settle(&mut s);
    assert_eq!(s.undo_len(), 1);
}

#[test]
fn ready_print_remains_worker_owned_through_reset_or_shutdown() {
    for reset in [true, false] {
        let (dir, mut s, request) = fixture();
        let folder = dir.path().join("Prints");
        let original = fs::read(dir.path().join("source.wav")).unwrap();
        let edit = Edit::new(s.document(), request.clip, 1.5, Transform::default()).unwrap();
        let generation = s.paged_generation();
        s.media
            .print_stretch(
                edit,
                scan_source(&dir),
                generation,
                folder.clone(),
                &s.audio,
            )
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !s.media.loading.front().unwrap().worker.is_finished() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        assert!(s.media.stretch_workers.print.busy());
        if reset {
            s.new_confirmed().unwrap();
            settle(&mut s);
            assert!(!s.media.stretch_workers.print.busy());
        } else {
            drop(s);
        }
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        assert_eq!(fs::read(dir.path().join("source.wav")).unwrap(), original);
    }
}
