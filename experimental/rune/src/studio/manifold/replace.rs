//! Replacement preview dialog. The musician is considering swapping one
//! instance's instrument: the dialog states exactly what the host has
//! confirmed will survive (clip identity, MIDI content) — or that it has
//! not confirmed anything — and nothing mutates until confirmed. Cancelling
//! discards the draft byte-cleanly.

use rune::tok::space::{S1, S2, S3, S6};
use rune::{Cx, El, col, row, spacer, text};
use rizzdaw_rune::design::{CAPTION, LABEL, SECTION, Tokens};

use super::state::{Action, State};
use super::{Host, dispatch};

pub fn view<S: Host + 'static>(s: &S, cx: &mut Cx<S>, t: Tokens) -> El {
    let _ = cx;
    let state: &State = s.manifold();
    let Some(replacement) = state.replacement.as_ref() else {
        return col().key("manifold-replace-closed");
    };

    let preservation = match replacement.preservation {
        Some(p) => {
            let clip = match p.clip_identity {
                Some(true) => "Clip identity preserved".to_owned(),
                Some(false) => "Clip identity will NOT survive".to_owned(),
                None => "Clip identity: host has not said".to_owned(),
            };
            let midi = match p.midi_notes {
                Some(n) => format!("MIDI content preserved — {n} notes"),
                None => "MIDI content: host has not said".to_owned(),
            };
            format!("{clip} · {midi}")
        }
        None => "Host has not confirmed what survives — nothing is guaranteed".to_owned(),
    };

    col()
        .key("manifold-replace")
        .role("dialog")
        .label(format!("Replace instrument with {}", replacement.candidate_name))
        .gap(S3)
        .padding(S6)
        .w(460.0)
        .fill(t.panel)
        .border(1.0, t.stroke)
        .radius(8.0)
        .child(
            row()
                .center_y()
                .child(
                    text(format!("Replace with {}", replacement.candidate_name))
                        .font(SECTION)
                        .color(t.text),
                )
                .child(spacer())
                .child(
                    button::<S>(t, "Cancel")
                        .on_press(|s: &mut S| dispatch(s, Action::CancelReplace)),
                ),
        )
        .child(
            text(preservation)
                .font(LABEL)
                .color(t.accent)
                .key("manifold-replace-preservation")
                .role("note"),
        )
        .child(
            text("The current instrument's saved state stays in the project; nothing changes until confirmed.")
                .font(CAPTION)
                .color(t.secondary),
        )
        .child(
            text("DEVELOPMENT FIXTURE — no audio or project mutation is wired in this harness.")
                .font(CAPTION)
                .color(t.warning),
        )
        .child(
            row().center_y().gap(S3).child(spacer()).child(
                button::<S>(t, "Confirm replacement")
                    .help("Emit the typed replacement intent")
                    .on_press(|s: &mut S| dispatch(s, Action::ConfirmReplace)),
            ),
        )
}

fn button<S: Host + 'static>(t: Tokens, label: &'static str) -> El {
    let face = row()
        .key(format!("manifold-replace-{label}"))
        .role("button")
        .label(label)
        .center()
        .h(28.0)
        .px(S3)
        .radius(5.0)
        .border(1.0, t.stroke)
        .fill(t.raised)
        .child(text(label).font(LABEL).color(t.text));
    t.interactive(face).press_on_return()
}
