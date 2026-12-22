//! Add-instrument flow: a two-column discovery catalog (categories, then
//! instruments) with keyboard selection. Forge is the shipped instrument;
//! Manifold entries are visibly marked development fixtures. Confirming
//! emits one typed [`Intent::AddInstrument`] — the host owns actually
//! creating anything.

use rune::tok::space::{S1, S2, S3, S6};
use rune::{Cx, El, col, row, spacer, text};
use rizzdaw_rune::design::{CAPTION, LABEL, SECTION, Tokens};

use super::state::{Action, CATEGORIES, State};
use super::{Host, dispatch};

/// Add-flow view. Renders nothing when closed so callers can compose it
/// unconditionally.
pub fn view<S: Host + 'static>(s: &S, cx: &mut Cx<S>, t: Tokens) -> El {
    let _ = cx;
    let state = s.manifold();
    if !state.add_flow.open {
        return col().key("manifold-addflow-closed");
    }
    let flow = &state.add_flow;
    let mut categories = col()
        .key("manifold-addflow-categories")
        .role("listbox")
        .label("Instrument categories")
        .gap(S1)
        .w(180.0);
    for (index, category) in CATEGORIES.iter().enumerate() {
        let selected = index == flow.category;
        categories = categories.child(
            choice::<S>(
                t,
                &format!("manifold-cat-{index}"),
                category.name(),
                selected,
                "",
            )
            .on_press(move |s: &mut S| dispatch(s, Action::SelectCategory(index))),
        );
    }
    let instruments = CATEGORIES[flow.category].instruments();
    let mut picks = col()
        .key("manifold-addflow-instruments")
        .role("listbox")
        .label("Instruments")
        .gap(S1)
        .grow(1.0);
    for (index, (_, name, fixture)) in instruments.iter().enumerate() {
        let selected = index == flow.instrument;
        picks = picks.child(
            choice::<S>(
                t,
                &format!("manifold-inst-{index}"),
                name,
                selected,
                if *fixture { "DEVELOPMENT FIXTURE" } else { "" },
            )
            .on_press(move |s: &mut S| dispatch(s, Action::SelectInstrument(index))),
        );
    }
    let (_, chosen_name, chosen_fixture) = instruments[flow.instrument];
    col()
        .key("manifold-addflow")
        .role("dialog")
        .label("Add instrument")
        .gap(S3)
        .padding(S6)
        .fill(t.panel)
        .border(1.0, t.stroke)
        .radius(8.0)
        .child(
            row()
                .center_y()
                .child(text("Add instrument").font(SECTION).color(t.text))
                .child(spacer())
                .child(
                    button::<S>(t, "Close")
                        .on_press(|s: &mut S| dispatch(s, Action::CloseAddFlow)),
                ),
        )
        .child(row().gap(S3).child(categories).child(picks))
        .child(
            row().center_y().gap(S3).child(spacer()).child(
                button::<S>(t, "Add instrument").help("Confirm the selection").on_press(
                    move |s: &mut S| {
                        let _ = (chosen_name, chosen_fixture);
                        dispatch(s, Action::ConfirmAdd);
                    },
                ),
            ),
        )
}

fn choice<S: Host + 'static>(
    t: Tokens,
    key: &str,
    name: &'static str,
    selected: bool,
    badge: &'static str,
) -> El {
    let mut face = row()
        .key(key.to_owned())
        .role("option")
        .label(name)
        .center_y()
        .gap(S2)
        .padding(S2)
        .fill(if selected { t.raised } else { t.panel })
        .border(1.0, if selected { t.accent } else { t.stroke })
        .radius(6.0)
        .child(text(name).font(LABEL).color(t.text).grow(1.0));
    if !badge.is_empty() {
        face = face.child(
            text(badge)
                .font(CAPTION)
                .color(t.background)
                .px(S1)
                .fill(t.warning)
                .radius(4.0),
        );
    }
    t.interactive(face).focus_selected(selected)
}

fn button<S: Host + 'static>(t: Tokens, label: &'static str) -> El {
    let face = row()
        .key(format!("manifold-addflow-{label}"))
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

/// Whether the flow is open — for host key routing and layout.
#[allow(dead_code)] // host composition surface
pub fn open(state: &State) -> bool {
    state.add_flow.open
}
