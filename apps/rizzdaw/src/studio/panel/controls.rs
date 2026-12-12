use egui::{Button, Color32, Frame, Response, RichText, Ui, vec2};
use rizz_ui::theme::{self, Icon};

pub(super) const AQUA: Color32 = Color32::from_rgb(101, 222, 227);
pub(super) const LILAC: Color32 = Color32::from_rgb(195, 175, 255);
pub(super) const LOCKED: &str = "Finish the current recording or Studio task first";

pub(super) fn style(ui: &mut Ui, compact: bool) {
    let pad = if compact { 5. } else { 8. };
    ui.spacing_mut().item_spacing = vec2(4., 3.);
    ui.spacing_mut().button_padding = vec2(pad, 2.);
    ui.spacing_mut().interact_size.y = 26.;
    let widgets = &mut ui.visuals_mut().widgets;
    widgets.inactive.weak_bg_fill = theme::RAISED;
    widgets.inactive.bg_stroke = (1., theme::STROKE).into();
    widgets.hovered.bg_stroke = (1., theme::TEXT_DIM).into();
}

pub(super) fn choice(label: &str, icon: Option<Icon>, active: bool) -> Button<'_> {
    let color = if active { AQUA } else { theme::TEXT };
    let button = Button::opt_image_and_text(
        icon.map(|i| i.image(15., color)),
        Some(RichText::new(label).color(color).into()),
    )
    .gap(5.)
    .selected(active);
    if active {
        button
            .fill(theme::lerp_color(theme::PANEL, AQUA, 0.16))
            .stroke((1., AQUA))
    } else {
        button
    }
}

pub(super) fn action(label: &str, icon: Option<Icon>, primary: Option<Color32>) -> Button<'_> {
    let color = if primary.is_some() {
        theme::BG
    } else {
        theme::TEXT
    };
    let text = RichText::new(label).color(color);
    let text = if primary.is_some() {
        text.strong()
    } else {
        text
    };
    let button =
        Button::opt_image_and_text(icon.map(|i| i.image(14., color)), Some(text.into())).gap(4.);
    if let Some(fill) = primary {
        button.fill(fill)
    } else {
        button
    }
}

pub(super) fn badge(ui: &mut Ui, label: &str, color: Color32) -> Response {
    Frame::new()
        .fill(theme::lerp_color(theme::PANEL, color, 0.1))
        .corner_radius(5)
        .inner_margin(egui::Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(label).strong().color(color))
        })
        .inner
}
