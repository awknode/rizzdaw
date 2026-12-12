use super::*;
use crate::RizzUi;
use crate::app_shell::{Workspace, transport::AppMenu};
use crate::model::{
    DocumentController,
    take::TakeTarget,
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
    arms: Vec<TakeTarget>,
    locked: bool,
}

fn setup() -> (Harness<'static, Host>, [ClipId; 2]) {
    fixture(7680)
}

fn fixture(fill_start: i64) -> (Harness<'static, Host>, [ClipId; 2]) {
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
    let ids = [(0, 3840, "Keys"), (fill_start, 120, "Fill")].map(|(start, length, name)| {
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
                host.arms.extend(shell.arrange.record_here);
            },
            Host {
                shell: None,
                model,
                requests: vec![],
                arms: vec![],
                locked: false,
            },
        );
    h.run_steps(3);
    (h, ids)
}

fn right_click(h: &mut Harness<'_, Host>, pos: Pos2, modifiers: egui::Modifiers) {
    h.event(egui::Event::ModifiersChanged(modifiers));
    h.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers,
        });
        h.run_steps(1);
    }
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run_steps(6);
}

#[test]
fn open_covered_clip_without_moving_its_overdub() {
    let (mut h, ids) = fixture(960);
    h.get_by_label("clip Fill").click_secondary();
    h.run_steps(5);
    h.get_by_label("Open layer…").click();
    h.run_steps(5);
    h.get_by_label("1 · Keys · 1.1.000").click();
    h.run_steps(5);
    assert_eq!(h.state().model.selection().clips, [ids[0]]);
    assert_eq!(h.state().requests, [AppMenu::FollowClip(ids[0])]);
    assert_eq!(h.state().model.undo_len(), 0);
    assert!(h.query_by_label("Overdub here").is_none());
}

#[test]
fn clip_overdub_anchors_at_right_click_even_if_view_changes() {
    let (mut h, _) = setup();
    let track = h.state().model.doc().tracks[0].id;
    let pos = h.get_by_label("clip Keys").rect().left_center() + Vec2::new(66., 0.);
    right_click(&mut h, pos, egui::Modifiers::NONE);
    h.get_by_label("Bar 1 · Beat 2");
    h.get_by_label("Track 1 · Parts");
    h.get_by_label("Record here on new track");
    assert!(h.state().arms.is_empty());
    h.state_mut()
        .shell
        .as_mut()
        .unwrap()
        .arrange
        .set_view(0.1, 1400.);
    h.run_steps(3);
    h.get_by_label("Overdub here").click();
    h.run_steps(4);
    assert_eq!(
        h.state().arms,
        [TakeTarget {
            track: Some(track),
            at: 960
        }]
    );
    assert!(h.state().requests.is_empty());
    assert_eq!(h.state().model.undo_len(), 0);
}

#[test]
fn new_track_from_clip_keeps_sixteenth_position_only() {
    let (mut h, _) = setup();
    h.state_mut().shell.as_mut().unwrap().arrange.grid = GridStep::Sixteenth;
    let pos = h.get_by_label("clip Keys").rect().left_center() + Vec2::new(62., 0.);
    right_click(&mut h, pos, egui::Modifiers::NONE);
    h.get_by_label("Bar 1 · Beat 2 + 240 ticks");
    h.get_by_label("Record here on new track").click();
    h.run_steps(4);
    assert_eq!(
        h.state().arms,
        [TakeTarget {
            track: None,
            at: 1200
        }]
    );
    assert_eq!(h.state().model.undo_len(), 0);
    assert!(h.state().requests.is_empty());
}

#[test]
fn blank_lane_alt_bypasses_grid_without_touching_selection() {
    let (mut h, ids) = setup();
    let track = h.state().model.doc().tracks[0].id;
    let selection = Selection::single(ids[0], track);
    h.state_mut()
        .model
        .apply(ModelAction::Select(selection.clone()))
        .unwrap();
    let pos = h.get_by_label("clip Keys").rect().left_center() + Vec2::new(251., 0.);
    right_click(&mut h, pos, egui::Modifiers::ALT);
    h.get_by_label("Bar 2 · Beat 2 + 220 ticks");
    h.get_by_label("Record here on new track");
    assert!(h.query_by_label("Delete").is_none());
    h.get_by_label("Overdub here").click();
    h.run_steps(4);
    assert_eq!(
        h.state().arms,
        [TakeTarget {
            track: Some(track),
            at: 5020
        }]
    );
    assert_eq!(h.state().model.selection(), selection);
    assert_eq!(h.state().model.undo_len(), 0);
}

#[test]
fn empty_space_only_arms_new_track_and_clamps_before_zero() {
    let (mut h, _) = setup();
    let pos = h.get_by_label("clip Keys").rect().left_center() + Vec2::new(12., 70.);
    h.state_mut()
        .shell
        .as_mut()
        .unwrap()
        .arrange
        .set_view(0.05, -960.);
    h.run_steps(3);
    right_click(&mut h, pos, egui::Modifiers::ALT);
    h.get_by_label("Bar 1 · Beat 1");
    assert!(h.query_by_label("Overdub here").is_none());
    h.get_by_label("Record here on new track").click();
    h.run_steps(4);
    assert_eq!(h.state().arms, [TakeTarget { track: None, at: 0 }]);
    assert_eq!(h.state().model.undo_len(), 0);
}

#[test]
fn disappearing_lane_cancels_menu() {
    let (mut h, _) = setup();
    let track = h.state().model.doc().tracks[0].id;
    let pos = h.get_by_label("clip Keys").rect().right_center() + Vec2::new(30., 0.);
    right_click(&mut h, pos, egui::Modifiers::NONE);
    h.get_by_label("Overdub here");
    h.state_mut()
        .model
        .edit(EditCommand::RemoveTrack { track })
        .unwrap();
    h.run_steps(3);
    assert!(h.query_by_label("Overdub here").is_none());
    assert!(h.query_by_label("Record here on new track").is_none());
    assert!(h.state().arms.is_empty());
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
