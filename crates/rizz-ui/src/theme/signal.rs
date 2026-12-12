//! Compact hierarchy shared by the native workspace and transient tools.
//! Keep prose proportional; only numbers and short key names use tabular type.
use super::{
    BG, FONT_BODY, FONT_HEADING, FONT_MONO, FONT_SMALL, GRID, PANEL, RADIUS_CONTROL, RADIUS_PANEL,
    STROKE, TEXT, TEXT_DIM, TRACK_COLORS, lerp_color,
};
use egui::{Button, Color32, Frame, Label, Margin, Response, RichText, TextStyle, Ui, vec2};

/// Navigation, source or preview.
pub const AQUA: Color32 = TRACK_COLORS[8];
/// Output, Apply or a committed change.
pub const LILAC: Color32 = Color32::from_rgb(197, 177, 255);

/// Primary context or dialog title, in the theme's semibold face.
pub fn title(text: impl Into<String>) -> RichText {
    RichText::new(text).heading().size(FONT_HEADING).color(TEXT)
}

/// A short field label. Preserve casing, including file and device names.
pub fn field(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .text_style(TextStyle::Button)
        .size(FONT_BODY)
        .color(TEXT)
}

/// Supporting explanation. Explicit color keeps this distinct from disabled text.
pub fn hint(text: impl Into<String>) -> RichText {
    RichText::new(text).size(FONT_MONO).color(TEXT_DIM)
}

/// Tabular value for levels, counts and timing.
pub fn value(text: impl Into<String>) -> RichText {
    RichText::new(text).monospace().size(FONT_MONO).color(TEXT)
}

/// Small, tracked section label. Use short, human-readable names, not filenames.
pub fn kicker(text: impl Into<String>, color: Color32) -> RichText {
    RichText::new(text)
        .heading()
        .size(FONT_SMALL)
        .extra_letter_spacing(0.65)
        .color(color)
}

/// Compact section marker. Use inside a horizontal row with the associated controls.
pub fn section(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let (rail, _) = ui.allocate_exact_size(vec2(3., 14.), egui::Sense::hover());
    ui.painter().rect_filled(rail, 2., color);
    ui.label(kicker(text, color))
}

/// Low-contrast surface for a related group (not for each individual setting).
pub fn inset() -> Frame {
    Frame::new()
        .fill(PANEL)
        .stroke((1., STROKE))
        .corner_radius(RADIUS_PANEL)
        .inner_margin(Margin::same((GRID * 2.) as i8))
}

/// Read-only state tag; its text always conveys the state independently of tint.
pub fn tag(ui: &mut Ui, text: &str, color: Color32) -> Response {
    Frame::new()
        .fill(lerp_color(BG, color, 0.10))
        .corner_radius(RADIUS_CONTROL)
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.add(Label::new(kicker(text, color)).selectable(false))
        })
        .inner
}

/// One-line summary with the complete accessible label and hover text.
pub fn summary(ui: &mut Ui, text: &str) -> Response {
    ui.add(Label::new(hint(text)).truncate())
        .on_hover_text(text)
}

/// Emphasize the primary action, using dark text on a light accent.
pub fn primary(text: &str, color: Color32) -> Button<'static> {
    Button::new(field(text).color(BG))
        .fill(color)
        .corner_radius(RADIUS_CONTROL)
        .min_size(vec2(0., 26.))
}

#[test]
fn role_text_stays_legible_on_editor_and_dialog_surfaces() {
    use super::{DANGER, RAISED, SUCCESS, WARNING, contrast_ratio};
    for ink in [AQUA, LILAC, DANGER, SUCCESS, WARNING, TEXT, TEXT_DIM] {
        for surface in [BG, PANEL, RAISED, lerp_color(BG, ink, 0.10)] {
            assert!(
                contrast_ratio(ink, surface) >= 4.5,
                "{ink:?} on {surface:?}"
            );
        }
    }
}
