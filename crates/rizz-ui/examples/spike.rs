//! T-15a spike: the transport bar plus a fake 32-track arrange view with GPU
//! waveforms and smooth zoom anchored at the cursor.
//!
//! ```text
//! cargo run -p rizz-ui --example spike --release
//! cargo run -p rizz-ui --example spike --release -- --bench 20 --px 2560 1440 --out frametimes.txt
//! ```
//!
//! Interactive controls:
//! - Ctrl+wheel zooms at the cursor and Shift+wheel scrolls horizontally;
//! - Space plays or stops;
//! - F12 toggles the dev overlay.
//!
//! `--bench N` plays for N seconds while sweeping the zoom from fully out to
//! fully in and back. It then prints CPU frame-time percentiles (from eframe's
//! `cpu_usage`) and exits.

use std::time::Instant;

use eframe::egui;
use rizz_ui::app_shell::arrange::zoom_limits;
use rizz_ui::app_shell::spike::SpikeShell;
use rizz_ui::dev::FrameStats;
use rizz_ui::model::{MockModel, UiModel};

struct Bench {
    seconds: f64,
    out: Option<String>,
    start: Option<Instant>,
    frames: FrameStats,
    build: FrameStats,
    warmup: u32,
    size_px: [f32; 2],
    done: bool,
}

struct App {
    shell: SpikeShell,
    model: MockModel,
    bench: Option<Bench>,
    want_px: Option<[f32; 2]>,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if let Some(cpu) = frame.info().cpu_usage {
            self.shell.dev.frame.record(cpu * 1000.0);
        }
        let ctx = ui.ctx().clone();
        if let Some([w, h]) = self.want_px.take() {
            // Request an exact physical size (e.g. 2560×1440 for R-PERF-02).
            let ppp = ctx.pixels_per_point();
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                w / ppp,
                h / ppp,
            )));
        }
        if let Some(b) = &mut self.bench {
            b.warmup = b.warmup.saturating_sub(1);
            if b.warmup == 0 && b.start.is_none() {
                b.start = Some(Instant::now());
                self.model.set_playing(true);
            }
            if let Some(start) = b.start {
                let t = start.elapsed().as_secs_f64();
                if let Some(cpu) = frame.info().cpu_usage {
                    b.frames.record(cpu * 1000.0);
                }
                if let Some(last) = self.shell.dev.build.samples().last() {
                    b.build.record(last);
                }
                // Sweep: 8 s period, log-zoom from fully out to fully in and back.
                let (lo, hi) = zoom_limits(self.model.doc().tempo_bpm, 48_000);
                let ph = (t % 8.0) / 8.0;
                let u = if ph < 0.5 { ph * 2.0 } else { 2.0 - ph * 2.0 };
                let ppt = (lo.ln() + (hi.ln() - lo.ln()) * u).exp();
                let w = ctx.content_rect().width() - 208.0;
                self.shell.arrange.set_zoom_target(ppt, w * 0.5);
                let r = ctx.content_rect();
                b.size_px = [
                    r.width() * ctx.pixels_per_point(),
                    r.height() * ctx.pixels_per_point(),
                ];
                if t >= b.seconds && !b.done {
                    b.done = true;
                    let adapter = frame
                        .wgpu_render_state()
                        .map(|rs| {
                            let i = rs.adapter.get_info();
                            format!("{} ({:?})", i.name, i.backend)
                        })
                        .unwrap_or_default();
                    let report = format!(
                        "adapter {adapter}\nframes {}\nwindow_px {}x{}\ncpu_frame_ms p50 {:.3} p95 {:.3} p99 {:.3} max {:.3} mean {:.3}\nui_build_ms p50 {:.3} p95 {:.3} p99 {:.3} max {:.3}\n",
                        b.frames.len(),
                        b.size_px[0],
                        b.size_px[1],
                        b.frames.percentile(50.0),
                        b.frames.percentile(95.0),
                        b.frames.percentile(99.0),
                        b.frames.max(),
                        b.frames.mean(),
                        b.build.percentile(50.0),
                        b.build.percentile(95.0),
                        b.build.percentile(99.0),
                        b.build.max(),
                    );
                    println!("{report}");
                    if let Some(path) = &b.out {
                        let _ = std::fs::write(path, &report);
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            ctx.request_repaint();
        }
        self.shell.ui(ui, &mut self.model);
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let mut bench = None;
    let mut out = None;
    let mut want_px = None;
    let mut track_h = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--bench" => {
                bench = args.get(i + 1).and_then(|s| s.parse::<f64>().ok());
                i += 1;
            }
            "--px" => {
                let w = args.get(i + 1).and_then(|s| s.parse::<f32>().ok());
                let h = args.get(i + 2).and_then(|s| s.parse::<f32>().ok());
                if let (Some(w), Some(h)) = (w, h) {
                    want_px = Some([w, h]);
                }
                i += 2;
            }
            "--track-height" => {
                track_h = args.get(i + 1).and_then(|s| s.parse::<f32>().ok());
                i += 1;
            }
            "--out" => {
                out = args.get(i + 1).cloned();
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RizzDAW — T-15a spike")
            .with_inner_size([1706.0, 960.0])
            .with_min_inner_size([1280.0 / 1.5, 720.0 / 1.5]),
        wgpu_options: egui_wgpu::WgpuConfiguration {
            surface: egui_wgpu::SurfaceConfig {
                present_mode: if bench.is_some() {
                    egui_wgpu::wgpu::PresentMode::AutoNoVsync
                } else {
                    egui_wgpu::wgpu::PresentMode::AutoVsync
                },
                ..egui_wgpu::SurfaceConfig::LOW_LATENCY
            },
            ..Default::default()
        },
        ..Default::default()
    };
    eframe::run_native(
        "rizz-spike",
        options,
        Box::new(move |cc| {
            rizz_ui::theme::install(&cc.egui_ctx);
            if let Some(rs) = &cc.wgpu_render_state {
                rizz_ui::widgets::waveform::install(rs);
                rizz_ui::views::visualizer::install(rs);
            }
            let mut shell = SpikeShell::default();
            shell.dev.open = true;
            if let Some(h) = track_h {
                shell.arrange.track_height = h;
            }
            Ok(Box::new(App {
                shell,
                model: MockModel::demo(32),
                want_px,
                bench: bench.map(|seconds| Bench {
                    seconds,
                    out,
                    start: None,
                    frames: FrameStats::new(1 << 20),
                    build: FrameStats::new(1 << 20),
                    warmup: 60,
                    size_px: [0.0; 2],
                    done: false,
                }),
            }))
        }),
    )
}
