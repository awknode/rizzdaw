//! The About print is generated in points, not a bitmap. No timer: even at
//! full motion an open About dialog can sleep while the transport is idle.

use egui::{
    Align2, Color32, Context, Id, Painter, Rect, Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::theme::{self, BG, Icon, PANEL, STROKE, TEXT, TEXT_DIM, lerp_color};
use crate::widgets::Button;

pub(super) const AQUA: Color32 = Color32::from_rgb(81, 247, 234);
const VIOLET: Color32 = Color32::from_rgb(150, 99, 255);
const PINK: Color32 = Color32::from_rgb(255, 55, 168);
const REPO: &str = "https://github.com/mojomast/rizzdaw";
const ISSUES: &str = "https://github.com/mojomast/rizzdaw/issues";

/// A slanted, split pulse used at both toolbar and poster scales.
pub(super) fn pulse(p: &Painter, r: Rect) {
    let unit = r.width() / 32.;
    for (i, (lo, hi)) in [
        (14., 21.),
        (7., 26.),
        (2., 17.),
        (13., 30.),
        (9., 21.),
        (12., 16.),
    ]
    .into_iter()
    .enumerate()
    {
        let point = |y| r.min + vec2(4. + i as f32 * 4.8 + (16. - y) * 0.2, y) * unit;
        let color = [AQUA, AQUA, VIOLET, VIOLET, PINK, PINK][i];
        p.line_segment([point(lo), point(hi)], Stroke::new(3.25 * unit, color));
    }
}

// Three fans of phase-shifted harmonics pass through the same envelope.
// Keep the upper left in negative space for the logotype.
fn ribbons(p: &Painter, rect: Rect, strands: usize) {
    let p = p.with_clip_rect(p.clip_rect().intersect(rect));
    let samples = (rect.width() / 3.).ceil() as usize;
    for (band, tint) in [VIOLET, PINK, AQUA].into_iter().enumerate() {
        for i in 0..=strands {
            let z = i as f32 / strands as f32;
            let points: Vec<_> = (0..=samples)
                .map(|j| {
                    let x = j as f32 / samples as f32;
                    let amp = 0.045 + 0.295 * (-((x - 0.745) * 4.7).powi(2)).exp();
                    let phase = x * 15. - z * 2.3 + band as f32 * 1.9;
                    let y = 0.74 - 0.33 * x * x
                        + amp * (phase.sin() + 0.25 * (phase * 2. + 3. * z).cos())
                        + (z - 0.5) * 0.11;
                    pos2(
                        rect.left() + x * rect.width(),
                        rect.top() + y * rect.height(),
                    )
                })
                .collect();
            if i == 0 || i == strands {
                for (w, alpha) in [(24., 0.045), (9., 0.1), (3., 0.36)] {
                    p.add(Shape::line(
                        points.clone(),
                        Stroke::new(w, tint.gamma_multiply(alpha)),
                    ));
                }
            }
            let color = lerp_color(tint, Color32::WHITE, 0.32 * z.powi(6));
            p.add(Shape::line(
                points,
                Stroke::new(1., color.gamma_multiply(0.25 + 0.7 * z.powi(3))),
            ));
        }
    }
}

fn poster(ui: &mut Ui, r: Rect) {
    let p = ui.painter();
    p.rect_filled(r, 10, BG);
    let field = r.shrink2(vec2(0., 12.));
    // Dotted sampling lattice and a one-dimensional amplitude trace.
    for i in 0..40 {
        for j in 0..13 {
            let dot = r.min + vec2((i as f32 + 0.5) * r.width() / 40., 18. + j as f32 * 20.);
            if field.contains(dot) && (i >= 19 || j >= 8) {
                p.circle_filled(dot, 0.85, Color32::from_white_alpha(35));
            }
        }
    }
    for i in 0..200 {
        let t = i as f32 / 200.;
        let x = r.left() + r.width() * t;
        let h = 2. + 22. * (t * 21.).sin().abs() * (t * 379.).sin().abs();
        let y = r.top() + r.height() * 0.73;
        p.vline(
            x,
            y - h..=y + h,
            Stroke::new(2., VIOLET.gamma_multiply(0.32)),
        );
    }
    ribbons(p, field, 24);
    let origin = r.min + vec2(32., 28.);
    pulse(p, Rect::from_min_size(origin, vec2(32., 32.)));
    p.text(
        origin + vec2(48., 16.),
        Align2::LEFT_CENTER,
        "DIGITAL AUDIO WORKSTATION",
        theme::mono(12.),
        AQUA,
    );
    let title = p.text(
        origin + vec2(-3., 30.),
        Align2::LEFT_TOP,
        "RizzDAW",
        theme::semibold(64.),
        Color32::WHITE,
    );
    let version = concat!("v", env!("CARGO_PKG_VERSION"));
    p.text(
        title.right_bottom() + vec2(16., -15.),
        Align2::LEFT_BOTTOM,
        version,
        theme::mono(16.),
        TEXT,
    );
    ui.interact(title, ui.scope_id().with("wordmark"), egui::Sense::hover())
        .widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Heading,
                true,
                format!("About RizzDAW {version}"),
            )
        });
}

pub(super) fn show(ctx: &Context) -> bool {
    let size = (ctx.content_rect().size() - vec2(48., 48.)).min(vec2(800., 496.));
    let modal = egui::Modal::new(Id::unique("rizz-about"))
        .backdrop_color(Color32::from_black_alpha(175))
        .frame(egui::Frame::NONE);
    let resp = modal.show(ctx, |ui| {
        ui.set_min_size(size);
        ui.set_max_size(size);
        let rect = ui.max_rect();
        let p = ui.painter().clone();
        theme::paint_shadow(&p, rect, 12, theme::Elevation::Overlay);
        p.rect_filled(rect, 12, PANEL);
        let mut art = rect.shrink(1.);
        art.set_bottom(rect.bottom() - 200.);
        poster(ui, art);
        p.rect_stroke(
            rect,
            12,
            Stroke::new(1., lerp_color(STROKE, VIOLET, 0.36)),
            StrokeKind::Inside,
        );
        let close = Rect::from_min_size(rect.right_top() + vec2(-48., 20.), vec2(28., 28.));
        let dismiss = ui
            .put(close, Button::icon(Icon::X, "Close About"))
            .clicked();
        let origin = art.left_bottom() + vec2(32., 22.);
        for (x, heading, row, sub) in [
            (
                0.,
                "PROJECT",
                "© 2026 SLOPTIMUS PRIME",
                concat!("RizzDAW contributors  ·  ", env!("CARGO_PKG_LICENSE")),
            ),
            (
                rect.width() * 0.46,
                "DESIGN CREDITS",
                "Inter & JetBrains Mono  ·  SIL OFL 1.1",
                "Lucide icons  ·  ISC  /  Feather portions  ·  MIT",
            ),
        ] {
            for (y, label, font, color) in [
                (0., heading, theme::mono(11.), AQUA),
                (24., row, theme::medium(15.), TEXT),
                (50., sub, theme::body(13.), TEXT_DIM),
            ] {
                let area = p.text(origin + vec2(x, y), Align2::LEFT_TOP, label, font, color);
                ui.interact(area, ui.scope_id().with(label), egui::Sense::hover())
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label));
            }
        }
        p.hline(
            rect.shrink(32.).x_range(),
            origin.y + 90.,
            Stroke::new(1., STROKE),
        );
        for (x, icon, label, url) in [
            (0., Icon::FolderOpen, "Repository", REPO),
            (148., Icon::Bug, "Report an issue", ISSUES),
        ] {
            let area = Rect::from_min_size(origin + vec2(x, 112.), vec2(136., 34.));
            if ui
                .put(
                    area,
                    Button::new(label)
                        .with_icon(icon)
                        .tooltip(url)
                        .min_size(area.size()),
                )
                .clicked()
            {
                ctx.open_url(egui::OpenUrl::new_tab(url));
            }
        }
        p.text(
            rect.right_bottom() - vec2(32., 48.),
            Align2::RIGHT_CENTER,
            "github.com/mojomast/rizzdaw",
            theme::mono(12.),
            TEXT_DIM,
        );
        dismiss
    });
    !resp.inner && !resp.should_close()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_and_credits_meet_body_text_contrast() {
        for (fg, bg) in [
            (AQUA, BG),
            (AQUA, PANEL),
            (TEXT, PANEL),
            (TEXT_DIM, PANEL),
            (TEXT_DIM, BG),
            (TEXT_DIM, theme::RAISED),
            (TEXT, lerp_color(theme::RAISED, AQUA, 0.28)),
        ] {
            assert!(theme::contrast_ratio(fg, bg) >= 4.5, "{fg:?} on {bg:?}");
        }
        // Even a custom white clip cannot wash out the name.
        assert!(theme::contrast_ratio(TEXT, lerp_color(BG, Color32::WHITE, 0.24)) >= 4.5);
    }
}
