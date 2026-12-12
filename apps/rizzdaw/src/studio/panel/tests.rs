use super::*;
use egui::{Key, Modifiers};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use rizz_ui::keymap::CommandId;

#[test]
fn preview_chord_does_not_play_the_song_or_toggle_the_focused_step() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = Harness::builder()
        .with_size(vec2(1280., 720.))
        .build_ui_state(
            |ui, app: &mut Option<crate::RizzApp>| {
                app.get_or_insert_with(|| {
                    crate::RizzApp::null_audio(ui.ctx(), dir.path()).unwrap()
                })
                .ui(ui);
            },
            None,
        );
    h.state_mut().as_mut().unwrap().command(CommandId::Drums);
    h.run_steps(5);
    h.get_by_label("Empty").click();
    h.run_steps(3);
    let grid = h.get_by_label("Pad 1 step 1 velocity 0").rect();
    let pos = grid.min + vec2(grid.width() / 32., grid.height() / 8.);
    h.hover_at(pos);
    h.drag_at(pos);
    h.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(3);
    for playing in [true, false] {
        h.key_press_modifiers(Modifiers::CTRL, Key::Space);
        h.run_steps(4);
        assert_eq!(
            h.get_by_label("Stop preview")
                .accesskit_node()
                .is_disabled(),
            !playing
        );
        assert!(h.get_by_label("Pad 1 step 1 velocity 100").is_focused());
        assert!(!h.state().as_ref().unwrap().session.engine().playing);
    }
}

#[test]
fn preview_requires_editor_focus_and_respects_text_popup_and_take() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut session = Session::new(&crate::AppOptions {
        paths: Some(crate::AppPaths::under(dir.path())),
        null_audio: true,
        ..Default::default()
    })
    .unwrap();
    let mut studio = Studio::default();
    studio.poll(&mut session);
    studio.switch(Some(Tab::Midi));
    studio.set_editor_focus(false);
    let mut h = Harness::builder()
        .with_context_setup(theme::install)
        .with_size(vec2(1280., 720.))
        .build_ui_state(
            |ui, (studio, session, text): &mut (Studio, Session, bool)| {
                if *text {
                    ui.text_edit_singleline(&mut String::new()).request_focus();
                }
                studio.ui(ui, session);
            },
            (studio, session, false),
        );
    let blocked = |h: &mut Harness<'_, (Studio, Session, bool)>| {
        h.key_press_modifiers(Modifiers::CTRL, Key::Space);
        h.run_steps(3);
        assert!(h.state().0.timeline.is_none());
    };
    blocked(&mut h);
    h.state_mut().0.set_editor_focus(true);
    h.state_mut().2 = true;
    h.run_steps(3);
    blocked(&mut h);
    h.state_mut().2 = false;
    h.run_steps(3);
    h.get_by_label("Print CLAP…").click();
    h.run_steps(3);
    h.get_by_label("Default patches");
    blocked(&mut h);
    h.key_press(Key::Escape);
    h.run_steps(3);
    h.get_by_label("Overdub").click();
    h.run_steps(3);
    assert!(h.state().0.exclusive());
    blocked(&mut h);
    assert!(h.state().0.midi.recording());
}
