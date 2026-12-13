use super::super::selection_tests::fixture;
use super::*;
use crate::model::DocumentController;
use egui_kittest::{Harness, kittest::Queryable};

#[test]
fn folders_create_toggle_change_members_and_ungroup_by_label() {
    let (mut model, [a, b, c]) = fixture([0, 960, 1920]);
    let first = model.doc().tracks[0].id;
    model
        .apply(ModelAction::Select(Selection::single(a, first)))
        .unwrap();
    let mut h = Harness::builder()
        .with_size(vec2(900., 480.))
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, (view, model): &mut (ArrangeView, DocumentController)| {
                let mut intents = Intents::default();
                view.show_workspace(ui, ui.max_rect(), model, &mut intents, true);
                for action in intents.actions {
                    model.apply(action).unwrap();
                }
            },
            (ArrangeView::default(), model),
        );
    h.run_steps(3);
    h.get_by_label("+ Folder").click();
    h.run_steps(4);
    h.get_by_role(egui::Role::TextInput).click();
    h.run_steps(2);
    h.event(egui::Event::Text("Rhythm".into()));
    h.run_steps(3);
    assert_eq!(h.state().0.folder_editor.as_ref().unwrap().name, "Rhythm");
    h.get_by_label("3  Lane").click();
    h.run_steps(3);
    h.get_by_label("Tracks: 2");
    h.get_by_label("Create folder").click();
    h.run_steps(4);
    assert_eq!(h.state().1.undo_len(), 1);
    h.get_by_label("Collapse folder Rhythm (2 tracks)").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(h.state().1.selection().is_empty());
    assert_eq!(h.query_all_by_label("track Lane").count(), 1);
    h.get_by_label("Mute track Lane").click();
    h.run_steps(3);
    assert!(h.state().1.doc().tracks[1].mute);
    h.get_by_label("Expand folder Rhythm (2 tracks)").click();
    h.run_steps(3);
    assert_eq!(h.query_all_by_label("track Lane").count(), 3);
    h.get_by_label("Edit folder Rhythm").click();
    h.run_steps(4);
    h.get_by_label("1  Lane  ·  Rhythm").click();
    h.run_steps(2);
    h.get_by_label("Apply changes").click();
    h.run_steps(4);
    assert!(h.state().1.doc().tracks[0].folder.is_none());
    assert!(h.state().1.doc().tracks[2].folder.is_some());
    h.get_by_label("Edit folder Rhythm").click();
    h.run_steps(4);
    h.get_by_label("Ungroup").click();
    h.run_steps(3);
    let doc = h.state().1.doc();
    assert!(doc.tracks.iter().all(|t| t.folder.is_none()));
    assert_eq!([a, b, c].map(|id| doc.find_clip(id).unwrap().0), [0, 1, 2]);
}

#[test]
fn folders_map_disjoint_rows_nudges_takes_and_hidden_selection() {
    let (mut model, [a, b, c]) = fixture([0, 960, 1920]);
    let ids = [0, 1, 2].map(|i| model.doc().tracks[i].id);
    model
        .apply(ModelAction::Folder(FolderEdit::Set {
            previous: None,
            name: "Kit".into(),
            tracks: vec![ids[0], ids[2]],
        }))
        .unwrap();
    let rows = Rows::new(model.doc());
    assert_eq!(
        [0, 1, 2, 3].map(|row| rows.track(row)),
        [None, Some(0), Some(2), Some(1)]
    );
    assert_eq!(rows.take_row(1), 3);
    assert_eq!(rows.take_row(3), 4);
    let mut shell = crate::RizzUi::new(&egui::Context::default());
    for expected in [a, c, b] {
        shell.command(CommandId::NextClip, &mut model);
        assert_eq!(model.selection().clips, [expected]);
    }
    shell.command(CommandId::PreviousTrack, &mut model);
    assert_eq!(model.selection().track, Some(ids[2]));
    model
        .apply(ModelAction::Select(Selection::single(a, ids[0])))
        .unwrap();
    for action in ArrangeView::default()
        .command_actions(CommandId::NudgeDown, &model)
        .unwrap()
    {
        model.apply(action).unwrap();
    }
    assert_eq!(model.doc().find_clip(a).unwrap().0, 2);
    model.apply(ModelAction::Undo).unwrap();
    model
        .apply(ModelAction::Folder(FolderEdit::Toggle("Kit".into())))
        .unwrap();
    let rows = Rows::new(model.doc());
    assert_eq!(rows.take_row(2), 0);
    assert_eq!(rows.take_row(3), 2);
    shell.command(CommandId::FirstTrack, &mut model);
    assert_eq!(model.selection().track, Some(ids[1]));
    shell.command(CommandId::NextClip, &mut model);
    assert_eq!(model.selection().clips, [b]);
    model
        .apply(ModelAction::Command(CommandId::SelectAll))
        .unwrap();
    assert_eq!(model.selection().clips, [b]);
    model
        .apply(ModelAction::Command(CommandId::Delete))
        .unwrap();
    assert!(model.doc().find_clip(a).is_some() && model.doc().find_clip(c).is_some());
}
