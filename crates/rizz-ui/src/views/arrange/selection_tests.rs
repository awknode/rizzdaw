use super::*;
use crate::RizzUi;
use crate::model::DocumentController;
use egui::{Context, Event, Modifiers, PointerButton, RawInput};
use rizz_core::document::Blake3Hex;
use rizz_core::{Clip, MediaId, MediaRef, Rgb, TrackId};
use std::sync::Arc;

/// Three clips, one per lane. Start with a clean undo history.
fn fixture(starts: [i64; 3]) -> (DocumentController, [ClipId; 3]) {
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
