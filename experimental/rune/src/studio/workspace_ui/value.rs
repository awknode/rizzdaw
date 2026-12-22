//! Reusable unit-entry value control (UIW02): labeled rows with a drag
//! track, exact typed entry carrying units, coarse/fine arrow stepping and
//! reset gestures. Same passive contract as the rest of the chrome: the
//! host owns value truth and receives absolute `SetValue` intents; the
//! control owns only entry interaction state. The entry buffer is permanent
//! state — never inside an Option that cancellation destroys (the framework
//! writes through `on_edit` even for focus-off transitions delivered after
//! cancellation).

use super::state::{Action, State, ValueControl};
use super::{Host, dispatch};
use crate::design::{CAPTION, LABEL, NUMBER, Tokens};
use rune::tok::space::{S1, S2};
use rune::{Cx, El, Key, Phase, Tx, col, row, text, text_input};

pub fn parse_entry(control: &ValueControl, text: &str) -> Result<f32, String> {
    let trimmed = text.trim();
    let body = match &control.unit {
        Some(unit) => trimmed
            .strip_suffix(unit.as_str())
            .unwrap_or(trimmed)
            .trim(),
        None => trimmed,
    };
    // Local decimal input (UIW66): a single comma with no period is a
    // decimal separator in much of the world — accept it exactly. A string
    // with both, or multiple commas, is ambiguous and refuses honestly
    // rather than guessing at thousands grouping.
    let normalized;
    let body = if body.matches(',').count() == 1 && !body.contains('.') {
        normalized = body.replacen(',', ".", 1);
        normalized.as_str()
    } else {
        body
    };
    let value: f32 = body
        .parse()
        .map_err(|_| format!("Not a number for {}", control.label))?;
    if !value.is_finite() {
        return Err(format!("Not a finite value for {}", control.label));
    }
    if value < control.min || value > control.max {
        return Err(format!(
            "{}..={} — {} is outside the range",
            control.min, control.max, value
        ));
    }
    Ok(value)
}

fn readout(control: &ValueControl, value: f32) -> String {
    let two = format!("{:.2}", value);
    let body = if two.parse::<f32>() == Ok(value) {
        two
    } else {
        format!("{}", value)
    };
    match &control.unit {
        Some(unit) => format!("{} {}", body, unit),
        None => body,
    }
}

fn track(t: Tokens, fraction: f32) -> El {
    row()
        .h(6.0)
        .radius(3.0)
        .fill(t.stroke)
        .child(col().w_frac(fraction).radius(3.0).fill(t.accent))
}

fn control_row<S: Host + 'static>(state: &State, t: Tokens, index: usize) -> El {
    let control = &state.values[index];
    let key = format!("wui-value-{}", control.key);
    let entering = state.entry.as_deref() == Some(control.key.as_str());
    let fraction = ((control.value - control.min) / (control.max - control.min)).clamp(0.0, 1.0);

    if entering {
        // Entry mode: the field replaces the row content. Escape cancels,
        // Enter commits; everything else belongs to the text editor.
        let mut entry_col = col()
            .key(key)
            .gap(S1)
            .padding(S2)
            .radius(6.0)
            .border(1.0, t.accent)
            .fill(t.raised);
        let field = text_input(&state.entry_edit, LABEL)
            .key(format!("wui-entry-{}", control.key))
            .label(format!("{} exact value", control.label))
            .single_line()
            .autofocus()
            .h(28.0)
            .grow(1.0)
            .on_edit(|s: &mut S| &mut s.workspace_ui_mut().entry_edit)
            .on_submit(move |s: &mut S, _tx| {
                dispatch(s, Action::CommitEntry);
            })
            .on_input_key(move |s: &mut S, event, _tx| match event.key {
                Key::Escape => {
                    dispatch(s, Action::CancelEntry);
                    true
                }
                _ => false,
            });
        entry_col = entry_col.child(field);
        if let Some(error) = &state.entry_error {
            entry_col = entry_col.child(
                text(error.clone())
                    .font(CAPTION)
                    .color(t.danger)
                    .key(format!("wui-entry-error-{}", control.key))
                    .role("alert"),
            );
        }
        return entry_col;
    }

    let face = col()
        .key(key)
        .role("slider")
        .label(control.label.clone())
        .a11y_value(readout(control, control.value))
        .range_value(control.value as f64, control.min as f64, control.max as f64)
        .range_step(control.step as f64)
        .help(format!(
            "{} Arrows step {}, Shift+arrows fine step, drag positions. Enter types an exact value; Delete resets to {}.",
            control.label,
            readout(control, control.step),
            readout(control, control.default),
        ))
        .gap(S1)
        .padding(S2)
        .radius(6.0)
        .border(1.0, t.stroke)
        .fill(t.panel)
        .child(
            row()
                .center_y()
                .gap(S2)
                .child(text(control.label.clone()).font(LABEL).color(t.text).w(110.0))
                .child(track(t, fraction).grow(1.0))
                .child(
                    text(readout(control, control.value))
                        .font(NUMBER)
                        .color(t.accent)
                        .w(76.0),
                ),
        );
    let control_key = control.key.clone();
    let control_key2 = control.key.clone();
    let control_key3 = control.key.clone();
    let (min, max, value) = (control.min, control.max, control.value);
    t.interactive(face)
        .instant_changes()
        .on_drag(move |s: &mut S, d, tx| {
            tx.instant();
            if d.phase == Phase::Down {
                d.data = value;
            }
            if d.clicks == 2 {
                dispatch(
                    s,
                    Action::ResetValue {
                        control: control_key.clone(),
                    },
                );
                return;
            }
            if d.cancelled() {
                dispatch(
                    s,
                    Action::SetValueAbsolute {
                        control: control_key.clone(),
                        value: d.data,
                    },
                );
                return;
            }
            // Horizontal drag: full travel across 240 logical points.
            let span = max - min;
            let next = (d.data + (d.dx / 240.0) * span).clamp(min, max);
            dispatch(
                s,
                Action::SetValueAbsolute {
                    control: control_key.clone(),
                    value: next,
                },
            );
        })
        .on_key_preview(move |s: &mut S, ev, tx| {
            if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
                return false;
            }
            let fine = ev.mods.shift;
            match ev.key {
                Key::Right | Key::Up => {
                    dispatch(
                        s,
                        Action::StepValue {
                            control: control_key2.clone(),
                            delta: 1.0,
                            fine,
                        },
                    );
                    true
                }
                Key::Left | Key::Down => {
                    dispatch(
                        s,
                        Action::StepValue {
                            control: control_key2.clone(),
                            delta: -1.0,
                            fine,
                        },
                    );
                    true
                }
                Key::Enter => {
                    dispatch(
                        s,
                        Action::BeginEntry {
                            control: control_key2.clone(),
                            seed: String::new(),
                        },
                    );
                    tx.focus(format!("wui-entry-{}", control_key2), true);
                    tx.instant();
                    true
                }
                Key::Text(ref typed)
                    if typed.chars().count() == 1 && !typed.contains(char::is_control) =>
                {
                    dispatch(
                        s,
                        Action::BeginEntry {
                            control: control_key2.clone(),
                            seed: typed.clone(),
                        },
                    );
                    tx.focus(format!("wui-entry-{}", control_key2), true);
                    tx.instant();
                    true
                }
                Key::Delete => {
                    dispatch(
                        s,
                        Action::ResetValue {
                            control: control_key2.clone(),
                        },
                    );
                    true
                }
                _ => false,
            }
        })
        .on_press(move |s: &mut S, tx: &mut Tx| {
            // Double-click reset, counted by the input system's real press
            // runs — never a timer of our own.
            if tx.press_clicks() >= 2 {
                dispatch(
                    s,
                    Action::ResetValue {
                        control: control_key3.clone(),
                    },
                );
            }
        })
}

/// All value rows in model order.
pub fn view<S: Host + 'static>(s: &S, _cx: &mut Cx<S>, t: Tokens) -> El {
    let state = s.workspace_ui();
    let mut root = col().key("wui-values").gap(S2).padding(S2);
    for index in 0..state.values.len() {
        root = root.child(control_row::<S>(state, t, index));
    }
    root
}
