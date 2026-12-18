//! egui rendering adapter for the shared Forge scalar-control contract.
use super::describe;
use crate::vm::forge::{
    Draft,
    control::{self, Gesture, Role, ScalarControl},
    modulation::ModulationTravel,
};
use crate::widgets::knob::fixed_travel_position;
use egui::{DragValue, Event, EventFilter, Key, PointerButton, Response, Slider, Ui, pos2};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScalarChange {
    /// No scalar gesture was received in this frame.
    Idle,
    /// A scalar gesture was received, but the canonical wire value is unchanged.
    Unchanged,
    /// The canonical wire value changed.
    Changed,
}

pub struct ScalarOutcome {
    pub response: Response,
    pub error: Option<String>,
    /// Canonical draft result of the scalar gesture processed in this frame.
    pub canonical_change: ScalarChange,
}

#[derive(Clone, Copy, Default)]
struct KeyInput {
    horizontal: f64,
    vertical: f64,
    reset: bool,
    modified_horizontal: bool,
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
                if matches!(key, Key::ArrowLeft | Key::ArrowRight) {
                    keys.modified_horizontal = true;
                }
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

fn text_input(ui: &Ui) -> bool {
    ui.input(|input| {
        input
            .raw
            .events
            .iter()
            .any(|event| matches!(event, Event::Text(_)))
    })
}

fn primary_press_in(ui: &Ui, rect: egui::Rect) -> bool {
    ui.input(|input| {
        input.raw.events.iter().any(|event| {
            matches!(
                event,
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    ..
                } if rect.contains(*pos)
            )
        })
    })
}

fn rail_double_clicked(ui: &Ui, response: &Response, rail_width: f32) -> bool {
    ui.input(|i| i.pointer.button_double_clicked(PointerButton::Primary))
        && ui.input(|i| i.pointer.latest_pos()).is_some_and(|pos| {
            response.rect.contains(pos) && pos.x <= response.rect.left() + rail_width
        })
}

fn accesskit_steps(ui: &Ui, id: egui::Id) -> f64 {
    ui.input(|input| {
        use egui::accesskit::Action;
        input.num_accesskit_action_requests(id, Action::Increment) as f64
            - input.num_accesskit_action_requests(id, Action::Decrement) as f64
    })
}

fn accesskit_set_value_requested(ui: &Ui, id: egui::Id) -> bool {
    ui.input(|input| {
        input
            .accesskit_action_requests(id, egui::accesskit::Action::SetValue)
            .next()
            .is_some()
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
    scalar_slider_with_travel(ui, draft, key, caption, None)
}

/// Render [`scalar_slider`] with optional canonical normalized modulation
/// travel bounds painted as a noninteractive strip across the rail.
pub fn scalar_slider_with_travel(
    ui: &mut Ui,
    draft: &mut Draft,
    key: &str,
    caption: &str,
    travel: Option<ModulationTravel>,
) -> Option<ScalarOutcome> {
    let control = ScalarControl::bind(draft, key)?;
    if control.role() != Role::Slider {
        return None;
    }
    let descriptor = control.descriptor();
    let mut x = control.normalized();
    let previous_width = ui.spacing().slider_width;
    let available = ui.available_width();
    let compact = available < 280.;
    let rail_width = if compact {
        (available - 96.).clamp(64., 160.)
    } else {
        (available - 180.).clamp(160., 420.)
    };
    ui.spacing_mut().slider_width = rail_width;
    let keys = key_input(ui);
    let text_edited = text_input(ui);
    let inner = ui.horizontal(|ui| {
        let rail = ui.add(
            Slider::new(&mut x, 0.0..=1.0)
                .show_value(false)
                .trailing_fill(true),
        );
        let value = ui.add(
            DragValue::new(&mut x)
                .speed(0.01)
                .range(0.0..=1.0)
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
        let caption = (!compact).then(|| ui.label(caption));
        (rail, value, caption)
    });
    ui.spacing_mut().slider_width = previous_width;

    let (rail_response, value_response, caption_response) = inner.inner;
    let static_help = control.accessibility_help();
    let travel_help;
    let help = if let Some(travel) = travel {
        travel_help = format!(
            "{} Potential modulation travel spans {:.0}%–{:.0}% of normalized control travel around a {:.0}% base; it is a static depth bound, not live playback.",
            static_help,
            travel.low * 100.,
            travel.high * 100.,
            travel.base * 100.,
        );
        travel_help.as_str()
    } else {
        static_help
    };
    let rail_response = describe(rail_response, &control.accessibility_label(caption), help);
    ui.ctx()
        .accesskit_node_builder(rail_response.id, |builder| {
            builder.set_numeric_value_step(control.normalized_step());
        });
    if let Some(travel) = travel {
        let rect = rail_response.rect.shrink2(egui::vec2(3., 0.));
        let x = |position: f64| rect.left() + rect.width() * position.clamp(0., 1.) as f32;
        let y = rect.bottom() - 2.5;
        let painter = ui.painter();
        if travel.high - travel.low > f64::EPSILON {
            painter.line_segment(
                [pos2(x(travel.low), y), pos2(x(travel.high), y)],
                egui::Stroke::new(3., crate::theme::signal::LILAC.gamma_multiply(0.62)),
            );
        } else if let Some(fixed) = fixed_travel_position(travel.low, travel.base, travel.high) {
            painter.circle_stroke(
                pos2(x(fixed), y),
                3.2,
                egui::Stroke::new(1.5, crate::theme::signal::LILAC.gamma_multiply(0.82)),
            );
        }
        painter.circle_filled(pos2(x(travel.base), y), 2.2, egui::Color32::WHITE);
    }
    let value_response = describe(
        value_response,
        &format!("{caption} value · {}", control.key()),
        help,
    );
    let mut response = rail_response.clone().union(value_response.clone());
    if let Some(caption_response) = caption_response {
        response = response.union(caption_response);
    }

    if rail_response.drag_started()
        || (rail_response.hovered() && primary_press_in(ui, rail_response.rect))
    {
        ui.memory_mut(|memory| memory.request_focus(rail_response.id));
    }

    let rail_focused = rail_response.has_focus();
    let editing_value = value_response.has_focus();
    if rail_focused {
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                rail_response.id,
                EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            );
        });
    }

    // Egui's unstepped keyboard/accesskit increments depend on rail geometry,
    // while its step grid would snap continuous and typed values. Translate
    // step gestures after layout instead, keeping the canonical draft continuous.
    let key_delta = if editing_value {
        keys.vertical
    } else if rail_focused {
        keys.horizontal + keys.vertical
    } else {
        0.
    };
    let accesskit_delta =
        accesskit_steps(ui, rail_response.id) + accesskit_steps(ui, value_response.id);
    let accesskit_value_edited = accesskit_set_value_requested(ui, rail_response.id)
        || accesskit_set_value_requested(ui, value_response.id);
    let step_delta = key_delta + accesskit_delta;

    // Horizontal egui slider keys ignore keyboard modifiers internally. Do not
    // mistake their geometry-sized movement for a canonical direct edit when
    // the shared contract deliberately leaves modified arrows to the host.
    let ignore_internal_key_edit = rail_focused && keys.modified_horizontal;

    let mut error = None;
    let mut change = ScalarChange::Idle;
    let gesture = if rail_double_clicked(ui, &response, rail_width) || (rail_focused && keys.reset)
    {
        Some(Gesture::Reset)
    } else if step_delta != 0. {
        Some(Gesture::Step(step_delta))
    } else if (response.changed() && !ignore_internal_key_edit)
        || (editing_value && text_edited)
        || accesskit_value_edited
    {
        Some(Gesture::SetPosition(x))
    } else {
        None
    };
    if let Some(gesture) = gesture {
        match control.apply(draft, gesture) {
            Ok(true) => change = ScalarChange::Changed,
            Ok(false) => change = ScalarChange::Unchanged,
            Err(message) => {
                change = ScalarChange::Unchanged;
                error = Some(message);
            }
        }
    }
    Some(ScalarOutcome {
        response,
        error,
        canonical_change: change,
    })
}
