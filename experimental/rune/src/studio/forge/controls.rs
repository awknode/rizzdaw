//! Paged Forge scalar editor. Only navigation lives here; the bound draft is
//! the source of both the readouts and the next keyboard/wheel increment.
use super::super::{Studio, fx};
use super::dock::{self, Dock, Gesture};
use rizz_dsp::forge::params::{DESCRIPTORS, Descriptor, Taper};
use rizz_vm::forge::control::{parse, position, readout, wire};
use rizz_vm::forge::{Draft, Target};
use rizzdaw_rune::design::{CAPTION, LABEL, NUMBER, Tokens};
use rune::{El, Phase, TextEdit, col, el, row, text, text_input};

/// Escape-in-entry for the root key chain: an open exact-entry box is the
/// innermost transient, so Escape cancels it rather than the page or draft.
pub(crate) fn cancel_entry(s: &mut Studio) -> bool {
    s.forge.controls.entry.take().is_some()
}

#[derive(Default)]
pub(super) struct State {
    pub(super) group: usize,
    // The roving keyboard stop is also the resize anchor, not the page start.
    anchor: usize,
    /// Exact numeric entry for one descriptor, typed straight at the knob.
    /// The descriptor key is stable across paging, unlike the tile index.
    pub(crate) entry: Option<(&'static str, rune::TextEdit)>,
}

#[derive(Clone, Copy)]
struct Cursor {
    section: usize,
    index: usize,
    selected: bool,
}

impl Cursor {
    fn move_by(self, s: &mut Studio, tx: &mut rune::Tx, delta: isize) {
        let state = &mut s.forge.controls;
        if state.group != self.section {
            return;
        }
        let items: Vec<_> = DESCRIPTORS
            .iter()
            .filter(|d| group(d.key) == Some(self.section))
            .collect();
        if items.is_empty() {
            return;
        }
        state.anchor = (self.index as isize + delta).rem_euclid(items.len() as isize) as usize;
        let key = format!("forge-deep-{}", items[state.anchor].key);
        dock::focus(s, tx, key);
    }
}

const GROUPS: &[&str] = &[
    "Voice", "Osc 1", "Osc 2", "Filter 1", "Filter 2", "Env 1", "Env 2", "Env 3", "LFO 1", "LFO 2",
    "LFO 3", "LFO 4", "Steps 1", "Steps 2", "Steps 3", "Steps 4", "Macros",
];

fn group(key: &str) -> Option<usize> {
    let family = key.split('.').next()?;
    let steps = if key.contains(".step.") { 4 } else { 0 };
    Some(match family {
        "matrix" => return None,
        "osc1" => 1,
        "osc2" => 2,
        "filter1" => 3,
        "filter2" => 4,
        "env1" => 5,
        "env2" => 6,
        "env3" => 7,
        "lfo1" => 8 + steps,
        "lfo2" => 9 + steps,
        "lfo3" => 10 + steps,
        "lfo4" => 11 + steps,
        k if k.starts_with("macro") => 16,
        _ => 0,
    })
}

#[derive(Clone, Copy)]
enum Change {
    Set(f64),
    Step(f64),
    Reset,
}

fn apply(draft: &mut Draft, d: &Descriptor, change: Change) -> Result<(), String> {
    let current = draft.value(d.key).ok_or("Missing Forge control")?;
    let next = match change {
        Change::Set(x) => wire(d, x),
        Change::Step(delta) => {
            let x = position(d, &current).ok_or("Unsupported Forge value")?;
            let steps = match d.taper {
                Taper::Linear | Taper::Log => 100.,
                _ => f64::from(d.max - d.min),
            };
            wire(d, x + delta / steps)
        }
        Change::Reset => {
            let x = d
                .normalize(f64::from(d.default))
                .unwrap_or_else(|| f64::from(d.default - d.min) / f64::from(d.max - d.min));
            wire(d, x)
        }
    };
    if next != current {
        draft.set(d.key, next)?;
    }
    Ok(())
}

fn knob(
    t: Tokens,
    target: Target,
    d: &'static Descriptor,
    (x, label): (f64, &str),
    size: f32,
    cursor: Option<Cursor>,
    modulated: &str,
    dock: &Dock,
) -> El {
    let colors = fx::PedalColors {
        enclosure: t.raised,
        edge: t.stroke,
        accent: t.accent,
        ink: t.text,
        metal: t.secondary,
    };
    let key = format!("forge-deep-{}", d.key);
    let arrows = if dock.enabled() {
        "Left/Right selects an item. Up/Down"
    } else {
        "Arrows"
    };
    let face = fx::knob_face(size, x as f32, colors, cursor.is_some(), None)
        .key(key.clone())
        .role("slider")
        .label(d.key)
        .range_value(x, 0., 1.)
        .a11y_value(label.to_owned())
        .help(format!(
            "{} Page Up/Down selects a control. {arrows} or wheel step; Delete or double-click resets.{mod_help}",
            d.help,
            mod_help = if modulated.is_empty() {
                String::new()
            } else {
                format!(" Modulated by {modulated}.")
            }
        ));
    let Some(cursor) = cursor else {
        return face.disabled(true);
    };
    let update = move |s: &mut Studio, change| {
        super::edit(s, target, move |draft| apply(draft, d, change));
    };
    let face = face
        .focus_ring(2., 1., t.text)
        .on_key_preview(move |s: &mut Studio, ev, tx| {
            if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
                return false;
            }
            match ev.key {
                rune::Key::PageUp => cursor.move_by(s, tx, -1),
                rune::Key::PageDown => cursor.move_by(s, tx, 1),
                rune::Key::Delete => update(s, Change::Reset),
                rune::Key::Enter => {
                    // Enter opens exact entry empty: the readout above the box
                    // already shows the current value, and an empty field makes
                    // typing unambiguous — no append-onto-seed accidents.
                    if s.forge.controls.entry.is_some() {
                        return false;
                    }
                    s.forge.controls.entry = Some((d.key, TextEdit::default()));
                    tx.instant();
                }
                rune::Key::Text(ref typed) if typed.chars().count() == 1 => {
                    // A printable character typed at a knob seeds exact entry
                    // with it, so typing "800" lands "800" in the box.
                    if s.forge.controls.entry.is_some() {
                        return false;
                    }
                    let mut edit = TextEdit::default();
                    edit.replace_text(typed.as_str());
                    s.forge.controls.entry = Some((d.key, edit));
                    tx.instant();
                }
                _ => return false,
            }
            true
        })
        .on_step(move |s: &mut Studio, delta, _| update(s, Change::Step(delta as f64)))
        .on_step_limit(move |s: &mut Studio, end, _| {
            update(s, Change::Set(if end { 1. } else { 0. }))
        })
        .on_set_value(move |s: &mut Studio, v, _| {
            if v.is_finite() {
                update(s, Change::Set(v));
            }
        })
        .on_double_press(move |s: &mut Studio, tx: &mut rune::Tx| {
            cursor.move_by(s, tx, 0);
            update(s, Change::Reset);
        })
        .on_wheel(move |s: &mut Studio, wheel, tx| {
            if wheel.cancelled || wheel.momentum || wheel.mods.cmd || wheel.mods.alt {
                return true;
            }
            let ticks = -wheel
                .ticks
                .unwrap_or_else(|| wheel.unrouted_dy.unwrap_or(wheel.dy) / 40.);
            if !ticks.is_finite() || ticks == 0. {
                return false;
            }
            let step = match d.taper {
                Taper::Integer | Taper::Choice(_) => ticks.signum(),
                _ if wheel.mods.shift => ticks / 10.,
                _ => ticks,
            };
            // Wheel input need not start with a pointer down. Keep subsequent
            // keyboard edits and the reflow anchor on the knob just edited.
            cursor.move_by(s, tx, 0);
            update(s, Change::Step(f64::from(step)));
            true
        })
        .on_drag(move |s: &mut Studio, drag, tx| {
            if drag.phase == Phase::Down {
                drag.data = x as f32;
                cursor.move_by(s, tx, 0);
            } else if drag.phase == Phase::Up && !drag.cancelled() {
                let delta = if drag.dx.abs() > drag.dy.abs() {
                    drag.dx
                } else {
                    -drag.dy
                };
                let travel = if drag.press_mods().shift { 1800. } else { 180. };
                if delta.is_finite() && delta != 0. {
                    update(s, Change::Set(f64::from(drag.data + delta / travel)));
                    tx.instant();
                }
            }
        })
        .focusable(cursor.selected);
    dock.on_select(&key, move |s| {
        let state = &mut s.forge.controls;
        if state.group == cursor.section {
            state.anchor = cursor.index;
        }
    });
    dock.bind(face, key, move |s, gesture, tx| match gesture {
        Gesture::Press => (),
        Gesture::Step(delta) => update(s, Change::Step(f64::from(delta))),
        Gesture::Reset => update(s, Change::Reset),
        Gesture::Page(delta) => cursor.move_by(s, tx, delta),
    })
}

fn tile(
    draft: &Draft,
    d: &'static Descriptor,
    t: Tokens,
    w: f32,
    h: f32,
    cursor: Option<Cursor>,
    entry: Option<&TextEdit>,
    dock: &Dock,
) -> El {
    let target = draft.target();
    let value = draft.value(d.key).unwrap_or_default();
    let x = position(d, &value);
    let label = readout(d, &value);
    let size = (h - 38.).clamp(28., 70.);
    // Destination feedback: routes naming this parameter mark the tile, so a
    // musician sees what is modulated without opening the Matrix page.
    let mut sources: Vec<&str> = draft
        .routes()
        .iter()
        .filter(|r| r["dest"].as_str() == Some(d.key))
        .filter_map(|r| r["source"].as_str())
        .collect();
    sources.sort_unstable();
    sources.dedup();
    let modulated = sources.join(", ");
    let caption = row()
        .center_y()
        .gap(3.)
        .child(text(d.key).font(CAPTION).color(t.secondary).max_lines(1));
    let caption = if sources.is_empty() {
        caption
    } else {
        caption.child(
            el().size(5., 5.)
                .fill(t.accent)
                .radius(2.5)
                .key(format!("forge-mod-{}", d.key))
                .label(format!("{} is modulated by {}", d.key, modulated)),
        )
    };
    col()
        .size(w, h)
        .items_center()
        .justify_center()
        .gap(2.)
        .fill(t.raised)
        .radius(t.control_radius)
        .child(caption)
        .child(knob(
            t,
            target,
            d,
            (x.unwrap_or_default(), &label),
            size,
            cursor.filter(|_| x.is_some()),
            &modulated,
            dock,
        ))
        .child(if let Some(edit) = entry {
            text_input(edit, rune::TextStyle::new(11., 500.))
                .key(format!("forge-entry-{}", d.key))
                .on_mount(|_: &mut Studio, tx| {
                    // The element only exists from this frame on; focusing it
                    // here is the production idiom (arrangement does the same).
                    tx.focus(format!("forge-entry-{}", d.key), false);
                })
                .label(format!("Exact value for {}", d.key))
                .help("Type a value with units, Enter commits, Escape cancels.")
                .single_line()
                // Readout-width, not tile-width: a full-width strip reads as a
                // glitch against the small knob readout it replaces.
                .size((w - 12.).clamp(48., 96.), 20.)
                .padding(4.)
                .color(t.text)
                .fill(t.background)
                .radius(4.)
                .focus_ring(1., 1., t.accent)
                .on_edit(move |s: &mut Studio| {
                    let entry = s
                        .forge
                        .controls
                        .entry
                        .as_mut()
                        .expect("entry open while editing");
                    &mut entry.1
                })
                .on_key_preview(move |s: &mut Studio, ev, tx| {
                    if ev.key == rune::Key::Escape {
                        s.forge.controls.entry = None;
                        tx.instant();
                        true
                    } else {
                        false
                    }
                })
                .on_submit(move |s: &mut Studio, tx| {
                    let Some((_, edit)) = s.forge.controls.entry.take() else {
                        return;
                    };
                    let typed = edit.text.clone();
                    let retry = typed.clone();
                    super::edit(s, target, move |draft| {
                        let value = parse(d, &typed)?;
                        draft.set(d.key, value)
                    });
                    if s.notice.is_empty() {
                        dock::focus(s, tx, format!("forge-deep-{}", d.key));
                    } else {
                        // Keep the entry open on a rejected parse so the
                        // musician can correct it rather than retype.
                        let mut again = TextEdit::default();
                        again.replace_text(&retry);
                        s.forge.controls.entry = Some((d.key, again));
                        tx.instant();
                    }
                })
        } else {
            text(label)
                .font(NUMBER)
                .color(t.text)
                .max_lines(1)
                .key(format!("forge-readout-{}", d.key))
        })
}

pub(super) fn view(
    s: &Studio,
    draft: &Draft,
    viz: &super::viz::Cache,
    t: Tokens,
    w: f32,
    h: f32,
    enabled: bool,
    dock: &Dock,
) -> El {
    let state = &s.forge.controls;
    let section = state.group;
    let items: Vec<_> = DESCRIPTORS
        .iter()
        .filter(|d| group(d.key) == Some(section))
        .collect();
    let columns = ((w / 174.) as usize).clamp(2, 4);
    // Live canonical analysis for the group being edited — the oscillator
    // shape, filter response, envelope or LFO the knobs below describe.
    // Short layouts keep the knobs; the strip yields first.
    let group_key = super::viz::viz_group(section).filter(|_| h >= 236.);
    let viz_h = if group_key.is_some() { 76. } else { 0. };
    let strip = group_key.and_then(|g| super::viz::strip(viz, draft, g, t, w, 56.));
    let grid_h = h - viz_h;
    let rows = if grid_h >= 190. { 2 } else { 1 };
    let count = rows * columns;
    let pages = items.len().div_ceil(count).max(1);
    let page = (state.anchor / count).min(pages - 1);
    let group_button = |forward: bool| {
        let (key, label) = if forward {
            ("next", "Group ›")
        } else {
            ("prev", "‹ Group")
        };
        let key = format!("forge-deep-{key}-group");
        let face = fx::button(t, key.clone(), label, 68., false, enabled, |_| {});
        if !enabled {
            return face;
        }
        dock.button(face, key, move |s, _| {
            let state = &mut s.forge.controls;
            let delta = if forward { 1 } else { GROUPS.len() - 1 };
            state.group = (state.group + delta) % GROUPS.len();
            state.anchor = 0;
        })
    };
    let page_button = |forward: bool| {
        let (key, label) = if forward {
            ("next", "Page ›")
        } else {
            ("prev", "‹ Page")
        };
        let key = format!("forge-deep-{key}-page");
        let enabled = enabled && pages > 1;
        let face = fx::button(t, key.clone(), label, 58., false, enabled, |_| {});
        if !enabled {
            return face;
        }
        dock.button(face, key, move |s, _| {
            let state = &mut s.forge.controls;
            if state.group == section {
                let delta = if forward { 1 } else { pages - 1 };
                state.anchor = ((state.anchor / count + delta) % pages) * count;
            }
        })
    };
    let nav = row()
        .center_y()
        .gap(4.)
        .child(group_button(false))
        .child(group_button(true))
        .child(
            el().w(w - 268.).center().child(
                text(format!("{} · {}/{}", GROUPS[section], page + 1, pages))
                    .font(LABEL)
                    .color(t.accent),
            ),
        )
        .child(page_button(false))
        .child(page_button(true));
    let mut body = col().size(w, h).gap(6.).child(nav);
    if let Some(strip) = strip {
        body = body.child(strip);
    }
    let width = (w - 6. * (columns - 1) as f32) / columns as f32;
    let height = (grid_h - 36. - 6. * (rows - 1) as f32) / rows as f32;
    let start = page * count;
    for (row_index, line) in items[start..(start + count).min(items.len())]
        .chunks(columns)
        .enumerate()
    {
        let mut strip = row().key(format!("forge-row-{row_index}")).gap(6.);
        for (column, d) in line.iter().enumerate() {
            let index = start + row_index * columns + column;
            let cursor = enabled.then_some(Cursor {
                section,
                index,
                selected: index == state.anchor,
            });
            let entry = state
                .entry
                .as_ref()
                .filter(|(key, _)| *key == d.key)
                .map(|(_, edit)| edit);
            strip = strip.child(
                tile(draft, d, t, width, height, cursor, entry, dock)
                    .key(format!("forge-tile-{}", d.key)),
            );
        }
        body = body.child(strip);
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{DeviceId, TrackId};
    use rizz_dsp::forge::params::V1;
    use serde_json::json;

    #[test]
    fn deep_groups_cover_every_scalar_except_matrix_depths() {
        let mut counts = [0; GROUPS.len()];
        for d in &DESCRIPTORS {
            if let Some(g) = group(d.key) {
                assert!(!d.key.starts_with("matrix."));
                counts[g] += 1;
            } else {
                assert!(d.key.starts_with("matrix."));
            }
        }
        assert_eq!(
            counts,
            [6, 11, 11, 7, 7, 8, 8, 8, 12, 12, 12, 12, 64, 64, 64, 64, 8]
        );
    }

    #[test]
    fn deep_steps_keep_forge_wire_types_and_reject_invalid_combinations() {
        let target = Target {
            track: TrackId::new(),
            slot: DeviceId::new(),
            revision: 1,
        };
        let mut draft = Draft::new(target, json!({"version":1,"set":{}})).unwrap();
        for (key, change, expected) in [
            ("osc1.unison", Change::Step(1.), json!(2)),
            ("osc2.table", Change::Set(1.), json!("White Rapids")),
            ("filter1.cascade", Change::Step(1.), json!(true)),
            ("filter2.cutoff", Change::Set(0.5), json!(0.5)),
            ("lfo4.step.32.value", Change::Set(0.), json!(0.)),
        ] {
            apply(&mut draft, V1::get(key).unwrap(), change).unwrap();
            assert_eq!(draft.value(key), Some(expected));
        }
        let sync = V1::get("lfo1.sync").unwrap();
        apply(&mut draft, sync, Change::Set(0.)).unwrap();
        assert_eq!(draft.value(sync.key), Some(json!("free")));
        apply(&mut draft, sync, Change::Reset).unwrap();
        assert_eq!(draft.value(sync.key), Some(json!("1/4")));
        let origin = V1::get("lfo1.origin").unwrap();
        assert!(apply(&mut draft, origin, Change::Set(1.)).is_err());
        assert_eq!(draft.value(origin.key), Some(json!("transport")));
        assert_eq!(draft.target(), target);
    }
}
