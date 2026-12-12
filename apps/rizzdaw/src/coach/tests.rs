use std::fs;

use egui::{Event, Key, Modifiers};
use egui_kittest::{Harness, kittest::Queryable};
use rizz_core::{Document, ProjectId, ProjectMeta, Rgb, Track, TrackId};
use rizz_engine::mix::{Patch, Point, Role};
use rizz_ui::{
    keymap::CommandId,
    model::{ModelAction, UiModel},
};
use rizzdaw_cli::Staging;
use serde_json::{Value, json};

use super::{load::load, plan::preview, save_recipe};
use crate::RizzApp;

#[test]
fn native_preview_save_apply_undo_and_stale_guard() {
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
    h.key_press(Key::F3);
    h.run_steps(3);
    h.get_by_label_contains("Fade up over bars 1–4");
    h.get_by_label("F2  ·  2 bars").click();
    h.run_steps(3);
    h.get_by_label_contains("Fade up over bars 1–2");
    for label in ["Bar 1", "Bar 4", "−60 dB", "0 dB", "Apply"] {
        assert!(h.output().shapes.iter().any(|item| matches!(&item.shape,
            egui::Shape::Text(text) if text.galley.text() == label && item.clip_rect.contains_rect(text.visual_bounding_rect()))), "hidden: {label}");
    }
    h.key_press(Key::F1);
    h.run_steps(3);
    h.get_by_label_contains("Fade up over bar 1");
    h.key_press(Key::Enter);
    h.run_steps(3);
    h.get_by_label("Save recipe…");
    // Bypass only the native filename dialog; compare the saved action with
    // the actual patch installed by Apply below.
    let plans = preview(&before, id, "fade in").unwrap();
    let path = save_recipe(dir.path().join("fade"), plans.current()).unwrap();
    assert_eq!(path, dir.path().join("fade.json"));
    let recipe: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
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
    h.key_press(Key::F3);
    h.run_steps(3);
    h.get_by_label_contains("16 kHz over bars 1–4");
    h.state_mut()
        .as_mut()
        .unwrap()
        .session
        .rename_mix_track(id, "Changed")
        .unwrap();
    h.run_steps(3);
    h.get_by_label_contains("Reopen Ideas");
    assert!(h.query_by_label("Apply").is_none());
    assert!(h.query_by_label("Save recipe…").is_none());
    assert!(h.query_by_label("Load recipe…").is_none());
    h.key_press(Key::Escape);
    h.run_steps(4);
    h.get_by_label("Mix Map");
    assert_eq!(h.state().as_ref().unwrap().session.undo_len(), undo + 1);
}

#[test]
fn phrase_tab_order_and_reloaded_nondefault_recipe_matches_the_single_applied_edit() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1024., 640.))
        .build_ui_state(
            |ui, state: &mut Option<(RizzApp, super::Coach)>| {
                let (app, coach) = state.get_or_insert_with(|| {
                    let mut app = RizzApp::null_audio(ui.ctx(), dir.path()).unwrap();
                    app.session.add_mix_bus(Role::Group).unwrap();
                    let coach = super::Coach::open(&app.session);
                    (app, coach)
                });
                coach.show(ui.ctx(), &mut app.session);
            },
            None,
        );
    h.run_steps(4);
    h.get_by_label("Load recipe…");
    h.key_press(Key::Tab);
    h.run_steps(3);
    assert!(h.get_by_label("Fade in").is_focused());
    h.key_press(Key::Tab);
    h.run_steps(3);
    assert!(h.get_by_label("Move left to right").is_focused());
    h.get_by_label("Close filter").click();
    h.run_steps(4);
    h.get_by_label("F3  ·  4 bars").click();
    h.run_steps(4);
    h.get_by_label_contains("300 Hz over bars 1–4");
    let (app, coach) = h.state().as_ref().unwrap();
    let id = coach.selected.unwrap();
    let undo = app.session.undo_len();
    let before = app.session.document().clone();
    let plan = coach.preview.as_ref().unwrap().as_ref().unwrap().current();
    let file = save_recipe(dir.path().join("sweep"), plan).unwrap();
    let saved: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        saved,
        json!({"version":1,"actions":[{"op":"automate","track":id.to_string(),
        "lane":"cutoff","points":[{"tick":0,"value":16000.0},{"tick":15360,"value":300.0}]}]})
    );
    assert!(
        Patch::read(app.session.document().track(id).unwrap())
            .unwrap()
            .cutoff
            .is_empty()
    );
    h.get_by_label("Quieter").click();
    h.run_steps(4);
    // Bypass only the file picker. An invalid import must disarm the old plan.
    let bad = dir.path().join("bad.json");
    fs::write(&bad, "{}").unwrap();
    h.state_mut().as_mut().unwrap().1.load_recipe(&bad, id);
    h.run_steps(4);
    h.get_by_label_contains("Choose a version 1");
    h.get_by_label("Apply").click();
    h.run_steps(4);
    assert_eq!(h.state().as_ref().unwrap().0.session.document(), &before);
    h.state_mut().as_mut().unwrap().1.load_recipe(&file, id);
    fs::remove_file(file).unwrap();
    h.run_steps(4);
    h.get_by_label_contains("Recipe loaded");
    h.get_by_label_contains("300 Hz over bars 1–4");
    assert_eq!(h.state().as_ref().unwrap().0.session.undo_len(), undo);
    h.get_by_label("Apply").click();
    h.run_steps(4);
    let session = &mut h.state_mut().as_mut().unwrap().0.session;
    assert_eq!(session.undo_len(), undo + 1);
    let patch = Patch::read(session.document().track(id).unwrap()).unwrap();
    assert_eq!(json!(patch.cutoff), saved["actions"][0]["points"]);
    session.apply(ModelAction::Undo).unwrap();
    assert_eq!(session.document(), &before);
}

fn track(name: &str, patch: Patch) -> Track {
    patch
        .apply(&Track::new(TrackId::new(), name, Rgb::new(11, 12, 13)))
        .unwrap()
}

#[test]
fn load_recognizes_all_24_exports_and_requires_live_matching_ids() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let lead = track("Lead", Patch::default());
    let id = lead.id();
    let bus = track(
        "Hall",
        Patch {
            role: Role::Room,
            ..Patch::default()
        },
    );
    let base =
        Document::new(ProjectMeta::new(ProjectId::new(), "Song", "", "")).with_track(lead.into());
    let doc = base.clone().with_track(bus.clone().into());
    for phrase in [
        "Fade in",
        "Quieter",
        "Move left to right",
        "Move right to left",
        "Open filter",
        "Close filter",
        "Make space for Hall",
        "Send to Hall",
    ] {
        let plans = preview(&doc, id, phrase).unwrap();
        for (index, choice) in plans.choices.iter().enumerate() {
            let file =
                save_recipe(dir.path().join(format!("choice-{index}.json")), choice).unwrap();
            let (request, loaded) = load(&file, &doc, id).unwrap();
            assert_eq!(request, phrase);
            assert_eq!(loaded.active, index);
            assert_eq!(loaded.current().recipe, choice.recipe);
            assert!(load(&file, &doc, bus.id()).is_err());
            if phrase.ends_with("Hall") {
                let other = base.clone().with_track(
                    track(
                        "Hall",
                        Patch {
                            role: Role::Room,
                            ..Patch::default()
                        },
                    )
                    .into(),
                );
                assert!(load(&file, &other, id).is_err());
            }
            fs::remove_file(file).unwrap();
        }
    }
}

#[test]
fn load_rejects_extra_instructions_ambiguous_json_and_edited_values() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let file = dir.path().join("idea.json");
    let lead = track("Lead", Patch::default());
    let id = lead.id();
    let doc =
        Document::new(ProjectMeta::new(ProjectId::new(), "Song", "", "")).with_track(lead.into());
    let action = format!(
        r#"{{"op":"automate","track":"{id}","lane":"volume","points":[{{"tick":0,"value":-3.0}}]}}"#
    );
    let valid = format!(r#"{{"version":1,"actions":[{action}]}}"#);
    let padded = format!("{valid:<4096}");
    fs::write(&file, &padded).unwrap();
    assert!(load(&file, &doc, id).is_ok());
    let occupied = preview(&doc, id, "fade in")
        .unwrap()
        .current()
        .patch
        .apply(doc.track(id).unwrap())
        .unwrap();
    assert!(load(&file, &doc.clone().with_tracks(vec![occupied.into()]), id).is_err());
    for invalid in [
        format!("{padded} "),
        format!("{valid}{{}}"),
        valid.replace("version\":1", "version\":2"),
        valid.replace("version\":1", "version\":2,\"version\":1"),
        valid.replace(&action, &format!("{action},{action}")),
        valid.replace("automate", "import_audio"),
        valid.replace("\"op\"", r#""op":"delete","op""#),
        valid.replace("\"lane\"", r#""path":"other.json","lane""#),
        valid.replace("\"tick\"", r#""tick":1,"tick""#),
        valid.replace("tick\":0", "tick\":1"),
        valid.replace("-3.0", "-3.0000001"),
        valid.replace("-3.0", "-4.0"),
        valid.replace(&id.to_string(), "Lead"),
        valid.replace(r#"{"tick":0,"value":-3.0}"#, "[0,-3.0]"),
    ] {
        fs::write(&file, &invalid).unwrap();
        assert!(load(&file, &doc, id).is_err(), "accepted {invalid}");
    }
}

#[test]
fn level_variations_keep_other_automation_and_export_the_selected_amount() {
    let existing = vec![Point {
        tick: 960,
        value: 0.2,
    }];
    let lead = track(
        "Lead",
        Patch {
            pan: existing.clone(),
            ..Patch::default()
        },
    );
    let id = lead.id();
    let room = track(
        "Hall",
        Patch {
            role: Role::Room,
            ..Patch::default()
        },
    );
    let target = room.id();
    let doc = Document::new(ProjectMeta::new(ProjectId::new(), "Song", "", ""))
        .with_track(lead.into())
        .with_track(room.into());
    assert!(preview(&doc, id, "move right to left").is_err());
    let quieter = preview(&doc, id, "quieter").unwrap();
    let duck = preview(&doc, id, "make space for Hall").unwrap();
    let send = preview(&doc, id, "send to Hall").unwrap();
    for (i, (offset, dip, level)) in [(-1., 3., -18.), (-3., 6., -12.), (-6., 12., -6.)]
        .into_iter()
        .enumerate()
    {
        let quiet = &quieter.choices[i];
        assert_eq!(
            quiet.patch.volume,
            [Point {
                tick: 0,
                value: offset
            }]
        );
        assert_eq!(quiet.patch.pan, existing);
        let recipe: Value = serde_json::from_str(&quiet.recipe).unwrap();
        assert_eq!(recipe["actions"][0]["points"], json!(quiet.patch.volume));
        for (plan, key, db, amount) in [
            (&duck.choices[i], "duck_from", "duck_db", dip),
            (&send.choices[i], "send", "send_db", level),
        ] {
            assert_eq!(plan.patch.pan, existing);
            let recipe: Value = serde_json::from_str(&plan.recipe).unwrap();
            assert_eq!(
                recipe["actions"][0],
                json!({"op":"route","track":id.to_string(), (key):target.to_string(), (db):amount})
            );
        }
        assert_eq!(duck.choices[i].patch.duck_db, dip);
        assert_eq!(send.choices[i].patch.send_db, level);
    }
}

#[test]
fn save_requires_a_new_json_destination() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let lead = track("Lead", Patch::default());
    let id = lead.id();
    let doc =
        Document::new(ProjectMeta::new(ProjectId::new(), "Song", "", "")).with_track(lead.into());
    let plans = preview(&doc, id, "open filter").unwrap();
    let plan = plans.current();
    let path = dir.path().join("idea.json");
    fs::write(&path, b"original").unwrap();
    for candidate in [path.clone(), dir.path().join("idea")] {
        let error = save_recipe(candidate, plan).unwrap_err();
        assert!(error.contains("already exists"));
        assert_eq!(fs::read(&path).unwrap(), b"original");
    }
    assert!(save_recipe(dir.path().join("song.rizz"), plan).is_err());
    assert!(save_recipe(dir.path().join("missing/idea.json"), plan).is_err());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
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
        let plans = preview(&doc, id, phrase).unwrap();
        let plan = plans.current();
        assert_eq!(plan.patch.position, Some([42., 24.]));
        assert_eq!(
            serde_json::from_str::<Value>(&plan.recipe).unwrap(),
            json!({
                "version":1, "actions":[{"op":"route","track":id.to_string(),(key):dest.to_string(),(db):level}]
            })
        );
    }
    assert_eq!(
        preview(&doc, id, "quieter").unwrap().current().patch.volume,
        [Point {
            tick: 0,
            value: -3.
        }]
    );
    assert_eq!(
        preview(&doc, id, "move left to right")
            .unwrap()
            .current()
            .patch
            .pan,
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
        preview(&doc, id, "open filter")
            .unwrap()
            .current()
            .patch
            .cutoff,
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
