use super::{Category, State, Studio, Ticket};
use crate::fx;
use rizzdaw_rune::design::{CAPTION, LABEL, Tokens};
use rune::{Cx, El, Key, Tx, el, text, text_input};
use std::sync::Arc;

const SEARCH: &str = "discovery-search";
const ROW: f32 = 28.;

fn window(state: &State, count: usize) -> std::ops::Range<usize> {
    let first = state
        .cursor
        .saturating_sub(count / 2)
        .min(state.rows.len().saturating_sub(count));
    first..(first + count).min(state.rows.len())
}

fn rows(state: &State, t: Tokens, w: f32, page: usize) -> El {
    let mount = state.mount.clone();
    let mut list = el()
        .key("discovery-results")
        .role("listbox")
        .label("Sounds and effects")
        .size(w, ROW * page as f32)
        .clip_soft(0.)
        .on_wheel(move |s: &mut Studio, ev, tx| {
            if !mount.current(s) || ev.dx.abs() > ev.dy.abs() {
                return false;
            }
            if !ev.cancelled {
                let state = &mut s.discovery;
                state.wheel -= ev.ticks.unwrap_or(ev.dy / ROW);
                let step = state.wheel.trunc() as isize;
                if step != 0 {
                    state.wheel -= step as f32;
                    state.move_to(state.cursor.saturating_add_signed(step));
                    tx.instant();
                }
            }
            true
        });
    if state.rows.is_empty() {
        return list.child(
            text("No matches · try fewer terms or another category")
                .font(LABEL)
                .color(t.secondary)
                .absolute(10., 6.),
        );
    }
    list = list.active_descendant(format!("discovery-row-{}", state.cursor));
    for (slot, i) in window(state, page).enumerate() {
        let mount = state.mount.clone();
        let item = state.rows[i];
        let selected = i == state.cursor;
        let ink = if selected { t.background } else { t.text };
        let dim = if selected { t.background } else { t.secondary };
        let name_width = if w >= 640. { 196. } else { w - 98. };
        let mut row = el()
            .key(format!("discovery-row-{i}"))
            .role("option")
            .label(format!("{} · {}", item.name(), item.category().title()))
            .size(w, ROW - 2.)
            .radius(t.control_radius)
            .fill(if selected { t.accent } else { t.panel })
            .hover_fill(if selected { t.accent } else { t.raised })
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                if mount.current(s) && s.discovery.rows.get(i) == Some(&item) {
                    s.discovery.move_to(i);
                    tx.focus(SEARCH, false);
                    tx.instant();
                }
            })
            .child(
                text(item.category().title())
                    .font(CAPTION)
                    .color(dim)
                    .absolute(10., 5.),
            )
            .child(
                el().size(name_width, 20.)
                    .clip_soft(0.)
                    .absolute(88., 5.)
                    .child(text(item.name()).font(LABEL).color(ink)),
            );
        if w >= 640. {
            row = row.child(
                text(item.detail())
                    .font(CAPTION)
                    .color(dim)
                    .absolute(296., 5.),
            );
        }
        list = list.child(row.absolute(0., slot as f32 * ROW));
    }
    list
}

fn navigate(state: &mut State, key: &Key, shift: bool, page: usize) -> bool {
    match key {
        Key::Escape => return state.review.take().is_some(),
        Key::Up | Key::Down if shift => {
            let tabs = Category::TABS;
            let i = tabs
                .iter()
                .position(|c| *c == state.category)
                .unwrap_or_default();
            let step = if *key == Key::Down { 1 } else { tabs.len() - 1 };
            state.filter(tabs[(i + step) % tabs.len()]);
        }
        Key::Up => state.move_to(state.cursor.saturating_sub(1)),
        Key::Down => state.move_to(state.cursor + 1),
        Key::PageUp => state.move_to(state.cursor.saturating_sub(page)),
        Key::PageDown => state.move_to(state.cursor + page),
        _ => return false,
    }
    true
}

fn search(
    s: &Studio,
    t: Tokens,
    w: f32,
    page: usize,
    ticket: Option<Arc<Ticket>>,
    armed: bool,
) -> El {
    let mount = s.discovery.mount.clone();
    let edit = mount.clone();
    let change = mount.clone();
    text_input(&s.discovery.query, LABEL)
        .key(SEARCH)
        .label("Search sounds and effects")
        .single_line()
        .max_len(100)
        .size(w, 32.)
        .padding(7.)
        .color(t.text)
        .fill(t.background)
        .border(1., t.stroke)
        .radius(t.control_radius)
        .focus_ring(2., 1., t.accent)
        .caret_color(t.accent)
        .placeholder("Search sounds · try bank:Bass", t.secondary)
        .on_edit_opt(move |s: &mut Studio| edit.current(s).then_some(&mut s.discovery.query))
        .on_input_change(move |s: &mut Studio, tx| {
            if change.current(s) {
                s.discovery.filter(s.discovery.category);
                tx.instant();
            }
        })
        .on_input_key(move |s: &mut Studio, event, tx| {
            if !mount.current(s) {
                return false;
            }
            if event.mods.alt || event.mods.logo || event.mods.ctrl || event.mods.cmd {
                return false;
            }
            if event.key == Key::Enter {
                // A held Return must never progress from review to commit.
                if !tx.key_repeat()
                    && event.mods.shift == armed
                    && let Some(ticket) = &ticket
                {
                    ticket.activate(s, armed);
                }
            } else if !navigate(&mut s.discovery, &event.key, event.mods.shift, page) {
                return false;
            }
            tx.instant();
            true
        })
}

/// Host minimum 520 × 240. Only the visible window owns row elements.
pub(crate) fn view(s: &Studio, _cx: &mut Cx<Studio>, w: f32, h: f32) -> El {
    let t = s.direction().tokens();
    let state = &s.discovery;
    let width = w - 24.;
    let page = ((h - 168.) / ROW).floor().max(1.) as usize;
    let current = Ticket::capture(s);
    let review = state
        .review
        .as_ref()
        .filter(|old| current.as_ref().is_ok_and(|now| old.same(now)));
    let armed = review.is_some();
    let reason = current.as_ref().err().copied();
    let ticket = review.cloned().or_else(|| current.ok().map(Arc::new));
    let mut root = el()
        .key("discovery")
        .size(w, h)
        .fill(t.panel)
        .clip_soft(0.)
        .child(search(s, t, width, page, ticket.clone(), armed).absolute(12., 10.))
        .child(rows(state, t, width, page).absolute(12., 86.));
    for (i, &category) in Category::TABS.iter().enumerate() {
        let mount = state.mount.clone();
        let title = category.title();
        let button = fx::button(
            t,
            format!("discovery-tab-{title}"),
            title,
            68.,
            state.category == category,
            true,
            |_| {},
        )
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            if !mount.current(s) {
                return;
            }
            s.discovery.filter(category);
            tx.focus(SEARCH, false);
            tx.instant();
        });
        root = root.child(button.absolute(12. + 73. * i as f32, 49.));
    }
    let pos = (state.cursor + 1).min(state.rows.len());
    root = root.child(
        text(format!("{pos} / {}", state.rows.len()))
            .key("discovery-count")
            .font(LABEL)
            .color(t.secondary)
            .absolute(w - 157., 56.),
    );
    for (key, title, hint, x, enabled, delta) in [
        (
            "discovery-prev",
            "‹",
            "Previous page · Page Up",
            w - 204.,
            state.cursor > 0,
            -(page as isize),
        ),
        (
            "discovery-next",
            "›",
            "Next page · Page Down",
            w - 50.,
            pos < state.rows.len(),
            page as isize,
        ),
    ] {
        let mount = state.mount.clone();
        let mut button = fx::button(t, key, title, 38., false, enabled, |_| {})
            .label(hint)
            .help(hint);
        if enabled {
            button = button.on_press(move |s: &mut Studio, tx: &mut Tx| {
                if mount.current(s) {
                    let state = &mut s.discovery;
                    state.move_to(state.cursor.saturating_add_signed(delta));
                    tx.focus(SEARCH, false);
                    tx.instant();
                }
            });
        }
        root = root.child(button.absolute(x, 49.));
    }

    let destination = s
        .song
        .doc()
        .tracks()
        .get(s.track)
        .map(|track| format!("Track {} · {}", s.track + 1, track.name()))
        .unwrap_or_else(|| "No track selected".into());
    let item = state.selected();
    let target = item.map_or_else(
        || destination.clone(),
        |item| format!("{} → {destination}", item.name()),
    );
    let detail = match reason {
        Some(reason) => reason,
        None if armed => "Shift+Enter  Confirm     Esc  Cancel",
        None => "↑ ↓  Select    Shift+↑ ↓  Category    Enter  Review",
    };
    let action = if armed {
        item.map_or("Confirm", |item| item.action())
    } else {
        "Review"
    };
    let mut button = fx::button(
        t,
        if armed {
            "discovery-confirm"
        } else {
            "discovery-review"
        },
        action,
        130.,
        armed,
        ticket.is_some(),
        |_| {},
    )
    .help(target.clone());
    if let Some(ticket) = ticket {
        button = button.on_press(move |s: &mut Studio, tx: &mut Tx| {
            if !tx.key_repeat() && ticket.mount.current(s) {
                ticket.activate(s, armed);
                tx.focus(SEARCH, false);
                tx.instant();
            }
        });
    }
    root = root
        .child(
            el().size(width - 142., 20.)
                .clip_soft(0.)
                .absolute(12., h - 70.)
                .child(
                    text(target)
                        .key("discovery-target")
                        .font(LABEL)
                        .color(if armed { t.accent } else { t.text }),
                ),
        )
        .child(
            text(detail)
                .font(CAPTION)
                .color(if reason.is_some() {
                    t.warning
                } else {
                    t.secondary
                })
                .absolute(12., h - 26.),
        )
        // A double click on Review must not accidentally confirm the change.
        .child(button.absolute(w - 142., h - if armed { 37. } else { 72. }));
    if let Some(review) = review {
        let summary = match review.item {
            super::Item::Forge(_)
                if s.song.doc().tracks()[s.track].native_instrument().is_some() =>
            {
                "Replace the Forge patch · keep existing MIDI"
            }
            super::Item::Forge(_) => "Assign Forge · keep existing MIDI",
            #[cfg(feature = "manifold-experimental")]
            super::Item::Strings(_) => "Stage in Strings · Apply there to save",
            super::Item::Effect(_) => "Append after existing inserts",
        };
        root = root.child(
            text(summary)
                .key("discovery-summary")
                .font(CAPTION)
                .color(t.text)
                .absolute(12., h - 49.),
        );
        let expected = review.clone();
        root = root.child(
            fx::button(t, "discovery-cancel", "Cancel", 130., false, true, |_| {})
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if expected.mount.current(s)
                        && s.discovery
                            .review
                            .as_ref()
                            .is_some_and(|now| Arc::ptr_eq(now, &expected))
                    {
                        s.discovery.review = None;
                        tx.focus(SEARCH, false);
                        tx.instant();
                    }
                })
                .absolute(w - 142., h - 72.),
        );
    } else if let Some(item) = item {
        root = root.child(
            el().size(width - 142., 18.)
                .clip_soft(0.)
                .absolute(12., h - 49.)
                .child(text(item.detail()).font(CAPTION).color(t.secondary)),
        );
    }
    root
}
