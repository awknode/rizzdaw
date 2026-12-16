use super::*;
use rizzdaw_cli::Staging;
use std::fs;

fn decode(path: &Path, cancel: &AtomicBool, recipe: Recipe) -> Result<Audio, String> {
    render_preview(path, cancel, recipe, None)
}

fn file_recipe() -> Recipe {
    Recipe::new(None, 60, 120., false)
}

#[test]
fn browser_forge_worker_plays_selected_root_at_tempo_and_discards_late_audio() {
    let mut files = Library::new(None);
    files.view.samples = Arc::new(
        index::combined(None, &AtomicBool::default())
            .unwrap()
            .samples,
    );
    assert_eq!(
        files
            .view
            .samples
            .iter()
            .filter(|s| matches!(s.kind, SoundKind::Forge(_)))
            .count(),
        128
    );
    let path = "rizz://Forge/Floor Pillow";
    // The sine sub should play A1 (55 Hz), not A4 or C1. Measure the
    // sustained second independently from the browser's octave selection.
    files.key = 69;
    files.view.tempo = 150.;
    files.preview(path.into(), true);
    assert!(files.decode.poll().is_none());
    wait(&files.decode);
    let audio = files.decode.poll().unwrap().unwrap();
    assert_eq!(audio.rate, 48000);
    assert_eq!(audio.frames.len(), 76800 + 12000);
    let crossings = audio.frames[12000..=60000]
        .windows(2)
        .filter(|pair| pair[0][0] <= 0. && pair[1][0] > 0.)
        .count();
    assert!((54..=56).contains(&crossings), "{crossings}");
    assert!(
        audio
            .frames
            .iter()
            .flatten()
            .all(|x| x.is_finite() && x.abs() < 1.)
    );
    files.view.tempo = 140.;
    files.preview("rizz://Forge/Wobble 1/8T".into(), true);
    assert!(files.decode.poll().is_none());
    wait(&files.decode);
    files.stop();
    assert!(files.decode.poll().is_none());
    assert!(files.view.preview.is_none() && !files.view.loading);
    assert!(files.view.recent.is_empty());
    let ctx = egui::Context::default();
    files.sync_tonic(&ctx);
    files.preview(path.into(), true);
    assert!(files.decode.poll().is_none());
    wait(&files.decode);
    files.poll(&ctx, true, true).unwrap();
    assert_eq!(files.view.recent.as_slice(), [path]);
    files.preview("missing.wav".into(), true);
    assert!(files.decode.poll().is_none());
    wait(&files.decode);
    assert!(files.poll(&ctx, true, true).is_err());
    assert_eq!(files.view.recent.as_slice(), [path]);
    assert!(audition::forge("Floor Pillow", 60, 120., &AtomicBool::new(true)).is_err());
}

#[test]
fn recent_promotes_distinct_paths_and_evicts_the_oldest() {
    let mut files = Library::new(None);
    for i in 0..65 {
        files.remember(&format!("{i}.wav"));
    }
    files.remember("1.wav");
    files.remember("1.wav");
    assert_eq!(files.view.recent.len(), 64);
    assert_eq!(&files.view.recent[..2], ["1.wav", "64.wav"]);
    assert_eq!(files.view.recent[63], "2.wav");
}

#[test]
fn browser_real_presets_change_pitch_without_touching_disk() {
    let cancel = AtomicBool::new(false);
    let found = index::combined(None, &cancel).unwrap();
    assert!(
        found
            .samples
            .iter()
            .any(|s| s.kind == SoundKind::Device(rizz_core::BuiltinKind::Pump))
    );
    assert!(
        found
            .samples
            .iter()
            .any(|s| s.kind == SoundKind::Chain("Slate Punch"))
    );
    let item = found
        .samples
        .iter()
        .find(|s| s.kind == SoundKind::Inspire("Prism"))
        .unwrap();
    let render = |key| {
        decode(
            Path::new(&item.path),
            &cancel,
            Recipe {
                tempo: 114.,
                kind: SoundKind::Inspire("Prism"),
                key,
                ..file_recipe()
            },
        )
        .unwrap()
        .frames
    };
    let low = render(60);
    let high = render(72);
    assert!(low.iter().any(|s| s[0].abs() > 0.001));
    let crossings = |frames: &[[f32; 2]]| {
        frames
            .windows(2)
            .filter(|p| p[0][0] < 0. && p[1][0] >= 0.)
            .count()
    };
    assert!(crossings(&high) > crossings(&low) * 3 / 2);
}

#[test]
fn catalog_preserves_metadata_and_ignores_bad_entries() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let root = dir.path().join("factory");
    fs::create_dir(&root).unwrap();
    let mut rows = vec![];
    for (category, file) in [
        ("Samples", "hit.wav"),
        ("Loops", "beat.wav"),
        ("Kits", "kit.json"),
        ("MIDI", "song.mid"),
        ("Templates", "start.rizz"),
        ("Songs", "song.rizz.json"),
        ("Samples", "../escape.wav"),
    ] {
        fs::write(root.join(file), []).unwrap();
        rows.push(serde_json::json!({"path":file,"category":category,"name":"Velvet", "tags":"warm dusk", "bpm":120, "key":"Am"}));
    }
    rows.push(serde_json::json!({"malformed":true}));
    fs::write(
        root.join("catalog.json"),
        serde_json::to_vec(&rows).unwrap(),
    )
    .unwrap();
    let mut found = index::Index::default();
    found.catalog(&root, &AtomicBool::default()).unwrap();
    assert!(found.partial);
    assert_eq!(found.samples.len(), 6);
    assert!(found.samples.iter().all(|s| s.factory
        && s.tags == "warm dusk"
        && s.bpm == Some(120.)
        && s.key == "Am"
        && s.name == "Velvet"));
    assert_eq!(found.samples[3].kind, SoundKind::Midi);
    assert_eq!(found.samples[4].kind, SoundKind::Project);
}

#[test]
fn browser_catalog_facets_override_flat_tags_without_losing_them() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    fs::write(dir.path().join("Theme.mid"), []).unwrap();
    let rows = serde_json::json!([{"path":"Theme.mid", "name":"Theme", "category":"Kits",
        "tags":"bright house", "genre":"jungle", "character":"glassy"}]);
    fs::write(dir.path().join("catalog.json"), rows.to_string()).unwrap();
    let mut found = index::Index::default();
    found.catalog(dir.path(), &AtomicBool::default()).unwrap();
    let item = &found.samples[0];
    assert_eq!(item.kind, SoundKind::Midi);
    assert_eq!(item.tags, "bright house");
    assert_eq!(item.genre, "jungle");
    assert_eq!(item.character, "glassy");
}

#[test]
fn browser_unicode_keys_agree_for_user_files_and_factory_catalog() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let root = dir.path();
    let mut rows = vec![];
    for key in ["F♯", "B♭m"] {
        let file = format!("Bell_{key}.wav");
        fs::write(root.join(&file), []).unwrap();
        rows.push(serde_json::json!({"path":file,"name":"Bell","category":"Samples","tags":"bright","key":key}));
    }
    let cancel = AtomicBool::default();
    let user = index::scan(root, &cancel).unwrap();
    fs::write(
        root.join("catalog.json"),
        serde_json::to_vec(&rows).unwrap(),
    )
    .unwrap();
    let mut factory = index::Index::default();
    factory.catalog(root, &cancel).unwrap();
    for found in [&user, &factory] {
        for (file, key, shift) in [("Bell_F♯.wav", "F#", -6), ("Bell_B♭m.wav", "Bbm", 2)] {
            let item = found
                .samples
                .iter()
                .find(|s| s.path.ends_with(file))
                .unwrap();
            assert_eq!(item.key, key);
            assert!(
                matches!(rizz_vm::browser::audition::tuning(item, 60), Tuning::Shift(n) if n == shift)
            );
        }
    }
}

#[test]
fn browser_tonic_change_discards_completed_inspire_and_queued_fx() {
    let mut files = Library::new(None);
    files.view.samples = Arc::new(
        index::combined(None, &AtomicBool::default())
            .unwrap()
            .samples,
    );
    let ctx = egui::Context::default();
    for kind in [
        SoundKind::Inspire("Prism"),
        SoundKind::Chain("Slate Punch"),
        SoundKind::MusicRack("Crosswind · layered"),
    ] {
        let path = files
            .view
            .samples
            .iter()
            .find(|s| s.kind == kind)
            .unwrap()
            .path
            .clone();
        files.key = 67;
        files.preview(path, true);
        if matches!(kind, SoundKind::Inspire(_)) {
            assert!(files.decode.poll().is_none());
            wait(&files.decode);
        }
        files.poll(&ctx, true, true).unwrap();
        assert!(files.view.preview.is_none() && files.view.wave.is_none());
        assert!(files.decode.pending.is_none() && files.decode.running.is_none());
    }
}

#[test]
fn user_loop_metadata_and_preview_fit_complete_not_truncated_cycles() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let root = dir.path();
    fs::create_dir(root.join("Loops")).unwrap();
    let path = root.join("Loops/Glow_90bpm_Dm.wav");
    let mut writer = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            sample_rate: 8000,
            channels: 1,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for _ in 0..64000 {
        writer.write_sample(8192i16).unwrap();
    }
    writer.finalize().unwrap();
    let cancel = AtomicBool::default();
    let found = index::scan(root, &cancel).unwrap();
    let sample = &found.samples[0];
    assert_eq!(sample.category, "Loops");
    assert_eq!(sample.key, "Dm");
    assert_eq!(sample.bpm, Some(90.));
    let audio = decode(
        &path,
        &cancel,
        Recipe {
            looped: true,
            tempo: 120.,
            sync_from: sample.bpm,
            ..file_recipe()
        },
    )
    .unwrap();
    assert!(audio.repeat);
    assert_eq!(audio.frames.len(), 48000);
    assert_eq!(audio.wave.seconds, 6.);
    assert_eq!(audio.wave.peaks[0], 0.125);
    assert!(crate::sampler::fit_loop(vec![[0.; 2]; 8000], 8000, 5., 0, &cancel).is_err());
}

fn write_a4(path: &Path, frames: u32) {
    let mut wav = hound::WavWriter::create(
        path,
        hound::WavSpec {
            sample_rate: 8000,
            channels: 2,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for i in 0..frames {
        let phase = std::f64::consts::TAU * 440. * f64::from(i) / 8000.;
        let x = (phase.sin() * 10000.) as i16;
        wav.write_sample(x).unwrap();
        wav.write_sample(-x).unwrap();
    }
    wav.finalize().unwrap();
}

#[test]
fn arrangement_history_requires_browser_origin_and_committed_audio() {
    use rizz_ui::model::{ModelAction, UiModel};
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let ctx = egui::Context::default();
    let mut app = crate::RizzApp::null_audio(&ctx, dir.path()).unwrap();
    let path = dir.path().join("pulse.wav");
    write_a4(&path, 8000);
    let mut complete = |action| {
        app.session.apply(action).unwrap();
        assert!(app.session.settings.sound_recent.is_empty());
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while app.session.media.importing() {
            assert!(std::time::Instant::now() < deadline);
            ctx.run_ui(Default::default(), |ui| app.ui(ui))
                .textures_delta
                .clear();
            std::thread::sleep(Duration::from_millis(2));
        }
        app.session.settings.sound_recent.clone()
    };
    assert!(
        complete(ModelAction::ImportFiles {
            paths: vec![path.clone()],
            track: None,
            at_ticks: 0
        })
        .is_empty()
    );
    let browser = |path| ModelAction::ImportBrowserAudio {
        path,
        track: None,
        at_ticks: 0,
    };
    assert!(
        complete(browser(
            dir.path().join("missing.wav").display().to_string()
        ))
        .is_empty()
    );
    let key = path.display().to_string();
    assert_eq!(complete(browser(key.clone())), [key.as_str()]);
    drop(app);
    let reopened = crate::RizzApp::null_audio(&egui::Context::default(), dir.path()).unwrap();
    assert_eq!(reopened.files.view.recent.as_slice(), [key]);
}

fn audition_file(files: &mut Library, path: &Path) -> Audio {
    files.preview(path.to_str().unwrap().into(), true);
    assert!(files.decode.poll().is_none());
    wait(&files.decode);
    files.decode.poll().unwrap().unwrap()
}

fn check_tone(audio: &Audio, expected_hz: usize) {
    assert_eq!(audio.rate, 8000);
    // Count upward crossings during a full interior second of the actual
    // worker result. Opposite-polarity channels must stay phase locked.
    let window = &audio.frames[4000..=12000];
    let hz = window
        .windows(2)
        .filter(|w| w[0][0] <= 0. && w[1][0] > 0.)
        .count();
    assert!(
        hz.abs_diff(expected_hz) <= 2,
        "measured {hz} Hz, expected {expected_hz}"
    );
    assert!(window.iter().all(|[l, r]| (l + r).abs() < 1e-5));
}

#[test]
fn browser_keyed_loop_fits_original_clock_and_drops_stale_pitch() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("Loop_90bpm_Am.wav");
    write_a4(&path, 64000);
    let original = fs::read(&path).unwrap();
    let mut files = Library::new(None);
    files.view.samples = Arc::new(
        index::scan(dir.path(), &AtomicBool::default())
            .unwrap()
            .samples,
    );
    files.view.tempo = 120.;
    files.key = 60;
    let synced = audition_file(&mut files, &path);
    assert!(synced.repeat);
    assert_eq!(synced.frames.len(), 48000);
    assert!(synced.wave.title.contains("+3 st · 120 BPM"));
    check_tone(&synced, 523);
    files.view.sync = false;
    let free = audition_file(&mut files, &path);
    assert_eq!(free.frames.len(), 64000);
    check_tone(&free, 523);
    assert_eq!(fs::read(&path).unwrap(), original);

    files.key = 67;
    files.preview(path.to_str().unwrap().into(), true);
    assert!(files.decode.poll().is_none());
    wait(&files.decode);
    // A different audition root wins even over an already finished render.
    files.poll(&egui::Context::default(), true, true).unwrap();
    assert!(files.view.wave.is_none() && files.view.preview.is_none());
    assert!(!files.view.loading);
    assert!(
        crate::sampler::fit_loop(vec![[0.; 2]; 8000], 8000, 0.75, 3, &AtomicBool::new(true))
            .is_err()
    );
}

#[test]
fn browser_one_shots_keep_duration_and_require_unambiguous_tonal_metadata() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("Bell_A.wav");
    write_a4(&path, 16000);
    let missing = dir.path().join("Bell.wav");
    let ambiguous = dir.path().join("Bell_Dm_A.wav");
    let drum = dir.path().join("Snare_A.wav");
    for copy in [&missing, &ambiguous, &drum] {
        fs::copy(&path, copy).unwrap();
    }
    let mut files = Library::new(None);
    files.view.samples = Arc::new(
        index::scan(dir.path(), &AtomicBool::default())
            .unwrap()
            .samples,
    );
    files.key = 67;
    let shot = audition_file(&mut files, &path);
    assert!(!shot.repeat);
    assert_eq!(shot.frames.len(), 16000);
    check_tone(&shot, 392);
    let dry = audition_file(&mut files, &missing);
    assert!(dry.wave.title.starts_with("Original pitch"));
    check_tone(&dry, 440);
    for other in [&ambiguous, &drum] {
        let audio = audition_file(&mut files, other);
        assert_eq!(audio.frames, dry.frames);
        assert!(audio.wave.title.starts_with("Original pitch"));
    }
    assert!(!crate::sampler::tonal(&[[0.; 2]; 800], 8000));
}

#[test]
fn browser_catalog_tonic_requires_a_single_key_and_short_attacks_stay_dry() {
    let mut item = rizz_ui::app_shell::docks::Sample::new("bell.wav".into(), "bell.wav");
    item.key = "Bb minor".into();
    assert!(matches!(
        rizz_vm::browser::audition::tuning(&item, 60),
        Tuning::Shift(2)
    ));
    item.key = "Dm Am".into();
    assert!(matches!(
        rizz_vm::browser::audition::tuning(&item, 60),
        Tuning::Unknown
    ));
    let attack = vec![[0.1, -0.1]; 400];
    let (audio, applied) =
        crate::sampler::fit_loop(attack.clone(), 8000, 1., 3, &AtomicBool::default()).unwrap();
    assert_eq!(applied, 0);
    assert_eq!(audio, attack);
}

#[test]
fn kit_file_previews_then_loads_into_studio() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("Glass.json");
    let rack = rizz_engine::rack::Rack::preset("house").unwrap();
    fs::write(&path, serde_json::to_vec(&rack).unwrap()).unwrap();
    let cancel = AtomicBool::default();
    let found = index::scan(dir.path(), &cancel).unwrap();
    assert_eq!(found.samples[0].kind, SoundKind::Rack);
    assert_eq!(found.samples[0].category, "Kits");
    let preview = decode(
        &path,
        &cancel,
        Recipe {
            kind: SoundKind::Rack,
            tempo: 120.,
            ..file_recipe()
        },
    )
    .unwrap();
    assert!(preview.wave.peaks.iter().any(|p| *p > 0.));
    let mut app = crate::RizzApp::null_audio(&egui::Context::default(), dir.path()).unwrap();
    app.studio.load_kit(&app.session, &path).unwrap();
    app.studio.poll(&mut app.session);
    assert_eq!(app.studio.active_tab(), Some(crate::studio::Tab::Drums));
    assert_eq!(
        app.session.studio_data().unwrap()["rack"],
        serde_json::to_value(rack).unwrap()
    );
}

#[test]
fn browser_keyboard_midi_track_and_dirty_project_guard() {
    use crate::RizzApp;
    use egui_kittest::{Harness, kittest::Queryable};
    use rizz_ui::model::UiModel;
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let root = dir.path().join("sounds");
    fs::create_dir(&root).unwrap();
    // One quarter note at 96 PPQ, followed by End of Track.
    fs::write(
        root.join("Notes.mid"),
        b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x64\x60\x80\x3c\0\0\xff\x2f\0",
    )
    .unwrap();
    fs::write(root.join("Start.rizz"), []).unwrap();
    fs::write(
        dir.path().join("settings.json"),
        serde_json::json!({"browser_dir":root}).to_string(),
    )
    .unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 850.))
        .build_ui_state(
            |ui, app: &mut Option<RizzApp>| {
                app.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), dir.path()).unwrap())
                    .ui(ui);
            },
            None,
        );
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while h.query_by_label("Notes.mid").is_none() {
        assert!(std::time::Instant::now() < deadline);
        h.step();
    }
    h.get_by_label("Favorite Notes.mid").click();
    h.run_steps(3);
    h.get_by_label("Notes.mid").focus();
    h.run_steps(3);
    h.key_press(egui::Key::Space);
    h.run_steps(3);
    while h.state().as_ref().unwrap().files.view.wave.is_none() {
        assert!(std::time::Instant::now() < deadline);
        h.step();
    }
    let app = h.state().as_ref().unwrap();
    assert_eq!(app.session.settings.sound_favorites.len(), 1);
    assert_eq!(app.session.settings.sound_recent.len(), 1);
    assert!(!app.session.engine().playing);
    assert!(!app.session.is_dirty());
    h.get_by_label("Add Notes.mid as MIDI track").click();
    h.run_steps(3);
    // The pending render already makes the session dirty; wait for commit.
    while h.state().as_ref().unwrap().files.midi.is_some() {
        assert!(std::time::Instant::now() < deadline);
        h.step();
    }
    let app = h.state().as_ref().unwrap();
    assert_eq!(app.session.undo_len(), 1);
    assert_eq!(
        app.session.document().tracks()[0].clips()[0].length().get(),
        3840
    );
    let before = app.session.document().clone();
    assert!(app.session.is_dirty());
    let epoch = app.session.studio_epoch();
    h.get_by_label("Open Start.rizz").click();
    h.run_steps(4);
    assert!(h.state().as_ref().unwrap().shell.unsaved_dialog_open());
    h.get_by_label("Cancel").click();
    h.run_steps(4);
    let app = h.state().as_ref().unwrap();
    assert!(!app.shell.unsaved_dialog_open());
    assert!(Arc::ptr_eq(&before, app.session.document()));
    assert_eq!(app.session.studio_epoch(), epoch);
    h.get_by_label("Start.rizz").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert!(h.state().as_ref().unwrap().shell.unsaved_dialog_open());
    h.get_by_label("Cancel").click();
    h.run_steps(4);
    let app = h.state().as_ref().unwrap();
    assert!(!app.shell.unsaved_dialog_open());
    assert_eq!(app.session.studio_epoch(), epoch);
    assert!(Arc::ptr_eq(&before, app.session.document()));
}

#[test]
fn recursive_scan_ignores_links_and_caps_depth() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let root = dir.path();
    let nested = root.join("Set/Drums");
    fs::create_dir_all(&nested).unwrap();
    fs::write(nested.join("Kick.WAV"), []).unwrap();
    fs::write(root.join("snare.FlAc"), []).unwrap();
    fs::write(root.join("notes.txt"), []).unwrap();
    fs::create_dir(root.join("fake.ogg")).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root, nested.join("loop")).unwrap();
        std::os::unix::fs::symlink(root.join("snare.FlAc"), root.join("link.wav")).unwrap();
    }
    let cancel = AtomicBool::default();
    let found = index::scan(root, &cancel).unwrap();
    assert_eq!(found.samples.len(), 2);
    assert_eq!(Path::new(&found.samples[0].path), nested.join("Kick.WAV"));
    assert!(!found.partial);
    let deep = root.join("d/".repeat(13));
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("hidden.mp3"), []).unwrap();
    let capped = index::scan(root, &cancel).unwrap();
    assert!(capped.partial);
    assert_eq!(capped.samples.len(), 2);
    cancel.store(true, Relaxed);
    assert!(index::scan(root, &cancel).is_err());
}

fn wait<T>(worker: &Latest<T>) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !worker.running.as_ref().unwrap().is_finished() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn completed_scan_cannot_replace_newer_folder() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let next = dir.path().join("new");
    fs::create_dir(&next).unwrap();
    fs::write(dir.path().join("old.wav"), []).unwrap();
    fs::write(next.join("new.wav"), []).unwrap();
    let mut library = Library::new(Some(dir.path()));
    let ctx = egui::Context::default();
    library.poll(&ctx, true, true).unwrap();
    wait(&library.scan);
    library.refresh(Some(&next));
    library.poll(&ctx, true, true).unwrap();
    assert!(library.view.samples.is_empty());
    wait(&library.scan);
    library.poll(&ctx, true, true).unwrap();
    assert_eq!(
        library.view.samples.iter().filter(|s| !s.factory).count(),
        1
    );
    assert!(library.view.samples[0].path.ends_with("new.wav"));
}

#[test]
fn gain_comparison_preempts_even_a_completed_uncollected_browser_preview() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let ctx = egui::Context::default();
    let mut app = crate::RizzApp::null_audio(&ctx, dir.path()).unwrap();
    let path = dir.path().join("fixture.wav");
    crate::studio::write_print(&path, &vec![[0.25, -0.25]; 1024], 48000).unwrap();
    app.files.preview(path.to_string_lossy().into_owned(), true);
    app.files.poll(&ctx, true, true).unwrap();
    wait(&app.files.decode);
    assert!(app.files.view.loading);
    app.stop_for_comparison();
    app.files.poll(&ctx, true, true).unwrap();
    assert!(app.files.view.wave.is_none());
    assert!(app.files.view.preview.is_none());
    assert!(!app.files.view.loading);
}

#[test]
fn browser_float_preview_refuses_unsafe_pcm_before_fit_and_history() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("Keys_A_90bpm.wav");
    let cancel = AtomicBool::default();
    let write = |last: f32| {
        let mut wav = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                sample_rate: 8000,
                channels: 2,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for _ in 0..7999 {
            wav.write_sample(0.5f32).unwrap();
            wav.write_sample(-0.25f32).unwrap();
        }
        wav.write_sample(-2f32).unwrap();
        wav.write_sample(last).unwrap();
        wav.finalize().unwrap();
    };
    write(2.);
    let audio = decode(&path, &cancel, file_recipe()).unwrap();
    assert_eq!(audio.frames.len(), 8000);
    assert_eq!(audio.frames[0], [0.25, -0.125]);
    assert_eq!(audio.frames[7999], [-1., 1.]);
    assert!(audio.wave.peaks.iter().all(|p| p.is_finite()));
    for bad in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        2.01,
        -2.01,
        f32::MAX,
    ] {
        write(bad);
        let result = decode(
            &path,
            &cancel,
            Recipe {
                looped: true,
                tempo: 120.,
                sync_from: Some(90.),
                tuning: Tuning::Shift(3),
                ..file_recipe()
            },
        );
        assert!(
            matches!(result, Err(e) if e.contains("Invalid preview sample")),
            "{bad}"
        );
    }
    let ctx = egui::Context::default();
    let mut files = Library::new(None);
    files.preview(path.display().to_string(), true);
    files.poll(&ctx, true, true).unwrap();
    wait(&files.decode);
    assert!(files.poll(&ctx, true, true).is_err());
    assert!(files.view.wave.is_none() && files.view.recent.is_empty());
    assert!(files.view.preview.is_none() && files.player.position().is_none());
}

#[test]
fn browser_worker_rejects_bad_rendered_samples_even_when_peaks_could_hide_nan() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -4.01, 4.01] {
        let mut frames = vec![[0.5; 2]; 320];
        frames[319][0] = bad;
        assert!(Audio::new(frames, 48000, false, String::new()).is_err());
    }
}

#[test]
fn preview_boundaries_stop_and_null_audio() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("test.wav");
    let mut writer = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            sample_rate: 8000,
            channels: 1,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for _ in 0..56000 {
        writer.write_sample(16384i16).unwrap();
    }
    writer.finalize().unwrap();
    let audio = decode(&path, &AtomicBool::default(), file_recipe()).unwrap();
    assert_eq!(audio.frames.len(), 48000);
    assert_eq!(audio.frames[0], [0.25; 2]);
    assert!(decode(&path, &AtomicBool::new(true), file_recipe()).is_err());
    let mut library = Library::new(None);
    let ctx = egui::Context::default();
    let name = path.to_str().unwrap().to_owned();
    library.preview(name.clone(), true);
    library.poll(&ctx, true, true).unwrap();
    wait(&library.decode);
    library.poll(&ctx, true, true).unwrap();
    assert_eq!(library.view.wave.as_ref().unwrap().peaks[0], 0.25);
    assert!(library.player.position().is_none());
    for null in [false, true] {
        library.preview(name.clone(), false);
        library.poll(&ctx, false, true).unwrap();
        wait(&library.decode);
        if !null {
            library.stop();
        }
        library.poll(&ctx, null, true).unwrap();
        assert!(library.view.preview.is_none());
        assert!(library.player.position().is_none());
    }
    fs::File::create(&path)
        .unwrap()
        .set_len(8 * 1024 * 1024 + 1)
        .unwrap();
    assert!(
        decode(&path, &AtomicBool::default(), file_recipe())
            .err()
            .unwrap()
            .contains("8 MiB")
    );
}
