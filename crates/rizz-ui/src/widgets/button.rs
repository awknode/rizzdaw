//! Buttons: primary (rizz gradient), secondary, ghost and icon-only.

use egui::{
    Color32, CursorIcon, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2, Widget,
    WidgetInfo,
};

use super::{InteractState, a11y_label};
use crate::theme::{
    self, ACCENT_A, Icon, RADIUS_CONTROL, RAISED, STROKE, STROKE_WIDTH, TEXT, TEXT_DIM, lerp_color,
};

/// Visual weight of a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonKind {
    /// Gradient-filled call to action.
    Primary,
    /// Raised surface with a hairline stroke.
    #[default]
    Secondary,
    /// No surface until hovered (toolbars).
    Ghost,
    /// Destructive action (danger colour).
    Danger,
}

/// A button with an optional icon and label.
///
/// Every button exposes an AccessKit name (the label, or the explicit
/// accessible name for icon-only buttons) and shows its shortcut in the
/// tooltip (§6.1 principle 3).
#[must_use = "add it with `ui.add(...)`"]
pub struct Button {
    icon: Option<Icon>,
    label: Option<String>,
    a11y: Option<String>,
    kind: ButtonKind,
    selected: Option<bool>,
    enabled: bool,
    min_size: Vec2,
    tooltip: Option<String>,
    shortcut: Option<String>,
    accent: Option<Color32>,
    icon_tint: Option<Color32>,
}

impl Button {
    /// A text button.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            icon: None,
            label: Some(label.into()),
            a11y: None,
            kind: ButtonKind::Secondary,
            selected: None,
            enabled: true,
            min_size: Vec2::new(0.0, 28.0),
            tooltip: None,
            shortcut: None,
            accent: None,
            icon_tint: None,
        }
    }

    /// An icon-only button. `name` is the accessible name and tooltip.
    pub fn icon(icon: Icon, name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            icon: Some(icon),
            label: None,
            a11y: Some(name.clone()),
            kind: ButtonKind::Ghost,
            selected: None,
            enabled: true,
            min_size: Vec2::splat(28.0),
            tooltip: Some(name),
            shortcut: None,
            accent: None,
            icon_tint: None,
        }
    }

    /// Adds a leading icon to a text button.
    pub fn with_icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Distinguish action families without changing the label's contrast.
    pub(crate) fn icon_tint(mut self, tint: Color32) -> Self {
        self.icon_tint = Some(tint);
        self
    }

    /// Sets the visual kind.
    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    /// Marks the button as selected/latched (e.g. loop on).
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    /// Expand a short label (e.g. M/S) for assistive technology and hover.
    pub(crate) fn full_name(mut self, name: String) -> Self {
        self.a11y = Some(name);
        self
    }

    /// Enables or disables the button.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Minimum size in points.
    pub fn min_size(mut self, size: Vec2) -> Self {
        self.min_size = size;
        self
    }

    /// Tooltip text.
    pub fn tooltip(mut self, text: impl Into<String>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// Shortcut hint shown in the tooltip.
    pub fn shortcut(mut self, text: Option<String>) -> Self {
        self.shortcut = text;
        self
    }

    /// Colour used for the selected state (default: accent violet).
    pub fn accent(mut self, color: Color32) -> Self {
        self.accent = Some(color);
        self
    }
}

impl Widget for Button {
    fn ui(self, ui: &mut Ui) -> Response {
        let font = theme::medium(theme::FONT_BODY);
        let galley = self
            .label
            .as_ref()
            .map(|l| ui.painter().layout_no_wrap(l.clone(), font, TEXT));
        let icon_size = 16.0;
        let pad_x = if self.label.is_some() { 12.0 } else { 6.0 };
        let mut w = pad_x * 2.0;
        if self.icon.is_some() {
            w += icon_size;
        }
        if let Some(g) = &galley {
            w += g.size().x;
            if self.icon.is_some() {
                w += 6.0;
            }
        }
        let size = Vec2::new(w.max(self.min_size.x), self.min_size.y);
        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, mut response) = ui.allocate_exact_size(size, sense);
        let name = a11y_label(self.a11y.as_deref(), self.label.as_deref());
        let enabled = self.enabled;
        let selected = self.selected.unwrap_or(false);
        response.widget_info(|| {
            if let Some(on) = self.selected {
                WidgetInfo::selected(Role::Button, enabled, on, &name)
            } else {
                WidgetInfo::labeled(Role::Button, enabled, &name)
            }
        });
        if ui.is_rect_visible(rect) {
            let st = InteractState::new(ui, &response, enabled);
            paint_button_surface(
                ui,
                rect,
                self.kind,
                &st,
                selected,
                self.accent.unwrap_or(ACCENT_A),
            );
            let fg = button_fg(self.kind, &st, selected);
            let mut x = rect.center().x - (w - pad_x * 2.0) * 0.5;
            if let Some(icon) = self.icon {
                let r = Rect::from_min_size(
                    egui::pos2(x, rect.center().y - icon_size * 0.5),
                    Vec2::splat(icon_size),
                );
                icon.paint(ui, r, icon_size, self.icon_tint.unwrap_or(fg));
                x += icon_size + 6.0;
            }
            if let Some(g) = galley {
                let pos = egui::pos2(x, rect.center().y - g.size().y * 0.5);
                ui.painter().galley(pos, g, fg);
            }
        }
        if enabled {
            response = response.on_hover_cursor(CursorIcon::PointingHand);
        }
        if self.tooltip.is_some() || self.a11y.is_some() || self.shortcut.is_some() {
            let tip = self.tooltip.unwrap_or(name);
            let text = match self.shortcut {
                Some(sc) => format!("{tip}  ·  {sc}"),
                None => tip,
            };
            response = response.on_hover_text(text);
        }
        response
    }
}

/// Paints the button background for `kind` in state `st`.
pub fn paint_button_surface(
    ui: &Ui,
    rect: Rect,
    kind: ButtonKind,
    st: &InteractState,
    selected: bool,
    accent: Color32,
) {
    let p = ui.painter();
    let press = if st.pressed { 0.97 } else { 1.0 };
    let r = Rect::from_center_size(rect.center(), rect.size() * press);
    match kind {
        ButtonKind::Primary => {
            let alpha = if st.enabled { 1.0 } else { 0.35 };
            theme::paint_gradient(p, r, RADIUS_CONTROL, alpha);
            if st.hover > 0.0 {
                p.rect_filled(
                    r,
                    RADIUS_CONTROL,
                    Color32::from_white_alpha((st.hover * 28.0) as u8),
                );
            }
        }
        ButtonKind::Secondary | ButtonKind::Danger => {
            let base = if selected {
                lerp_color(RAISED, accent, 0.28)
            } else {
                RAISED
            };
            let fill = lerp_color(base, TEXT, 0.05 * st.hover);
            let stroke_col = if selected {
                accent
            } else {
                lerp_color(STROKE, ACCENT_A, 0.5 * st.hover)
            };
            let fill = if st.enabled {
                fill
            } else {
                fill.gamma_multiply(0.6)
            };
            p.rect(
                r,
                RADIUS_CONTROL,
                fill,
                Stroke::new(STROKE_WIDTH, stroke_col),
                StrokeKind::Inside,
            );
        }
        ButtonKind::Ghost => {
            if selected {
                p.rect_filled(r, RADIUS_CONTROL, accent.gamma_multiply(0.22));
            }
            if st.hover > 0.0 {
                p.rect_filled(
                    r,
                    RADIUS_CONTROL,
                    Color32::from_white_alpha((st.hover * 14.0) as u8),
                );
            }
        }
    }
    if st.focused {
        theme::paint_focus_ring(p, rect, RADIUS_CONTROL);
    }
}

/// Foreground (text/icon) colour of a button.
#[must_use]
pub fn button_fg(kind: ButtonKind, st: &InteractState, selected: bool) -> Color32 {
    let c = match kind {
        ButtonKind::Primary => Color32::WHITE,
        ButtonKind::Danger => theme::DANGER,
        _ if selected => TEXT,
        _ => lerp_color(
            TEXT_DIM,
            TEXT,
            st.hover.max(if st.pressed { 1.0 } else { 0.0 }),
        ),
    };
    if st.enabled { c } else { c.gamma_multiply(0.4) }
}
