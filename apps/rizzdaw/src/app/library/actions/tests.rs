use super::*;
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
fn browser_slot_order_is_checked_and_chain_undo_restores_document() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let (mut app, id) = setup(&egui::Context::default(), dir.path());
    let before = app.session.document().clone();
    let depth = app.session.undo_len();
    let action = LibraryAction {
        kind: SoundKind::Chain("Slate Punch"),
        target: LibraryTarget::Slot(DeviceTarget::Track(id), 0, None),
    };
    app.dispatch_library(Some(action)).unwrap();
    assert_eq!(app.session.document().track(id).unwrap().devices().len(), 2);
    assert!(app.dispatch_library(Some(action)).is_err());
    assert_eq!(app.session.undo_len(), depth + 1);
    app.session.apply(ModelAction::Undo).unwrap();
    assert_eq!(app.session.document(), &before);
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
