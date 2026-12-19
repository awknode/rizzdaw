//! Shared lanes and helpers for the cohesive section renderings (ADSR,
//! filter response, oscillator, LFO). The sections' copy, ordering and
//! geometry come from the pinned shared views; these helpers only keep the
//! host chrome — stepping, roving focus, ring binding — identical across
//! every lane type.
use super::super::Studio;
use super::controls::Cursor;
use super::dock::{Dock, Gesture};
use super::edit;
use rizz_vm::forge::Target;
use rizz_vm::forge::control::ScalarControl;
use rizzdaw_rune::design::{LABEL, NUMBER, Tokens};
use rune::{El, row, text};

/// One canonical step of a discrete or boolean control through the shared
/// scalar conversion, so stepping feel matches every other host exactly.
pub(super) fn step_control(s: &mut Studio, target: Target, key: &'static str, delta: f64) {
    edit(s, target, move |draft| {
        let control = ScalarControl::bind(draft, key).ok_or("Missing Forge lane control")?;
        let gesture = control.step_gesture(delta, false);
        control.apply(draft, gesture)?;
        Ok(())
    });
}

/// A discrete choice lane: ‹ value › stepping with the patch/DSP choice
/// names verbatim, because hosts must not invent aliases or parameter IDs.
/// Participates in the roving-anchor keyboard model exactly like the rotary
/// lanes: Page Up/Down selects a control, arrows step, clicks anchor it.
pub(super) struct LaneText {
    pub label: String,
    pub value: String,
    pub help: String,
    pub value_text: String,
}

pub(super) fn choice_lane(
    target: Target,
    key: &'static str,
    text_out: LaneText,
    cursor: Option<Cursor>,
    t: Tokens,
    dock: &Dock,
) -> El {
    let elem_key = format!("forge-deep-{key}");
    let face = row()
        .center_y()
        .gap(4.)
        .key(elem_key.clone())
        .role("slider")
        .label(text_out.label)
        .a11y_value(text_out.value)
        .help(format!(
            "{} Page Up/Down selects a control. Arrows step the choice.",
            text_out.help
        ))
        .child(text("‹").font(LABEL).color(t.accent))
        .child(
            text(text_out.value_text)
                .font(NUMBER)
                .color(t.text)
                .max_lines(1)
                .key(format!("{elem_key}-value")),
        )
        .child(text("›").font(LABEL).color(t.accent));
    finish_lane(face, elem_key, target, key, cursor, t, dock)
}

/// A boolean toggle lane: the same stepping chrome as a choice lane, with
/// the canonical on/off readout as its value.
pub(super) fn toggle_lane(
    target: Target,
    key: &'static str,
    text_out: LaneText,
    cursor: Option<Cursor>,
    t: Tokens,
    dock: &Dock,
) -> El {
    // Boolean descriptors step off→on→off through the same canonical gesture
    // as choices; only the chrome differs, and even that stays consistent.
    choice_lane(target, key, text_out, cursor, t, dock)
}

fn finish_lane(
    face: El,
    elem_key: String,
    target: Target,
    key: &'static str,
    cursor: Option<Cursor>,
    t: Tokens,
    dock: &Dock,
) -> El {
    let Some(cursor) = cursor else {
        return face.disabled(true);
    };
    let face = face
        .focus_ring(2., 1., t.text)
        .on_step(move |s: &mut Studio, delta, _| step_control(s, target, key, delta as f64))
        .on_key_preview(move |s: &mut Studio, ev, tx| {
            if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
                return false;
            }
            match ev.key {
                rune::Key::PageUp => cursor.move_by(s, tx, -1),
                rune::Key::PageDown => cursor.move_by(s, tx, 1),
                rune::Key::Left | rune::Key::Down => step_control(s, target, key, -1.),
                rune::Key::Right | rune::Key::Up => step_control(s, target, key, 1.),
                _ => return false,
            }
            true
        })
        .focusable(cursor.selected);
    dock.on_select(&elem_key, move |s| {
        let state = &mut s.forge.controls;
        if state.group == cursor.section {
            state.anchor = cursor.index;
        }
    });
    dock.bind(face, elem_key, move |s, gesture, tx| match gesture {
        Gesture::Step(delta) => step_control(s, target, key, f64::from(delta)),
        Gesture::Page(delta) => cursor.move_by(s, tx, delta),
        _ => (),
    })
}
