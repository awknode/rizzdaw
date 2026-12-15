//! Adapt the native routing model without exposing it to the UI crate.
use super::Session;
use rizz_engine::mix::v2::{Patch, Role};
use rizz_ui::views::mixer::{Bus, Route, RoutingEdit};
use rizz_ui::vm::mixer::ReturnKind;

#[test]
fn mixer_return_round_trip_uses_the_native_undo_stack() {
    use super::{EditCommand, ModelAction, Rgb, RizzApp, TrackId, UiModel, Workspace};
    use egui_kittest::{Harness, kittest::Queryable};
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            |ui, state: &mut Option<RizzApp>| {
                let app =
                    state.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), dir.path()).unwrap());
                app.arrangement(ui, Workspace::default());
            },
            None,
        );
    let track = TrackId::new();
    h.state_mut()
        .as_mut()
        .unwrap()
        .session
        .apply(ModelAction::Edit(EditCommand::AddTrack {
            id: track,
            name: "Keys".into(),
            color: Rgb::new(120, 160, 150),
            index: None,
        }))
        .unwrap();
    h.run_steps(4);
    for name in ["Full mixer", "+ Return", "Room return", "Send from Keys"] {
        h.get_by_label(name).click();
        h.run_steps(4);
    }
    h.get_by_role_and_label(egui::Role::Button, "Room 1")
        .click();
    h.run_steps(4);
    let session = &h.state().as_ref().unwrap().session;
    let source = &session.document().tracks()[0];
    let target = &session.document().tracks()[1];
    assert_eq!(read(target).unwrap().bus, Bus::Room);
    assert_eq!(read(source).unwrap().send, Some(target.id()));
    let depth = session.undo_len();
    h.get_by_label("Send from Keys").click();
    h.run_steps(4);
    let start = h.get_by_label("Send level").rect().left_center() + egui::vec2(70., 0.);
    let end = start - egui::vec2(35., 0.);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    h.event(egui::Event::PointerMoved(start));
    h.event(button(start, true));
    h.run_steps(2);
    h.event(egui::Event::PointerMoved(end));
    h.run_steps(2);
    assert_eq!(h.state().as_ref().unwrap().session.undo_len(), depth);
    h.event(button(end, false));
    h.run_steps(3);
    let session = &h.state().as_ref().unwrap().session;
    assert_eq!(session.undo_len(), depth + 1);
    assert!(read(&session.document().tracks()[0]).unwrap().send_db < -12.);
    h.get_by_label("Disconnect send").click();
    h.run_steps(4);
    let session = &mut h.state_mut().as_mut().unwrap().session;
    assert_eq!(session.undo_len(), depth + 2);
    assert_eq!(read(&session.document().tracks()[0]).unwrap().send, None);
    session
        .apply(ModelAction::Command(super::CommandId::Undo))
        .unwrap();
    assert!(
        read(&session.document().tracks()[0])
            .unwrap()
            .send
            .is_some()
    );
}

fn route(patch: &Patch) -> Route {
    Route {
        bus: match patch.role {
            Role::Track => Bus::Track,
            Role::Return => Bus::Empty,
            Role::Group => Bus::Group,
            Role::Room => Bus::Room,
            Role::Echo => Bus::Echo,
        },
        output: patch.output,
        send: patch.sends.first().map(|s| s.target),
        send_db: patch.sends.first().map_or(patch.idle_send_db, |s| s.db),
    }
}

#[test]
fn mixer_inline_name_is_one_native_undo_and_invalid_names_leave_no_edit() {
    use super::{CommandId, EditCommand, ModelAction, Rgb, TrackId, UiModel};
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut session = Session::new(&crate::AppOptions {
        null_audio: true,
        paths: Some(crate::AppPaths::under(dir.path())),
        ..Default::default()
    })
    .unwrap();
    let track = TrackId::new();
    session
        .apply(ModelAction::Edit(EditCommand::AddTrack {
            id: track,
            name: "Bass".into(),
            color: Rgb::new(120, 160, 150),
            index: None,
        }))
        .unwrap();
    let before = session.document().clone();
    let depth = session.undo_len();
    assert!(apply(&mut session, RoutingEdit::Rename(track, "   ".into())).is_err());
    assert!(
        apply(
            &mut session,
            RoutingEdit::Rename(track, "Bass\nLead".into())
        )
        .is_err()
    );
    apply(&mut session, RoutingEdit::Rename(track, "  Sub  ".into())).unwrap();
    assert_eq!(session.document().track(track).unwrap().name(), "Sub");
    assert_eq!(session.undo_len(), depth + 1);
    session
        .apply(ModelAction::Command(CommandId::Undo))
        .unwrap();
    assert_eq!(session.document(), &before);
}

#[test]
fn mixer_parallel_recipe_is_one_undoable_transaction() {
    use super::{EditCommand, ModelAction, Rgb, RizzApp, Selection, TrackId, UiModel, Workspace};
    use egui_kittest::{Harness, kittest::Queryable};
    use rizz_engine::mix::v2::Tap;
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 800.))
        .build_ui_state(
            |ui, state: &mut Option<RizzApp>| {
                let app =
                    state.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), dir.path()).unwrap());
                app.arrangement(ui, Workspace::default());
            },
            None,
        );
    let id = TrackId::new();
    let session = &mut h.state_mut().as_mut().unwrap().session;
    session
        .apply(ModelAction::Edit(EditCommand::AddTrack {
            id,
            name: "Kit".into(),
            color: Rgb::new(120, 160, 150),
            index: None,
        }))
        .unwrap();
    session
        .apply(ModelAction::Select(Selection {
            track: Some(id),
            clips: vec![],
        }))
        .unwrap();
    let before = session.document().clone();
    let depth = session.undo_len();
    h.run_steps(4);
    for label in ["Full mixer", "+ Return", "Parallel crush"] {
        h.get_by_label(label).click();
        h.run_steps(4);
    }
    let session = &mut h.state_mut().as_mut().unwrap().session;
    assert_eq!(session.undo_len(), depth + 1);
    let tracks = session.document().tracks();
    assert_eq!(tracks.len(), 2);
    let send = Patch::read(&tracks[0]).unwrap().sends[0];
    assert_eq!((send.tap, send.target), (Tap::PreFader, tracks[1].id()));
    assert_eq!(tracks[1].devices().len(), 2);
    session
        .apply(ModelAction::Command(super::CommandId::Undo))
        .unwrap();
    assert_eq!(session.document(), &before);
    assert!(
        rizz_ui::vm::mixer::RECIPES
            .iter()
            .map(|r| (r.0, r.1))
            .eq(rizz_engine::mix::recipes::ALL
                .iter()
                .map(|r| (r.name, r.label)))
    );
}

#[test]
fn mixer_ghost_preview_includes_sub_excludes_bus_and_rejects_changed_targets() {
    use super::{EditCommand, ModelAction, Rgb, RizzApp, Selection, TrackId, UiModel, Workspace};
    use egui_kittest::{Harness, kittest::Queryable};
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440., 900.))
        .build_ui_state(
            |ui, state: &mut Option<RizzApp>| {
                let app =
                    state.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), dir.path()).unwrap());
                app.arrangement(ui, Workspace::default());
            },
            None,
        );
    let session = &mut h.state_mut().as_mut().unwrap().session;
    let add = |id, name: &str| {
        ModelAction::Edit(EditCommand::AddTrack {
            id,
            name: name.into(),
            color: Rgb::new(120, 160, 150),
            index: None,
        })
    };
    let kick = TrackId::new();
    let sub = TrackId::new();
    session.apply(add(kick, "Ghost")).unwrap();
    session.apply(add(sub, "Deep Sub")).unwrap();
    session.apply(add(TrackId::new(), "Ambassador")).unwrap();
    session.apply(add(TrackId::new(), "Pads")).unwrap();
    let bus = session.add_return(ReturnKind::Group).unwrap();
    session.rename_mix_track(bus, "Bass group").unwrap();
    session
        .apply(ModelAction::Select(Selection {
            track: Some(kick),
            clips: vec![],
        }))
        .unwrap();
    let revision = session.edit_generation().unwrap();
    let before = session.undo_len();
    h.run_steps(4);
    for label in ["Full mixer", "+ Return", "Ghost kick pump"] {
        h.get_by_label(label).click();
        h.run_steps(4);
    }
    for label in [
        "Trigger · 1. Ghost",
        "Duck 2 tracks",
        "2. Deep Sub",
        "4. Pads",
        "Mute trigger and apply",
    ] {
        assert!(h.query_by_label(label).is_some(), "missing {label}");
    }
    let session = &mut h.state_mut().as_mut().unwrap().session;
    assert_eq!(session.undo_len(), before);
    assert!(!session.document().track(kick).unwrap().mute());
    session.rename_mix_track(sub, "Keys").unwrap();
    let error = session
        .apply_routing_recipe("ghost_kick_pump", kick, revision)
        .unwrap_err();
    assert!(error.contains("Reopen the recipe"), "{error}");
    assert_eq!(session.undo_len(), before + 1);
    assert!(!session.document().track(kick).unwrap().mute());
}

#[test]
fn mixer_pre_send_and_ghost_trigger_use_one_undo_each() {
    use super::{EditCommand, ModelAction, Rgb, RizzApp, TrackId, UiModel, Workspace};
    use egui_kittest::{Harness, kittest::Queryable};
    use rizz_engine::mix::v2::Tap;
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 800.))
        .build_ui_state(
            |ui, state: &mut Option<RizzApp>| {
                let app =
                    state.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), dir.path()).unwrap());
                app.arrangement(ui, Workspace::default());
            },
            None,
        );
    let pad = TrackId::new();
    let ghost = TrackId::new();
    let s = &mut h.state_mut().as_mut().unwrap().session;
    for (id, name) in [(pad, "Pad"), (ghost, "Ghost")] {
        s.apply(ModelAction::Edit(EditCommand::AddTrack {
            id,
            name: name.into(),
            color: Rgb::new(100, 130, 170),
            index: None,
        }))
        .unwrap();
    }
    let bus = s.add_return(ReturnKind::Empty).unwrap();
    let depth = s.undo_len();
    h.run_steps(4);
    for label in ["Full mixer", "Send from Pad", "Pre"] {
        h.get_by_label(label).click();
        h.run_steps(4);
    }
    h.get_by_role_and_label(egui::Role::Button, "Return 1")
        .click();
    h.run_steps(4);
    let s = &h.state().as_ref().unwrap().session;
    let read = |s: &Session| Patch::read(s.document().track(pad).unwrap()).unwrap();
    assert_eq!(read(s).sends[0].target, bus);
    assert_eq!(read(s).sends[0].tap, Tap::PreFader);
    assert_eq!(s.undo_len(), depth + 1);
    for label in ["Send from Pad", "Use muted trigger", "Duck source: None"] {
        h.get_by_label(label).click();
        h.run_steps(4);
    }
    h.get_by_role_and_label(egui::Role::Button, "Ghost").click();
    h.run_steps(4);
    let s = &mut h.state_mut().as_mut().unwrap().session;
    assert_eq!(s.undo_len(), depth + 2);
    assert_eq!(read(s).duck_from, Some(ghost));
    assert_eq!(read(s).duck.key_tap, Tap::PreFader);
    s.apply(ModelAction::Undo).unwrap();
    assert_eq!(read(s).duck_from, None);
    assert_eq!(read(s).sends.len(), 1);
    s.apply(ModelAction::Undo).unwrap();
    assert!(read(s).sends.is_empty());
}

pub(super) fn read(track: &rizz_core::Track) -> Option<Route> {
    Patch::read(track).ok().as_ref().map(route)
}

pub(super) fn apply(session: &mut Session, edit: RoutingEdit) -> Result<(), String> {
    match edit {
        RoutingEdit::Rename(id, name) => session.rename_mix_track(id, &name),
        RoutingEdit::Recipe {
            name,
            source,
            revision,
        } => session.apply_routing_recipe(name, source, revision),
        RoutingEdit::Intent(intent) => session.apply_mixer_intent(intent),
        RoutingEdit::Add(bus) => session
            .add_return(match bus {
                Bus::Room => ReturnKind::Reverb,
                Bus::Echo => ReturnKind::Delay,
                Bus::Empty => ReturnKind::Empty,
                Bus::Group => ReturnKind::Group,
                Bus::Track => return Err("Choose a return bus".into()),
            })
            .map(|_| ()),
        // A gesture in progress has no stable revision and cannot start an edit.
        RoutingEdit::Send { .. } => Err("Finish the current gesture before editing sends".into()),
    }
}
