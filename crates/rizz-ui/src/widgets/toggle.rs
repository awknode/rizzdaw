//! Switch toggle with an animated thumb and a gradient track when on.

use egui::{
    Color32, CursorIcon, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2, Widget,
    WidgetInfo,
};

use super::InteractState;
use crate::theme::{self, ACCENT_A, BG, STROKE, TEXT, TEXT_DIM, lerp_color};

/// An on/off switch with an optional text label.
#[must_use = "add it with `ui.add(...)`"]
pub struct Toggle<'a> {
    on: &'a mut bool,
    label: String,
    show_label: bool,
    enabled: bool,
}

impl<'a> Toggle<'a> {
    /// A switch bound to `on`. The label is shown and used as the accessible name.
    pub fn new(on: &'a mut bool, label: impl Into<String>) -> Self {
        Self {
            on,
            label: label.into(),
            show_label: true,
            enabled: true,
        }
    }
    /// Hides the visible label (it remains the accessible name).
    pub fn hide_label(mut self) -> Self {
        self.show_label = false;
        self
    }
    /// Enables or disables the switch.
    pub fn enabled(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }
}

impl Widget for Toggle<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let track = Vec2::new(34.0, 20.0);
        let galley = self.show_label.then(|| {
            ui.painter()
                .layout_no_wrap(self.label.clone(), theme::body(theme::FONT_BODY), TEXT)
        });
        let w = track.x + galley.as_ref().map_or(0.0, |g| g.size().x + 8.0);
        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, mut response) = ui.allocate_exact_size(Vec2::new(w, 28.0), sense);
        if response.clicked() {
            *self.on = !*self.on;
            response.mark_changed();
        }
        let on = *self.on;
        let label = self.label.clone();
        let enabled = self.enabled;
        response.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, on, &label));
        if ui.is_rect_visible(rect) {
            let st = InteractState::new(ui, &response, self.enabled);
            let t = theme::animate_bool(ui.ctx(), response.id.with("on"), on);
            let tr = Rect::from_min_size(
                Pos2::new(rect.left(), rect.center().y - track.y * 0.5),
                track,
            );
            paint_switch(ui, tr, t, &st);
            if let Some(g) = galley {
                let col = if st.enabled {
                    TEXT
                } else {
                    TEXT_DIM.gamma_multiply(0.6)
                };
                ui.painter().galley(
                    Pos2::new(tr.right() + 8.0, rect.center().y - g.size().y * 0.5),
                    g,
                    col,
                );
            }
        }
        if self.enabled {
            response = response.on_hover_cursor(CursorIcon::PointingHand);
        }
        response
    }
}

/// Paints a switch track `tr` with on-amount `t` in state `st`.
pub fn paint_switch(ui: &Ui, tr: Rect, t: f32, st: &InteractState) {
    let p = ui.painter();
    let r = (tr.height() * 0.5) as u8;
    let alpha = if st.enabled { 1.0 } else { 0.35 };
    p.rect(
        tr,
        r,
        lerp_color(BG, STROKE, 0.6 + 0.4 * st.hover),
        Stroke::new(1.0, lerp_color(STROKE, ACCENT_A, 0.4 * st.hover)),
        StrokeKind::Inside,
    );
    if t > 0.0 {
        theme::paint_gradient(p, tr, r, t * alpha);
    }
    let knob_r = tr.height() * 0.5 - 3.0;
    let x = egui::lerp((tr.left() + 3.0 + knob_r)..=(tr.right() - 3.0 - knob_r), t);
    let c = Pos2::new(x, tr.center().y);
    p.circle_filled(
        c + Vec2::new(0.0, 1.0),
        knob_r,
        Color32::from_black_alpha(80),
    );
    p.circle_filled(
        c,
        knob_r + if st.pressed { 1.0 } else { 0.0 },
        Color32::WHITE.gamma_multiply(if st.enabled { 1.0 } else { 0.5 }),
    );
    if st.focused {
        theme::paint_focus_ring(p, tr, r);
    }
}
