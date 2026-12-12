//! Draw the authored offsets, not a simulated waveform or meter reading.
use egui::{Align2, Rect, Sense, Ui, pos2, vec2};
use rizz_core::time::TICKS_PER_BAR;
use rizz_ui::theme::{self, signal::AQUA};

use super::plan::{Plan, Shape};

pub(super) fn draw(ui: &mut Ui, plan: &Plan) {
    let patch = &plan.patch;
    let (points, high, low) = match plan.shape {
        Shape::Fade => (&patch.volume, "0 dB", "−60 dB"),
        Shape::Pan => (&patch.pan, "100% R", "100% L"),
        Shape::Filter => (&patch.cutoff, "16 kHz", "300 Hz"),
        Shape::Quieter => (&patch.volume, "0 dB", "−6 dB"),
        Shape::Duck => return level(ui, -patch.duck_db),
        Shape::Send => return level(ui, patch.send_db),
    };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 96.), Sense::hover());
    let plot = Rect::from_min_max(rect.min + vec2(56., 10.), rect.max - vec2(8., 26.));
    let painter = ui.painter();
    // Keep four bars visible at every duration so speed and hold compare
    // directly. The engine interpolates in dB, pan offset or octaves.
    let x = |bars| plot.left() + plot.width() * bars / 4.;
    // Tint the sweep span, leaving the held portion on the plain grid.
    if let [_, end] = points.as_slice() {
        let mut sweep = plot;
        sweep.max.x = x(end.tick as f32 / TICKS_PER_BAR as f32);
        painter.rect_filled(sweep, 0., theme::lerp_color(theme::BG, AQUA, 0.09));
    }
    for bar in 0..4 {
        let start = x(bar as f32);
        painter.vline(start, plot.y_range(), (1., theme::STROKE));
        painter.text(
            pos2(x(bar as f32 + 0.5), rect.bottom()),
            Align2::CENTER_BOTTOM,
            format!("Bar {}", bar + 1),
            theme::mono(theme::FONT_MONO),
            theme::TEXT_DIM,
        );
    }
    painter.vline(plot.right(), plot.y_range(), (1., theme::STROKE));
    painter.hline(plot.x_range(), plot.center().y, (1., theme::STROKE));
    for (value, y) in [(high, plot.top()), (low, plot.bottom())] {
        painter.hline(plot.x_range(), y, (1., theme::STROKE));
        painter.text(
            pos2(plot.left() - 10., y),
            Align2::RIGHT_CENTER,
            value,
            theme::mono(theme::FONT_MONO),
            theme::TEXT_DIM,
        );
    }
    let mut last = None;
    for point in points {
        let v = point.value;
        let height = match plan.shape {
            Shape::Fade => 1. + v / 60.,
            Shape::Pan => (1. + v) / 2.,
            Shape::Filter => (v / 300.).log2() / (16000_f32 / 300.).log2(),
            Shape::Quieter => 1. + v / 6.,
            Shape::Duck | Shape::Send => return,
        };
        let bars = point.tick as f32 / TICKS_PER_BAR as f32;
        let at = pos2(x(bars), plot.bottom() - height * plot.height());
        if let Some(from) = last {
            painter.line_segment([from, at], (2.5, AQUA));
        }
        painter.circle_filled(at, 4., AQUA);
        last = Some(at);
    }
    if let Some(at) = last {
        painter.hline(at.x..=plot.right(), at.y, (2., AQUA));
    }
}

// Routing has no authored timeline. Show the send level or maximum
// reduction on a fixed dB scale instead of inventing a duck envelope.
fn level(ui: &mut Ui, db: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
    let ruler = rect.shrink2(vec2(24., 0.));
    let painter = ui.painter();
    let y = ruler.top() + 8.;
    let x = |v: f32| ruler.right() + v / 24. * ruler.width();
    painter.hline(ruler.x_range(), y, (3., theme::STROKE));
    for value in [-24, -18, -12, -6, 0] {
        let tick = x(value as f32);
        painter.vline(tick, y - 4.0..=y + 4., (1., theme::TEXT_DIM));
        painter.text(
            pos2(tick, rect.bottom()),
            Align2::CENTER_BOTTOM,
            format!("{value} dB"),
            theme::mono(theme::FONT_MONO),
            theme::TEXT_DIM,
        );
    }
    painter.hline(x(db)..=ruler.right(), y, (3., AQUA));
    painter.circle_filled(pos2(x(db), y), 5., AQUA);
}
