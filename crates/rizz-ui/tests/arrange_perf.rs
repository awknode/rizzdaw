//! T-20 R-PERF-02 evidence: CPU UI-build frame times of the real arrange
//! view (not the T-15 spike) on the 32-track demo fixture at 2560×1440.
//!
//! Method: the full [`RizzUi`] shell runs headlessly in egui_kittest with the
//! transport playing (playhead follow animates, continuous repaint). Each
//! frame's wall-clock UI build time (view layout, clip/widget emission and
//! tessellation input preparation — everything inside `RizzUi::ui`) is
//! recorded; 20 warm-up frames are discarded. The zoom is then swept fully
//! in, which exercises the densest waveform/clip emission path.
//!
//! Run it with `cargo test -p rizz-ui --release --test arrange_perf -- --nocapture`
//! and copy the printed table into `docs/evidence/T-20.md`. The test only
//! fails on catastrophic regressions (a generous ceiling), because machine
//! load makes tight timing assertions flaky.

use std::time::Instant;

use egui::vec2;
use egui_kittest::Harness;
use rizz_ui::model::{MockModel, ModelAction, TransportCmd, UiModel};
use rizz_ui::{LayoutState, RizzUi};

struct Shell {
    rizz: Option<RizzUi>,
    model: MockModel,
    last_build_ms: f32,
}

fn harness() -> Harness<'static, Shell> {
    let mut model = MockModel::demo(32);
    let _ = model.apply(ModelAction::Transport(TransportCmd::Play));
    Harness::builder()
        .with_size(vec2(2560.0, 1440.0))
        .with_theme(egui::Theme::Dark)
        .with_max_steps(8)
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
                let t0 = Instant::now();
                rizz.ui(ui, &mut s.model);
                s.last_build_ms = t0.elapsed().as_secs_f32() * 1000.0;
            },
            Shell {
                rizz: None,
                model,
                last_build_ms: 0.0,
            },
        )
}

fn percentile(sorted: &[f32], p: f32) -> f32 {
    let idx = ((sorted.len() as f32 - 1.0) * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn sweep(h: &mut Harness<'static, Shell>, frames: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames);
    for i in 0..frames {
        // Sweep the zoom target across the whole range over the run: the
        // first half zooms in, the second half zooms back out.
        let t = i as f64 / frames as f64;
        let phase = if t < 0.5 { t * 2.0 } else { (1.0 - t) * 2.0 };
        let ppt = 0.0002604 * (2.4f64 / 0.0002604).powf(phase);
        h.state_mut()
            .rizz
            .as_mut()
            .unwrap()
            .arrange
            .set_view(ppt, 0.0);
        h.step();
        out.push(h.state().last_build_ms);
    }
    out
}

#[test]
fn arrange_build_times_32_tracks() {
    let mut h = harness();
    for _ in 0..20 {
        h.step();
    }
    let mut samples = sweep(&mut h, 120);
    samples.sort_by(f32::total_cmp);
    let p50 = percentile(&samples, 0.50);
    let p95 = percentile(&samples, 0.95);
    let p99 = percentile(&samples, 0.99);
    let max = samples[samples.len() - 1];
    eprintln!(
        "arrange UI build ({} frames, playing, zoom sweep, 2560x1440):         
  p50 {p50:.2} ms  p95 {p95:.2} ms  p99 {p99:.2} ms  max {max:.2} ms",
        samples.len()
    );
    // Wall-clock test timing is inherently flaky under CI load and debug
    // builds are ~10x slower than the release numbers the evidence is based
    // on, so this is a catastrophe-only ceiling (a pathological regression
    // like an accidental O(n^2) over clips); the evidence lives in
    // docs/evidence/T-20.md and is collected in release mode.
    assert!(
        p95 < 100.0,
        "arrange UI build p95 {p95:.2} ms is pathological even for a loaded debug machine"
    );
}
