use super::*;
use crate::{AppOptions, AppPaths};
use egui_kittest::{Harness, kittest::Queryable};

fn harness(home: &std::path::Path) -> Harness<'static, Option<(Canvas, Session)>> {
    let options = AppOptions {
        null_audio: true,
        paths: Some(AppPaths::under(home)),
        ..Default::default()
    };
    let mut h = Harness::builder()
        .with_size(vec2(1280., 720.))
        .build_ui_state(
            move |ui, state: &mut Option<(Canvas, Session)>| {
                let (map, s) = state.get_or_insert_with(|| {
                    theme::install(ui.ctx());
                    let mut c = Canvas::default();
                    c.open();
                    (c, Session::new(&options).unwrap())
                });
                if map.visible() {
                    map.ui(ui, s);
                }
            },
            None,
        );
    h.run_steps(4);
    h
}

fn add_track(s: &mut Session, name: &str) {
    let [r, g, b, _] = theme::track_color(s.doc().tracks.len()).to_array();
    s.apply(Action::Edit(EditCommand::AddTrack {
        id: TrackId::new(),
        name: name.to_string(),
        color: rizz_core::Rgb::new(r, g, b),
        index: None,
    }))
    .unwrap();
}

#[test]
fn tall_map_starts_at_first_row_reveals_last_row_and_fits_all() {
    let home = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let mut h = harness(&home);
    let (map, s) = h.state_mut().as_mut().unwrap();
    add_track(s, "Drums");
    for i in 2..=35 {
        add_track(
            s,
            &format!("A long name for an instrument in the ensemble {i}"),
        );
    }
    let g = Graph::read(s).unwrap();
    map.open();
    h.run_steps(4);
    h.get_by_label("From Drums to Final mix");
    let (map, _) = h.state_mut().as_mut().unwrap();
    let window = map.view.window;
    let first = map.view.screen(g.nodes[0].rect);
    assert_eq!(first.min, window.min + vec2(30., 22.));
    assert!(window.contains_rect(map.view.screen(g.nodes[3].rect)));

    map.select(g.nodes[34].id);
    map.reveal = true;
    h.run_steps(3);
    let view = &h.state().as_ref().unwrap().0.view;
    let last = view.screen(g.nodes[34].rect);
    assert_eq!(last.left(), first.left());
    assert_eq!(last.bottom(), window.bottom() - 22.);
    assert!(window.contains_rect(view.screen(g.nodes[31].rect)));

    h.get_by_label("Fit").click();
    h.run_steps(3);
    let view = &h.state().as_ref().unwrap().0.view;
    for node in &g.nodes {
        assert!(window.shrink(20.).contains_rect(view.screen(node.rect)));
    }
    drop(h);
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn native_view_drag_keyboard_copy_disconnect_undo_and_layout() {
    let home = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let mut h = harness(&home);
    h.get_by_label("Start with a sound");
    let (map, s) = h.state_mut().as_mut().unwrap();
    assert!(!s.is_dirty());
    for name in ["Vocal", "Bass", "Keys", "Drums"] {
        add_track(s, name);
    }
    let original = s.document().clone();
    map.open();
    h.run_steps(4);
    h.get_by_label("Fit").click();
    h.run_steps(3);
    h.get_by_label("Make space for");
    assert!(std::sync::Arc::ptr_eq(
        h.state().as_ref().unwrap().1.document(),
        &original
    ));
    h.get_by_label("Group").click();
    h.run_steps(4);
    h.get_by_label("Echo").click();
    h.run_steps(4);
    let start = h
        .get_by_label("Vocal: Sound goes to · drag to a group or Final mix")
        .rect()
        .center();
    let end = h.get_by_label("Select Group 1").rect().center();
    h.hover_at(start);
    h.run_steps(2);
    h.drag_at(start);
    h.run_steps(2);
    h.hover_at(end);
    h.run_steps(3);
    h.drop_at(end);
    h.run_steps(4);
    let s = &h.state().as_ref().unwrap().1;
    assert_eq!(
        Patch::read(&s.document().tracks()[0]).unwrap().output,
        Some(s.doc().tracks[4].id)
    );
    // Making the vocal duck from its own group would feed a downstream
    // control signal back into the vocal. A duplicate copy is invalid too.
    let g = Graph::read(s).unwrap();
    assert!(g.eligible(0, Route::Space)[4].is_err());
    assert!(g.eligible(0, Route::Copy)[4].is_err());
    h.get_by_label("Also send a copy: Add echo or room without losing the original.")
        .focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    h.get_by_label("06   Echo 1").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    let s = &h.state().as_ref().unwrap().1;
    assert_eq!(
        Patch::read(&s.document().tracks()[0]).unwrap().send,
        Some(s.doc().tracks[5].id)
    );
    h.get_by_label("Disconnect").click();
    h.run_steps(4);
    assert!(
        Patch::read(&h.state().as_ref().unwrap().1.document().tracks()[0])
            .unwrap()
            .send
            .is_none()
    );
    h.get_by_label("Reset").click();
    h.run_steps(4);
    assert!(
        Patch::read(&h.state().as_ref().unwrap().1.document().tracks()[0])
            .unwrap()
            .output
            .is_none()
    );
    h.get_by_label("Undo").click();
    h.run_steps(3);
    assert!(
        Patch::read(&h.state().as_ref().unwrap().1.document().tracks()[0])
            .unwrap()
            .output
            .is_some()
    );
    let start = h.get_by_label("Select Bass").rect().center();
    let end = start + vec2(44., 13.);
    h.hover_at(start);
    h.run_steps(2);
    h.drag_at(start);
    h.run_steps(2);
    h.hover_at(end);
    h.run_steps(3);
    h.drop_at(end);
    h.run_steps(3);
    let s = &h.state().as_ref().unwrap().1;
    assert!(
        Patch::read(&s.document().tracks()[1])
            .unwrap()
            .position
            .is_some()
    );
    assert_eq!(s.undo_len(), 10);
    h.get_by_label("Auto-layout").click();
    h.run_steps(3);
    let s = &h.state().as_ref().unwrap().1;
    assert!(
        Patch::read(&s.document().tracks()[1])
            .unwrap()
            .position
            .is_none()
    );
    h.get_by_label("Back").click();
    h.run_steps(2);
    let (map, s) = h.state().as_ref().unwrap();
    assert!(!map.visible());
    assert_eq!(s.undo_len(), 11);
    drop(h);
    let _ = std::fs::remove_dir_all(home);
}
