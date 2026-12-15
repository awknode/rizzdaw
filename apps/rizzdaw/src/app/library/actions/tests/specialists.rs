use super::*;
use crate::studio::Tab;
use rizz_engine::rack::Rack;
use rizz_ui::app_shell::layout::{BrowserTab, DockTab};

#[test]
fn browser_kit_space_auditions_and_enter_loads_only_drums_with_beat_undo() {
    // Audition the other row so a successful preview cannot mask missing
    // load history. Exercise both native and indexed activation paths.
    for native in [true, false] {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let path = dir.path().join("Local.json");
        let local = Rack::preset("breaks").unwrap();
        std::fs::write(&path, serde_json::to_vec(&local).unwrap()).unwrap();
        let (preview, load, expected) = if native {
            ("Local.json", "House beat", Rack::preset("house").unwrap())
        } else {
            ("House beat", "Local.json", local)
        };
        let mut h = Harness::builder()
            .with_size(egui::vec2(1440., 960.))
            .build_ui_state(
                |ui, state: &mut Option<RizzApp>| {
                    let app = state.get_or_insert_with(|| {
                        let mut app = RizzApp::null_audio(ui.ctx(), dir.path()).unwrap();
                        let mut index = super::super::super::index::combined(
                            Some(dir.path()),
                            &Default::default(),
                        )
                        .unwrap();
                        index
                            .samples
                            .retain(|s| s.name == "House beat" || s.path == path.to_str().unwrap());
                        app.files.scan.cancel();
                        app.files.view.samples = Arc::new(index.samples);
                        app.shell.layout.browser_open = true;
                        app.shell.layout.browser_tab = BrowserTab::Files;
                        app.shell.layout.studio_floating = false;
                        app
                    });
                    app.ui(ui);
                },
                None,
            );
        h.run_steps(4);
        let app = h.state().as_ref().unwrap();
        let before = app.session.document().clone();
        let key = |name: &str| {
            app.files
                .view
                .samples
                .iter()
                .find(|s| s.name == name)
                .unwrap()
                .path
                .clone()
        };
        let preview_path = key(preview);
        let load_path = key(load);
        h.get_by_label(preview).focus();
        h.run_steps(2);
        h.key_press(egui::Key::Space);
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while h.state().as_ref().unwrap().files.view.wave.is_none() {
            assert!(std::time::Instant::now() < deadline);
            h.step();
        }
        let app = h.state().as_ref().unwrap();
        let wave = app.files.view.wave.as_ref().unwrap();
        assert!(wave.peaks.iter().any(|&peak| peak > 0.));
        assert!((wave.seconds - 240. / before.tempo().get() as f32).abs() < 0.001);
        assert!(!app.session.is_dirty() && !app.session.engine().playing);
        assert_eq!(app.studio.active_tab(), None);
        assert_eq!(
            app.session.settings.sound_recent.as_slice(),
            [preview_path.as_str()]
        );

        h.get_by_label(load).focus();
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(5);
        let app = h.state().as_ref().unwrap();
        assert_eq!(app.studio.active_tab(), Some(Tab::Drums));
        assert_eq!(
            app.session.studio_data().unwrap()["rack"],
            serde_json::to_value(expected).unwrap()
        );
        assert_eq!(
            app.session.settings.sound_recent.as_slice(),
            [load_path.as_str(), preview_path.as_str()]
        );
        assert!(Arc::ptr_eq(&before, app.session.document()));
        h.get_by_label("Undo beat").click();
        h.run_steps(4);
        let app = h.state().as_ref().unwrap();
        assert_eq!(
            app.session.studio_data().unwrap()["rack"],
            serde_json::to_value(Rack::default()).unwrap()
        );
        assert_eq!(app.session.settings.sound_recent[0], load_path);
        assert_eq!(app.session.undo_len(), 0);
        assert!(Arc::ptr_eq(&before, app.session.document()));
    }
}

#[test]
fn browser_specialist_drags_cannot_create_a_song_load_drums_or_insert_forge_as_fx() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440., 960.))
        .build_ui_state(
            move |ui, state: &mut Option<RizzApp>| {
                let app = state.get_or_insert_with(|| {
                    let (mut app, _) = setup(ui.ctx(), dir.path());
                    let mut index =
                        super::super::super::index::combined(None, &Default::default()).unwrap();
                    index.samples.retain(|s| {
                        matches!(
                            s.kind,
                            SoundKind::Style("minimal")
                                | SoundKind::DrumKit("house")
                                | SoundKind::Forge("Wobble 1/8T")
                        )
                    });
                    app.files.scan.cancel();
                    app.files.view.samples = Arc::new(index.samples);
                    app.shell.layout.browser_open = true;
                    app.shell.layout.browser_tab = BrowserTab::Files;
                    app.shell.layout.dock_open = true;
                    app.shell.layout.dock_tab = DockTab::Devices;
                    app
                });
                app.ui(ui);
            },
            None,
        );
    h.run_steps(4);
    let app = h.state().as_ref().unwrap();
    let before = app.session.document().clone();
    let depth = app.session.undo_len();
    let epoch = app.session.studio_epoch();
    for (name, payload) in [
        ("Glass Orchard", None),
        ("House beat", None),
        ("Wobble 1/8T", Some(SoundKind::Forge("Wobble 1/8T"))),
    ] {
        let start = h.get_by_label(name).rect().center();
        let end = if payload.is_some() {
            h.get_by_label("Insert device at position 1")
                .rect()
                .center()
        } else {
            egui::pos2(740., h.get_by_label("Mute track Voice").rect().center().y)
        };
        h.drag_at(start);
        h.run_steps(2);
        h.event(egui::Event::PointerMoved(start + egui::vec2(14., 0.)));
        h.run_steps(2);
        assert_eq!(
            egui::DragAndDrop::payload::<SoundKind>(&h.ctx).as_deref(),
            payload.as_ref()
        );
        h.event(egui::Event::PointerMoved(end));
        h.run_steps(2);
        h.drop_at(end);
        h.run_steps(4);
        let app = h.state().as_ref().unwrap();
        assert!(app.files.style.is_none() && app.files.forge.is_none());
        assert!(app.files.view.wave.is_none() && !app.files.view.loading);
        assert!(app.session.settings.sound_recent.is_empty());
        assert_eq!(app.studio.active_tab(), None);
        assert_eq!(app.session.studio_epoch(), epoch);
        assert_eq!(app.session.undo_len(), depth);
        assert!(Arc::ptr_eq(&before, app.session.document()));
    }
}
