use super::*;
use egui::Modifiers;
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use rizz_core::{
    Clip, ClipId, MediaId, MediaRef, Rgb, Ticks, TrackId, document::Blake3Hex, edit::EditCommand,
};
use rizz_ui::model::{ModelAction, Selection, UiModel};
use rizzdaw_cli::Staging;

type App<'a> = Harness<'a, Option<RizzApp>>;

fn workspace(dir: &Staging) -> App<'_> {
    let mut h = Harness::builder()
        .with_size(vec2(1280., 720.))
        .build_ui_state(
            |ui, app: &mut Option<RizzApp>| {
                app.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), dir.path()).unwrap())
                    .ui(ui);
            },
            None,
        );
    h.run_steps(4);
    h
}

fn chord(h: &mut App<'_>, key: Key) {
    h.key_press_modifiers(Modifiers::COMMAND, key);
    h.run_steps(4);
}

#[test]
fn browser_search_owns_text_edits_until_blur() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = workspace(&dir);
    let app = h.state_mut().as_mut().unwrap();
    let track = TrackId::new();
    let media = MediaId::new();
    let hash = Blake3Hex::new("0".repeat(64)).unwrap();
    let id = ClipId::new();
    for edit in [
        EditCommand::AddTrack {
            id: track,
            name: "Test".into(),
            color: Rgb::new(100, 180, 240),
            index: None,
        },
        EditCommand::AddMedia {
            media: MediaRef::new(media, "kick.wav", hash, 1, 48000, 48000).unwrap(),
        },
        EditCommand::AddClip {
            track,
            clip: Clip::new(id, media, Ticks(0), Ticks(960)).unwrap(),
        },
    ] {
        app.session.apply(ModelAction::Edit(edit)).unwrap();
    }
    app.command(CommandId::SelectAll);
    app.command(CommandId::NudgeRight);
    app.session
        .apply(ModelAction::Select(Selection::default()))
        .unwrap();
    let moved = app.session.document().clone();
    assert!(moved.tracks()[0].clips()[0].start().get() > 0);
    let history = app.session.undo_len();
    h.run_steps(3);

    let search = "Search browser";
    h.get_by_label(search).focus();
    h.run_steps(3);
    h.event(Event::Text("kick".into()));
    h.run_steps(3);
    assert_eq!(h.get_by_label(search).value().as_deref(), Some("kick"));
    chord(&mut h, Key::Z);
    assert_eq!(h.get_by_label(search).value().unwrap_or_default(), "");
    assert_eq!(h.state().as_ref().unwrap().session.undo_len(), history);
    chord(&mut h, Key::Y);
    assert_eq!(h.get_by_label(search).value().as_deref(), Some("kick"));
    chord(&mut h, Key::A);
    h.event(Event::Text("snare".into()));
    h.run_steps(3);
    assert_eq!(h.get_by_label(search).value().as_deref(), Some("snare"));
    let session = &h.state().as_ref().unwrap().session;
    assert!(std::sync::Arc::ptr_eq(&moved, session.document()));
    assert_eq!(session.undo_len(), history);
    assert_eq!(session.selection(), Selection::default());

    h.key_press(Key::Enter);
    h.run_steps(3);
    chord(&mut h, Key::A);
    assert_eq!(h.state().as_ref().unwrap().session.selection().clips, [id]);
    chord(&mut h, Key::Z);
    let session = &h.state().as_ref().unwrap().session;
    assert_eq!(session.undo_len(), history - 1);
    assert_eq!(session.document().tracks()[0].clips()[0].start(), Ticks(0));
}

#[test]
fn palette_cannot_interrupt_a_take() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = workspace(&dir);
    h.state_mut()
        .as_mut()
        .unwrap()
        .command(CommandId::MidiStudio);
    h.run_steps(5);
    h.get_by_label("Overdub").click();
    h.run_steps(4);
    assert!(h.state().as_ref().unwrap().studio.exclusive());
    chord(&mut h, Key::K);
    assert!(!h.state().as_ref().unwrap().shell.palette_open());
    h.get_by_label("Stop take").click();
    h.run_steps(4);
    assert!(!h.state().as_ref().unwrap().studio.exclusive());
}

#[test]
fn palette_returns_keys_to_docked_and_floating_drums() {
    for floating in [false, true] {
        let dir = Staging::new(&std::env::temp_dir()).unwrap();
        let mut h = workspace(&dir);
        let app = h.state_mut().as_mut().unwrap();
        app.shell.layout.studio_floating = floating;
        app.command(CommandId::LoopFour);
        app.command(CommandId::Drums);
        h.run_steps(5);
        h.get_by_label("Empty").click();
        h.run_steps(4);
        assert!(!h.get_by_label("Undo beat").accesskit_node().is_disabled());

        chord(&mut h, Key::K);
        assert!(h.state().as_ref().unwrap().shell.palette_open());
        assert!(h.get_by_label("Command palette search").is_focused());
        h.key_press(Key::Escape);
        h.run_steps(4);
        let app = h.state().as_ref().unwrap();
        assert!(!app.shell.palette_open());
        assert!(app.studio.visible());
        chord(&mut h, Key::Z);
        assert!(h.get_by_label("Undo beat").accesskit_node().is_disabled());
        assert!(h.state().as_ref().unwrap().session.doc().loop_enabled);
    }
}
