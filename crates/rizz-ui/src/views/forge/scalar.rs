//! egui rendering adapter for the shared Forge scalar-control contract.
use super::describe;
use crate::vm::forge::{
    Draft,
    control::{self, Gesture, Role, ScalarControl},
};
use egui::{Response, Slider, SliderClamping, Ui};

pub struct ScalarOutcome {
    pub response: Response,
    pub error: Option<String>,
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
    ui.spacing_mut().slider_width = if compact {
        (available - 96.).clamp(64., 160.)
    } else {
        (available - 180.).clamp(160., 420.)
    };
    let response = ui.add(
        Slider::new(&mut x, 0.0..=1.0)
            .text(if compact { "" } else { caption })
            .clamping(SliderClamping::Edits)
            .step_by(0.01)
            .trailing_fill(true)
            .custom_formatter(move |n, _| {
                let wire = control::wire(descriptor, n);
                control::readout(descriptor, &wire)
            })
            .custom_parser(move |text| {
                control::parse(descriptor, text)
                    .ok()
                    .and_then(|wire| control::position(descriptor, &wire))
            }),
    );
    ui.spacing_mut().slider_width = previous_width;
    let response = describe(
        response,
        &control.accessibility_label(caption),
        control.accessibility_help(),
    );
    let mut error = None;
    let gesture = if response.double_clicked() {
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
