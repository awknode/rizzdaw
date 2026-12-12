use super::*;
use crate::{AppOptions, AppPaths, RizzApp};
use egui_kittest::{Harness, kittest::Queryable};
use rizz_ui::keymap::CommandId;
use std::time::Duration;

struct Case(PathBuf);
impl Case {
    fn new() -> Self {
        Self(std::env::temp_dir().join(uuid::Uuid::new_v4().to_string()))
    }
    fn options(&self) -> AppOptions {
        AppOptions {
            paths: Some(AppPaths::under(&self.0)),
            null_audio: true,
            ..Default::default()
        }
    }
}
impl Drop for Case {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn settle(s: &mut Session, studio: &mut Studio) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        s.tick().unwrap();
        studio.poll(s);
        if !studio.busy() && !s.busy() {
            return;
        }
        assert!(Instant::now() < deadline, "{}", studio.status);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn starter_print_undo_and_project_draft() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    let starter = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/afterglow/Afterglow.rizz.json");
    s.open(starter).unwrap();
    settle(&mut s, &mut studio);
    assert!(!s.is_dirty());
    let track = &s.doc().tracks[0];
    s.apply(ModelAction::Select(rizz_ui::model::Selection::single(
        track.clips[0].id,
        track.id,
    )))
    .unwrap();
    assert!(selected_source(&s).unwrap().is_file());
    let n = s.doc().tracks.len();
    studio.switch(Some(Tab::Sampler));
    studio.preview(&s).unwrap();
    assert!(studio.head().is_some());
    assert!(studio.preview.position().is_none());
    assert!(!s.is_dirty());
    studio.print(&s).unwrap();
    studio.switch(None);
    assert!(studio.visible());
    settle(&mut s, &mut studio);
    assert_eq!(s.doc().tracks.len(), n + 1, "{}", studio.status);
    assert_eq!(s.doc().tracks[n].clips[0].length, 3840);
    assert!(selected_source(&s).unwrap().starts_with(&case.0));
    s.apply(ModelAction::Undo).unwrap();
    settle(&mut s, &mut studio);
    assert_eq!(s.doc().tracks.len(), n);
    studio.switch(Some(Tab::Midi));
    assert!(studio.head().is_none());
    let mut pattern = studio.midi.save();
    pattern["notes"] = json!([{"start":0,"duration":480,"key":60,"velocity":112}]);
    studio.midi.restore(&pattern).unwrap();
    let synth = studio.render(120., 48000).unwrap();
    studio.sampled = true;
    let sampled = studio.render(120., 48000).unwrap();
    assert_ne!(sampled, synth);
    assert!(sampled.iter().any(|f| f[0].abs() > 0.05));
    studio.sync(&mut s);
    let draft = s.studio_data().unwrap().clone();
    let path = case.0.join("session.rizz");
    s.save_as(&path).unwrap();
    settle(&mut s, &mut studio);
    s.open(&path).unwrap();
    settle(&mut s, &mut studio);
    assert!(!s.is_dirty());
    assert!(!studio.visible());
    assert_eq!(s.studio_data(), Some(&draft));
    assert_eq!(studio.midi.save(), pattern);
    assert!(studio.sampled);
}

#[test]
fn modal_dispatch_isolated_from_shell_and_null_audio() {
    let case = Case::new();
    let options = case.options();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            move |ui, app: &mut Option<RizzApp>| {
                app.get_or_insert_with(|| RizzApp::new(ui.ctx(), options.clone()).unwrap())
                    .ui(ui);
            },
            None,
        );
    h.state_mut().as_mut().unwrap().command(CommandId::Sampler);
    h.run_steps(5);
    h.get_by_label("Preview").click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);
    h.get_by_label("Record audio").click();
    h.run_steps(3);
    h.get_by_label("Input disabled under null audio. Restart with an audio device to record.");
    h.get_by_label("Piano roll").click();
    h.run_steps(3);
    h.get_by_label("Use sampler");
    // AccessKit labels can still be present behind a clip. Check the painted
    // lane and pitch header, including the actual viewport clipping rectangle.
    let painted_y = |label: &str| {
        h.output()
            .shapes
            .iter()
            .find_map(|item| {
                if let egui::Shape::Text(text) = &item.shape
                    && text.galley.text() == label
                    && item.clip_rect.contains_rect(text.visual_bounding_rect())
                {
                    Some(text.pos.y)
                } else {
                    None
                }
            })
            .unwrap_or_else(|| panic!("hidden roll label: {label}"))
    };
    assert!(painted_y("VEL") - painted_y("PITCH") > 270.);
    h.get_by_label("Close Studio").click();
    h.run_steps(3);
    let app = h.state().as_ref().unwrap();
    assert!(!app.session.is_dirty());
    assert_eq!(app.session.undo_len(), 0);
    assert!(app.session.studio_data().is_none());
}

#[test]
#[ignore = "starts the platform audio backend and enumerates input devices"]
fn input_preferences_are_visible_at_720p() {
    let case = Case::new();
    let mut options = case.options();
    options.null_audio = false;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            move |ui, app: &mut Option<RizzApp>| {
                app.get_or_insert_with(|| RizzApp::new(ui.ctx(), options.clone()).unwrap())
                    .ui(ui);
            },
            None,
        );
    h.state_mut().as_mut().unwrap().command(CommandId::Record);
    h.run_steps(5);
    assert!(h.output().shapes.iter().any(|item| {
        matches!(&item.shape,egui::Shape::Text(text)
            if text.galley.text()=="Save input preferences" && item.clip_rect.contains_rect(text.visual_bounding_rect()))
    }));
}

#[test]
fn take_placement_import_failure_and_epoch_guard() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let mut studio = Studio::default();
    settle(&mut s, &mut studio);
    let tracks = s.doc().tracks.len();
    let folder = case.0.join("Takes");
    let take = print::spawn(
        folder.clone(),
        "Test take",
        vec![[0.1, -0.1]; 4800],
        48000,
        1920,
    )
    .unwrap()
    .join()
    .unwrap()
    .unwrap();
    studio.finished(&mut s, Ok(take.clone()), true);
    settle(&mut s, &mut studio);
    assert_eq!(s.doc().tracks[tracks].clips[0].start, 1920);
    assert_eq!(studio.last_take, Some(take.0));
    let broken = folder.join("damaged.wav");
    std::fs::write(&broken, b"bad audio").unwrap();
    studio.finished(&mut s, Ok((broken.clone(), 0)), true);
    settle(&mut s, &mut studio);
    assert!(studio.status.contains("Import failed"));
    assert_eq!(studio.last_take, Some(broken.clone()));
    assert!(broken.is_file());
    studio.switch(Some(Tab::Sampler));
    studio.print(&s).unwrap();
    s.new_confirmed().unwrap();
    settle(&mut s, &mut studio);
    assert_eq!(s.doc().tracks.len(), tracks);
    assert!(!studio.visible());
    assert!(studio.last_take.is_none());
}

#[test]
fn future_data_stays_intact_and_known_drafts_keep_sibling_keys() {
    let case = Case::new();
    let mut s = Session::new(&case.options()).unwrap();
    let future = json!({"version":22,"future":{"foo":1}});
    s.set_studio_data(future.clone()).unwrap();
    let mut studio = Studio::default();
    studio.poll(&mut s);
    assert!(studio.protected.is_some());
    studio.sampled = true;
    studio.sync(&mut s);
    assert_eq!(s.studio_data(), Some(&future));
    let known = json!({"version":1,"instrument":"synth","midi":studio.midi.save(),"sampler":studio.sampler.save(),"extra":[1,2]});
    s.set_studio_data(known).unwrap();
    let mut reopened = Studio::default();
    reopened.poll(&mut s);
    reopened.sampled = true;
    reopened.sync(&mut s);
    let draft = s.studio_data().unwrap();
    assert_eq!(draft["extra"], json!([1, 2]));
    assert_eq!(draft["instrument"], "sampler");
}
