//! T-33: host projections include the folder picker and live dock status.

use egui::{Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rizz_core::edit::DeviceTarget;
use rizz_ui::app_shell::docks::DockInput;
use rizz_ui::model::MockModel;
use rizz_ui::views::devices::FakeDeviceData;
use rizz_ui::{LayoutState, RizzUi, theme};

#[derive(Default)]
struct App {
    ui: Option<RizzUi>,
    model: Option<MockModel>,
}

fn harness(scale: f32) -> Harness<'static, App> {
    sized_harness(scale, vec2(1280.0, 720.0), LayoutState::default())
}

fn sized_harness(scale: f32, size: egui::Vec2, layout: LayoutState) -> Harness<'static, App> {
    Harness::builder()
        .with_size(size)
        .with_pixels_per_point(scale)
        .with_context_setup(rizz_ui::theme::install)
        .build_ui_state(
            move |ui, app: &mut App| {
                let shell = app.ui.get_or_insert_with(|| {
                    let mut shell = RizzUi::with_layout(ui.ctx(), layout.clone());
                    shell.enable_app_menu();
                    shell
                });
                shell.project_docks(DockInput {
                    chain: FakeDeviceData::chain(DeviceTarget::Master, 42),
                    files: Default::default(),
                    plugins: vec![("Unsupported".into(), false), ("Effect".into(), true)],
                    master_latency: 0,
                });
                shell.ui(ui, app.model.get_or_insert_with(MockModel::empty));
            },
            App::default(),
        )
}

#[test]
fn take_name_fits_both_headers_and_does_not_repeat_over_pan() {
    let name = "Take-cf392468-cc49-42f0-97af-2e639dcc1959";
    for scale in [1., 1.5] {
        let mut h = harness(scale);
        let mut model = MockModel::demo(3);
        model.doc_mut().tracks[1].name = name.into();
        h.state_mut().model = Some(model);
        h.run_steps(5);
        let strip = h.get_by_label(&format!("Channel {name}")).rect();
        let header = h.get_by_label(&format!("track {name}")).rect();
        let mute = h.get_by_label(&format!("Mute track {name}")).rect();
        let pan = h.get_by_label(&format!("{name} pan")).rect();
        let mut titles = [false; 2];
        for shape in &h.output().shapes {
            let egui::Shape::Text(text) = &shape.shape else {
                continue;
            };
            if !text.galley.text().starts_with(name) {
                continue;
            }
            assert!(text.galley.elided);
            let bounds = egui::Rect::from_min_size(text.pos, text.galley.size());
            if header.contains_rect(bounds) {
                assert!(bounds.right() < mute.left());
                titles[0] = true;
            } else {
                assert!(strip.contains_rect(bounds) && bounds.bottom() < pan.top());
                titles[1] = true;
            }
        }
        assert_eq!(titles, [true, true]);
    }
}

#[test]
fn native_cpu_and_visualizer_have_separate_space_in_both_modes() {
    for scale in [1.0, 1.5] {
        for size in [vec2(1280.0, 720.0), vec2(2560.0, 1440.0)] {
            let mut h = sized_harness(scale, size, LayoutState::default());
            h.run_steps(3);
            for mode in ["Oscilloscope", "Spectrum visualizer"] {
                let load = h.get_by_label("Audio engine load").rect();
                let scope = h.get_by_label(mode).rect();
                assert!(
                    load.right() < scope.left(),
                    "{size:?} {scale} {load:?} {scope:?}"
                );
                assert!(h.get_by_label("Grid: 1/16").rect().right() < load.left());
                if mode == "Oscilloscope" {
                    h.get_by_label("OSC").click();
                    h.run_steps(3);
                }
            }
        }
    }
}

#[test]
fn projected_latency_caption_meets_text_contrast_on_raised_cards() {
    let layout = LayoutState {
        dock_tab: rizz_ui::app_shell::layout::DockTab::Devices,
        ..Default::default()
    };
    let mut h = sized_harness(1.5, vec2(1280.0, 720.0), layout);
    h.run_steps(5);
    let mut count = 0;
    for shape in &h.output().shapes {
        if let egui::Shape::Text(text) = &shape.shape
            && text.galley.text().starts_with("latency:")
        {
            let color = text
                .override_text_color
                .unwrap_or(text.galley.job.sections[0].format.color);
            assert_eq!(color.a(), 255);
            assert!(theme::contrast_ratio(color, theme::RAISED) >= 4.5);
            count += 1;
        }
    }
    assert_eq!(count, 3);
}

#[test]
fn compact_mixer_preserves_requested_height_and_separates_control_targets() {
    for scale in [1.0, 1.5] {
        for height in [220.0, 250.0, 276.0, 280.0] {
            let layout = LayoutState {
                dock_height: height,
                ..Default::default()
            };
            let mut h = sized_harness(scale, vec2(1280.0, 720.0), layout);
            h.state_mut().model = Some(MockModel::demo(1));
            h.run_steps(6);
            let shell = h.state().ui.as_ref().unwrap();
            let dock_bottom = shell.last_central_rect.bottom() + height;
            let channel = h.get_by_label("Channel Kick").rect();
            let pan = h.get_by_label("Kick pan").rect();
            let volume = h.get_by_label("Kick volume").rect();
            let mute = h.get_by_label("Mute Kick").rect();
            let master = h.get_by_label("Master volume").rect();
            assert!(pan.bottom() <= volume.top());
            assert!(
                volume.bottom() < mute.top(),
                "{scale} {height} {volume:?} {mute:?}"
            );
            assert!(channel.bottom() <= dock_bottom && master.bottom() <= dock_bottom);
            // A layout that merely forces the mixer taller would steal timeline space.
            assert!(
                (dock_bottom - (720.0 - 8.0 - 26.0)).abs() < 1.0,
                "{height} {dock_bottom}"
            );
        }
    }
}

#[test]
fn populating_an_empty_dock_keeps_the_fader_readout_clear_of_mute() {
    for scale in [1.0, 1.5] {
        let mut h = harness(scale);
        h.run_steps(5);
        let empty = h.state().ui.as_ref().unwrap().last_central_rect;
        h.state_mut().model = Some(MockModel::demo(2));
        h.run_steps(6);
        assert_eq!(empty, h.state().ui.as_ref().unwrap().last_central_rect);
        let fader = h.get_by_label("Kick volume").rect();
        let mute = h.get_by_label("Mute Kick").rect();
        assert!(fader.bottom() <= mute.top(), "{scale}: {fader:?} {mute:?}");
    }
}

#[test]
fn browser_search_has_a_name_and_tab_skips_unavailable_plugins() {
    let mut h = harness(1.0);
    h.run_steps(3);
    h.get_by_label("Plugins").click();
    h.run_steps(3);
    assert!(h.get_by_label("Unsupported").accesskit_node().is_disabled());
    h.get_by_label("Search browser").focus();
    h.run_steps(2);
    h.key_press(Key::Tab);
    h.run_steps(2);
    assert!(h.get_by_label("Effect").is_focused());
}

#[test]
fn unselected_audio_is_enabled_and_track_switches_report_both_states() {
    let mut h = harness(1.0);
    h.state_mut().model = Some(MockModel::demo(1));
    h.run_steps(4);
    for name in ["track Kick", "clip Drums 1"] {
        let node = h.get_by_label(name);
        assert!(!node.accesskit_node().is_disabled(), "{name}");
        assert_eq!(node.accesskit_node().is_selected(), Some(false));
    }
    let before = h.get_by_label("Mute track Kick").accesskit_node().toggled();
    assert!(before.is_some());
    h.get_by_label("Mute track Kick").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    let after = h.get_by_label("Mute track Kick").accesskit_node().toggled();
    assert_ne!(before, after);
    assert_eq!(
        after,
        h.get_by_label("Mute Kick").accesskit_node().toggled()
    );
}
