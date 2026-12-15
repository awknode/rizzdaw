use super::*;
mod specialists;
use egui_kittest::{Harness, kittest::Queryable};
use rizz_core::{Rgb, TrackId, edit::EditCommand};
use rizz_ui::{
    app_shell::{Workspace, docks::Sample},
    model::{ModelAction, Selection},
};

fn setup(ctx: &egui::Context, path: &std::path::Path) -> (RizzApp, TrackId) {
    let mut app = RizzApp::null_audio(ctx, path).unwrap();
    let id = TrackId::new();
    app.session
        .apply(ModelAction::Edit(EditCommand::AddTrack {
            id,
            name: "Voice".into(),
            color: Rgb::new(50, 90, 80),
            index: None,
        }))
        .unwrap();
    app.session
        .apply(ModelAction::Select(Selection {
            track: Some(id),
            clips: vec![],
        }))
        .unwrap();
    (app, id)
}

#[test]
fn browser_style_space_previews_without_creating_a_song_or_losing_edits() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 850.))
        .build_ui_state(
            move |ui, app: &mut Option<(RizzApp, TrackId)>| {
                let (app, _) = app.get_or_insert_with(|| {
                    let (mut app, id) = setup(ui.ctx(), dir.path());
                    let index = super::super::index::combined(None, &Default::default()).unwrap();
                    app.files.view.samples = Arc::new(
                        index
                            .samples
                            .into_iter()
                            .filter(|s| matches!(s.kind, SoundKind::Style(_)))
                            .collect(),
                    );
                    app.shell.layout.browser_open = true;
                    app.shell.layout.browser_tab = rizz_ui::app_shell::layout::BrowserTab::Files;
                    app.set_style_preview(|style, _| {
                        assert_eq!(style, crate::Starter::Orchard);
                        Ok(vec![[0.25, -0.25]; 48000])
                    });
                    (app, id)
                });
                app.arrangement(ui, Workspace::default());
            },
            None,
        );
    h.run_steps(4);
    let app = &h.state().as_ref().unwrap().0;
    let before = app.session.document().clone();
    let depth = app.session.undo_len();
    h.get_by_label("Glass Orchard").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(3);
    let (app, _) = h.state_mut().as_mut().unwrap();
    assert_eq!(
        app.files.view.preview.as_deref(),
        Some("rizz://Styles/Glass Orchard")
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let audio = loop {
        if let Some(result) = app.files.decode.poll() {
            break result.unwrap();
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    };
    assert_eq!(audio.rate, 48000);
    assert_eq!(audio.frames[0], [0.25, -0.25]);
    assert!(app.files.style.is_none());
    assert!(Arc::ptr_eq(&before, app.session.document()));
    assert_eq!(app.session.undo_len(), depth);
    assert!(app.session.is_dirty());
    h.key_press(egui::Key::Space);
    h.run_steps(3);
    let (app, _) = h.state().as_ref().unwrap();
    assert!(app.files.view.preview.is_none());
    assert!(app.files.decode.pending.is_none());
    assert!(app.files.style.is_none());
}

#[test]
fn browser_style_project_switch_cancels_running_preview_and_rejects_late_audio() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let ctx = egui::Context::default();
    let mut app = RizzApp::null_audio(&ctx, dir.path()).unwrap();
    app.library_actions(&ctx, false);
    let index = super::super::index::combined(None, &Default::default()).unwrap();
    app.files.view.samples = Arc::new(index.samples);
    let (started, ready) = mpsc::channel();
    let (observed, stopped) = mpsc::channel();
    app.set_style_preview(move |_, cancel| {
        started.send(()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !cancel.load(std::sync::atomic::Ordering::Relaxed) {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        observed.send(()).unwrap();
        // Even a success racing cancellation must not populate the next song.
        Ok(vec![[0.5, -0.5]; 128])
    });
    app.files
        .preview("rizz://Styles/Glass Orchard".into(), true);
    assert!(app.files.decode.poll().is_none());
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    app.session.new_confirmed().unwrap();
    app.library_actions(&ctx, false);
    stopped.recv_timeout(Duration::from_secs(5)).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while app.files.decode.running.is_some() {
        assert!(app.files.decode.poll().is_none());
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert!(app.files.view.preview.is_none());
    assert!(!app.files.view.loading);
    assert!(app.files.view.wave.is_none());
    assert!(app.files.style.is_none());
}

#[test]
fn browser_clean_style_enter_emits_one_new_song_request_without_launching_cli() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 850.))
        .build_ui_state(
            |ui, (app, requests): &mut (Option<RizzApp>, Vec<LibraryAction>)| {
                let app = app.get_or_insert_with(|| {
                    let mut app = RizzApp::null_audio(ui.ctx(), dir.path()).unwrap();
                    let index = super::super::index::combined(None, &Default::default()).unwrap();
                    app.files.view.samples = Arc::new(
                        index
                            .samples
                            .into_iter()
                            .filter(|s| matches!(s.kind, SoundKind::Style(_)))
                            .collect(),
                    );
                    app.shell.layout.browser_open = true;
                    app.shell.layout.browser_tab = rizz_ui::app_shell::layout::BrowserTab::Files;
                    app.session.tick().unwrap();
                    app
                });
                app.shell
                    .project_docks(crate::app::dock_input(&app.session, app.files.view.clone()));
                app.shell
                    .ui_in_workspace(ui, &mut app.session, Workspace::default());
                // Capture immediately before production dispatch, never run create().
                requests.extend(LibraryMailbox::take(ui.ctx()));
            },
            (None, vec![]),
        );
    h.run_steps(4);
    h.get_by_label("Glass Orchard").focus();
    h.run_steps(2);
    let app = h.state().0.as_ref().unwrap();
    clean(&app.session).unwrap();
    let before = app.session.document().clone();
    h.key_press(egui::Key::Space);
    h.run_steps(2);
    assert!(h.state().1.is_empty());
    assert!(!h.state().0.as_ref().unwrap().session.audio.pending());
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(matches!(
        h.state().1.as_slice(),
        [LibraryAction {
            kind: SoundKind::Style("minimal"),
            target: LibraryTarget::NewSong
        }]
    ));
    h.state_mut().1.clear();
    h.get_by_label("Dubstep · Pressure Lock").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(matches!(
        h.state().1.as_slice(),
        [LibraryAction {
            kind: SoundKind::Style("dubstep"),
            target: LibraryTarget::NewSong
        }]
    ));
    let app = h.state().0.as_ref().unwrap();
    assert!(Arc::ptr_eq(&before, app.session.document()));
    assert!(app.files.style.is_none());
    assert!(!app.session.paths.local.join("Style songs").exists());
}

#[test]
fn browser_forge_enter_and_track_drop_wait_for_draft_then_cancel_or_apply() {
    use crate::windows::{forge_synth, settle_forge};
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440., 900.))
        .build_ui_state(
            move |ui, state: &mut Option<(RizzApp, TrackId)>| {
                let (app, _) = state.get_or_insert_with(|| {
                    let mut app =
                        RizzApp::null_audio(ui.ctx(), dir.path().join("profile")).unwrap();
                    let (session, id) = forge_synth(dir.path());
                    app.session = session;
                    app.session
                        .apply(ModelAction::Select(Selection {
                            track: Some(id),
                            clips: vec![],
                        }))
                        .unwrap();
                    app.files.view.samples = Arc::new(vec![Sample::forge(
                        rizz_dsp::forge::presets::find("Crosswalk").unwrap(),
                    )]);
                    app.shell.layout.browser_open = true;
                    app.shell.layout.browser_tab = rizz_ui::app_shell::layout::BrowserTab::Files;
                    (app, id)
                });
                app.arrangement(ui, Workspace::default());
            },
            None,
        );
    h.run_steps(5);
    let (app, id) = h.state().as_ref().unwrap();
    let before = app.session.document().clone();
    let depth = app.session.undo_len();
    let expected = Some((*id, "Crosswalk"));
    let load = |h: &mut Harness<'_, Option<(RizzApp, TrackId)>>,
                release: mpsc::Sender<()>,
                input: &str| {
        let app = &mut h.state_mut().as_mut().unwrap().0;
        assert_eq!(app.take_forge_preset(), None);
        assert!(app.windows.forge.open, "{input}: Forge did not open");
        assert!(
            app.windows.forge.browser_draft().is_none(),
            "{input}: early draft"
        );
        release.send(()).unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            h.run_steps(2);
            let app = &h.state().as_ref().unwrap().0;
            if app.windows.forge.browser_draft().is_some() {
                assert_eq!(app.windows.forge.browser_draft(), expected);
                assert!(Arc::ptr_eq(&before, app.session.document()));
                assert_eq!(app.session.undo_len(), depth);
                break;
            }
            assert!(std::time::Instant::now() < until);
        }
        h.run_steps(4);
    };
    let app = &mut h.state_mut().as_mut().unwrap().0;
    let release = app.windows.forge.defer_library();
    h.get_by_label("Favorite Crosswalk").click();
    h.run_steps(2);
    h.get_by_label("Crosswalk").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    let app = &mut h.state_mut().as_mut().unwrap().0;
    app.session
        .apply(ModelAction::Select(Selection {
            track: None,
            clips: vec![],
        }))
        .unwrap();
    load(&mut h, release, "Enter");
    h.get_by_label("Cancel").click();
    h.run_steps(4);
    let app = &mut h.state_mut().as_mut().unwrap().0;
    assert!(app.windows.forge.browser_draft().is_none());
    assert_eq!(app.session.undo_len(), depth);
    assert_eq!(app.session.media.pending(), 0);
    h.get_by_label("Close window").click();
    h.run_steps(6);
    let app = &mut h.state_mut().as_mut().unwrap().0;
    assert!(!app.windows.forge.open);
    let release = app.windows.forge.defer_library();
    let start = h.get_by_label("Crosswalk").rect().center();
    let end = egui::pos2(740., h.get_by_label("Mute track Bass").rect().center().y);
    h.drag_at(start);
    h.run_steps(2);
    h.event(egui::Event::PointerMoved(start + egui::vec2(14., 0.)));
    h.run_steps(2);
    assert_eq!(
        egui::DragAndDrop::payload::<SoundKind>(&h.ctx).as_deref(),
        Some(&SoundKind::Forge("Crosswalk"))
    );
    h.event(egui::Event::PointerMoved(end));
    h.run_steps(2);
    h.drop_at(end);
    h.run_steps(3);
    load(&mut h, release, "drop");
    let app = &h.state().as_ref().unwrap().0;
    assert_eq!(
        app.files.view.favorites.as_slice(),
        ["rizz://Forge/Crosswalk"]
    );
    assert_eq!(
        app.session.settings.sound_recent.as_slice(),
        ["rizz://Forge/Crosswalk"]
    );
    h.get_by_label("Apply").click();
    h.run_steps(3);
    let (app, id) = h.state_mut().as_mut().unwrap();
    assert!(app.session.media.importing());
    settle_forge(&mut app.session);
    assert_eq!(app.session.undo_len(), depth + 1);
    let slot = app
        .session
        .document()
        .track(*id)
        .unwrap()
        .native_instrument()
        .unwrap();
    let patch: serde_json::Value = serde_json::from_str(&slot.patch_json).unwrap();
    assert_eq!(patch["preset"], "Crosswalk");
    h.run_steps(3);
    assert!(!h.state().as_ref().unwrap().0.windows.forge.open);
}

#[test]
fn browser_forge_refusal_or_blocked_delivery_never_records_recent() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let ctx = egui::Context::default();
    let (mut app, id) = setup(&ctx, root.path());
    app.files.view.samples = Arc::new(vec![Sample::forge(
        rizz_dsp::forge::presets::find("Crosswalk").unwrap(),
    )]);
    let request = |app: &mut RizzApp, id| {
        app.dispatch_library(Some(LibraryAction {
            kind: SoundKind::Forge("Crosswalk"),
            target: LibraryTarget::Track(id),
        }))
        .unwrap();
        let (track, preset) = app.take_forge_preset().unwrap();
        app.windows.forge.choose_preset(&app.session, track, preset);
    };
    request(&mut app, id); // Unsaved destination.
    assert!(app.windows.forge.take_loaded().is_none());
    assert!(app.files.view.recent.is_empty() && app.session.settings.sound_recent.is_empty());
    let saved = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let (s, id) = crate::windows::forge_synth(saved.path());
    app.session = s;
    request(&mut app, id);
    app.library_actions(&ctx, true);
    assert!(!app.windows.forge.open);
    app.windows.forge.begin_test_conversion(&app.session, id);
    request(&mut app, id); // Existing dirty draft.
    assert_eq!(app.windows.forge.browser_draft(), Some((id, "Wobble 1/8T")));
    assert!(app.windows.forge.take_loaded().is_none());
    assert!(app.files.view.recent.is_empty() && app.session.settings.sound_recent.is_empty());
}

#[test]
fn browser_forge_latest_only_rejects_stale_generation_path_and_replacement() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let ctx = egui::Context::default();
    let (mut app, id) = setup(&ctx, dir.path());
    app.files.view.samples = Arc::new(
        super::super::index::combined(None, &Default::default())
            .unwrap()
            .samples,
    );
    let request = |app: &mut RizzApp, name| {
        app.dispatch_library(Some(LibraryAction {
            kind: SoundKind::Forge(name),
            target: LibraryTarget::Track(id),
        }))
    };
    request(&mut app, "Floor Pillow").unwrap();
    request(&mut app, "Wobble 1/8T").unwrap();
    assert_eq!(app.take_forge_preset(), Some((id, "Wobble 1/8T")));
    request(&mut app, "Floor Pillow").unwrap();
    app.files.forge.as_mut().unwrap().path = Some(dir.path().join("elsewhere.rizz"));
    assert_eq!(app.take_forge_preset(), None);
    request(&mut app, "Floor Pillow").unwrap();
    app.files.forge.as_mut().unwrap().generation += 1;
    assert_eq!(app.take_forge_preset(), None);
    request(&mut app, "Floor Pillow").unwrap();
    app.library_actions(&ctx, true);
    assert_eq!(app.take_forge_preset(), None);
    request(&mut app, "Floor Pillow").unwrap();
    assert!(request(&mut app, "Missing preset").is_err());
    assert_eq!(app.take_forge_preset(), None);
    request(&mut app, "Floor Pillow").unwrap();
    app.session.new_confirmed().unwrap();
    assert_eq!(app.take_forge_preset(), None);
    assert!(request(&mut app, "Floor Pillow").is_err());
}

#[test]
fn browser_enter_assigns_inspire_to_selected_track_in_one_undo() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440., 900.))
        .build_ui_state(
            move |ui, app: &mut Option<(RizzApp, TrackId)>| {
                let (app, _) = app.get_or_insert_with(|| {
                    let (mut app, id) = setup(ui.ctx(), dir.path());
                    let mut sample = Sample::new("rizz://Inspire/Prism".into(), "Prism");
                    sample.kind = SoundKind::Inspire("Prism");
                    app.files.view.samples = Arc::new(vec![sample]);
                    app.shell.layout.browser_open = true;
                    app.shell.layout.browser_tab = rizz_ui::app_shell::layout::BrowserTab::Files;
                    (app, id)
                });
                app.arrangement(ui, Workspace::default());
            },
            None,
        );
    h.run_steps(4);
    let before = h.state().as_ref().unwrap().0.session.document().clone();
    let depth = h.state().as_ref().unwrap().0.session.undo_len();
    h.get_by_label("Prism").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    let (app, id) = h.state_mut().as_mut().unwrap();
    assert_eq!(
        crate::session::track_tone::assigned(app.session.document(), *id).unwrap(),
        Some(Tone::PRISM)
    );
    assert_eq!(app.session.undo_len(), depth + 1);
    assert_eq!(
        app.session.settings.sound_recent.as_slice(),
        ["rizz://Inspire/Prism"]
    );
    app.session.apply(ModelAction::Undo).unwrap();
    assert_eq!(app.session.document(), &before);
}

#[test]
fn browser_actual_chain_drag_to_slot_and_favorite_survive_native_undo() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440., 900.))
        .build_ui_state(
            move |ui, app: &mut Option<(RizzApp, TrackId)>| {
                let (app, _) = app.get_or_insert_with(|| {
                    let (mut app, id) = setup(ui.ctx(), dir.path());
                    let mut item = Sample::new("rizz://Chains/Slate Punch".into(), "Slate Punch");
                    item.kind = SoundKind::Chain("Slate Punch");
                    item.category = "Chains".into();
                    item.index_metadata();
                    app.files.view.samples = Arc::new(vec![item]);
                    app.shell.layout.browser_open = true;
                    app.shell.layout.browser_tab = rizz_ui::app_shell::layout::BrowserTab::Files;
                    app.shell.layout.dock_open = true;
                    app.shell.layout.dock_tab = rizz_ui::app_shell::layout::DockTab::Devices;
                    (app, id)
                });
                app.arrangement(ui, Workspace::default());
            },
            None,
        );
    h.run_steps(4);
    h.get_by_label("Favorite Slate Punch").click();
    h.run_steps(3);
    let before = h.state().as_ref().unwrap().0.session.document().clone();
    h.get_by_label("Slate Punch").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(3);
    let app = &h.state().as_ref().unwrap().0;
    assert_eq!(
        app.files.view.preview.as_deref(),
        Some("rizz://Chains/Slate Punch")
    );
    assert_eq!(app.session.document(), &before);
    let start = h.get_by_label("Slate Punch").rect().center();
    let end = h
        .get_by_label("Insert device at position 1")
        .rect()
        .center();
    h.drag_at(start);
    h.run_steps(2);
    h.event(egui::Event::PointerMoved(start + egui::vec2(14., 0.)));
    h.run_steps(2);
    assert_eq!(
        egui::DragAndDrop::payload::<SoundKind>(&h.ctx).as_deref(),
        Some(&SoundKind::Chain("Slate Punch"))
    );
    h.event(egui::Event::PointerMoved(end));
    h.run_steps(2);
    h.drop_at(end);
    h.run_steps(3);
    let (app, id) = h.state_mut().as_mut().unwrap();
    assert_eq!(
        app.session.document().track(*id).unwrap().devices().len(),
        2
    );
    app.session.apply(ModelAction::Undo).unwrap();
    assert_eq!(app.session.document(), &before);
    assert_eq!(
        app.session.settings.sound_favorites.as_slice(),
        ["rizz://Chains/Slate Punch"]
    );
    assert_eq!(
        app.session.settings.sound_recent.as_slice(),
        ["rizz://Chains/Slate Punch"]
    );
}

#[test]
fn browser_factory_rack_keyboard_preserves_existing_assignment_and_undo() {
    use rizz_engine::mix::MusicRack;
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 850.))
        .build_ui_state(
            move |ui, app: &mut Option<(RizzApp, TrackId)>| {
                let (app, _) = app.get_or_insert_with(|| {
                    let (mut app, id) = setup(ui.ctx(), dir.path());
                    let index = super::super::index::combined(None, &Default::default()).unwrap();
                    app.files.view.samples = Arc::new(
                        index
                            .samples
                            .into_iter()
                            .filter(|s| {
                                matches!(s.kind, SoundKind::MusicRack(_) | SoundKind::DrumKit(_))
                            })
                            .collect(),
                    );
                    app.shell.layout.browser_width = 200.;
                    app.shell.layout.browser_open = true;
                    app.shell.layout.browser_tab = rizz_ui::app_shell::layout::BrowserTab::Files;
                    (app, id)
                });
                app.arrangement(ui, Workspace::default());
            },
            None,
        );
    h.run_steps(5);
    let app = &h.state().as_ref().unwrap().0;
    let before = app.session.document().clone();
    let depth = app.session.undo_len();
    h.get_by_label("Crosswind · layered").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(3);
    let app = &h.state().as_ref().unwrap().0;
    assert_eq!(
        app.files.view.preview.as_deref(),
        Some("rizz://Racks/Crosswind · layered")
    );
    assert!(Arc::ptr_eq(&before, app.session.document()));
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    let (app, id) = h.state_mut().as_mut().unwrap();
    assert_eq!(app.session.undo_len(), depth + 1);
    let assigned = app.session.document().clone();
    assert_eq!(
        MusicRack::read(assigned.track(*id).unwrap())
            .unwrap()
            .unwrap()
            .name,
        "Crosswind · layered"
    );
    for name in ["Understory · splits", "missing"] {
        assert!(
            app.dispatch_library(Some(LibraryAction {
                kind: SoundKind::MusicRack(name),
                target: LibraryTarget::Selected
            }))
            .is_err()
        );
        assert!(Arc::ptr_eq(&assigned, app.session.document()));
    }
    app.session.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(&before, app.session.document()));
    app.dispatch_library(Some(LibraryAction {
        kind: SoundKind::DrumKit("house"),
        target: LibraryTarget::Selected,
    }))
    .unwrap();
    app.studio.poll(&mut app.session);
    assert_eq!(
        app.session.studio_data().unwrap()["rack"],
        serde_json::to_value(rizz_engine::rack::Rack::preset("house").unwrap()).unwrap()
    );
}

#[test]
fn browser_rack_lane_drop_rejects_duplicates_and_preserves_shelf_on_new_project() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440., 900.))
        .build_ui_state(
            move |ui, state: &mut Option<(RizzApp, TrackId)>| {
                let (app, _) = state.get_or_insert_with(|| {
                    let (mut app, id) = setup(ui.ctx(), dir.path());
                    let index = super::super::index::combined(None, &Default::default()).unwrap();
                    app.files.view.samples = Arc::new(index.samples);
                    app.shell.layout.browser_open = true;
                    app.shell.layout.browser_tab = rizz_ui::app_shell::layout::BrowserTab::Files;
                    (app, id)
                });
                app.arrangement(ui, Workspace::default());
            },
            None,
        );
    h.run_steps(5);
    h.get_by_label("Search browser").click();
    h.run_steps(2);
    h.event(egui::Event::Text("type:rack crosswind".into()));
    h.run_steps(3);
    h.get_by_label("Favorite Crosswind · layered").click();
    h.run_steps(3);
    let depth = h.state().as_ref().unwrap().0.session.undo_len();
    for _ in 0..2 {
        let start = h.get_by_label("Crosswind · layered").rect().center();
        let end = egui::pos2(740., h.get_by_label("Mute track Voice").rect().center().y);
        h.drag_at(start);
        h.run_steps(2);
        h.event(egui::Event::PointerMoved(start + egui::vec2(14., 0.)));
        h.run_steps(2);
        assert_eq!(
            egui::DragAndDrop::payload::<SoundKind>(&h.ctx).as_deref(),
            Some(&SoundKind::MusicRack("Crosswind · layered"))
        );
        h.event(egui::Event::PointerMoved(end));
        h.run_steps(2);
        h.drop_at(end);
        h.run_steps(3);
        let (app, id) = h.state().as_ref().unwrap();
        assert_eq!(app.session.undo_len(), depth + 1);
        assert!(
            rizz_engine::mix::MusicRack::read(app.session.document().track(*id).unwrap())
                .unwrap()
                .is_some()
        );
    }
    let app = &mut h.state_mut().as_mut().unwrap().0;
    app.session.new_confirmed().unwrap();
    egui::DragAndDrop::set_payload(&h.ctx, SoundKind::MusicRack("Crosswind · layered"));
    h.run_steps(4);
    assert!(egui::DragAndDrop::payload::<SoundKind>(&h.ctx).is_none());
    h.get_by_label("Unfavorite Crosswind · layered");
    assert!(h.query_by_label("Understory · splits").is_none());
    let app = &h.state().as_ref().unwrap().0;
    assert_eq!(app.session.undo_len(), 0);
    assert_eq!(
        app.files.view.recent.as_slice(),
        ["rizz://Racks/Crosswind · layered"]
    );
    assert_eq!(
        app.files.view.favorites.as_slice(),
        ["rizz://Racks/Crosswind · layered"]
    );
}

#[test]
fn browser_midi_enter_inserts_on_selected_track_and_rejects_overlap() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("Notes.mid");
    std::fs::write(
        &path,
        b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x64\x60\x80\x3c\0\0\xff\x2f\0",
    )
    .unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 850.))
        .build_ui_state(
            |ui, state: &mut Option<(RizzApp, TrackId)>| {
                let (app, _) = state.get_or_insert_with(|| {
                    let (mut app, id) = setup(ui.ctx(), dir.path());
                    let mut item = Sample::new(path.to_str().unwrap().into(), "Notes.mid");
                    item.kind = SoundKind::Midi;
                    item.category = "MIDI".into();
                    app.files.view.samples = Arc::new(vec![item]);
                    app.shell.layout.browser_open = true;
                    app.shell.layout.browser_tab = rizz_ui::app_shell::layout::BrowserTab::Files;
                    (app, id)
                });
                app.arrangement(ui, Workspace::default());
            },
            None,
        );
    h.run_steps(4);
    h.get_by_label("Notes.mid").focus();
    h.run_steps(2);
    let before = h.state().as_ref().unwrap().0.session.document().clone();
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    let (app, id) = h.state_mut().as_mut().unwrap();
    assert!(app.session.media.importing());
    settle_browser_midi(app);
    assert_eq!(app.session.document().tracks().len(), before.tracks().len());
    let clips = app.session.document().track(*id).unwrap().clips();
    assert_eq!(clips.len(), 1);
    assert_eq!(clips[0].start().get(), 0);
    assert!(
        app.files
            .place_midi(&mut app.session, path.to_str().unwrap(), 960, Some(*id))
            .unwrap_err()
            .contains("unoccupied")
    );
    app.session.apply(ModelAction::Undo).unwrap();
    assert_eq!(app.session.document(), &before);
}

fn settle_browser_midi(app: &mut RizzApp) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while app.session.media.importing() {
        assert!(std::time::Instant::now() < deadline);
        app.session.tick().unwrap();
        std::thread::sleep(Duration::from_millis(2));
    }
    app.files
        .poll_midi(&egui::Context::default(), app.session.studio_epoch())
        .unwrap();
}

fn midi_request(app: &mut RizzApp, path: &std::path::Path) -> MidiPlacement {
    std::fs::write(
        path,
        b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x64\x60\x80\x3c\0\0\xff\x2f\0",
    )
    .unwrap();
    let mut item = Sample::new(path.to_str().unwrap().into(), "Keys.mid");
    item.kind = SoundKind::Midi;
    app.files.view.samples = Arc::new(vec![item]);
    MidiPlacement {
        source: MidiSource {
            path: path.to_str().unwrap().into(),
            catalog: Arc::downgrade(&app.files.view.samples),
            epoch: app.session.studio_epoch(),
            generation: app.session.edit_generation().unwrap(),
        },
        destination: MidiDestination::NewTrack,
    }
}

#[test]
fn refused_midi_supersedes_both_stages_of_a_delayed_forge_request() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let ctx = egui::Context::default();
    let (mut app, _) = setup(&ctx, root.path());
    let saved = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let (session, id) = crate::windows::forge_synth(saved.path());
    app.session = session;
    let before = app.session.document().clone();
    for delivered in [false, true] {
        app.files.view.samples = Arc::new(vec![Sample::forge(
            rizz_dsp::forge::presets::find("Crosswalk").unwrap(),
        )]);
        app.dispatch_library(Some(LibraryAction {
            kind: SoundKind::Forge("Crosswalk"),
            target: LibraryTarget::Track(id),
        }))
        .unwrap();
        if delivered {
            let (track, name) = app.take_forge_preset().unwrap();
            app.windows.forge.choose_preset(&app.session, track, name);
            assert!(app.windows.forge.open);
        }
        let mut placement = midi_request(&mut app, &root.path().join("Keys.mid"));
        placement.destination = MidiDestination::Selected(None);
        placement.send(&ctx);
        app.library_actions(&ctx, false);
        assert!(app.take_forge_preset().is_none());
        assert!(!app.windows.forge.open && app.windows.forge.take_loaded().is_none());
        assert!(app.files.midi.is_none() && app.files.view.recent.is_empty());
        assert!(Arc::ptr_eq(&before, app.session.document()));
    }
}

#[test]
fn browser_midi_refuses_missing_selection_competition_and_stale_or_blocked_plus() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let ctx = egui::Context::default();
    let (mut app, id) = setup(&ctx, dir.path());
    let path = dir.path().join("Keys.mid");
    let p = midi_request(&mut app, &path);
    app.session
        .apply(ModelAction::Select(Default::default()))
        .unwrap();
    let before = app.session.document().clone();
    let depth = app.session.undo_len();
    for destination in [
        MidiDestination::Selected(None),
        MidiDestination::Selected(Some(id)),
    ] {
        assert!(
            app.browser_midi(
                &ctx,
                MidiPlacement {
                    destination,
                    ..p.clone()
                }
            )
            .is_err()
        );
    }
    let mut stale = p.clone();
    stale.source.epoch += 1;
    assert!(app.browser_midi(&ctx, stale).is_err());
    p.clone().send(&ctx);
    MidiPlacement {
        destination: MidiDestination::Lane(id, 0),
        ..p.clone()
    }
    .send(&ctx);
    app.library_actions(&ctx, false);
    p.clone().send(&ctx);
    app.library_actions(&ctx, true);
    app.shell.show_about = true;
    p.clone().send(&ctx);
    app.library_actions(&ctx, false);
    app.shell.show_about = false;
    ctx.run_ui(
        egui::RawInput {
            focused: false,
            ..Default::default()
        },
        |_| {
            p.clone().send(&ctx);
            app.library_actions(&ctx, false);
        },
    )
    .textures_delta
    .clear();
    let current = midi_request(&mut app, &path);
    assert!(app.browser_midi(&ctx, p).is_err());
    assert!(!app.session.media.importing() && app.files.midi.is_none());
    assert!(Arc::ptr_eq(&before, app.session.document()));
    assert_eq!(app.session.undo_len(), depth);
    assert!(app.files.view.recent.is_empty());
    ctx.run_ui(
        egui::RawInput {
            focused: true,
            ..Default::default()
        },
        |_| {
            current.clone().send(&ctx);
            app.library_actions(&ctx, false);
        },
    )
    .textures_delta
    .clear();
    settle_browser_midi(&mut app);
    assert_eq!(
        app.session.document().tracks().len(),
        before.tracks().len() + 1
    );
    assert_eq!(app.files.view.recent.as_slice(), [path.to_str().unwrap()]);
}

#[test]
fn browser_midi_rack_draft_vetoes_admission_and_late_publication() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let ctx = egui::Context::default();
    let (mut app, id) = setup(&ctx, dir.path());
    let mut p = midi_request(&mut app, &dir.path().join("Keys.mid"));
    let draft = egui::Id::unique(("rack draft", app.session.studio_epoch(), id));
    let before = app.session.document().clone();
    let selection = app.session.selection();
    let depth = app.session.undo_len();
    ctx.data_mut(|m| m.insert_temp(draft, true));
    for destination in [
        MidiDestination::Selected(Some(id)),
        MidiDestination::Lane(id, 960),
    ] {
        p.destination = destination;
        assert!(
            app.browser_midi(&ctx, p.clone())
                .unwrap_err()
                .contains("pending rack")
        );
        assert!(!app.session.media.importing() && app.files.midi.is_none());
    }
    ctx.data_mut(|m| m.insert_temp(draft, false));
    app.browser_midi(&ctx, p).unwrap();
    ctx.data_mut(|m| m.insert_temp(draft, true));
    app.files.guard_midi_publication(&ctx, &app.session);
    settle_browser_midi(&mut app);
    assert!(app.session.rack_draft_pending(&ctx, id));
    assert!(Arc::ptr_eq(&before, app.session.document()));
    assert_eq!(app.session.selection(), selection);
    assert_eq!(app.session.undo_len(), depth);
    assert!(app.files.view.recent.is_empty());
}

#[test]
fn browser_midi_host_escape_vetoes_ready_publication_and_same_frame_plus() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let ctx = egui::Context::default();
    let (mut app, id) = setup(&ctx, dir.path());
    let plus = midi_request(&mut app, &dir.path().join("Keys.mid"));
    let before = app.session.document().clone();
    let depth = app.session.undo_len();
    app.browser_midi(
        &ctx,
        MidiPlacement {
            destination: MidiDestination::Lane(id, 960),
            ..plus.clone()
        },
    )
    .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !app.session.media.pattern_ready() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    let raw = egui::RawInput {
        events: vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        ..Default::default()
    };
    ctx.run_ui(raw, |ui| {
        plus.clone().send(&ctx);
        app.ui(ui);
        assert!(MidiPlacement::take(&ctx).is_none());
        assert!(app.files.escape_pressed(&ctx));
    })
    .textures_delta
    .clear();
    assert!(app.files.midi.is_none() && !app.session.media.importing());
    assert!(Arc::ptr_eq(&before, app.session.document()));
    assert_eq!(app.session.undo_len(), depth);
    assert!(app.session.settings.sound_recent.is_empty());
}

#[test]
fn browser_midi_drop_binds_lane_and_rejects_cancel_or_edit_undo_aba() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let ctx = egui::Context::default();
    let (mut app, selected) = setup(&ctx, dir.path());
    let path = dir.path().join("Keys.mid");
    std::fs::write(
        &path,
        b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x64\x60\x80\x3c\0\0\xff\x2f\0",
    )
    .unwrap();
    let mut item = Sample::new(path.to_str().unwrap().into(), "Keys.mid");
    item.kind = SoundKind::Midi;
    app.files.view.samples = Arc::new(vec![item]);
    let add = |id| {
        ModelAction::Edit(EditCommand::AddTrack {
            id,
            name: "Other".into(),
            color: Rgb::new(50, 90, 80),
            index: None,
        })
    };
    let lane = TrackId::new();
    app.session.apply(add(lane)).unwrap();
    app.session
        .apply(ModelAction::Select(Selection {
            track: Some(selected),
            clips: vec![],
        }))
        .unwrap();
    let mut p = MidiPlacement {
        source: MidiSource {
            path: path.to_str().unwrap().into(),
            catalog: Arc::downgrade(&app.files.view.samples),
            epoch: app.session.studio_epoch(),
            generation: app.session.edit_generation().unwrap(),
        },
        destination: MidiDestination::Lane(lane, 1920),
    };
    let before = app.session.document().clone();
    app.browser_midi(&ctx, p.clone()).unwrap();
    app.files.cancel_midi();
    settle_browser_midi(&mut app);
    assert!(app.files.view.recent.is_empty());
    app.browser_midi(&ctx, p.clone()).unwrap();
    app.files.check_midi_epoch(p.source.epoch + 1);
    settle_browser_midi(&mut app);
    assert!(app.files.view.recent.is_empty());
    assert_eq!(app.session.document(), &before);
    app.browser_midi(&ctx, p.clone()).unwrap();
    app.session.apply(add(TrackId::new())).unwrap();
    app.session.apply(ModelAction::Undo).unwrap();
    let pending = app.files.midi.take().unwrap();
    settle_browser_midi(&mut app);
    assert!(pending.reply.try_recv().unwrap().is_err());
    assert_eq!(app.session.document(), &before);
    assert!(app.browser_midi(&ctx, p.clone()).is_err());
    p.source.generation = app.session.edit_generation().unwrap();
    app.browser_midi(&ctx, p).unwrap();
    assert!(app.files.view.recent.is_empty());
    settle_browser_midi(&mut app);
    assert_eq!(app.files.view.recent.as_slice(), [path.to_str().unwrap()]);
    assert_eq!(
        app.session.document().track(lane).unwrap().clips()[0]
            .start()
            .get(),
        1920
    );
    assert!(
        app.session
            .document()
            .track(selected)
            .unwrap()
            .clips()
            .is_empty()
    );
    app.session.apply(ModelAction::Undo).unwrap();
    assert_eq!(app.session.document(), &before);
}

#[test]
fn browser_enter_guards_pending_import_and_clean_open_changes_epoch_once() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let song = dir.path().join("Target.rizz");
    let midi = dir.path().join("Pending.mid");
    std::fs::write(
        &midi,
        b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x64\x60\x80\x3c\0\0\xff\x2f\0",
    )
    .unwrap();
    let (mut source, id) = setup(&egui::Context::default(), dir.path());
    source.session.save_as(&song).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while source.session.is_saving() {
        assert!(std::time::Instant::now() < deadline);
        source.session.tick().unwrap();
        std::thread::sleep(Duration::from_millis(2));
    }
    drop(source);
    for pending in [false, true] {
        // Drive the installed arrangement route without polling the render
        // queue: the pending case must be dirty *before* the first undo edit.
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280., 850.))
            .build_ui_state(
                |ui, app: &mut Option<RizzApp>| {
                    let app = app.get_or_insert_with(|| {
                        let mut app = RizzApp::null_audio(ui.ctx(), dir.path()).unwrap();
                        let mut item = Sample::new(song.to_str().unwrap().into(), "Target.rizz");
                        item.kind = SoundKind::Project;
                        app.files.view.samples = Arc::new(vec![item]);
                        app.shell.layout.browser_open = true;
                        app.shell.layout.browser_tab =
                            rizz_ui::app_shell::layout::BrowserTab::Files;
                        app
                    });
                    app.arrangement(ui, Workspace::default());
                },
                None,
            );
        h.run_steps(4);
        h.get_by_label("Target.rizz").focus();
        h.run_steps(2);
        let app = h.state_mut().as_mut().unwrap();
        if pending {
            app.files
                .place_midi(&mut app.session, midi.to_str().unwrap(), 0, None)
                .unwrap();
        }
        let before = app.session.document().clone();
        let epoch = app.session.studio_epoch();
        assert_eq!(app.session.undo_len(), 0);
        assert_eq!(app.session.is_dirty(), pending);
        let recent = app.session.settings.sound_recent.clone();
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        let app = h.state().as_ref().unwrap();
        assert_eq!(app.shell.unsaved_dialog_open(), pending);
        if pending {
            assert_eq!(app.session.settings.sound_recent, recent);
            h.get_by_label("Cancel").click();
            h.run_steps(4);
            let app = h.state().as_ref().unwrap();
            assert!(!app.shell.unsaved_dialog_open());
            assert!(Arc::ptr_eq(&before, app.session.document()));
            assert_eq!(app.session.studio_epoch(), epoch);
            assert!(app.session.is_dirty());
            let app = h.state_mut().as_mut().unwrap();
            app.session.new_confirmed().unwrap();
            let replacement = app.session.document().clone();
            settle_browser_midi(app);
            assert!(app.files.midi.is_none());
            assert!(Arc::ptr_eq(&replacement, app.session.document()));
            assert!(
                !app.files
                    .view
                    .recent
                    .iter()
                    .any(|p| std::path::Path::new(p) == midi)
            );
        } else {
            assert_eq!(app.session.studio_epoch(), epoch + 1);
            assert_eq!(app.session.project_path(), Some(song.as_path()));
            assert!(app.session.document().track(id).is_some());
            assert_eq!(
                app.session.settings.sound_recent.as_slice(),
                [song.to_str().unwrap()]
            );
        }
    }
}

#[test]
fn browser_project_origin_survives_guard_and_palette_open_preserves_sound_slots() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let ctx = egui::Context::default();
    let (mut app, _) = setup(&ctx, dir.path());
    let song = dir.path().join("Choice.rizz");
    let path = song.display().to_string();
    app.session.save_as(&song).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while app.session.is_saving() {
        assert!(std::time::Instant::now() < deadline);
        app.session.tick().unwrap();
        std::thread::sleep(Duration::from_millis(2));
    }
    let mut item = Sample::new(path.clone(), "Choice.rizz");
    item.kind = SoundKind::Project;
    app.files.view.samples = Arc::new(vec![item]);
    let full: Vec<_> = (0..64).map(|i| format!("{i}.wav")).collect();
    app.files.view.recent = Arc::new(full.clone());
    app.session.settings.sound_recent.clone_from(&full);
    let epoch = app.session.studio_epoch();
    app.session
        .apply(ModelAction::OpenRecent(path.clone()))
        .unwrap();
    app.actions(None).unwrap();
    assert_eq!(app.session.studio_epoch(), epoch + 1);
    assert_eq!(app.session.settings.sound_recent, full);
    assert_eq!(*app.files.view.recent, full);

    app.shell.open_song(
        dir.path().join("Missing.rizz").display().to_string(),
        &mut app.session,
    );
    assert!(app.actions(None).is_err());
    assert_eq!(app.session.settings.sound_recent, full);

    app.session
        .apply(ModelAction::Edit(EditCommand::AddTrack {
            id: TrackId::new(),
            name: "Temporary".into(),
            color: Rgb::new(1, 2, 3),
            index: None,
        }))
        .unwrap();
    app.shell.open_song(path.clone(), &mut app.session);
    let continuation = app.shell.pending_guard().unwrap();
    assert_eq!(app.session.settings.sound_recent, full);
    app.session
        .save_as(dir.path().join("Temporary.rizz"))
        .unwrap();
    while app.session.is_saving() {
        assert!(std::time::Instant::now() < deadline);
        app.session.tick().unwrap();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!app.session.is_dirty());
    app.shell.resume_after_save(continuation, &mut app.session);
    app.actions(None).unwrap();
    assert_eq!(app.session.studio_epoch(), epoch + 2);
    assert_eq!(app.session.settings.sound_recent.len(), 64);
    assert_eq!(app.session.settings.sound_recent[0], path);
    assert_eq!(app.session.settings.sound_recent[1..], full[..63]);
}

#[test]
fn browser_slot_order_is_checked_and_chain_undo_restores_document() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let (mut app, id) = setup(&egui::Context::default(), dir.path());
    let mut item = Sample::new("rizz://Chains/Slate Punch".into(), "Slate Punch");
    item.kind = SoundKind::Chain("Slate Punch");
    app.files.view.samples = Arc::new(vec![item]);
    let before = app.session.document().clone();
    let depth = app.session.undo_len();
    let action = LibraryAction {
        kind: SoundKind::Chain("Slate Punch"),
        target: LibraryTarget::Slot(DeviceTarget::Track(id), 0, None),
    };
    app.dispatch_library(Some(action)).unwrap();
    assert_eq!(app.session.document().track(id).unwrap().devices().len(), 2);
    assert_eq!(
        app.session.settings.sound_recent.as_slice(),
        ["rizz://Chains/Slate Punch"]
    );
    assert!(app.dispatch_library(Some(action)).is_err());
    assert_eq!(app.session.undo_len(), depth + 1);
    app.session.apply(ModelAction::Undo).unwrap();
    assert_eq!(app.session.document(), &before);
}

#[test]
fn vetoed_forge_close_cannot_discard_a_later_edit() {
    use rizz_ui::app_shell::dialogs::GuardedAction;

    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut app =
        RizzApp::null_audio(&egui::Context::default(), root.path().join("profile")).unwrap();
    let (session, id) = crate::windows::forge_synth(root.path());
    app.session = session;
    app.shell
        .resume_after_save(GuardedAction::Close, &mut app.session);
    app.windows.forge.begin_test_conversion(&app.session, id);
    assert!(app.shell.take_close_confirmed());
    assert!(app.guard_close().unwrap_err().contains("Forge"));
    assert!(
        app.open_welcome_project(root.path().join("unopened.rizz"))
            .unwrap_err()
            .contains("Forge")
    );
    app.windows.forge = Default::default();
    app.session
        .apply(ModelAction::Edit(EditCommand::AddTrack {
            id: TrackId::new(),
            name: "After veto".into(),
            color: Rgb::new(50, 90, 80),
            index: None,
        }))
        .unwrap();
    assert!(app.session.is_dirty());
    assert!(!app.shell.request_close(&app.session));
    assert!(app.shell.unsaved_dialog_open());
}

#[test]
fn local_forge_edits_block_style_launch_late_open_and_project_replacement() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut app =
        RizzApp::null_audio(&egui::Context::default(), root.path().join("profile")).unwrap();
    let (session, id) = crate::windows::forge_synth(root.path());
    app.session = session;
    clean(&app.session).unwrap();
    let original = app.session.document().clone();
    let path = root.path().join("song.rizz");
    let epoch = app.session.studio_epoch();
    app.windows.forge.begin_test_conversion(&app.session, id);
    for style in ["minimal", "dubstep"] {
        let launch = LibraryAction {
            kind: SoundKind::Style(style),
            target: LibraryTarget::NewSong,
        };
        assert!(
            app.dispatch_library(Some(launch))
                .unwrap_err()
                .contains("Forge")
        );
        assert!(app.files.style.is_none());
        // Only the local Forge draft changes between launch and completion.
        app.windows.forge = Default::default();
        app.guard_replacement().unwrap();
        let (tx, result) = mpsc::channel();
        app.files.style = Some(PendingStyle {
            id: style,
            epoch,
            generation: app.session.edit_generation(),
            path: app.session.project_path().map(PathBuf::from),
            original: original.clone(),
            result,
        });
        app.windows.forge.begin_test_conversion(&app.session, id);
        tx.send(Ok(path.clone())).unwrap();
        let error = app.dispatch_library(None).unwrap_err();
        assert!(error.contains("open the new song manually"));
        assert!(error.contains(path.to_str().unwrap()));
        assert!(app.files.style.is_none());
    }
    for action in [
        ModelAction::Command(rizz_ui::keymap::CommandId::NewProject),
        ModelAction::OpenRecent(path.to_string_lossy().into_owned()),
        ModelAction::OpenBrowserSong(path.to_string_lossy().into_owned()),
    ] {
        app.session.requests.push(action);
        assert!(app.actions(None).unwrap_err().contains("Forge"));
    }
    assert_eq!(app.session.studio_epoch(), epoch);
    assert!(Arc::ptr_eq(app.session.document(), &original));
    assert!(app.windows.forge.browser_draft().is_some());
    assert_eq!(app.session.undo_len(), 0);
}

#[test]
fn dirty_style_request_and_late_song_cannot_replace_user_edits() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let (mut app, _) = setup(&egui::Context::default(), dir.path());
    let before = app.session.document().clone();
    assert!(
        app.dispatch_library(Some(LibraryAction {
            kind: SoundKind::Style("minimal"),
            target: LibraryTarget::NewSong
        }))
        .is_err()
    );
    assert!(app.files.style.is_none());
    let (tx, result) = mpsc::channel();
    tx.send(Ok(dir.path().join("Song.rizz"))).unwrap();
    app.files.style = Some(PendingStyle {
        id: "dubstep",
        epoch: app.session.studio_epoch(),
        generation: app.session.edit_generation(),
        path: app.session.project_path().map(PathBuf::from),
        original: before.clone(),
        result,
    });
    assert!(
        app.dispatch_library(None)
            .unwrap_err()
            .contains("open the new song manually")
    );
    assert_eq!(app.session.document(), &before);
}
