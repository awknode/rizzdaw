//! Card and panel-header containers.

use egui::{Align2, Color32, InnerResponse, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2};

use crate::theme::{self, Elevation, Icon, RAISED, STROKE, TEXT, TEXT_DIM};

/// A raised card with a title row (device cards, settings groups).
pub struct Card {
    title: String,
    accent: Option<Color32>,
    width: Option<f32>,
}

impl Card {
    /// A card titled `title`.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            accent: None,
            width: None,
        }
    }

    /// A thin accent bar along the top edge (e.g. track colour).
    #[must_use]
    pub fn accent(mut self, c: Color32) -> Self {
        self.accent = Some(c);
        self
    }

    /// Fixed width in points.
    #[must_use]
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }

    /// Shows the card. `header_right` adds widgets right-aligned in the title
    /// row (bypass toggle, menu). `body` fills the card.
    pub fn show<R>(
        self,
        ui: &mut Ui,
        header_right: impl FnOnce(&mut Ui),
        body: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let pad = 12.0;
        let where_shadow = ui.painter().add(egui::Shape::Noop);
        let where_bg = ui.painter().add(egui::Shape::Noop);
        let width = self.width.unwrap_or_else(|| ui.available_width());
        let top = ui.cursor().min;
        let inner_rect = Rect::from_min_size(
            top + Vec2::splat(pad),
            Vec2::new(
                width - 2.0 * pad,
                ui.available_height().max(0.0) - 2.0 * pad,
            ),
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(inner_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.horizontal(|ui| {
            ui.set_min_height(24.0);
            ui.label(
                egui::RichText::new(&self.title)
                    .font(theme::semibold(theme::FONT_BODY))
                    .color(TEXT),
            );
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                header_right,
            );
        });
        child.add_space(4.0);
        let r = body(&mut child);
        let used = child.min_rect();
        let rect = Rect::from_min_max(top, Pos2::new(top.x + width, used.bottom() + pad));
        let resp = ui.allocate_rect(rect, Sense::hover());
        let p = ui.painter();
        let mut shadows = Vec::new();
        {
            // Two-layer soft shadow (§6.2).
            let near = egui::Shadow {
                offset: [0, 1],
                blur: 3,
                spread: 0,
                color: Color32::from_black_alpha(90),
            };
            let far = egui::Shadow {
                offset: [0, 6],
                blur: 16,
                spread: 0,
                color: Color32::from_black_alpha(60),
            };
            shadows.push(egui::Shape::from(far.as_shape(rect, theme::RADIUS_PANEL)));
            shadows.push(egui::Shape::from(near.as_shape(rect, theme::RADIUS_PANEL)));
        }
        p.set(where_shadow, egui::Shape::Vec(shadows));
        p.set(
            where_bg,
            egui::epaint::RectShape::new(
                rect,
                theme::RADIUS_PANEL,
                RAISED,
                Stroke::new(1.0, STROKE),
                egui::StrokeKind::Inside,
            ),
        );
        if let Some(c) = self.accent {
            let bar = Rect::from_min_size(
                rect.min + Vec2::new(12.0, 0.0),
                Vec2::new(rect.width() - 24.0, 2.0),
            );
            p.rect_filled(bar, 1, c);
        }
        let _ = Elevation::Card;
        InnerResponse::new(r, resp)
    }
}

/// Paints a panel header: an optional icon plus a small uppercase title, with
/// a hairline below. Returns the rect where right-aligned actions can go.
pub fn panel_header(ui: &mut Ui, icon: Option<Icon>, title: &str) -> Rect {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, title));
    let p = ui.painter();
    let mut x = rect.left() + 12.0;
    if let Some(icon) = icon {
        icon.paint(
            ui,
            Rect::from_center_size(Pos2::new(x + 7.0, rect.center().y), Vec2::splat(14.0)),
            14.0,
            TEXT_DIM,
        );
        x += 22.0;
    }
    p.text(
        Pos2::new(x, rect.center().y),
        Align2::LEFT_CENTER,
        title.to_uppercase(),
        theme::semibold(theme::FONT_SMALL),
        TEXT_DIM,
    );
    p.hline(
        rect.x_range(),
        theme::snap(p, rect.bottom() - 0.5),
        Stroke::new(1.0, STROKE),
    );
    rect
}
