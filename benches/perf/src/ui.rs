//! R-PERF-02 dev-overlay capture; optional empty shell for R-PERF-03/05 proxies.

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, ensure};
use eframe::egui::{self, ViewportCommand};
use rizz_ui::dev::FrameStats;
use rizz_ui::views::arrange::zoom_limits;
use rizz_ui::{LayoutState, RizzUi, UiModel};

use crate::fixture::RATE;
use crate::playback::Playback;

const SIZE: egui::Vec2 = egui::vec2(2560.0, 1440.0);
const WARM_UP: usize = 30;
const COUNT: usize = 180;

struct App {
    shell: RizzUi,
    model: Playback,
    phase: Option<usize>,
    count: usize,
    builds: FrameStats,
    ready: Option<Instant>,
    idle_frames: usize,
    done: Rc<Cell<bool>>,
}

impl App {
    fn capture(&mut self, phase: usize, cpu: f32, ctx: &egui::Context) {
        self.count += 1;
        self.shell.record_frame_time(cpu);
        if let Some(ms) = self.shell.dev.build.samples().last() {
            self.builds.record(ms);
        }
        if self.count != WARM_UP + COUNT {
            return;
        }
        let label = ["out", "in"][phase];
        let frames = &self.shell.dev.frame;
        let size = ctx.content_rect().size() * ctx.pixels_per_point();
        let status = self.model.engine();
        if (size - SIZE).length() > 1.0
            || !status.playing
            || status.fault_reset
            || self.builds.len() != COUNT
        {
            eprintln!("invalid measurement: size={size:?}, status={status:?}");
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        println!(
            "# R-PERF-02 zoom={label} points_per_tick={:.7} pixels={size:?} scale={} n={} cpu_ms p50={:.3} p95={:.3} p99={:.3} max={:.3} build_p95={:.3} null_xruns_so_far={}",
            self.shell.arrange.px_per_tick(),
            ctx.pixels_per_point(),
            frames.len(),
            frames.percentile(50.0),
            frames.percentile(95.0),
            frames.percentile(99.0),
            frames.max(),
            self.builds.percentile(95.0),
            status.xrun_count
        );
        for (cpu, build) in frames.samples().zip(self.builds.samples()) {
            println!("{label},{cpu:.6},{build:.6}");
        }
        if phase == 0 {
            self.count = 0;
            self.phase = Some(1);
            self.zoom(1);
        } else {
            self.done.set(true);
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn zoom(&mut self, phase: usize) {
        let (out, zoomed) = zoom_limits(self.model.doc().tempo_bpm, RATE);
        self.shell
            .arrange
            .set_view(if phase == 0 { out } else { zoomed }, 0.0);
    }

    fn idle(&mut self, ctx: &egui::Context) {
        // At least one native frame has returned to the event loop. Do not
        // schedule any more work in the observer's [5,15) second window.
        let elapsed = self
            .ready
            .get_or_insert_with(|| {
                println!("SHELL_READY");
                Instant::now()
            })
            .elapsed();
        if (5.0..15.0).contains(&elapsed.as_secs_f64()) {
            self.idle_frames += 1;
        }
        let limit = Duration::from_secs(17);
        if elapsed >= limit {
            println!("idle_frames={}", self.idle_frames);
            self.done.set(true);
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else {
            ctx.request_repaint_after(limit - elapsed);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.current_pass_index() == 0 && !self.done.get() {
            self.model.update();
            if let Some(phase) = self.phase {
                if let Some(cpu) = frame.info().cpu_usage {
                    self.capture(phase, cpu, &ctx);
                } else {
                    ctx.send_viewport_cmd(ViewportCommand::InnerSize(
                        SIZE / ctx.pixels_per_point(),
                    ));
                }
                ctx.request_repaint();
            } else if frame.info().cpu_usage.is_some() {
                self.idle(&ctx);
            } else {
                ctx.request_repaint();
            }
        }
        self.shell.ui(ui, &mut self.model);
    }
}

pub fn run(dir: Option<&Path>) -> Result<()> {
    let done = Rc::new(Cell::new(false));
    let finished = done.clone();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 860.0])
            .with_decorations(dir.is_none()),
        ..Default::default()
    };
    let model = Playback::start(dir)?;
    let capture = dir.is_some();
    eframe::run_native(
        "RizzDAW performance probe",
        options,
        Box::new(move |cc| {
            let layout = if capture {
                LayoutState {
                    dock_open: false,
                    browser_open: false,
                    track_height: 36.0,
                    ..Default::default()
                }
            } else {
                LayoutState::default()
            };
            let shell = RizzUi::with_layout(&cc.egui_ctx, layout);
            let state = cc.wgpu_render_state.as_ref().ok_or("wgpu required")?;
            rizz_ui::widgets::waveform::install(state);
            rizz_ui::views::visualizer::install(state);
            let mut app = App {
                shell,
                model,
                phase: capture.then_some(0),
                count: 0,
                builds: FrameStats::new(COUNT),
                ready: None,
                idle_frames: 0,
                done,
            };
            if capture {
                let info = state.adapter.get_info();
                println!(
                    "# adapter={} backend={:?}\nzoom,cpu_ms,build_ms",
                    info.name, info.backend
                );
                app.shell.dev_tools = true;
                app.shell.dev.open = true;
                app.shell.dev.frame = FrameStats::new(COUNT);
                app.zoom(0);
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow!("eframe: {e}"))?;
    ensure!(finished.get(), "window closed before capture completed");
    Ok(())
}
