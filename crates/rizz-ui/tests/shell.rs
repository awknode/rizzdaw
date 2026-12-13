//! T-15 acceptance tests:
//! - snapshots of the style gallery and the empty main window at 1280×720 and
//!   2560×1440 (plus the demo project, palette and dialogs);
//! - keyboard navigation: Tab reaches every gallery control;
//! - reactive repaint: no repaint when idle, continuous repaint while playing;
//! - command palette, unsaved-changes guard and dock toggling flows.

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::wgpu::{WgpuTestRenderer, create_render_state, default_wgpu_setup};
use rizz_ui::dev::gallery::{DISABLED_NAMES, GalleryState, INTERACTIVE_NAMES, gallery_ui};
use rizz_ui::model::{MockModel, ModelAction, TransportCmd, UiModel};
use rizz_ui::{LayoutState, RizzUi};

/// wgpu device creation and teardown are serialized: running several
/// software-adapter devices concurrently crashed intermittently on Windows.
fn gpu_lock() -> std::sync::MutexGuard<'static, ()> {
    static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());
    GPU.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct Shell {
    rizz: Option<RizzUi>,
    model: MockModel,
}

fn renderer() -> WgpuTestRenderer {
    let rs = create_render_state(
        default_wgpu_setup(),
        egui_wgpu::RendererOptions::PREDICTABLE,
    );
    rizz_ui::widgets::waveform::install(&rs);
    rizz_ui::views::visualizer::install(&rs);
    WgpuTestRenderer::from_render_state(rs)
}

fn shell_harness(w: f32, h: f32, model: MockModel, wgpu: bool) -> Harness<'static, Shell> {
    let mut b = Harness::builder()
        .with_size(egui::vec2(w, h))
        .with_theme(egui::Theme::Dark)
        .with_max_steps(64)
        .with_context_setup(rizz_ui::theme::install);
    if wgpu {
        b = b.renderer(renderer());
    }
    b.build_ui_state(
        |ui, s: &mut Shell| {
            let rizz = s.rizz.get_or_insert_with(|| {
                let mut r = RizzUi::with_layout(ui.ctx(), LayoutState::default());
                r.dev_tools = true;
                r
            });
            rizz.project_compressor_readings(s.model.compressor_readings());
            rizz.ui(ui, &mut s.model);
        },
        Shell { rizz: None, model },
    )
}

fn gallery_harness(w: f32, h: f32, wgpu: bool) -> Harness<'static, GalleryState> {
    let mut b = Harness::builder()
        .with_size(egui::vec2(w, h))
        .with_theme(egui::Theme::Dark)
        .with_context_setup(rizz_ui::theme::install);
    if wgpu {
        b = b.renderer(renderer());
    }
    b.build_ui_state(
        |ui, s: &mut GalleryState| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(rizz_ui::theme::BG).inner_margin(16))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| gallery_ui(ui, s));
                });
        },
        GalleryState::default(),
    )
}

// ---- Snapshots ---------------------------------------------------------------

fn references() -> egui_kittest::SnapshotOptions {
    let options = egui_kittest::SnapshotOptions::new();
    if cfg!(target_os = "linux") {
        options.output_path("tests/linux-references")
    } else {
        options
    }
}

#[test]
fn snapshot_gallery_1280x720() {
    let _gpu = gpu_lock();
    let mut h = gallery_harness(1280.0, 720.0, true);
    h.run_steps(3);
    h.snapshot_options("t15_gallery_1280x720", &references());
}

#[test]
fn snapshot_gallery_2560x1440() {
    let _gpu = gpu_lock();
    let mut h = gallery_harness(2560.0, 1440.0, true);
    h.run_steps(3);
    h.snapshot_options("t15_gallery_2560x1440", &references());
}

#[test]
fn snapshot_empty_main_window_1280x720() {
    let _gpu = gpu_lock();
    let mut h = shell_harness(1280.0, 720.0, MockModel::empty(), true);
    h.run_steps(3);
    h.snapshot_options("t15_empty_main_1280x720", &references());
}

#[test]
fn snapshot_empty_main_window_2560x1440() {
    let _gpu = gpu_lock();
    let mut h = shell_harness(2560.0, 1440.0, MockModel::empty(), true);
    h.run_steps(3);
    h.snapshot_options("t15_empty_main_2560x1440", &references());
}

#[test]
fn snapshot_demo_main_window_1280x720() {
    let _gpu = gpu_lock();
    let mut h = shell_harness(1280.0, 720.0, MockModel::demo(32), true);
    h.run_steps(3);
    h.snapshot_options("t15_demo_main_1280x720", &references());
}

#[test]
fn snapshot_demo_main_window_2560x1440() {
    let _gpu = gpu_lock();
    let mut h = shell_harness(2560.0, 1440.0, MockModel::demo(32), true);
    h.run_steps(3);
    h.snapshot_options("t15_demo_main_2560x1440", &references());
}

#[test]
fn snapshot_devices_dock_1280x720() {
    let _gpu = gpu_lock();
    let mut h = shell_harness(1280.0, 720.0, MockModel::demo(32), true);
    h.run_steps(2);
    // There is a Devices tab in both docks; choose the lower (bottom-dock) one.
    let tab = h
        .get_all_by_label("Devices")
        .max_by(|a, b| {
            a.rect()
                .center()
                .y
                .partial_cmp(&b.rect().center().y)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .expect("bottom Devices tab");
    tab.click();
    h.run_steps(4);
    h.snapshot_options("t21_devices_dock_1280x720", &references());
}

#[test]
fn snapshot_palette_and_shortcuts() {
    let _gpu = gpu_lock();
    let mut h = shell_harness(1280.0, 720.0, MockModel::demo(32), true);
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run_steps(2);
    h.get_by_label("Command palette search").type_text("zo");
    h.run_steps(3);
    h.snapshot_options("t15_palette_1280x720", &references());
    h.key_press(Key::Escape);
    h.run_steps(2);
    h.state_mut().rizz.as_mut().expect("ui").show_shortcuts = true;
    h.run_steps(3);
    h.snapshot_options("t15_shortcuts_1280x720", &references());
}

#[test]
fn snapshot_unsaved_dialog() {
    let _gpu = gpu_lock();
    let mut model = MockModel::demo(32);
    model.set_dirty(true);
    let mut h = shell_harness(1280.0, 720.0, model, true);
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::N);
    h.run_steps(3);
    h.snapshot_options("t15_unsaved_dialog_1280x720", &references());
}

// ---- Keyboard navigation -------------------------------------------------------

#[test]
fn tab_reaches_every_gallery_control_in_visual_order() {
    let mut h = gallery_harness(2560.0, 1440.0, false);
    h.run_steps(2);
    let mut order: Vec<&str> = Vec::new();
    for _ in 0..(INTERACTIVE_NAMES.len() + 8) {
        h.key_press(Key::Tab);
        h.run_steps(1);
        let focused: Vec<&str> = INTERACTIVE_NAMES
            .iter()
            .chain(DISABLED_NAMES.iter())
            .copied()
            .filter(|n| h.query_by_label(n).is_some_and(|node| node.is_focused()))
            .collect();
        assert!(focused.len() <= 1, "several focused: {focused:?}");
        if let Some(f) = focused.first()
            && order.last() != Some(f)
            && !order.contains(f)
        {
            order.push(f);
        }
    }
    for d in DISABLED_NAMES {
        assert!(!order.contains(d), "disabled control {d} received focus");
    }
    assert_eq!(
        order, INTERACTIVE_NAMES,
        "Tab order must follow the visual order"
    );
}

#[test]
fn gallery_controls_expose_accesskit_names_and_values() {
    let h = gallery_harness(2560.0, 1440.0, false);
    let knob = h.get_by_label("Cutoff");
    assert_eq!(knob.value().as_deref(), Some("65%"));
    let tempo = h.get_by_label("Tempo");
    assert!(tempo.accesskit_node().numeric_value().is_some());
    for n in INTERACTIVE_NAMES.iter().chain(DISABLED_NAMES) {
        assert!(h.query_by_label(n).is_some(), "missing accessible node {n}");
    }
}

#[test]
fn keyboard_adjusts_focused_knob() {
    let mut h = gallery_harness(2560.0, 1440.0, false);
    h.run_steps(1);
    h.get_by_label("Cutoff").focus();
    h.run_steps(2);
    h.key_press(Key::ArrowUp);
    h.run_steps(1);
    assert!((h.state().knob - 0.67).abs() < 1e-4, "{}", h.state().knob);
    assert!(
        h.get_by_label("Cutoff").is_focused(),
        "focus kept after ArrowUp"
    );
    for _ in 0..2 {
        h.key_press(Key::ArrowDown);
        h.run_steps(1);
    }
    assert!((h.state().knob - 0.63).abs() < 1e-4, "{}", h.state().knob);
}

// ---- Reactive repaint (R-PERF-03) -------------------------------------------------

#[test]
fn idle_shell_stops_repainting() {
    let mut h = shell_harness(1280.0, 720.0, MockModel::demo(32), false);
    let steps = h
        .try_run()
        .expect("an idle shell must settle (no continuous repaint)");
    assert!(steps < 64, "settled after {steps} steps");
}

#[test]
fn playing_shell_keeps_repainting() {
    let mut model = MockModel::demo(32);
    let _ = model.apply(ModelAction::Transport(TransportCmd::Play));
    let mut h = shell_harness(1280.0, 720.0, model, false);
    assert!(h.try_run().is_err(), "playback must repaint every frame");
}

// ---- Flows ---------------------------------------------------------------------------

#[test]
fn palette_runs_a_command() {
    let mut h = shell_harness(1280.0, 720.0, MockModel::demo(32), false);
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run_steps(2);
    assert!(h.state().rizz.as_ref().expect("ui").palette_open());
    h.get_by_label("Command palette search")
        .type_text("toggle bottom");
    h.run_steps(1);
    h.key_press(Key::Enter);
    h.run_steps(2);
    let r = h.state().rizz.as_ref().expect("ui");
    assert!(!r.palette_open());
    assert!(!r.layout.dock_open, "the dock was toggled closed");
}

#[test]
fn space_plays_and_tab_toggles_dock() {
    let mut h = shell_harness(1280.0, 720.0, MockModel::demo(4), false);
    h.run_steps(2);
    h.key_press(Key::Space);
    h.run_steps(1);
    assert!(h.state().model.engine().playing);
    h.key_press(Key::Space);
    h.run_steps(1);
    assert!(!h.state().model.engine().playing);
    h.key_press(Key::Tab);
    h.run_steps(1);
    assert!(!h.state().rizz.as_ref().expect("ui").layout.dock_open);
}

#[test]
fn unsaved_guard_cancel_keeps_project_and_dont_save_proceeds() {
    let mut model = MockModel::demo(8);
    model.set_dirty(true);
    let mut h = shell_harness(1280.0, 720.0, model, false);
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::N);
    h.run_steps(2);
    assert!(h.state().rizz.as_ref().expect("ui").unsaved_dialog_open());
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert_eq!(
        h.state().model.doc().tracks.len(),
        8,
        "cancel keeps the project"
    );
    h.key_press_modifiers(Modifiers::COMMAND, Key::N);
    h.run_steps(2);
    h.get_by_label("Don’t Save").click();
    h.run_steps(2);
    assert!(
        h.state().model.doc().tracks.is_empty(),
        "new project created"
    );
}

#[test]
fn unsaved_guard_save_saves_then_proceeds() {
    let mut model = MockModel::demo(8);
    model.set_dirty(true);
    let mut h = shell_harness(1280.0, 720.0, model, false);
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::N);
    h.run_steps(2);
    h.get_by_label("Save").click();
    h.run_steps(2);
    let log = &h.state().model;
    assert!(log.doc().tracks.is_empty());
}

#[test]
fn close_guard() {
    let mut model = MockModel::demo(2);
    model.set_dirty(true);
    let mut h = shell_harness(1280.0, 720.0, model, false);
    h.run_steps(1);
    let s = h.state_mut();
    let rizz = s.rizz.as_mut().expect("ui");
    assert!(!rizz.request_close(&s.model), "dirty project blocks close");
    h.run_steps(2);
    h.get_by_label("Don’t Save").click();
    h.run_steps(2);
    let s = h.state_mut();
    let rizz = s.rizz.as_mut().expect("ui");
    assert!(rizz.take_close_confirmed());
    assert!(rizz.request_close(&s.model));
}
