//! Design system: tokens, fonts, egui style, motion and elevation helpers
//! (SPEC §6.1, §6.2).
//!
//! Call [`install`] once per [`egui::Context`]. It registers the bundled fonts
//! (Inter and JetBrains Mono), the egui style derived from the tokens, the
//! image loaders used for the Lucide icons, and the shared rizz gradient
//! texture.

pub mod icons;
pub mod signal;
pub mod tokens;

pub use icons::Icon;

use std::sync::Arc;

use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id, Margin,
    Painter, Rect, Shadow, Stroke, StrokeKind, TextStyle, TextureHandle, TextureOptions, Vec2,
    epaint::RectShape,
};
use serde::{Deserialize, Serialize};

pub use tokens::*;

/// Font family name of Inter Medium.
pub const FAMILY_MEDIUM: &str = "inter-medium";
/// Font family name of Inter SemiBold.
pub const FAMILY_SEMIBOLD: &str = "inter-semibold";

/// Text style of large numeric displays (the transport clock).
pub const STYLE_DISPLAY: &str = "display";
/// Text style of numeric readouts (tabular JetBrains Mono).
pub const STYLE_READOUT: &str = "readout";

static INTER_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.ttf");
static INTER_MEDIUM: &[u8] = include_bytes!("../../assets/fonts/Inter-Medium.ttf");
static INTER_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");
static MONO_REGULAR: &[u8] = include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf");
static MONO_MEDIUM: &[u8] = include_bytes!("../../assets/fonts/JetBrainsMono-Medium.ttf");

/// User-facing appearance settings (persisted with the layout).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UiSettings {
    /// Disable non-essential animation (§6.1 principle 4).
    pub reduce_motion: bool,
}

/// Theme resources stored in the egui context (see [`Theme::get`]).
#[derive(Clone)]
pub struct Theme {
    /// Horizontal 256×1 texture of the rizz gradient.
    pub gradient: TextureHandle,
    /// Current appearance settings.
    pub settings: UiSettings,
}

impl Theme {
    fn id() -> Id {
        Id::unique("rizz-theme")
    }

    /// Returns the installed theme. Installs it first if needed.
    #[must_use]
    pub fn get(ctx: &Context) -> Self {
        if let Some(t) = ctx.data(|d| d.get_temp::<Self>(Self::id())) {
            return t;
        }
        install(ctx);
        ctx.data(|d| d.get_temp::<Self>(Self::id()))
            .expect("theme installed")
    }

    /// Updates the appearance settings.
    pub fn set_settings(ctx: &Context, settings: UiSettings) {
        let mut t = Self::get(ctx);
        t.settings = settings;
        ctx.data_mut(|d| d.insert_temp(Self::id(), t));
        ctx.global_style_mut(|s| {
            s.animation_time = if settings.reduce_motion {
                0.0
            } else {
                ANIM_FAST
            };
        });
    }

    /// Whether Reduce Motion is on.
    #[must_use]
    pub fn reduce_motion(ctx: &Context) -> bool {
        ctx.data(|d| d.get_temp::<Self>(Self::id()))
            .is_some_and(|t| t.settings.reduce_motion)
    }
}

/// Builds the font definitions with the bundled fonts (§6.2 typography).
#[must_use]
pub fn font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    add("Inter-Regular", INTER_REGULAR);
    add("Inter-Medium", INTER_MEDIUM);
    add("Inter-SemiBold", INTER_SEMIBOLD);
    add("JetBrainsMono-Regular", MONO_REGULAR);
    add("JetBrainsMono-Medium", MONO_MEDIUM);

    // egui's own default fonts are not linked (their Ubuntu-font-1.0 licence is
    // outside the D-7 allowlist). The bundled fonts cover every glyph the UI
    // uses; kittest's missing-glyph panic policy verifies this in the tests.
    let fallback_prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let fallback_mono = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    let with = |first: &str, fb: &[String]| {
        let mut v = vec![first.to_owned()];
        v.extend(fb.iter().cloned());
        v
    };
    fonts.families.insert(
        FontFamily::Proportional,
        with("Inter-Regular", &fallback_prop),
    );
    fonts.families.insert(
        FontFamily::Monospace,
        with("JetBrainsMono-Regular", &fallback_mono),
    );
    fonts.families.insert(
        FontFamily::Name(FAMILY_MEDIUM.into()),
        with("Inter-Medium", &fallback_prop),
    );
    fonts.families.insert(
        FontFamily::Name(FAMILY_SEMIBOLD.into()),
        with("Inter-SemiBold", &fallback_prop),
    );
    fonts.families.insert(
        FontFamily::Name("mono-medium".into()),
        with("JetBrainsMono-Medium", &fallback_mono),
    );
    fonts
}

/// Font of Inter Medium at `size`.
#[must_use]
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_MEDIUM.into()))
}

/// Font of Inter SemiBold at `size`.
#[must_use]
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_SEMIBOLD.into()))
}

/// Font of JetBrains Mono Medium at `size` (numeric readouts).
#[must_use]
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("mono-medium".into()))
}

/// Font of Inter Regular at `size`.
#[must_use]
pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Builds the egui [`egui::Style`] from the tokens.
#[must_use]
pub fn style(settings: UiSettings) -> egui::Style {
    let mut style = egui::Style {
        text_styles: [
            (TextStyle::Small, FontId::proportional(FONT_SMALL)),
            (TextStyle::Body, FontId::proportional(FONT_BODY)),
            (TextStyle::Button, medium(FONT_BODY)),
            (TextStyle::Heading, semibold(FONT_HEADING)),
            (TextStyle::Monospace, FontId::monospace(FONT_MONO)),
            (TextStyle::Name(STYLE_DISPLAY.into()), mono(FONT_DISPLAY)),
            (TextStyle::Name(STYLE_READOUT.into()), mono(FONT_MONO)),
        ]
        .into(),
        animation_time: if settings.reduce_motion {
            0.0
        } else {
            ANIM_FAST
        },
        explanation_tooltips: false,
        ..Default::default()
    };

    let s = &mut style.spacing;
    s.item_spacing = Vec2::new(GRID * 2.0, GRID * 2.0);
    s.button_padding = Vec2::new(GRID * 3.0, GRID);
    s.window_margin = Margin::same(12);
    s.menu_margin = Margin::same(6);
    s.interact_size = Vec2::new(GRID * 10.0, GRID * 7.0);
    s.icon_spacing = GRID * 2.0;
    s.scroll.bar_width = 6.0;
    s.scroll.floating = true;

    let v = &mut style.visuals;
    *v = egui::Visuals::dark();
    v.dark_mode = true;
    v.override_text_color = None;
    v.panel_fill = PANEL;
    v.window_fill = RAISED;
    v.window_stroke = Stroke::new(STROKE_WIDTH, STROKE);
    v.window_corner_radius = CornerRadius::same(RADIUS_PANEL + 2);
    v.menu_corner_radius = CornerRadius::same(RADIUS_PANEL);
    v.window_shadow = Shadow {
        offset: [0, 12],
        blur: 32,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    v.popup_shadow = Shadow {
        offset: [0, 8],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };
    v.extreme_bg_color = BG;
    v.faint_bg_color = RAISED;
    v.text_edit_bg_color = Some(BG);
    v.hyperlink_color = ACCENT_A;
    v.warn_fg_color = WARNING;
    v.error_fg_color = DANGER;
    v.selection.bg_fill = ACCENT_A.gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(STROKE_WIDTH, TEXT);
    v.slider_trailing_fill = true;

    let r = CornerRadius::same(RADIUS_CONTROL);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = PANEL;
    w.noninteractive.weak_bg_fill = PANEL;
    w.noninteractive.bg_stroke = Stroke::new(STROKE_WIDTH, STROKE);
    w.noninteractive.fg_stroke = Stroke::new(STROKE_WIDTH, TEXT_DIM);
    w.noninteractive.corner_radius = r;
    w.inactive.bg_fill = RAISED;
    w.inactive.weak_bg_fill = RAISED;
    w.inactive.bg_stroke = Stroke::new(STROKE_WIDTH, STROKE);
    w.inactive.fg_stroke = Stroke::new(STROKE_WIDTH, TEXT);
    w.inactive.corner_radius = r;
    w.hovered.bg_fill = lerp_color(RAISED, TEXT, 0.06);
    w.hovered.weak_bg_fill = lerp_color(RAISED, TEXT, 0.06);
    w.hovered.bg_stroke = Stroke::new(STROKE_WIDTH, lerp_color(STROKE, ACCENT_A, 0.45));
    w.hovered.fg_stroke = Stroke::new(STROKE_WIDTH, TEXT);
    w.hovered.corner_radius = r;
    w.hovered.expansion = 0.0;
    w.active.bg_fill = lerp_color(RAISED, ACCENT_A, 0.25);
    w.active.weak_bg_fill = lerp_color(RAISED, ACCENT_A, 0.25);
    w.active.bg_stroke = Stroke::new(STROKE_WIDTH, ACCENT_A);
    w.active.fg_stroke = Stroke::new(STROKE_WIDTH, TEXT);
    w.active.corner_radius = r;
    w.active.expansion = 0.0;
    w.open = w.active;
    style
}

/// Installs fonts, style, image loaders and the gradient texture.
pub fn install(ctx: &Context) {
    install_with(ctx, UiSettings::default());
}

/// Like [`install`] with explicit settings.
pub fn install_with(ctx: &Context, settings: UiSettings) {
    ctx.set_fonts(font_definitions());
    // Ctrl+Plus/Minus are timeline zoom (R-UI-08), not GUI scale.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_style_of(egui::Theme::Dark, style(settings));
    egui_extras::install_image_loaders(ctx);
    let pixels: Vec<Color32> = (0..256).map(|i| rizz_gradient(i as f32 / 255.0)).collect();
    let gradient = ctx.load_texture(
        "rizz-gradient",
        egui::ColorImage::new([256, 1], pixels),
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(Theme::id(), Theme { gradient, settings }));
}

/// Animates `value` towards `target` over `seconds`, honouring Reduce Motion.
///
/// egui requests repaints only while the animation is running, which keeps the
/// reactive repaint policy (R-PERF-03).
#[must_use]
pub fn animate(ctx: &Context, id: Id, target: f32, seconds: f32) -> f32 {
    let t = if Theme::reduce_motion(ctx) {
        0.0
    } else {
        seconds
    };
    ctx.animate_value_with_time(id, target, t)
}

/// Animates a boolean to `0..=1` with an ease-out curve (honours Reduce Motion).
#[must_use]
pub fn animate_bool(ctx: &Context, id: Id, on: bool) -> f32 {
    let t = if Theme::reduce_motion(ctx) {
        0.0
    } else {
        ANIM_FAST
    };
    ctx.animate_bool_with_time_and_easing(id, on, t, egui::emath::easing::cubic_out)
}

/// Paints a rounded rectangle filled with the rizz gradient (left → right).
pub fn paint_gradient(painter: &Painter, rect: Rect, radius: impl Into<CornerRadius>, alpha: f32) {
    let theme = Theme::get(painter.ctx());
    let tint = Color32::WHITE.gamma_multiply(alpha.clamp(0.0, 1.0));
    painter.add(RectShape::filled(rect, radius, tint).with_texture(
        theme.gradient.id(),
        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
    ));
}

/// Elevation level for [`paint_shadow`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Elevation {
    /// Cards and raised controls.
    Card,
    /// Floating popups, toasts, the command palette.
    Overlay,
}

/// Paints the two-layer soft shadow (§6.2) under `rect`.
pub fn paint_shadow(painter: &Painter, rect: Rect, radius: u8, level: Elevation) {
    let (near, far) = match level {
        Elevation::Card => (
            Shadow {
                offset: [0, 1],
                blur: 3,
                spread: 0,
                color: Color32::from_black_alpha(90),
            },
            Shadow {
                offset: [0, 6],
                blur: 16,
                spread: 0,
                color: Color32::from_black_alpha(60),
            },
        ),
        Elevation::Overlay => (
            Shadow {
                offset: [0, 2],
                blur: 6,
                spread: 0,
                color: Color32::from_black_alpha(110),
            },
            Shadow {
                offset: [0, 18],
                blur: 40,
                spread: 0,
                color: Color32::from_black_alpha(120),
            },
        ),
    };
    painter.add(far.as_shape(rect, radius));
    painter.add(near.as_shape(rect, radius));
}

/// Paints a panel/card surface: shadow, fill, and a 1 px hairline stroke.
pub fn paint_surface(painter: &Painter, rect: Rect, fill: Color32, level: Option<Elevation>) {
    if let Some(level) = level {
        paint_shadow(painter, rect, RADIUS_PANEL, level);
    }
    painter.rect(
        rect,
        RADIUS_PANEL,
        fill,
        Stroke::new(STROKE_WIDTH, STROKE),
        StrokeKind::Inside,
    );
}

/// Paints the keyboard focus ring (gradient-tinted, 2 px outside the widget).
pub fn paint_focus_ring(painter: &Painter, rect: Rect, radius: u8) {
    painter.rect_stroke(
        rect.expand(2.0),
        radius + 2,
        Stroke::new(1.5, lerp_color(ACCENT_A, ACCENT_B, 0.35)),
        StrokeKind::Outside,
    );
}

/// Snaps a coordinate to the centre of a physical pixel, for crisp 1 px lines.
#[must_use]
pub fn snap(painter: &Painter, v: f32) -> f32 {
    painter.round_to_pixel_center(v)
}

/// Paints a polyline coloured along the rizz gradient, with a soft glow.
pub fn paint_gradient_polyline(p: &Painter, pts: &[egui::Pos2], width: f32, alpha: f32) {
    if pts.len() < 2 {
        return;
    }
    let mut glow = egui::Mesh::default();
    let mut core = egui::Mesh::default();
    let n = pts.len();
    for (mesh, w, a) in [(&mut glow, width * 4.0, 0.18), (&mut core, width, 1.0)] {
        for i in 0..n {
            let prev = pts[i.saturating_sub(1)];
            let next = pts[(i + 1).min(n - 1)];
            let dir = (next - prev).normalized();
            let normal = Vec2::new(-dir.y, dir.x) * (w * 0.5);
            let c = rizz_gradient(i as f32 / (n - 1) as f32).gamma_multiply(a * alpha);
            let base = mesh.vertices.len() as u32;
            mesh.colored_vertex(pts[i] + normal, c);
            mesh.colored_vertex(pts[i] - normal, c);
            if i > 0 {
                mesh.add_triangle(base - 2, base - 1, base);
                mesh.add_triangle(base - 1, base + 1, base);
            }
        }
    }
    p.add(egui::Shape::mesh(glow));
    p.add(egui::Shape::mesh(core));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_bundle_inter_and_jetbrains_mono() {
        let f = font_definitions();
        assert_eq!(f.families[&FontFamily::Proportional][0], "Inter-Regular");
        assert_eq!(
            f.families[&FontFamily::Monospace][0],
            "JetBrainsMono-Regular"
        );
        assert!(f.font_data.contains_key("Inter-SemiBold"));
    }

    #[test]
    fn style_uses_tokens() {
        let s = style(UiSettings::default());
        assert_eq!(s.visuals.panel_fill, PANEL);
        assert_eq!(
            s.visuals.widgets.inactive.corner_radius,
            CornerRadius::same(RADIUS_CONTROL)
        );
        let reduced = style(UiSettings {
            reduce_motion: true,
        });
        assert!(reduced.animation_time.abs() < f32::EPSILON);
    }
}
