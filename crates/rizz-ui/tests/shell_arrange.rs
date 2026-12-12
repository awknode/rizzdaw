//! T-20 shell-integration tests: the real [`RizzUi`] shell driven by a real
//! [`DocumentController`]. These tests verify the wiring the per-view tests
//! cannot see: the keymap routes undo/redo/nudge/delete into document edits,
//! edit gestures collapse to single undo entries end-to-end, the Edit menu
//! shows undo labels, and OS file drops produce the documented
//! `ImportFiles` seam action.

use std::path::PathBuf;
use std::sync::Arc;

use egui::{Key, Modifiers, Pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rizz_core::document::{Blake3Hex, MediaRef};
use rizz_core::edit::{EditCommand, apply};
use rizz_core::{Clip, ClipId, Document, MediaId, ProjectId, ProjectMeta, Rgb, Ticks, TrackId};
use rizz_ui::app_shell::transport::AppMenu;
use rizz_ui::keymap::CommandId;
use rizz_ui::model::{DocumentController, UiModel};
use rizz_ui::views::arrange::{HEADER_WIDTH, RULER_HEIGHT};
use rizz_ui::{LayoutState, RizzUi};

const PPT: f32 = 0.05;
const BAR: i64 = 3840;
const RATE: u32 = 48_000;

fn controller_fixture() -> DocumentController {
    let doc = Document::new(ProjectMeta::new(ProjectId::new(), "shell-it", "t", "0"));
    let mut d = Arc::new(doc);
    let media_id = MediaId::new();
    let media = MediaRef::new(
        media_id,
        "C:/audio/kick.wav",
        hash(),
        2,
        RATE,
        RATE as u64 * 60,
    )
    .unwrap();
    d = apply(&d, &EditCommand::AddMedia { media }).unwrap();
    let mut tracks = Vec::new();
    for i in 0..3 {
        let id = TrackId::new();
        tracks.push(id);
        d = apply(
            &d,
            &EditCommand::AddTrack {
                id,
                name: format!("Track {}", i + 1),
                color: Rgb::new(200, 100, 50),
                index: Some(i),
            },
        )
        .unwrap();
    }
    let clip = Clip::new(ClipId::new(), media_id, Ticks(2 * BAR), Ticks(4 * BAR)).unwrap();
    d = apply(
        &d,
        &EditCommand::AddClip {
            track: tracks[0],
            clip,
        },
    )
    .unwrap();
    let mut ctl = DocumentController::new(d);
    ctl.mark_saved();
    ctl
}

fn hash() -> Blake3Hex {
    Blake3Hex::new("c".repeat(64)).unwrap()
}

struct Shell {
    rizz: Option<RizzUi>,
    model: DocumentController,
}

fn shell_harness(model: DocumentController) -> Harness<'static, Shell> {
    Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_theme(egui::Theme::Dark)
        .with_max_steps(64)
        .with_context_setup(rizz_ui::theme::install)
        .build_ui_state(
            |ui, s: &mut Shell| {
                let rizz = s.rizz.get_or_insert_with(|| {
                    let layout = LayoutState {
                        dock_open: false,
                        browser_open: false,
                        ..LayoutState::default()
                    };
                    RizzUi::with_layout(ui.ctx(), layout)
                });
                rizz.ui(ui, &mut s.model);
            },
            Shell { rizz: None, model },
        )
}

fn arrange(h: &Harness<'static, Shell>) -> egui::Rect {
    h.state().rizz.as_ref().unwrap().last_central_rect
}

fn live() -> Harness<'static, Shell> {
    let mut h = shell_harness(controller_fixture());
    h.state_mut().rizz.as_mut().unwrap().enable_app_menu();
    h.run_steps(3);
    h
}

#[test]
fn native_studio_dispatches_one_host_request_per_click() {
    let mut h = live();
    for (label, request) in [
        ("MIDI Studio", AppMenu::MidiStudio),
        ("Sampler", AppMenu::Sampler),
        ("Record", AppMenu::Record),
    ] {
        h.get_by_label(label).click();
        h.run_steps(3);
        let shell = h.state_mut().rizz.as_mut().unwrap();
        assert_eq!(shell.take_app_menu(), Some(request));
        assert_eq!(shell.take_app_menu(), None);
    }
    assert!(!h.state().model.is_dirty());
}

#[test]
fn native_loops_edit_the_document_and_preserve_disabled_range_across_undo() {
    let mut h = live();
    let mut status = h.state().model.engine();
    status.sample_rate = RATE;
    status.position_samples = 120_000; // bar 2 beat 2 at 120 BPM
    h.state_mut().model.set_engine_status(status);
    for (label, end) in [
        ("Loop 1 bar", 7680),
        ("Loop 2 bars", 11520),
        ("Loop 4 bars", 19200),
        ("Loop 8 bars", 34560),
    ] {
        h.get_by_label(label).click();
        h.run_steps(3);
        let doc = h.state().model.document();
        assert!(doc.loop_enabled());
        assert_eq!(doc.loop_range(), Some((Ticks(3840), Ticks(end))));
    }
    let Shell { model, rizz } = h.state_mut();
    rizz.as_mut().unwrap().command(CommandId::SelectAll, model);
    h.run_steps(2);
    h.get_by_label("Loop Selection").click();
    h.run_steps(3);
    assert_eq!(h.state().model.doc().loop_range, Some((7680, 23040)));
    key(&mut h, Key::L);
    assert!(!h.state().model.doc().loop_enabled);
    assert_eq!(h.state().model.doc().loop_range, Some((7680, 23040)));
    ctrl_z(&mut h);
    assert!(h.state().model.doc().loop_enabled);
    ctrl_z(&mut h);
    assert_eq!(h.state().model.doc().loop_range, Some((3840, 34560)));
    assert!(h.state().model.is_dirty());
}

#[test]
fn about_is_modal_and_closes_via_escape_or_button() {
    let mut h = live();
    for escape in [true, false] {
        let Shell { model, rizz } = h.state_mut();
        rizz.as_mut().unwrap().command(CommandId::About, model);
        h.run_steps(4);
        h.get_by_label(concat!("About RizzDAW v", env!("CARGO_PKG_VERSION")));
        h.get_by_label("Repository");
        h.get_by_label("Report an issue");
        key(&mut h, Key::L);
        key_cmd(&mut h, Modifiers::CTRL, Key::K);
        assert!(!h.state().model.is_dirty());
        assert!(!h.state().rizz.as_ref().unwrap().palette_open());
        if escape {
            key(&mut h, Key::Escape);
        } else {
            h.get_by_label("Close About").click();
            h.run_steps(3);
        }
        assert!(!h.state().rizz.as_ref().unwrap().show_about);
    }
}

/// x of a tick inside the arrange lanes.
fn x_of(rect: egui::Rect, tick: i64) -> f32 {
    rect.left() + HEADER_WIDTH + tick as f32 * PPT
}

/// y of the centre of lane `ti` (no scrolling in these fixtures).
fn lane_y(h: &Harness<'static, Shell>, rect: egui::Rect, ti: usize) -> f32 {
    let th = h.state().rizz.as_ref().unwrap().arrange.track_height;
    rect.top() + RULER_HEIGHT + ti as f32 * th + th / 2.0
}

fn setup(h: &mut Harness<'static, Shell>) -> egui::Rect {
    h.run_steps(2);
    h.state_mut()
        .rizz
        .as_mut()
        .unwrap()
        .arrange
        .set_view(f64::from(PPT), 0.0);
    h.run_steps(1);
    arrange(h)
}

fn drag(h: &mut Harness<'static, Shell>, from: Pos2, steps: &[Pos2]) {
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for &p in steps {
        h.hover_at(p);
        h.step();
    }
    let last = *steps.last().unwrap();
    h.drop_at(last);
    h.step();
}

fn key_cmd(h: &mut Harness<'static, Shell>, modifiers: Modifiers, key: Key) {
    // Real integrations (egui-winit) set the logical `command` bit together
    // with `ctrl` on Windows; egui shortcut matching requires it.
    let modifiers = if modifiers.ctrl {
        modifiers | Modifiers::COMMAND
    } else {
        modifiers
    };
    h.input_mut().events.push(egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers,
    });
    h.input_mut().events.push(egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: false,
        repeat: false,
        modifiers,
    });
    h.step();
    h.run_steps(1);
}

fn key(h: &mut Harness<'static, Shell>, key: Key) {
    key_cmd(h, Modifiers::NONE, key);
}

fn ctrl_z(h: &mut Harness<'static, Shell>) {
    key_cmd(h, Modifiers::CTRL, Key::Z);
}

fn ctrl_y(h: &mut Harness<'static, Shell>) {
    key_cmd(h, Modifiers::CTRL, Key::Y);
}

fn click_clip_a(h: &mut Harness<'static, Shell>, rect: egui::Rect) {
    // Clip A: track 0, start bar 2, length 4 bars.
    let pos = Pos2::new(x_of(rect, 3 * BAR), lane_y(h, rect, 0));
    h.hover_at(pos);
    h.step();
    h.drag_at(pos);
    h.step();
    h.drop_at(pos);
    h.step();
}

#[test]
fn nudge_undo_redo_through_shell_keymap() {
    let mut h = shell_harness(controller_fixture());
    let rect = setup(&mut h);
    click_clip_a(&mut h, rect);
    assert_eq!(h.state().model.selection().clips.len(), 1);

    key(&mut h, Key::ArrowRight);
    let d = h.state().model.doc();
    assert_eq!(d.tracks[0].clips[0].start, 2 * BAR + 960, "nudged one beat");
    assert_eq!(h.state().model.undo_len(), 1);

    ctrl_z(&mut h);
    let d = h.state().model.doc();
    assert_eq!(
        d.tracks[0].clips[0].start,
        2 * BAR,
        "undo reverted the nudge"
    );
    ctrl_y(&mut h);
    let d = h.state().model.doc();
    assert_eq!(
        d.tracks[0].clips[0].start,
        2 * BAR + 960,
        "redo replayed it"
    );
}

#[test]
fn drag_move_is_one_undo_entry_end_to_end() {
    let mut h = shell_harness(controller_fixture());
    let rect = setup(&mut h);
    let from = Pos2::new(x_of(rect, 3 * BAR), lane_y(&h, rect, 0));
    let to = Pos2::new(x_of(rect, 4 * BAR), lane_y(&h, rect, 0));
    drag(&mut h, from, &[to]);
    let d = h.state().model.doc();
    assert_eq!(d.tracks[0].clips[0].start, 3 * BAR, "moved one bar");
    assert_eq!(h.state().model.undo_len(), 1, "the whole drag is one entry");

    ctrl_z(&mut h);
    let d = h.state().model.doc();
    assert_eq!(
        d.tracks[0].clips[0].start,
        2 * BAR,
        "single undo reverts the drag"
    );
}

#[test]
fn delete_key_removes_selection_through_shell() {
    let mut h = shell_harness(controller_fixture());
    let rect = setup(&mut h);
    click_clip_a(&mut h, rect);
    key(&mut h, Key::Delete);
    assert!(h.state().model.doc().tracks[0].clips.is_empty());
    ctrl_z(&mut h);
    assert_eq!(
        h.state().model.doc().tracks[0].clips.len(),
        1,
        "undo restores"
    );
}

#[test]
fn undo_labels_feed_the_edit_menu() {
    // NOTE: egui popups/menus do not open inside egui_kittest (reproduced
    // with a minimal `ui.menu_button` harness: neither accesskit clicks nor
    // raw pointer clicks toggle the popup open), so the menu rows cannot be
    // queried directly. What this test can verify end-to-end is the data the
    // Edit menu renders: `undo_label`/`can_undo` after edits through the UI.
    let mut h = shell_harness(controller_fixture());
    let rect = setup(&mut h);
    // The Edit menu button exists in the transport strip.
    let _ = h.get_by_label("Edit");
    assert!(h.state().model.undo_label().is_none());
    assert!(!h.state().model.can_undo());
    click_clip_a(&mut h, rect);
    key(&mut h, Key::ArrowRight);
    assert_eq!(h.state().model.undo_label().as_deref(), Some("Nudge Clip"));
    assert!(h.state().model.can_undo());
    assert!(!h.state().model.can_redo());
    ctrl_z(&mut h);
    assert!(h.state().model.undo_label().is_none());
    assert_eq!(h.state().model.redo_label().as_deref(), Some("Nudge Clip"));
}

// ---- OS file drop -----------------------------------------------------------

#[derive(Debug)]
struct TestFile(PathBuf);

impl egui::DroppedFile for TestFile {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }
}

#[test]
fn os_file_drop_emits_import_request_at_drop_position() {
    let mut h = shell_harness(controller_fixture());
    let rect = setup(&mut h);
    // Hover over lane 1 at bar 3, then drop two files.
    let pos = Pos2::new(x_of(rect, 3 * BAR), lane_y(&h, rect, 1));
    h.hover_at(pos);
    h.step();
    h.input_mut().dropped_files = vec![
        Arc::new(TestFile(PathBuf::from("C:/audio/snare.wav"))),
        Arc::new(TestFile(PathBuf::from("C:/audio/hat.wav"))),
    ];
    h.step();
    let reqs = &h.state().model.import_requests;
    assert_eq!(reqs.len(), 1, "exactly one import request");
    let (paths, track, at) = &reqs[0];
    assert_eq!(paths.len(), 2);
    let lane1 = h.state().model.doc().tracks[1].id;
    assert_eq!(*track, Some(lane1), "dropped over lane 1 -> track 1");
    // bar 3, snapped to the beat grid (exactly on the grid already).
    assert_eq!(*at, 3 * BAR);
}
