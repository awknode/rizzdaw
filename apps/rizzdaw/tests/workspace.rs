//! From real timeline pointer events to a working editor (not just a tab switch).
use egui::{Modifiers, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use rizz_core::ProjectId;
use rizz_engine::rack::Rack;
use rizz_ui::model::{ModelAction, UiModel, visual::Music};
use rizzdaw::RizzApp;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

struct Song(PathBuf);

impl Song {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("rizz-workspace-{}", ProjectId::new()));
        std::fs::create_dir(&path).unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/afterglow");
        let mut doc: Value = serde_json::from_slice(
            &std::fs::read(source.join("Afterglow-Live.rizz.json")).unwrap(),
        )
        .unwrap();
        for media in doc["project"]["media"].as_array().unwrap() {
            let name = media["rel_path"].as_str().unwrap();
            std::fs::copy(source.join(name), path.join(name)).unwrap();
        }
        // Keep all three editor types in view, even on a short display. Only
        // the first instance of the shared WAV carries a drum recipe.
        let tracks = doc["project"]["tracks"].as_array_mut().unwrap();
        tracks.swap(3, 1);
        tracks[0]["clips"][0]["org.rizzdaw.rack"] = json!(Rack::preset("breaks").unwrap());
        tracks[0]["clips"][0]["name"] = json!("Tagged beat");
        tracks[0]["clips"][1]["name"] = json!("Plain audio");
        std::fs::write(
            path.join("clip.rizz.json"),
            serde_json::to_vec(&doc).unwrap(),
        )
        .unwrap();
        Self(path)
    }

    fn open(&self) -> Harness<'_, Option<RizzApp>> {
        let mut h = Harness::builder()
            .with_size(vec2(1440., 900.))
            .build_ui_state(
                |ui, app: &mut Option<RizzApp>| {
                    app.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), &self.0).unwrap())
                        .ui(ui);
                },
                None,
            );
        let session = &mut h.state_mut().as_mut().unwrap().session;
        session.open(self.0.join("clip.rizz.json")).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while session.busy() {
            assert!(Instant::now() < deadline);
            session.tick().unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
        h.run_steps(4);
        h
    }
}

impl Drop for Song {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn click_clip(h: &mut Harness<'_, Option<RizzApp>>, label: &str) {
    // Full-length clips can extend beyond the viewport. Click one beat
    // inside their visible body, away from the trim/fade/gain handles.
    let rect = h.get_by_label(&format!("clip {label}")).rect();
    let at = pos2(rect.left() + 40., rect.center().y);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(4);
    let s = &h.state().as_ref().unwrap().session;
    let selection = s.selection();
    let [id] = selection.clips.as_slice() else {
        panic!("expected single selection")
    };
    let (t, c) = s.doc().find_clip(*id).unwrap();
    assert_eq!(s.doc().tracks[t].clips[c].name, label);
}

#[test]
fn files_drag_to_sampler_launcher_loads_one_wav_without_importing_a_track() {
    let song = Song::new();
    let folder = song.0.join("library");
    std::fs::create_dir(&folder).unwrap();
    std::fs::copy(song.0.join("break.wav"), folder.join("break λ.wav")).unwrap();
    std::fs::write(
        song.0.join("settings.json"),
        json!({"browser_dir": folder}).to_string(),
    )
    .unwrap();
    let mut h = song.open();
    let count = h.state().as_ref().unwrap().session.doc().tracks.len();
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.query_by_label("break λ.wav").is_none() {
        assert!(Instant::now() < deadline, "Files did not index sample");
        h.step();
    }
    let from = h.get_by_label("break λ.wav").rect().center();
    let to = h.get_by_label("Sampler").rect().center();
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    h.hover_at(from + vec2(12., 0.));
    h.step();
    h.hover_at(to);
    h.run_steps(3);
    h.drop_at(to);
    h.run_steps(5);
    while h.query_by_label("Detect transients").is_none() {
        assert!(Instant::now() < deadline, "Drop did not load a sample");
        h.step();
    }
    let app = h.state().as_ref().unwrap();
    assert_eq!(
        app.shell.active_studio,
        Some(rizz_ui::keymap::CommandId::Sampler)
    );
    assert_eq!(app.session.doc().tracks.len(), count);
    assert!(!app.session.busy());
}

#[test]
fn dismissing_a_clip_menu_keeps_the_editor_and_song_intact() {
    let song = Song::new();
    let mut h = song.open();
    click_clip(&mut h, "MIDI · Glass keys");
    let before = h.state().as_ref().unwrap().session.document().clone();
    h.get_by_label("clip Tagged beat").click_secondary();
    h.run_steps(4);
    assert!(h.ctx.any_popup_open());
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(!h.ctx.any_popup_open());
    h.get_by_label("Update MIDI clip");
    let app = h.state().as_ref().unwrap();
    assert!(Arc::ptr_eq(&before, app.session.document()));
    assert_eq!(app.session.undo_len(), 0);
}

#[test]
fn right_click_arms_a_location_and_record_resets_without_editing_the_song() {
    let song = Song::new();
    let mut h = song.open();
    h.set_size(vec2(1280., 720.));
    h.run_steps(4);
    let session = &h.state().as_ref().unwrap().session;
    let original = session.document().clone();
    let track = session.doc().tracks[0].id;
    let clip = h.get_by_label("clip Tagged beat");
    // Right-click halfway through a two-bar clip. Moving to the menu item
    // must not change the position, even after opening the docked editor.
    clip.click_secondary();
    h.run_steps(4);
    h.get_by_label("Overdub here").click();
    h.run_steps(6);
    let take = h
        .state()
        .as_ref()
        .unwrap()
        .shell
        .arrange
        .take
        .as_ref()
        .unwrap();
    assert_eq!(take.target.track, Some(track));
    assert_eq!(take.target.at, 3840);
    assert_eq!(take.length, 0);
    h.get_by_label("OVERDUB");
    h.key_press_modifiers(Modifiers::ALT, egui::Key::Num4);
    h.run_steps(5);
    let app = h.state().as_ref().unwrap();
    assert!(
        app.shell
            .arrange
            .take
            .as_ref()
            .unwrap()
            .target
            .track
            .is_none()
    );
    assert_eq!(app.session.undo_len(), 0);
    assert!(Arc::ptr_eq(&original, app.session.document()));
    h.get_by_label("NEW TRACK");
    h.get_by_label("Close Studio").click();
    h.run_steps(5);
    assert!(h.state().as_ref().unwrap().shell.arrange.take.is_none());
}

#[test]
fn waveform_mode_preserves_editor_routing_and_song() {
    let song = Song::new();
    let mut h = song.open();
    let original = h.state().as_ref().unwrap().session.document().clone();
    h.get_by_label("Clip previews: Musical").click();
    h.run_steps(4);
    assert!(h.state().as_ref().unwrap().shell.arrange.waveform_only);
    h.get_by_label("clip Tagged beat")
        .click_modifiers(Modifiers::SHIFT);
    h.run_steps(4);
    assert!(h.query_by_label("Undo beat").is_none());
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::E);
    h.run_steps(5);
    h.get_by_label("Undo beat");
    assert_eq!(
        h.state().as_ref().unwrap().shell.active_studio,
        Some(rizz_ui::keymap::CommandId::Drums)
    );
    h.get_by_label("Clip previews: Waveforms").click();
    h.run_steps(4);
    let app = h.state().as_ref().unwrap();
    assert!(!app.shell.arrange.waveform_only);
    assert!(Arc::ptr_eq(&original, app.session.document()));
    assert_eq!(app.session.undo_len(), 0);
}

#[test]
fn draft_transpose_reaches_the_timeline_only_on_update_and_tracks_undo() {
    let song = Song::new();
    let mut h = song.open();
    click_clip(&mut h, "MIDI · Glass keys");
    let id = h.state().as_ref().unwrap().session.selection().clips[0];
    let keys = |app: &RizzApp| {
        let Music::Roll { notes, .. } = app.shell.arrange.previews[&id].music.as_ref() else {
            panic!("missing piano roll");
        };
        notes.iter().map(|n| n.key).collect::<Vec<_>>()
    };
    let original = keys(h.state().as_ref().unwrap());
    assert_eq!(original.len(), 19);
    let revised: Vec<_> = original.iter().map(|n| n + 12).collect();
    // The compact piano roll's Edit menu sits below the main Edit menu.
    h.query_all_by_label("Edit")
        .find(|item| item.rect().top() > 100.)
        .unwrap()
        .click();
    h.run_steps(4);
    h.get_by_label("+12").click();
    h.run_steps(4);
    assert_eq!(keys(h.state().as_ref().unwrap()), original);
    h.get_by_label("Update MIDI clip").click();
    let deadline = Instant::now() + Duration::from_secs(10);
    while keys(h.state().as_ref().unwrap()) != revised {
        assert!(
            Instant::now() < deadline,
            "transpose did not reach arrangement"
        );
        h.step();
    }
    for (action, expected) in [(ModelAction::Undo, original), (ModelAction::Redo, revised)] {
        h.state_mut()
            .as_mut()
            .unwrap()
            .session
            .apply(action)
            .unwrap();
        h.run_steps(4);
        assert_eq!(keys(h.state().as_ref().unwrap()), expected);
    }
}

#[test]
fn one_click_routes_by_clip_not_shared_media_and_browsing_is_clean() {
    let song = Song::new();
    let mut h = song.open();
    let original = h.state().as_ref().unwrap().session.document().clone();
    click_clip(&mut h, "MIDI · Glass keys");
    h.get_by_label("Update MIDI clip");
    click_clip(&mut h, "Tagged beat");
    h.get_by_label("Undo beat");
    let app = h.state().as_ref().unwrap();
    let tagged = app.session.selection().clips[0];
    assert!(matches!(
        app.shell.arrange.previews[&tagged].music.as_ref(),
        Music::Beat { .. }
    ));
    click_clip(&mut h, "Plain audio");
    let app = h.state().as_ref().unwrap();
    let plain = app.session.selection().clips[0];
    assert!(!app.shell.arrange.previews.contains_key(&plain));
    // The decoder is asynchronous; four UI frames can finish before it.
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.query_by_label("Detect transients").is_none() {
        assert!(
            Instant::now() < deadline,
            "Sampler did not load Plain audio"
        );
        h.step();
    }
    click_clip(&mut h, "MIDI · Glass keys");
    h.get_by_label("Update MIDI clip");
    let s = &h.state().as_ref().unwrap().session;
    assert!(Arc::ptr_eq(&original, s.document()));
    assert!(!s.is_dirty());
    assert_eq!(s.undo_len(), 0);
}

#[test]
fn close_reclick_and_return_from_a_floating_map_preserve_the_roll() {
    let song = Song::new();
    let mut h = song.open();
    click_clip(&mut h, "MIDI · Glass keys");
    h.get_by_label("Close Studio").click();
    h.run_steps(4);
    assert!(h.query_by_label("Update MIDI clip").is_none());
    click_clip(&mut h, "MIDI · Glass keys");
    h.get_by_label("Update MIDI clip");
    h.get_by_label("Mix Map").click();
    h.run_steps(5);
    h.get_by_label("Float").click();
    h.run_steps(5);
    h.get_by_label("clip MIDI · Glass keys");
    h.get_by_label("Update MIDI clip");
    h.get_by_label("Back").click();
    h.run_steps(4);
    assert!(h.query_by_label("Back").is_none());
    h.get_by_label("Update MIDI clip");
    assert!(!h.state().as_ref().unwrap().session.is_dirty());
}

#[test]
fn a_click_on_a_grip_opens_the_clip_and_keeps_its_lane_visible_at_720p() {
    let song = Song::new();
    let mut h = song.open();
    h.set_size(vec2(1280., 720.));
    h.run_steps(5);
    let label = "clip Dusk chords";
    let clip = h.get_by_label(label).rect();
    let grip = pos2(clip.center().x, clip.top() + 6.);
    h.hover_at(grip);
    h.step();
    h.drag_at(grip);
    h.step();
    h.drop_at(grip);
    h.run_steps(6);
    let app = h.state().as_ref().unwrap();
    assert!(h.get_by_label(label).rect().bottom() <= app.shell.last_central_rect.bottom());
    h.get_by_label("Return to draft");
    assert!(!app.session.is_dirty());
}

#[test]
fn shift_selection_and_drag_do_not_open_an_editor() {
    let song = Song::new();
    let mut h = song.open();
    let label = "clip Tagged beat";
    h.get_by_label(label).click_modifiers(Modifiers::SHIFT);
    h.run_steps(4);
    assert_eq!(
        h.state().as_ref().unwrap().session.selection().clips.len(),
        1
    );
    assert!(h.query_by_label("Undo beat").is_none());
    let from = h.get_by_label(label).rect().center();
    let to = from + vec2(90., 0.);
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    h.hover_at(to);
    h.step();
    h.drop_at(to);
    h.run_steps(4);
    assert!(h.query_by_label("Undo beat").is_none());
    assert!(h.state().as_ref().unwrap().session.is_dirty());
}
