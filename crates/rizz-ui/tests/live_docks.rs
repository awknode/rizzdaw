//! T-33: host projections include the folder picker and live dock status.

use egui::{Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rizz_core::edit::DeviceTarget;
use rizz_ui::RizzUi;
use rizz_ui::app_shell::docks::DockInput;
use rizz_ui::model::MockModel;
use rizz_ui::views::devices::FakeDeviceData;

#[derive(Default)]
struct App {
    ui: Option<RizzUi>,
    model: Option<MockModel>,
}

fn harness(scale: f32) -> Harness<'static, App> {
    Harness::builder()
        .with_size(vec2(1280.0, 720.0))
        .with_pixels_per_point(scale)
        .with_context_setup(rizz_ui::theme::install)
        .build_ui_state(
            |ui, app: &mut App| {
                let shell = app.ui.get_or_insert_with(|| RizzUi::new(ui.ctx()));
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
