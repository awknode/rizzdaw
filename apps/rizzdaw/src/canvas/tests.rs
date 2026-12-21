use super::*;
use crate::{AppOptions, AppPaths};
use egui_kittest::{Harness, kittest::Queryable};

fn harness(home: &std::path::Path) -> Harness<'static, Option<(Canvas, Session)>> {
    workspace(home, false)
}

fn workspace(home: &std::path::Path, banner: bool) -> Harness<'static, Option<(Canvas, Session)>> {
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
                if banner {
                    egui::Panel::top("banner").exact_size(40.).show(ui, |ui| {
                        ui.label("Agent Link");
                    });
                }
                let floating = map.floating();
                if map.visible() {
                    map.ui(ui, s);
                }
                if floating {
                    let _ = ui.button("Arrangement");
                }
            },
            None,
        );
    h.run_steps(4);
    h
}

fn drag(h: &mut Harness<'static, Option<(Canvas, Session)>>, start: Pos2, end: Pos2) {
    h.hover_at(start);
    h.run_steps(2);
    h.drag_at(start);
    h.run_steps(2);
    h.hover_at(end);
    h.run_steps(3);
    h.drop_at(end);
    h.run_steps(4);
}

#[test]
fn float_move_resize_and_expand_keep_selection_and_clear_the_banner() {
    let home = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let mut h = workspace(&home, true);
    let (map, s) = h.state_mut().as_mut().unwrap();
    add_track(s, "Voice");
    add_track(s, "Bass");
    map.open();
    let original = s.document().clone();
    h.run_steps(4);
    let banner = h.get_by_label("Agent Link").rect();
    assert!(h.get_by_label("Back").rect().top() > banner.bottom());
    h.get_by_label("Select Bass").click();
    h.run_steps(3);
    h.get_by_label("Float").click();
    h.run_steps(8);
    let window = |ctx: &egui::Context| ctx.memory(|m| m.area_rect(Canvas::layer().id).unwrap());
    let first = window(&h.ctx);
    assert!(first.top() > banner.bottom());
    h.get_by_label("From Bass to Final mix");
    h.get_by_label("+").click();
    h.run_steps(3);
    let zoom = h.state().as_ref().unwrap().0.view.zoom;
    let title = first.center_top() + vec2(0., 12.);
    drag(&mut h, title, title + vec2(55., 24.));
    let moved = window(&h.ctx);
    assert!(moved.left() > first.left() + 30.);
    assert_eq!(h.state().as_ref().unwrap().0.view.zoom, zoom);
    let corner = moved.right_bottom() - vec2(2., 2.);
    drag(&mut h, corner, corner - vec2(410., 130.));
    let smaller = window(&h.ctx);
    assert!(smaller.width() < 600. && smaller.height() < moved.height());
    h.get_by_label("Details").click();
    h.run_steps(3);
    h.get_by_label("Rename");
    h.get_by_label("Expand").click();
    h.run_steps(4);
    h.get_by_label("From Bass to Final mix");
    assert!(h.get_by_label("Back").rect().top() > banner.bottom());
    let (map, s) = h.state().as_ref().unwrap();
    assert!(map.visible() && !map.floating());
    assert!(std::sync::Arc::ptr_eq(&original, s.document()));
    drop(h);
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn outside_click_returns_shortcuts_and_outside_drop_does_not_move_card() {
    let home = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let mut h = workspace(&home, true);
    let (map, s) = h.state_mut().as_mut().unwrap();
    add_track(s, "Voice");
    map.open();
    h.run_steps(4);
    h.get_by_label("Float").click();
    h.run_steps(8);
    assert!(h.state().as_ref().unwrap().0.owns_keyboard(&h.ctx));
    let outside = h.get_by_label("Arrangement").rect().center();
    let card = h.get_by_label("Select Voice").rect().center();
    drag(&mut h, card, outside);
    assert_eq!(h.state().as_ref().unwrap().1.undo_len(), 1);
    h.get_by_label("Arrangement").click();
    h.run_steps(3);
    assert!(!h.state().as_ref().unwrap().0.owns_keyboard(&h.ctx));
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    let (map, s) = h.state().as_ref().unwrap();
    assert!(map.floating());
    assert_eq!(s.undo_len(), 1);
    h.get_by_label("Fit").click();
    h.run_steps(3);
    assert!(h.state().as_ref().unwrap().0.owns_keyboard(&h.ctx));
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    let (map, _) = h.state().as_ref().unwrap();
    assert!(!map.visible() && !map.floating() && !map.owns_keyboard(&h.ctx));
    drop(h);
    let _ = std::fs::remove_dir_all(home);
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
fn mixer_graph_counts_both_send_taps_and_blocks_duplicate_destinations() {
    use rizz_ui::vm::mixer::{Action as Mix, ReturnKind, SendSlot};
    let home = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = harness(home.path());
    let (_, s) = h.state_mut().as_mut().unwrap();
    add_track(s, "Keys");
    let room = s.add_return(ReturnKind::Reverb).unwrap();
    let empty = s.add_return(ReturnKind::Empty).unwrap();
    for (index, target) in [room, empty].into_iter().enumerate() {
        let intent = s.mixer_strips()[0]
            .intent(Mix::Send {
                index,
                value: Some(SendSlot {
                    target,
                    db: -18.,
                    pre: index == 1,
                }),
            })
            .unwrap();
        s.apply_mixer_intent(intent).unwrap();
    }
    let g = Graph::read(s).unwrap();
    assert!(g.edges.contains(&(0, 1, Route::Copy)));
    assert!(g.edges.contains(&(0, 2, Route::Copy)));
    assert_eq!(g.nodes[2].kind(), "RETURN");
    assert!(g.eligible(0, Route::Copy)[2].is_err());
    assert!(g.eligible(0, Route::Main)[2].is_err());
    h.run_steps(3);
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
