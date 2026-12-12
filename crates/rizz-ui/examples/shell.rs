//! The full mock RizzDAW shell on the mock model.
//!
//! ```text
//! cargo run -p rizz-ui --example shell --release
//! cargo run -p rizz-ui --example shell --release -- --empty --dev-gallery
//! ```
//!
//! Flags:
//! - `--empty`: start with an empty project (onboarding state);
//! - `--dev-gallery`: enable the F12 overlay and the style gallery in release builds;
//! - `--banners`: show the device-lost and read-only banners;
//! - `--play`: start playing (for comparing CPU load with the idle state);
//! - `--bench N`: after N seconds print CPU frame-time percentiles and exit;
//! - `--layout FILE`: load and save the layout JSON at FILE.

use eframe::egui;
use rizz_ui::model::{Banner, MockModel};
use rizz_ui::{LayoutState, RizzUi};

struct App {
    rizz: RizzUi,
    model: MockModel,
    layout_file: Option<String>,
    bench: Option<(f64, std::time::Instant)>,
    window_start: Option<u64>,
    window_end: Option<u64>,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if let Some(cpu) = frame.info().cpu_usage {
            self.rizz.record_frame_time(cpu);
        }
        let ctx = ui.ctx().clone();
        // R-UI-09: guard the window close button.
        if ctx.input(|i| i.viewport().close_requested()) && !self.rizz.request_close(&self.model) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if self.rizz.take_close_confirmed() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.rizz.ui(ui, &mut self.model);
        if let Some((secs, start)) = self.bench {
            let el = start.elapsed().as_secs_f64();
            let total = self.rizz.dev.frame.total_frames();
            // Idle window [6 s, 16 s): count frames drawn in between. The
            // scheduled wake-ups at 6 s, 16 s and the end are single frames,
            // not a continuous repaint.
            if el >= 6.0 && self.window_start.is_none() {
                self.window_start = Some(total);
            }
            if el >= 16.0 && self.window_end.is_none() {
                self.window_end = Some(total);
            }
            if el >= secs {
                let f = &self.rizz.dev.frame;
                let in_window = match (self.window_start, self.window_end) {
                    (Some(a), Some(b)) => b.saturating_sub(a).saturating_sub(1).to_string(),
                    _ => "n/a".to_owned(),
                };
                println!(
                    "frames_total {} frames_in_idle_window_6_16s {} cpu_frame_ms p50 {:.3} p95 {:.3} p99 {:.3} max {:.3}",
                    f.total_frames(),
                    in_window,
                    f.percentile(50.0),
                    f.percentile(95.0),
                    f.percentile(99.0),
                    f.max()
                );
                self.bench = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                let next = [6.0, 16.0, secs]
                    .into_iter()
                    .find(|t| *t > el)
                    .unwrap_or(secs);
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(next - el + 0.001));
            }
        }
    }

    fn on_exit(&mut self) {
        if let Some(path) = &self.layout_file {
            let _ = std::fs::write(path, self.rizz.layout.to_json());
        }
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let layout_file = args
        .iter()
        .position(|a| a == "--layout")
        .and_then(|i| args.get(i + 1).cloned());
    let empty = has("--empty");
    let dev = has("--dev-gallery");
    let banners = has("--banners");
    let play = has("--play");
    let bench = args
        .iter()
        .position(|a| a == "--bench")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse::<f64>().ok());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RizzDAW")
            .with_inner_size([1440.0, 860.0])
            .with_min_inner_size([960.0, 540.0]),
        ..Default::default()
    };
    eframe::run_native(
        "rizz-shell",
        options,
        Box::new(move |cc| {
            let layout = layout_file
                .as_ref()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .map(|s| LayoutState::from_json(&s))
                .unwrap_or_default();
            let mut rizz = RizzUi::with_layout(&cc.egui_ctx, layout);
            rizz.dev_tools |= dev;
            if let Some(rs) = &cc.wgpu_render_state {
                rizz_ui::widgets::waveform::install(rs);
                rizz_ui::views::visualizer::install(rs);
            }
            let mut model = if empty {
                MockModel::empty()
            } else {
                MockModel::demo(32)
            };
            if banners {
                model.banners = vec![Banner::DeviceLost, Banner::ReadOnlyNewerVersion];
            }
            model.set_playing(play);
            Ok(Box::new(App {
                rizz,
                model,
                layout_file,
                bench: bench.map(|s| (s, std::time::Instant::now())),
                window_start: None,
                window_end: None,
            }))
        }),
    )
}
