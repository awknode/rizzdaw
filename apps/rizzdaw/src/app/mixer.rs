//! Adapt the native routing model without exposing it to the UI crate.
use super::Session;
use rizz_engine::mix::{Patch, Role};
use rizz_ui::views::mixer::{Bus, Route, RoutingEdit};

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
            Role::Group => Bus::Group,
            Role::Room => Bus::Room,
            Role::Echo => Bus::Echo,
        },
        output: patch.output,
        send: patch.send,
        send_db: patch.send_db,
    }
}

pub(super) fn read(track: &rizz_core::Track) -> Option<Route> {
    Patch::read(track).ok().as_ref().map(route)
}

pub(super) fn apply(session: &mut Session, edit: RoutingEdit) -> Result<(), String> {
    match edit {
        RoutingEdit::Add(bus) => session
            .add_mix_bus(match bus {
                Bus::Room => Role::Room,
                Bus::Echo => Role::Echo,
                Bus::Group => Role::Group,
                Bus::Track => return Err("Choose a return bus".into()),
            })
            .map(|_| ()),
        RoutingEdit::Send {
            track,
            previous,
            destination,
            db,
        } => {
            let source = session
                .document()
                .tracks()
                .iter()
                .find(|t| t.id() == track)
                .ok_or("Source track no longer exists")?;
            let mut patch = Patch::read(source)?;
            if route(&patch) != previous {
                return Err("Routing changed; please retry the send".into());
            }
            patch.send = destination;
            patch.send_db = db;
            session.set_mix_patch(track, patch)
        }
    }
}
