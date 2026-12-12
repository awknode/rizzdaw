use super::*;
use egui::Modifiers;
use egui_kittest::{Harness, kittest::Queryable};
use rizz_ui::model::UiModel;
use rizzdaw_cli::Staging;

type App<'a> = Harness<'a, Option<RizzApp>>;

fn studio(dir: &Staging) -> App<'_> {
    let mut h = Harness::builder()
        .with_size(vec2(1280., 720.))
        .build_ui_state(
            |ui, maybe: &mut Option<RizzApp>| {
                maybe
                    .get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), dir.path()).unwrap())
                    .ui(ui);
            },
            None,
        );
    h.run_steps(4);
    h.state_mut()
        .as_mut()
        .unwrap()
        .command(CommandId::MidiStudio);
    h.run_steps(5);
    h
}

fn click(h: &mut App<'_>, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(5);
}

fn editor(h: &App<'_>) -> Rect {
    h.state().as_ref().unwrap().host.last.unwrap().1
}

#[test]
fn take_locks_project_but_leaves_stop_available() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = studio(&dir);
    assert!(h.state().as_ref().unwrap().link_available());
    click(&mut h, "Overdub");
    let app = h.state_mut().as_mut().unwrap();
    assert!(app.studio.exclusive() && !app.link_available());
    app.command(CommandId::NewProject);
    assert!(app.session.requests.is_empty());
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(h.state().as_ref().unwrap().studio.visible());
    click(&mut h, "Stop take");
    assert!(h.state().as_ref().unwrap().link_available());
}

#[test]
fn drawer_presets_float_and_dock_restore_mixer() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = studio(&dir);
    let app = h.state().as_ref().unwrap();
    let drawer = editor(&h);
    assert!(
        drawer.width() > 1240. && (320.0..360.).contains(&drawer.height()),
        "{drawer:?}"
    );
    assert!(app.shell.last_central_rect.height() > 145.);
    let saved_height = app.shell.layout.dock_height;
    click(&mut h, "Compact");
    assert!(editor(&h).height() < drawer.height());
    click(&mut h, "Expand");
    assert!(editor(&h).height() > drawer.height());
    click(&mut h, "Float");
    assert!(
        h.state()
            .as_ref()
            .unwrap()
            .session
            .settings
            .layout
            .studio_floating
    );
    let float = editor(&h);
    assert!(float.width() < drawer.width());
    click(&mut h, "Compact");
    assert!(editor(&h).height() < float.height());
    h.set_size(vec2(840., 540.));
    h.run_steps(6);
    let small = editor(&h);
    assert!(
        small.min.x >= 0. && small.max.x <= 840. && small.max.y <= 540.,
        "{small:?}"
    );
    click(&mut h, "Dock");
    click(&mut h, "Close Studio");
    let app = h.state().as_ref().unwrap();
    assert!(!app.studio.visible() && app.shell.layout.dock_open);
    assert_eq!(app.shell.layout.dock_height, saved_height);
}

#[test]
fn only_focused_pane_handles_edits_and_escape() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = studio(&dir);
    h.state_mut().as_mut().unwrap().command(CommandId::LoopFour);
    h.run_steps(3);
    assert!(h.state().as_ref().unwrap().session.doc().loop_enabled);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(3);
    assert!(h.state().as_ref().unwrap().session.doc().loop_enabled);
    let center = h.state().as_ref().unwrap().shell.last_central_rect.center();
    h.event(Event::PointerMoved(center));
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: center,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.run_steps(2);
    }
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(3);
    assert!(!h.state().as_ref().unwrap().session.doc().loop_enabled);
    h.key_press(Key::Escape);
    h.run_steps(2);
    click(&mut h, "Float");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(!h.state().as_ref().unwrap().studio.visible());
}
