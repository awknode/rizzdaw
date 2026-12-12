use super::*;
use crate::RizzUi;
use crate::app_shell::{Workspace, transport::AppMenu};
use crate::model::{
    DocumentController,
    visual::{ClipPreview, Music},
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use rizz_core::{Clip, MediaId, MediaRef, Rgb, TrackId, document::Blake3Hex};
use std::sync::Arc;

struct Host {
    shell: Option<RizzUi>,
    model: DocumentController,
    requests: Vec<AppMenu>,
    locked: bool,
}

fn setup() -> (Harness<'static, Host>, [ClipId; 2]) {
    let mut doc = DocumentController::empty();
    let media_id = MediaId::new();
    let media = MediaRef::new(
        media_id,
        "phrase.wav",
        Blake3Hex::new("a".repeat(64)).unwrap(),
        2,
        48000,
        480000,
    )
    .unwrap();
    doc.edit(EditCommand::AddMedia { media }).unwrap();
    let track = TrackId::new();
    doc.edit(EditCommand::AddTrack {
        id: track,
        name: "Parts".into(),
        color: Rgb::new(123, 125, 240),
        index: None,
    })
    .unwrap();
    let ids = [(0, 3840, "Keys"), (7680, 120, "Fill")].map(|(start, length, name)| {
        let id = ClipId::new();
        let clip = Clip::new(id, media_id, Ticks(start), Ticks(length))
            .unwrap()
            .with_name(name);
        doc.edit(EditCommand::AddClip { track, clip }).unwrap();
        id
    });
    let mut model = DocumentController::new(doc.document().clone());
    model.add_peaks(media_id, "Notes", 48000, 480000, &[]);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 720.))
        .with_context_setup(theme::install)
        .build_ui_state(
            move |ui, host: &mut Host| {
                let shell = host.shell.get_or_insert_with(|| {
                    let mut shell = RizzUi::new(ui.ctx());
                    shell.enable_app_menu();
                    shell.arrange.set_view(0.05, 0.);
                    Arc::make_mut(&mut shell.arrange.previews).insert(
                        ids[1],
                        ClipPreview {
                            music: Arc::new(Music::Beat {
                                steps: [[0; 16]; 4],
                                swing: 0,
                            }),
                            offset: 0.,
                            span: 120.,
                        },
                    );
                    shell
                });
                shell.ui_in_workspace(
                    ui,
                    &mut host.model,
                    Workspace {
                        locked: host.locked,
                        ..Default::default()
                    },
                );
                if let Some(request) = shell.take_app_menu() {
                    host.requests.push(request);
                }
            },
            Host {
                shell: None,
                model,
                requests: vec![],
                locked: false,
            },
        );
    h.run_steps(3);
    (h, ids)
}

#[test]
fn narrow_grip_preserves_group_until_editor_action_and_blocks_shortcuts() {
    let (mut h, ids) = setup();
    h.state_mut()
        .model
        .apply(ModelAction::Command(CommandId::SelectAll))
        .unwrap();
    h.get_by_label("clip Fill").click_secondary();
    h.run_steps(4);
    h.get_by_label("2 clips selected");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::D);
    h.key_press(egui::Key::Delete);
    h.run_steps(4);
    assert_eq!(h.state().model.selection().clips, ids);
    assert_eq!(h.state().model.undo_len(), 0);
    assert!(h.state().requests.is_empty());
    h.get_by_label("Open in Drums").click();
    h.run_steps(4);
    assert_eq!(h.state().model.selection().clips, [ids[1]]);
    assert_eq!(h.state().requests, [AppMenu::FollowClip(ids[1])]);
}

#[test]
fn group_delete_undo_and_stale_selection() {
    let (mut h, ids) = setup();
    h.state_mut()
        .model
        .apply(ModelAction::Command(CommandId::SelectAll))
        .unwrap();
    h.get_by_label("clip Keys").click_secondary();
    h.run_steps(4);
    h.get_by_label("Delete").click();
    h.run_steps(4);
    assert_eq!(h.state().model.undo_len(), 1);
    assert!(h.state().model.doc().tracks[0].clips.is_empty());
    h.state_mut()
        .model
        .apply(ModelAction::Command(CommandId::Undo))
        .unwrap();
    h.run_steps(3);
    h.get_by_label("clip Keys").click_secondary();
    h.run_steps(4);
    h.get_by_label("Open in Sampler");
    let track = h.state().model.doc().tracks[0].id;
    h.state_mut()
        .model
        .apply(ModelAction::Select(Selection::single(ids[1], track)))
        .unwrap();
    h.run_steps(3);
    assert!(h.query_by_label("Open in Sampler").is_none());
    assert_eq!(h.state().model.doc().tracks[0].clips.len(), 2);
}

#[test]
fn split_requires_interior_playhead_and_lock_cancels_menu() {
    let (mut h, _) = setup();
    h.get_by_label("clip Keys").click_secondary();
    h.run_steps(4);
    assert!(
        h.get_by_label("Split at playhead")
            .accesskit_node()
            .is_disabled()
    );
    let mut status = h.state().model.engine();
    status.sample_rate = 48000;
    status.position_samples = 24000;
    h.state_mut().model.set_engine_status(status);
    h.run_steps(3);
    h.get_by_label("Split at playhead").click();
    h.run_steps(4);
    assert_eq!(h.state().model.doc().tracks[0].clips[0].length, 960);
    assert_eq!(h.state().model.undo_len(), 1);
    h.get_by_label("clip Fill").click_secondary();
    h.run_steps(3);
    h.get_by_label("Open in Drums");
    h.state_mut().locked = true;
    h.run_steps(3);
    assert!(h.query_by_label("Open in Drums").is_none());
    assert!(h.state().requests.is_empty());
}
