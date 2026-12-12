//! Developer tooling (SPEC §6.6): frame statistics and the F12 overlay.
//!
//! The overlay shows a frame-time graph with p50/p95/p99, the repaint causes
//! of the last pass (which verifies the reactive repaint policy, R-PERF-03),
//! and the engine load and queue figures that the model reports.

pub mod gallery;

use std::collections::VecDeque;

use egui::{Align2, Color32, Context, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

use crate::model::EngineStatusSnapshot;
use crate::theme::{
    self, DANGER, Elevation, RADIUS_PANEL, RAISED, STROKE, SUCCESS, TEXT, TEXT_DIM, WARNING,
};

/// Rolling CPU frame-time statistics, in milliseconds.
#[derive(Debug, Clone, Default)]
pub struct FrameStats {
    samples: VecDeque<f32>,
    capacity: usize,
    total_frames: u64,
}

impl FrameStats {
    /// Keeps the last `capacity` samples.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            samples: VecDeque::with_capacity(capacity),
            capacity: capacity.max(1),
            total_frames: 0,
        }
    }

    /// Records one frame time in milliseconds.
    pub fn record(&mut self, ms: f32) {
        if self.samples.len() == self.capacity {
            self.samples.pop_front();
        }
        self.samples.push_back(ms);
        self.total_frames += 1;
    }

    /// Number of samples kept.
    #[must_use]
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    /// Whether no samples were recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Frames recorded since creation.
    #[must_use]
    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }

    /// Samples, oldest first.
    pub fn samples(&self) -> impl Iterator<Item = f32> + '_ {
        self.samples.iter().copied()
    }

    /// Nearest-rank percentile (`p` in `0..=100`). Returns 0 when empty.
    #[must_use]
    pub fn percentile(&self, p: f32) -> f32 {
        if self.samples.is_empty() {
            return 0.0;
        }
        let mut v: Vec<f32> = self.samples.iter().copied().collect();
        v.sort_by(f32::total_cmp);
        let rank = ((p / 100.0) * v.len() as f32).ceil().max(1.0) as usize;
        v[rank.min(v.len()) - 1]
    }

    /// Mean frame time.
    #[must_use]
    pub fn mean(&self) -> f32 {
        if self.samples.is_empty() {
            return 0.0;
        }
        self.samples.iter().sum::<f32>() / self.samples.len() as f32
    }

    /// Maximum frame time.
    #[must_use]
    pub fn max(&self) -> f32 {
        self.samples.iter().copied().fold(0.0, f32::max)
    }
}

/// State of the F12 developer overlay.
#[derive(Debug, Clone)]
pub struct DevOverlay {
    /// Whether the overlay is visible.
    pub open: bool,
    /// CPU frame times reported by the host (eframe `cpu_usage`).
    pub frame: FrameStats,
    /// Time spent building the UI (`RizzUi::ui`), measured internally.
    pub build: FrameStats,
    /// Extra lines supplied by the host (plan compile time, queue depths, ...).
    pub extra: Vec<String>,
    last_causes: Vec<String>,
}

impl Default for DevOverlay {
    fn default() -> Self {
        Self {
            open: false,
            frame: FrameStats::new(600),
            build: FrameStats::new(600),
            extra: Vec::new(),
            last_causes: Vec::new(),
        }
    }
}

impl DevOverlay {
    /// Captures the repaint causes of the current pass. Call once per frame.
    pub fn capture_causes(&mut self, ctx: &Context) {
        let causes = ctx.repaint_causes();
        if !causes.is_empty() {
            self.last_causes = causes
                .iter()
                .take(4)
                .map(|c| {
                    let s = c.to_string();
                    // Keep only the file name and the reason.
                    s.rsplit(['/', '\\']).next().unwrap_or(&s).to_owned()
                })
                .collect();
        }
    }

    /// Paints the overlay in the top-right corner of `ctx`.
    pub fn show(&mut self, ctx: &Context, status: &EngineStatusSnapshot) {
        if !self.open {
            return;
        }
        let screen = ctx.content_rect();
        let size = Vec2::new(320.0, 214.0 + 16.0 * self.extra.len() as f32);
        let rect = Rect::from_min_size(
            Pos2::new(screen.right() - size.x - 12.0, screen.top() + 64.0),
            size,
        );
        egui::Area::new(egui::Id::unique("rizz-dev-overlay"))
            .order(egui::Order::Debug)
            .fixed_pos(rect.min)
            .interactable(false)
            .show(ctx, |ui| {
                let p = ui.painter();
                theme::paint_shadow(p, rect, RADIUS_PANEL, Elevation::Overlay);
                p.rect(
                    rect,
                    RADIUS_PANEL,
                    RAISED.gamma_multiply(0.97),
                    Stroke::new(1.0, STROKE),
                    StrokeKind::Inside,
                );
                let mono = theme::mono(11.0);
                let mut y = rect.top() + 10.0;
                p.text(
                    Pos2::new(rect.left() + 12.0, y),
                    Align2::LEFT_TOP,
                    "DEV OVERLAY  ·  F12",
                    theme::semibold(11.0),
                    TEXT_DIM,
                );
                y += 20.0;
                let f = &self.frame;
                let line = format!(
                    "cpu frame  p50 {:5.2}  p95 {:5.2}  p99 {:5.2} ms",
                    f.percentile(50.0),
                    f.percentile(95.0),
                    f.percentile(99.0)
                );
                p.text(
                    Pos2::new(rect.left() + 12.0, y),
                    Align2::LEFT_TOP,
                    line,
                    mono.clone(),
                    TEXT,
                );
                y += 16.0;
                let line = format!(
                    "ui build   p50 {:5.2}  p95 {:5.2}  max {:5.2} ms",
                    self.build.percentile(50.0),
                    self.build.percentile(95.0),
                    self.build.max()
                );
                p.text(
                    Pos2::new(rect.left() + 12.0, y),
                    Align2::LEFT_TOP,
                    line,
                    mono.clone(),
                    TEXT_DIM,
                );
                y += 20.0;
                // Graph: last 240 frames, 0..16 ms, with the 7 ms budget line.
                let g = Rect::from_min_size(
                    Pos2::new(rect.left() + 12.0, y),
                    Vec2::new(size.x - 24.0, 60.0),
                );
                p.rect_filled(g, 4, Color32::from_black_alpha(80));
                let budget_y = g.bottom() - g.height() * (7.0 / 16.0);
                p.hline(
                    g.x_range(),
                    budget_y,
                    Stroke::new(1.0, WARNING.gamma_multiply(0.6)),
                );
                let n = 240usize;
                let vals: Vec<f32> = f.samples().collect();
                let start = vals.len().saturating_sub(n);
                let bw = g.width() / n as f32;
                let mut shapes = Vec::with_capacity(n);
                for (i, v) in vals[start..].iter().enumerate() {
                    let h = (v / 16.0).min(1.0) * g.height();
                    let x = g.left() + i as f32 * bw;
                    let c = if *v <= 7.0 {
                        SUCCESS
                    } else if *v <= 12.0 {
                        WARNING
                    } else {
                        DANGER
                    };
                    shapes.push(Shape::rect_filled(
                        Rect::from_min_max(
                            Pos2::new(x, g.bottom() - h),
                            Pos2::new(x + bw.max(1.0), g.bottom()),
                        ),
                        0,
                        c.gamma_multiply(0.85),
                    ));
                }
                p.extend(shapes);
                y = g.bottom() + 8.0;
                let lines = [
                    format!(
                        "engine load avg {:4.1}%  max {:4.1}%",
                        status.callback_load_pct_avg, status.callback_load_pct_max_recent
                    ),
                    format!(
                        "xruns {}  missed plans {}  {} Hz / {}",
                        status.xrun_count,
                        status.missed_plan_count,
                        status.sample_rate,
                        status.block_size
                    ),
                ];
                for l in lines.iter().chain(self.extra.iter()) {
                    p.text(
                        Pos2::new(rect.left() + 12.0, y),
                        Align2::LEFT_TOP,
                        l,
                        mono.clone(),
                        TEXT_DIM,
                    );
                    y += 16.0;
                }
                p.text(
                    Pos2::new(rect.left() + 12.0, y),
                    Align2::LEFT_TOP,
                    "repaint:",
                    mono.clone(),
                    TEXT_DIM,
                );
                y += 14.0;
                for c in self.last_causes.iter().take(2) {
                    p.text(
                        Pos2::new(rect.left() + 12.0, y),
                        Align2::LEFT_TOP,
                        truncate(c, 46),
                        theme::mono(10.0),
                        TEXT_DIM,
                    );
                    y += 13.0;
                }
            });
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_owned()
    } else {
        let mut t: String = s.chars().take(n - 1).collect();
        t.push('…');
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_nearest_rank() {
        let mut s = FrameStats::new(100);
        for i in 1..=100 {
            s.record(i as f32);
        }
        assert!((s.percentile(50.0) - 50.0).abs() < 1e-6);
        assert!((s.percentile(95.0) - 95.0).abs() < 1e-6);
        assert!((s.percentile(100.0) - 100.0).abs() < 1e-6);
        assert!((s.mean() - 50.5).abs() < 1e-6);
    }

    #[test]
    fn ring_drops_oldest() {
        let mut s = FrameStats::new(3);
        for v in [10.0, 1.0, 2.0, 3.0] {
            s.record(v);
        }
        assert_eq!(s.len(), 3);
        assert!((s.max() - 3.0).abs() < 1e-6);
        assert_eq!(s.total_frames(), 4);
    }
}
