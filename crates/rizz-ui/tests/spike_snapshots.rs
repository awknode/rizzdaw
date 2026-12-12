//! T-15a evidence: GPU-rendered snapshots of the spike (transport bar plus a
//! 32-track arrange view) at 2560×1440, fully zoomed out and zoomed in.

use egui_kittest::Harness;
use egui_kittest::wgpu::{WgpuTestRenderer, create_render_state, default_wgpu_setup};
use rizz_ui::app_shell::spike::SpikeShell;
use rizz_ui::model::{MockModel, ModelAction, TransportCmd, UiModel};

struct State {
    shell: SpikeShell,
    model: MockModel,
}

fn harness(w: f32, h: f32, state: State) -> Harness<'static, State> {
    let rs = create_render_state(
        default_wgpu_setup(),
        egui_wgpu::RendererOptions::PREDICTABLE,
    );
    rizz_ui::widgets::waveform::install(&rs);
    Harness::builder()
        .with_size(egui::vec2(w, h))
        .with_theme(egui::Theme::Dark)
        .with_context_setup(|ctx| rizz_ui::theme::install(ctx))
        .renderer(WgpuTestRenderer::from_render_state(rs))
        .build_ui_state(|ui, s: &mut State| s.shell.ui(ui, &mut s.model), state)
}

fn demo_state() -> State {
    let mut model = MockModel::demo(32);
    // Park the playhead at bar 5 (4 bars × 3840 ticks × 12.5 samples/tick).
    let _ = model.apply(ModelAction::Transport(TransportCmd::Seek(
        rizz_core::Ticks(4 * 3840),
    )));
    State {
        shell: SpikeShell::default(),
        model,
    }
}

#[test]
fn spike_zoomed_out_2560x1440() {
    let mut h = harness(2560.0, 1440.0, demo_state());
    h.run_steps(4);
    h.snapshot("t15a_spike_zoomed_out_2560x1440");
}

#[test]
fn spike_zoomed_in_2560x1440() {
    let mut s = demo_state();
    // ~1 px per 16 samples around bar 5.
    s.shell.arrange.set_view(25.0 / 16.0, 4.0 * 3840.0 - 200.0);
    s.shell.arrange.track_height = 120.0;
    let mut h = harness(2560.0, 1440.0, s);
    h.run_steps(4);
    h.snapshot("t15a_spike_zoomed_in_2560x1440");
}

#[test]
fn spike_mid_zoom_1280x720() {
    let mut s = demo_state();
    s.shell.arrange.set_view(0.05, 0.0);
    let mut h = harness(1280.0, 720.0, s);
    h.run_steps(4);
    h.snapshot("t15a_spike_mid_zoom_1280x720");
}
