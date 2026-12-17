//! egui rendering adapter for the shared Forge scalar-control contract.
use super::describe;
use crate::vm::forge::{
    Draft,
    control::{self, Gesture, Role, ScalarControl},
};
use std::cell::Cell;

use egui::{Key, PointerButton, Response, Slider, SliderClamping, Ui};

pub struct ScalarOutcome {
    pub response: Response,
    pub error: Option<String>,
}

fn rail_double_clicked(ui: &Ui, response: &Response, rail_width: f32) -> bool {
    ui.input(|i| i.pointer.button_double_clicked(PointerButton::Primary))
        && ui.input(|i| i.pointer.latest_pos()).is_some_and(|pos| {
            response.rect.contains(pos) && pos.x <= response.rect.left() + rail_width
        })
}

/// Render one continuous canonical Forge parameter as a normalized-position
/// slider while displaying and parsing physical units through the descriptor.
/// The returned response is host-independent; Apply, undo and automation
/// gestures remain with the embedding adapter.
pub fn scalar_slider(
    ui: &mut Ui,
    draft: &mut Draft,
    key: &str,
    caption: &str,
) -> Option<ScalarOutcome> {
    let control = ScalarControl::bind(draft, key)?;
    if control.role() != Role::Slider {
        return None;
    }
    let descriptor = control.descriptor();
    let mut x = control.normalized();
    let previous_width = ui.spacing().slider_width;
    let available = ui.available_width();
    let compact = available < 340.;
    let rail_width = if compact {
        (available - 96.).clamp(64., 160.)
    } else {
        (available - 180.).clamp(160., 420.)
    };
    ui.spacing_mut().slider_width = rail_width;
    let editing_text = ui.ctx().text_edit_focused();
    let reset_key = ui.input(|i| i.num_presses(Key::Home) + i.num_presses(Key::Delete) > 0);
    // egui snaps values inside Slider before forwarding writes; keep exact text
    // entry for the single write produced by parsing it.
    let typed_position = Cell::new(None);
    let response = ui.add(
        Slider::from_get_set(0.0..=1.0, |new| {
            if let Some(new) = new {
                x = typed_position.take().unwrap_or(new);
            }
            x
        })
        .text(if compact { "" } else { caption })
        .clamping(SliderClamping::Edits)
        .step_by(0.01)
        .drag_value_speed(0.01)
        .trailing_fill(true)
        .custom_formatter(move |n, _| {
            let wire = control::wire(descriptor, n);
            control::readout(descriptor, &wire)
        })
        .custom_parser(|text| {
            typed_position.set(None);
            let parsed = control::parse(descriptor, text)
                .ok()
                .and_then(|wire| control::position(descriptor, &wire));
            typed_position.set(parsed);
            parsed
        }),
    );
    ui.spacing_mut().slider_width = previous_width;
    let response = describe(
        response,
        &control.accessibility_label(caption),
        control.accessibility_help(),
    );
    let mut error = None;
    let focused_keys = response.has_focus() && !editing_text;
    let gesture = if rail_double_clicked(ui, &response, rail_width) || (focused_keys && reset_key) {
        Some(Gesture::Reset)
    } else if response.changed() {
        Some(Gesture::SetPosition(x))
    } else {
        None
    };
    if let Some(gesture) = gesture
        && let Err(message) = control.apply(draft, gesture)
    {
        error = Some(message);
    }
    Some(ScalarOutcome { response, error })
}
