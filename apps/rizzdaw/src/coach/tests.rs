use egui::{Event, Key, Modifiers, OutputCommand};
use egui_kittest::{Harness, kittest::Queryable};
use rizz_core::{Document, ProjectId, ProjectMeta, Rgb, Track, TrackId};
use rizz_engine::mix::{Patch, Point, Role};
use rizz_ui::{
    keymap::CommandId,
    model::{ModelAction, UiModel},
};
use rizzdaw_cli::Staging;
use serde_json::{Value, json};

use super::plan::preview;
use crate::RizzApp;

#[test]
fn native_preview_copy_apply_undo_and_stale_guard() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            |ui, app: &mut Option<RizzApp>| {
                app.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), dir.path()).unwrap())
                    .ui(ui);
            },
            None,
        );
    h.run_steps(4);
    h.get_by_label("Ideas").click();
    h.run_steps(4);
    h.get_by_label_contains("Select a track in the arrangement");
    h.key_press(Key::Escape);
    h.run_steps(4);
    let s = &mut h.state_mut().as_mut().unwrap().session;
    let id = s.add_mix_bus(Role::Group).unwrap();
    let before = s.document().clone();
    let undo = s.undo_len();
    h.run_steps(4);
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run_steps(3);
    h.event(Event::Text("Ideas".into()));
    h.run_steps(3);
    h.key_press(Key::Enter);
    h.run_steps(4);
    h.event(Event::Text("fade in".into()));
    h.run_steps(3);
    h.get_by_label_contains("Fade up over bar 1");
    h.key_press(Key::Enter);
    h.run_steps(3);
    h.get_by_label("Copy recipe").click();
    h.step();
    let recipe = h
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|cmd| match cmd {
            OutputCommand::CopyText(text) => Some(serde_json::from_str::<Value>(text).unwrap()),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        recipe,
        json!({"version":1,"actions":[{"op":"automate","track":id.to_string(),
        "lane":"volume","points":[{"tick":0,"value":-60.0},{"tick":3840,"value":0.0}]}]})
    );
    let app = h.state_mut().as_mut().unwrap();
    app.command(CommandId::Undo);
    assert_eq!(app.session.document(), &before);
    assert_eq!(app.session.undo_len(), undo);
    app.session
        .apply(ModelAction::BeginGesture("Busy".into()))
        .unwrap();
    h.run_steps(3);
    h.get_by_label("Apply").click();
    h.run_steps(4);
    h.get_by_label_contains("Finish editing");
    let s = &mut h.state_mut().as_mut().unwrap().session;
    assert_eq!(s.document(), &before);
    s.apply(ModelAction::EndGesture).unwrap();
    h.run_steps(3);
    h.get_by_label("Apply").click();
    h.run_steps(4);
    let s = &h.state().as_ref().unwrap().session;
    assert_eq!(s.undo_len(), undo + 1);
    let patch = Patch::read(s.document().track(id).unwrap()).unwrap();
    assert_eq!(patch.role, Role::Group);
    assert_eq!(json!(patch.volume), recipe["actions"][0]["points"]);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(4);
    assert_eq!(h.state().as_ref().unwrap().session.document(), &before);

    h.get_by_label("Ideas").click();
    h.run_steps(4);
    h.get_by_label("Open filter").click();
    h.run_steps(3);
    h.get_by_label_contains("Open a low-pass filter");
    h.state_mut()
        .as_mut()
        .unwrap()
        .session
        .rename_mix_track(id, "Changed")
        .unwrap();
    h.run_steps(3);
    h.get_by_label_contains("Reopen Ideas");
    assert!(h.query_by_label("Apply").is_none());
    assert!(h.query_by_label("Copy recipe").is_none());
    h.key_press(Key::Escape);
    h.run_steps(4);
    h.get_by_label("Mix Map");
    assert_eq!(h.state().as_ref().unwrap().session.undo_len(), undo + 1);
}

fn track(name: &str, patch: Patch) -> Track {
    patch
        .apply(&Track::new(TrackId::new(), name, Rgb::new(11, 12, 13)))
        .unwrap()
}

#[test]
fn phrases_preserve_settings_and_decline_ambiguous_or_unsafe_edits() {
    let lead = track(
        "Lead",
        Patch {
            position: Some([42., 24.]),
            ..Patch::default()
        },
    );
    let drums = track("Drums", Patch::default());
    let echo = track(
        "Echo",
        Patch {
            role: Role::Echo,
            ..Patch::default()
        },
    );
    let id = lead.id();
    let doc = Document::new(ProjectMeta::new(ProjectId::new(), "Song", "", ""))
        .with_track(lead.into())
        .with_track(drums.clone().into())
        .with_track(echo.clone().into());
    for (phrase, key, dest, db, level) in [
        ("send to Echo", "send", echo.id(), "send_db", -12.),
        (
            "Make space for DRUMS",
            "duck_from",
            drums.id(),
            "duck_db",
            6.,
        ),
    ] {
        let plan = preview(&doc, id, phrase).unwrap();
        assert_eq!(plan.patch.position, Some([42., 24.]));
        assert_eq!(
            serde_json::from_str::<Value>(&plan.recipe).unwrap(),
            json!({
                "version":1, "actions":[{"op":"route","track":id.to_string(),(key):dest.to_string(),(db):level}]
            })
        );
    }
    assert_eq!(
        preview(&doc, id, "quieter").unwrap().patch.volume,
        [Point {
            tick: 0,
            value: -3.
        }]
    );
    assert_eq!(
        preview(&doc, id, "move left to right").unwrap().patch.pan,
        [
            Point {
                tick: 0,
                value: -0.75
            },
            Point {
                tick: 3840,
                value: 0.75
            }
        ]
    );
    assert_eq!(
        preview(&doc, id, "open filter").unwrap().patch.cutoff,
        [
            Point {
                tick: 0,
                value: 300.
            },
            Point {
                tick: 3840,
                value: 16000.
            }
        ]
    );
    for phrase in [
        "fade in then send to Echo",
        "make space for lead",
        "send to Drums",
        "send to missing",
    ] {
        assert!(preview(&doc, id, phrase).is_err());
    }
    let duplicate = doc
        .clone()
        .with_track(track("drums", Patch::default()).into());
    assert!(preview(&duplicate, id, "make space for Drums").is_err());
    let routed = track(
        "Vox",
        Patch {
            send: Some(echo.id()),
            duck_from: Some(id),
            volume: vec![Point {
                tick: 120,
                value: 1.,
            }],
            ..Patch::default()
        },
    );
    let vox = routed.id();
    let doc = doc.with_track(routed.into());
    for phrase in ["fade in", "send to Echo", "make space for Drums"] {
        assert!(preview(&doc, vox, phrase).is_err());
    }
    assert!(preview(&doc, id, "make space for Vox").is_err()); // cycle
}
