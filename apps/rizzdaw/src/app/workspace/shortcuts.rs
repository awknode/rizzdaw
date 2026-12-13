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

fn tool(h: &mut App<'_>, key: Key) {
    h.key_press_modifiers(Modifiers::ALT, key);
    h.run_steps(4);
}

#[test]
fn tools_launch_from_arrangement_and_focused_editor_without_recording() {
    use crate::studio::Tab;
    for floating in [false, true] {
        let dir = Staging::new(&std::env::temp_dir()).unwrap();
        let mut h = workspace(&dir);
        h.state_mut().as_mut().unwrap().shell.layout.studio_floating = floating;
        for (key, tab) in [
            (Key::Num1, Tab::Midi),
            (Key::Num2, Tab::Drums),
            (Key::Num3, Tab::Sampler),
            (Key::Num4, Tab::Record),
        ] {
            tool(&mut h, key);
            let app = h.state().as_ref().unwrap();
            assert_eq!(app.studio.active_tab(), Some(tab));
            assert!(app.host.focused && !app.studio.exclusive());
        }
        tool(&mut h, if floating { Key::Num5 } else { Key::Num6 });
        let app = h.state().as_ref().unwrap();
        assert_eq!(app.canvas.visible(), floating);
        assert_eq!(app.ideas.is_some(), !floating);
        assert_eq!(app.session.undo_len(), 0);
    }
}

#[test]
fn header_arm_switches_one_shot_target_without_editing_or_opening_input() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = workspace(&dir);
    let app = h.state_mut().as_mut().unwrap();
    let ids = [TrackId::new(), TrackId::new()];
    for (id, name) in ids.into_iter().zip(["Vocal", "Guitar"]) {
        app.session
            .apply(ModelAction::Edit(EditCommand::AddTrack {
                id,
                name: name.into(),
                color: Rgb::new(100, 180, 240),
                index: None,
            }))
            .unwrap();
    }
    let history = app.session.undo_len();
    h.run_steps(4);
    for (id, name) in ids.into_iter().zip(["Vocal", "Guitar"]) {
        h.get_by_label(&format!("Arm track {name}")).click();
        h.run_steps(4);
        let app = h.state().as_ref().unwrap();
        assert_eq!(
            app.studio.take_view(&app.session).unwrap().target.track,
            Some(id)
        );
        assert!(app.studio.input_peaks().is_none());
        assert!(app.studio.record_panel_open());
    }
    h.get_by_label("Disarm track Guitar").click();
    h.run_steps(4);
    let app = h.state().as_ref().unwrap();
    assert!(!app.studio.record_panel_open());
    assert!(app.studio.take_view(&app.session).is_none());
    assert_eq!(app.session.undo_len(), history);
}

#[test]
fn overdub_here_latches_clicked_track_and_beat_without_opening_input() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = workspace(&dir);
    let app = h.state_mut().as_mut().unwrap();
    let track = TrackId::new();
    let media = MediaId::new();
    let hash = Blake3Hex::new("0".repeat(64)).unwrap();
    for edit in [
        EditCommand::AddTrack {
            id: track,
            name: "Guitar".into(),
            color: Rgb::new(100, 180, 240),
            index: None,
        },
        EditCommand::AddMedia {
            media: MediaRef::new(media, "guitar.wav", hash, 1, 48000, 96000).unwrap(),
        },
        EditCommand::AddClip {
            track,
            clip: Clip::new(ClipId::new(), media, Ticks(0), Ticks(3840))
                .unwrap()
                .with_name("Verse"),
        },
    ] {
        app.session.apply(ModelAction::Edit(edit)).unwrap();
    }
    let history = app.session.undo_len();
    app.shell.arrange.set_view(0.05, 0.);
    h.run_steps(4);
    let pos = h.get_by_label("clip Verse").rect().left_center() + vec2(48., 0.);
    h.event(Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.run_steps(1);
    }
    h.run_steps(6);
    h.get_by_label("Overdub here").click();
    h.run_steps(4);
    let app = h.state().as_ref().unwrap();
    let view = app.studio.take_view(&app.session).unwrap();
    assert_eq!(view.phase, "Ready");
    assert_eq!(view.target.track, Some(track));
    assert_eq!(view.target.at, 960);
    assert!(app.studio.input_peaks().is_none());
    assert_eq!(app.session.undo_len(), history);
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
    tool(&mut h, Key::Num4);
    assert!(!h.state().as_ref().unwrap().studio.visible());
    tool(&mut h, Key::ArrowRight);
    assert_eq!(
        h.state().as_ref().unwrap().session.selection(),
        Selection::default()
    );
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
    tool(&mut h, Key::ArrowRight);
    assert_eq!(
        h.state().as_ref().unwrap().session.selection(),
        Selection::single(id, track)
    );
    assert!(!h.state().as_ref().unwrap().studio.visible());
    chord(&mut h, Key::A);
    assert_eq!(h.state().as_ref().unwrap().session.selection().clips, [id]);
    chord(&mut h, Key::Z);
    let session = &h.state().as_ref().unwrap().session;
    assert_eq!(session.undo_len(), history - 1);
    assert_eq!(session.document().tracks()[0].clips()[0].start(), Ticks(0));
    h.state_mut().as_mut().unwrap().windows.error = Some("Test modal".into());
    tool(&mut h, Key::PageDown);
    assert_eq!(h.state().as_ref().unwrap().session.selection().clips, [id]);
}

#[test]
fn escape_dismisses_the_step_menu_before_the_editor() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = workspace(&dir);
    tool(&mut h, Key::Num2);
    let grid = h.get_by_label("Pad 1 step 1 velocity 121").rect();
    let pos = grid.min + vec2(grid.width() / 32., grid.height() / 8.);
    h.hover_at(pos);
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Secondary,
            modifiers: Modifiers::NONE,
        });
    }
    h.run_steps(4);
    h.get_by_label("Clear row");
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(h.query_by_label("Clear row").is_none());
    h.get_by_label("Undo beat");
    assert!(h.state().as_ref().unwrap().studio.visible());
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
    tool(&mut h, Key::Num5);
    assert!(!h.state().as_ref().unwrap().canvas.visible());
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
        tool(&mut h, Key::Num4);
        assert!(!h.state().as_ref().unwrap().studio.record_panel_open());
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
