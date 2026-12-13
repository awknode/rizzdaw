use super::*;
use crate::RizzUi;
use crate::model::DocumentController;
use egui::{Context, Event, Modifiers, PointerButton, RawInput};
use rizz_core::document::Blake3Hex;
use rizz_core::{Clip, MediaId, MediaRef, Rgb, TrackId};
use std::sync::Arc;

/// Three clips, one per lane. Start with a clean undo history.
pub(super) fn fixture(starts: [i64; 3]) -> (DocumentController, [ClipId; 3]) {
    let mut builder = DocumentController::empty();
    let media_id = MediaId::new();
    let media = MediaRef::new(
        media_id,
        "take.wav",
        Blake3Hex::new("a".repeat(64)).unwrap(),
        2,
        48_000,
        480_000,
    )
    .unwrap();
    builder.edit(EditCommand::AddMedia { media }).unwrap();
    let clips = starts.map(|start| {
        let track = TrackId::new();
        builder
            .edit(EditCommand::AddTrack {
                id: track,
                name: "Lane".into(),
                color: Rgb::new(100, 150, 200),
                index: None,
            })
            .unwrap();
        let id = ClipId::new();
        let clip = Clip::new(id, media_id, Ticks(start), Ticks(960)).unwrap();
        builder.edit(EditCommand::AddClip { track, clip }).unwrap();
        id
    });
    (DocumentController::new(builder.document().clone()), clips)
}

fn select(model: &mut DocumentController, clips: &[ClipId]) {
    let track = Some(model.doc().tracks[0].id);
    model
        .apply(ModelAction::Select(Selection {
            clips: clips.to_vec(),
            track,
        }))
        .unwrap();
}

#[test]
fn navigation_is_stable_across_ties_empty_lanes_and_group_selections() {
    use CommandId::*;
    let (mut model, [a, b, c]) = fixture([960, 960, 0]);
    let first = model.doc().tracks[0].id;
    let empty = model.doc().tracks[1].id;
    let last = model.doc().tracks[2].id;
    model
        .edit(EditCommand::MoveClip {
            clip: b,
            dx: Ticks(0),
            to_track: Some(first),
        })
        .unwrap();
    let mut model = DocumentController::new(model.document().clone());
    let original = model.document().clone();
    let mut shell = RizzUi::new(&Context::default());
    let row = |track| Selection {
        clips: vec![],
        track: Some(track),
    };
    for (key, expected) in [
        (PreviousClip, Selection::single(c, last)),
        (NextClip, Selection::single(c, last)),
        (PreviousClip, Selection::single(b, first)),
        (FirstClip, Selection::single(a, first)),
        (PreviousClip, Selection::single(a, first)),
        (NextClip, Selection::single(b, first)),
        (NextTrack, row(empty)),
        (LastClip, row(empty)),
        (PreviousClip, Selection::single(b, first)),
        (NextClip, Selection::single(c, last)),
        (PreviousTrack, row(empty)),
        (NextClip, Selection::single(c, last)),
        (FirstTrack, row(first)),
        (LastClip, Selection::single(b, first)),
        (LastTrack, row(last)),
    ] {
        shell.command(key, &mut model);
        assert_eq!(model.selection(), expected, "{key:?}");
    }
    select(&mut model, &[a, c]);
    shell.command(PreviousTrack, &mut model);
    assert_eq!(model.selection(), row(empty));
    assert_eq!(model.undo_len(), 0);
    assert!(model.unhandled.is_empty());
    assert!(Arc::ptr_eq(&original, model.document()));
}

#[test]
fn navigation_keys_reveal_both_axes_and_keep_edits_separate() {
    use crate::app_shell::Workspace;
    use egui::Key;
    use egui_kittest::{Harness, kittest::Queryable};
    let (model, [a, _, c]) = fixture([0, 960, 100_000]);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100., 600.))
        .build_ui_state(
            |ui, (shell, model, workspace)| {
                let shell = shell.get_or_insert_with(|| {
                    let mut shell = RizzUi::new(ui.ctx());
                    shell.enable_app_menu();
                    shell.arrange.track_height = 200.;
                    shell.arrange.set_view(0.1, 0.);
                    shell
                });
                shell.ui_in_workspace(ui, model, *workspace);
            },
            (None::<RizzUi>, model, Workspace::default()),
        );
    h.run_steps(3);
    h.key_press_modifiers(Modifiers::ALT, Key::ArrowRight);
    h.run_steps(3);
    assert_eq!(h.state().1.selection().clips, [a]);
    h.key_press_modifiers(Modifiers::ALT, Key::PageDown);
    h.run_steps(3);
    assert!(h.state().1.selection().clips.is_empty());
    let view = &h.state().0.as_ref().unwrap().arrange;
    assert!(view.scroll_y > 0. && view.scroll_y <= 400.);
    assert_eq!(view.scroll_ticks(), 0.);
    h.key_press_modifiers(Modifiers::ALT, Key::Home);
    h.run_steps(3);
    let view = &h.state().0.as_ref().unwrap().arrange;
    assert!(view.scroll_ticks() > 0. && view.scroll_ticks() <= 100_000.);
    assert!(view.scroll_ticks() + f64::from(view.view_width) / view.px_per_tick() >= 100_960.);
    h.get_by_label("Track 3 of 3: Lane, clip 1 of 1: take, tick 100000");
    assert_eq!(h.state().1.selection().clips, [c]);
    assert_eq!(h.state().1.undo_len(), 0);
    assert!(h.state().1.unhandled.is_empty());
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    assert_eq!(h.state().1.doc().tracks[2].clips[0].start, 100_960);
    assert_eq!(h.state().1.undo_len(), 1);
    for (locked, editor_focus, modal) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        h.state_mut().2.locked = locked;
        h.state_mut().2.editor_focus = editor_focus;
        h.state_mut().0.as_mut().unwrap().show_shortcuts = modal;
        h.key_press_modifiers(Modifiers::ALT, Key::ArrowLeft);
        h.run_steps(3);
        assert_eq!(h.state().1.selection().clips, [c]);
        assert_eq!(h.state().1.undo_len(), 1);
    }
}

#[test]
fn shift_marquee_retracts_to_current_hits_and_delete_spares_the_rest() {
    for (shift, release_clear) in [(true, false), (true, true), (false, false)] {
        let (mut model, [a, b, c]) = fixture([0, 3840, 7680]);
        select(&mut model, &[a]);
        let mut view = ArrangeView::default();
        view.set_view(0.05, 0.0);
        let ctx = Context::default();
        let modifiers = Modifiers {
            shift,
            ..Default::default()
        };
        let mut frame = |pos, pressed: Option<bool>| {
            let mut events = vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(pos)];
            if let Some(pressed) = pressed {
                events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers,
                });
            }
            let raw = RawInput {
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| {
                let mut intents = Intents::default();
                let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(900., 400.));
                view.show(ui, rect, &model, &mut intents);
                for action in intents.actions {
                    model.apply(action).unwrap();
                }
            });
            output.textures_delta.clear();
            model.selection().clips
        };
        let origin = Pos2::new(HEADER_WIDTH + 100., RULER_HEIGHT + 80.);
        let across = Pos2::new(HEADER_WIDTH + 420., RULER_HEIGHT + 155.);
        let shrink = Pos2::new(HEADER_WIDTH + 220., RULER_HEIGHT + 110.);
        frame(origin, None);
        frame(origin, Some(true));
        frame(across, None);
        assert_eq!(
            frame(across, None),
            if shift { vec![a, b, c] } else { vec![b, c] }
        );
        let hits = if shift { vec![a, b] } else { vec![b] };
        assert_eq!(frame(shrink, None), hits);
        if release_clear {
            // The last pointer movement may arrive with the release itself.
            assert_eq!(frame(origin, Some(false)), [a]);
        } else {
            assert_eq!(frame(shrink, Some(false)), hits);
        }
        assert_eq!(model.undo_len(), 0);
        model
            .apply(ModelAction::Command(CommandId::Delete))
            .unwrap();
        assert!(model.doc().find_clip(c).is_some());
        assert_eq!(model.doc().find_clip(b).is_some(), release_clear);
        assert_eq!(model.doc().find_clip(a).is_some(), !shift);
    }
}

#[test]
fn blocked_nudges_explain_the_boundary_and_never_start_a_partial_edit() {
    use CommandId::*;
    let (mut model, [a, b, c]) = fixture([0, 3840, i64::MAX - 1000]);
    let mut shell = RizzUi::new(&Context::default());
    let original = model.document().clone();
    for (command, selection, hint) in [
        (NudgeLeft, vec![b, a], "project start"),
        (NudgeUp, vec![b, a], "first track"),
        (NudgeDown, vec![b, c], "last track"),
        (NudgeRight, vec![b, c], "timeline"),
        (NudgeLeft, vec![a], "project start"),
        (NudgeRight, vec![], "Select clips"),
    ] {
        select(&mut model, &selection);
        let reason = shell
            .arrange
            .checked_command_actions(command, &model)
            .unwrap_err();
        assert!(reason.contains(hint), "{reason}");
        shell.command(command, &mut model);
        assert!(model.unhandled.is_empty());
        assert_eq!(model.selection().clips, selection);
        assert!(Arc::ptr_eq(&original, model.document()));
        assert_eq!(model.undo_len(), 0);
    }
}

#[test]
fn legal_group_nudges_preserve_offsets_and_undo_in_one_step() {
    use CommandId::*;
    let (mut model, [a, b, _]) = fixture([240, 3950, 7680]);
    let mut shell = RizzUi::new(&Context::default());
    shell.arrange.grid = GridStep::Sixteenth;
    select(&mut model, &[a, b]);
    let original = model.document().clone();
    for (command, expected) in [
        (NudgeLeft, [(0, 0), (1, 3710)]),
        (NudgeRight, [(0, 480), (1, 4190)]),
        (NudgeDown, [(1, 240), (2, 3950)]),
    ] {
        shell.command(command, &mut model);
        let doc = model.doc();
        let actual = [a, b].map(|id| {
            let (lane, clip) = doc.find_clip(id).unwrap();
            (lane, doc.tracks[lane].clips[clip].start)
        });
        assert_eq!(actual, expected);
        assert_eq!(model.undo_len(), 1);
        shell.command(Undo, &mut model);
        assert!(Arc::ptr_eq(&original, model.document()));
    }
}
