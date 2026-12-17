//! egui rendering adapter for the shared Forge scalar-control contract.
use super::describe;
use crate::vm::forge::{
    Draft,
    control::{self, Gesture, Role, ScalarControl},
};
use egui::{Event, Key, Modifiers, PointerButton, Response, Slider, SliderClamping, Ui};

pub struct ScalarOutcome {
    pub response: Response,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Default)]
struct KeyInput {
    horizontal: f64,
    vertical: f64,
    reset: bool,
}

fn key_input(ui: &Ui) -> KeyInput {
    ui.input(|input| {
        let mut keys = KeyInput::default();
        for event in &input.raw.events {
            let Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                continue;
            };
            if modifiers.alt || modifiers.ctrl || modifiers.command || modifiers.mac_cmd {
                continue;
            }
            let amount = if modifiers.shift { 0.1 } else { 1. };
            match key {
                Key::ArrowRight => keys.horizontal += amount,
                Key::ArrowLeft => keys.horizontal -= amount,
                Key::ArrowUp => keys.vertical += amount,
                Key::ArrowDown => keys.vertical -= amount,
                Key::Home | Key::Delete => keys.reset = true,
                _ => (),
            }
        }
        keys
    })
}

fn rail_double_clicked(ui: &Ui, response: &Response, rail_width: f32) -> bool {
    ui.input(|i| i.pointer.button_double_clicked(PointerButton::Primary))
        && ui.input(|i| i.pointer.latest_pos()).is_some_and(|pos| {
            response.rect.contains(pos) && pos.x <= response.rect.left() + rail_width
        })
}

fn consume_key(ui: &Ui, key: Key) {
    ui.input_mut(|input| {
        input.count_and_consume_key(Modifiers::NONE, key);
        input.count_and_consume_key(Modifiers::SHIFT, key);
    });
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
    let keys = key_input(ui);
    let response = ui.add(
        Slider::new(&mut x, 0.0..=1.0)
            .text(if compact { "" } else { caption })
            .clamping(SliderClamping::Edits)
            .drag_value_speed(0.01)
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

    // Egui's unstepped keyboard/accesskit increments depend on rail geometry,
    // while its step grid would snap continuous and typed values. Translate
    // step gestures after layout instead, keeping the canonical draft continuous.
    let editing_value = response.has_focus() && ui.ctx().text_edit_focused();
    let rail_focused = response.has_focus() && !editing_value;
    if rail_focused {
        for key in [
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::ArrowUp,
            Key::ArrowDown,
        ] {
            consume_key(ui, key);
        }
    } else if editing_value {
        consume_key(ui, Key::ArrowUp);
        consume_key(ui, Key::ArrowDown);
    }

    let key_delta = if editing_value {
        keys.vertical
    } else if rail_focused {
        keys.horizontal + keys.vertical
    } else {
        0.
    };
    let accesskit_delta = ui.input(|input| {
        use egui::accesskit::Action;
        input.num_accesskit_action_requests(response.id, Action::Increment) as f64
            - input.num_accesskit_action_requests(response.id, Action::Decrement) as f64
    });
    let step_delta = key_delta + accesskit_delta;

    let mut error = None;
    let gesture = if rail_double_clicked(ui, &response, rail_width) || (rail_focused && keys.reset)
    {
        Some(Gesture::Reset)
    } else if step_delta != 0. {
        Some(Gesture::Step(step_delta))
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
