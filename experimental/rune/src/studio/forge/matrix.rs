//! One slot per page. Only navigation lives here; the bound Draft owns every edit.
use super::super::{Studio, fx};
use super::dock::{self, Dock, Gesture};
use rizz_dsp::forge::params::{DESCRIPTORS, DESTINATIONS, V1};
use rizz_vm::forge::{Draft, Target, modulation::SOURCES};
use rizzdaw_rune::design::{CAPTION, LABEL, NUMBER, Tokens};
use rune::{El, Phase, col, el, row, text};
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct State {
    page: usize,
}

const SLOTS: usize = 16;
const GAP: f32 = 6.;
const PREV: &str = "forge-matrix-prev";
const NEXT: &str = "forge-matrix-next";

fn route(draft: &Draft, slot: u64) -> Option<&Value> {
    draft.routes().iter().find(|r| r["slot"] == slot)
}

fn populate(draft: &mut Draft, slot: u64, add: bool) -> Result<(), String> {
    if route(draft, slot).is_some() == add {
        return Err(format!("Matrix slot {slot} changed"));
    }
    // Match the desktop's neutral new route. Deletion also clears its override.
    draft.route(
        slot,
        add.then(|| {
            json!({
                "slot": slot, "source": SOURCES[0], "dest": DESCRIPTORS[0].key, "depth": 0.
            })
        }),
    )
}

fn cycle(draft: &mut Draft, slot: u64, field: &str, backwards: bool) -> Result<(), String> {
    // Read again at dispatch so a change to another column is never overwritten.
    let mut row = route(draft, slot).cloned().ok_or("Matrix route removed")?;
    let destinations = DESCRIPTORS[..DESTINATIONS].iter().map(|d| d.key);
    let choices: Vec<_> = match field {
        "source" => SOURCES.into_iter().map(Some).collect(),
        "via" => std::iter::once(None)
            .chain(SOURCES.into_iter().map(Some))
            .collect(),
        "dest" => destinations.map(Some).collect(),
        _ => return Err("Unknown matrix column".into()),
    };
    let index = choices
        .iter()
        .position(|&v| v == row[field].as_str())
        .ok_or("Unknown matrix value")?;
    let step = if backwards { choices.len() - 1 } else { 1 };
    if let Some(value) = choices[(index + step) % choices.len()] {
        row[field] = json!(value);
    } else {
        row.as_object_mut()
            .ok_or("Expected a matrix row")?
            .remove(field);
    }
    draft.route(slot, Some(row))
}

#[derive(Clone, Copy)]
struct Page {
    target: Target,
    slot: u64,
    t: Tokens,
    enabled: bool,
}

impl Page {
    fn choice(
        self,
        route: &Value,
        field: &'static str,
        label: &str,
        width: f32,
        dock: &Dock,
    ) -> El {
        let value = route[field].as_str().unwrap_or("None");
        let slot = self.slot;
        let key = format!("forge-matrix-{slot}-{field}");
        let change = move |s: &mut Studio, back| {
            super::edit(s, self.target, |d| cycle(d, slot, field, back));
        };
        let face = fx::button(
            self.t,
            key.clone(),
            &format!("{label}: {value}"),
            width,
            false,
            self.enabled,
            move |s| change(s, false),
        )
        .label(format!("Matrix slot {slot} {label}: {value}"))
        .help(format!(
            "{} Enter advances; {} step both ways.",
            match field {
                "via" => "Scale the source by an optional second signal.",
                "dest" => V1::get(value).map_or("Control to modulate.", |d| d.help),
                _ => "Choose the modulation signal.",
            },
            if dock.enabled() { "Up/Down" } else { "arrows" }
        ));
        if !self.enabled {
            return face;
        }
        let face = face
            .press_on_return()
            .on_step(move |s: &mut Studio, delta, tx| {
                change(s, (delta as f64) < 0.);
                tx.instant();
            });
        let face = if dock.enabled() {
            let focus_key = key.clone();
            face.on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                dock::focus(s, tx, focus_key.clone());
                change(s, false);
                tx.instant();
            })
        } else {
            face
        };
        dock.bind(face, key, move |s, gesture, tx| {
            match gesture {
                Gesture::Press => change(s, false),
                Gesture::Step(delta) => change(s, delta < 0),
                Gesture::Reset | Gesture::Page(_) => return,
            }
            tx.instant();
        })
    }

    fn depth(self, draft: &Draft, width: f32, dock: &Dock) -> El {
        let slot = self.slot;
        let key = format!("matrix.{slot}.depth");
        let (Some(desc), Some(value)) = (V1::get(&key), draft.plain(&key)) else {
            return text("Depth unavailable")
                .key("forge-matrix-depth-unavailable")
                .font(CAPTION)
                .color(self.t.secondary);
        };
        let min = f64::from(desc.min);
        let max = f64::from(desc.max);
        let set = move |s: &mut Studio, next: f64| {
            if next.is_finite() {
                let next = next.clamp(min, max);
                super::edit(s, self.target, |d| {
                    if d.plain(desc.key) == Some(next) {
                        return Ok(());
                    }
                    d.set_plain(desc.key, next)
                });
            }
        };
        let t = self.t;
        let ink = if self.enabled { t.accent } else { t.secondary };
        let center = width * 0.5;
        let extent = value as f32 * (center - 6.);
        let readout = format!("{:+.1}%", value * 100.);
        let control = format!("forge-matrix-{slot}-depth");
        let face = el()
            .key(control.clone())
            .role("slider")
            .label(format!("Matrix slot {slot} signed depth"))
            .range_value(value, min, max)
            .a11y_value(readout.clone())
            .help(format!(
                "{} Drag horizontally, {} step 1%, Delete or double press resets.",
                desc.help,
                if dock.enabled() { "Up/Down" } else { "arrows" }
            ))
            .size(width, 30.)
            .center()
            .radius(t.control_radius)
            .fill(t.raised)
            .child(text(format!("Depth  {readout}")).font(NUMBER).color(ink))
            .child(el().size(width - 12., 2.).absolute(6., 25.).fill(t.stroke))
            .child(
                el().size(extent.abs().max(1.), 2.)
                    .absolute(center + extent.min(0.), 25.)
                    .fill(ink),
            )
            .child(
                el().size(4., 6.)
                    .absolute(center + extent - 2., 23.)
                    .radius(2.)
                    .fill(ink),
            );
        if !self.enabled {
            return face.disabled(true);
        }
        let docked = dock.enabled();
        let face = face
            .focusable(true)
            .focus_ring(2., 1., t.text)
            .hover_fill(t.stroke)
            .on_key_preview(move |s: &mut Studio, ev, tx| {
                if ev.key != rune::Key::Delete
                    || ev.mods.cmd
                    || ev.mods.ctrl
                    || ev.mods.alt
                    || ev.mods.logo
                {
                    return false;
                }
                set(s, f64::from(desc.default));
                tx.instant();
                true
            })
            .on_step(move |s: &mut Studio, delta, tx| {
                set(s, value + delta as f64 / 100.);
                tx.instant();
            })
            .on_step_limit(move |s: &mut Studio, end, tx| {
                set(s, if end { max } else { min });
                tx.instant();
            })
            .on_set_value(move |s: &mut Studio, v, tx| {
                set(s, v);
                tx.instant();
            })
            .on_double_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                set(s, f64::from(desc.default));
                tx.instant();
            })
            .on_drag(move |s: &mut Studio, drag, tx| {
                if drag.phase == Phase::Down {
                    if docked {
                        dock::focus(s, tx, format!("forge-matrix-{slot}-depth"));
                    }
                    drag.data = value as f32;
                } else if !drag.cancelled() && (drag.dx != 0. || drag.data != value as f32) {
                    let scale =
                        if drag.press_mods().shift { 0.1 } else { 1. } / f64::from(center - 6.);
                    set(s, f64::from(drag.data) + f64::from(drag.dx) * scale);
                    tx.instant();
                }
            });
        dock.bind(face, control, move |s, gesture, tx| {
            match gesture {
                Gesture::Step(delta) => set(s, value + f64::from(delta) / 100.),
                Gesture::Reset => set(s, f64::from(desc.default)),
                Gesture::Press | Gesture::Page(_) => return,
            }
            tx.instant();
        })
    }
}

pub(super) fn view(
    s: &Studio,
    draft: &Draft,
    t: Tokens,
    w: f32,
    h: f32,
    enabled: bool,
    dock: &Dock,
) -> El {
    let page = s.forge.matrix.page;
    let slot = page as u64 + 1;
    let target = draft.target();
    let current = route(draft, slot);
    let add = current.is_none();
    let docked = dock.enabled();
    if enabled && docked {
        dock.pager(|s, delta, tx| {
            let (offset, key) = if delta < 0 {
                (SLOTS - 1, PREV)
            } else {
                (1, NEXT)
            };
            s.forge.matrix.page = (s.forge.matrix.page + offset) % SLOTS;
            dock::focus(s, tx, key);
            tx.instant();
        });
    }
    let nav = |key: &'static str, label: &'static str, offset: usize| {
        let face = fx::button(t, key, label, 64., false, enabled, |_| {})
            .label(format!("{label} matrix slot, currently {slot} of {SLOTS}"))
            .help("Page Up and Page Down move between matrix slots.");
        if !enabled {
            return face;
        }
        dock.button(face, key, move |s, _| {
            s.forge.matrix.page = (page + offset) % SLOTS;
        })
    };
    let header = row()
        .gap(GAP)
        .items_center()
        .child(nav(PREV, "Prev", SLOTS - 1))
        .child(
            el().size(w - 240. - 3. * GAP, 30.).center().child(
                text(format!(
                    "Slot {slot:02}/{SLOTS}  ·  {} used",
                    draft.routes().len()
                ))
                .font(LABEL)
                .color(t.text),
            ),
        )
        .child(nav(NEXT, "Next", 1));
    let route_key = format!("forge-matrix-{slot}-route");
    let face = fx::button(
        t,
        route_key.clone(),
        if add { "Add route" } else { "Remove" },
        112.,
        add && enabled,
        enabled,
        |_| {},
    )
    .label(format!(
        "{} route in matrix slot {slot}",
        if add { "Add" } else { "Remove" }
    ))
    .help(if add {
        "Start at zero depth."
    } else {
        "Remove this route and its depth override."
    });
    let header = header.child(if enabled {
        dock.button(face, route_key, move |s, _| {
            super::edit(s, target, |d| populate(d, slot, add));
        })
    } else {
        face
    });
    let body = col()
        .size(w, h)
        .gap(GAP)
        .justify_center()
        .child(header)
        .on_key_preview(move |s: &mut Studio, ev, tx| {
            if docked || !enabled || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
                return false;
            }
            let offset = match ev.key {
                rune::Key::PageUp => SLOTS - 1,
                rune::Key::PageDown => 1,
                _ => return false,
            };
            s.forge.matrix.page = (page + offset) % SLOTS;
            tx.focus(if offset == 1 { NEXT } else { PREV }, true);
            tx.instant();
            true
        });
    let Some(current) = current else {
        return body.child(
            text("Empty slot · Add a route, then set its signed depth.")
                .key("forge-matrix-empty")
                .font(CAPTION)
                .color(t.secondary),
        );
    };
    let p = Page {
        target,
        slot,
        t,
        enabled,
    };
    let width = w - 2. * GAP;
    body.child(
        row()
            .key("forge-matrix-choices")
            .gap(GAP)
            .child(p.choice(current, "source", "Source", width * 0.32, dock))
            .child(p.choice(current, "via", "Via", width * 0.28, dock))
            .child(p.choice(current, "dest", "To", width * 0.40, dock)),
    )
    .child(p.depth(draft, w, dock))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{DeviceId, TrackId};

    #[test]
    fn matrix_edits_preserve_overrides_and_remove_only_the_selected_route() {
        let target = Target {
            track: TrackId::new(),
            slot: DeviceId::new(),
            revision: 7,
        };
        let mut d = Draft::new(
            target,
            json!({"version":1,"set":{"matrix.16.depth":0.25,"matrix.2.depth":1.},
            "route":[{"slot":2,"source":"env1","dest":"osc1.level","depth":0.1},
            {"slot":16,"source":"macro8","via":"wheel","dest":"glide.time","depth":0.7}]}),
        )
        .unwrap();
        let other = route(&d, 2).unwrap().clone();
        cycle(&mut d, 16, "source", false).unwrap();
        cycle(&mut d, 16, "dest", false).unwrap();
        let edited = route(&d, 16).unwrap();
        assert_eq!(
            edited,
            &json!({"slot":16,"source":"lfo1","via":"wheel","dest":"filter1.cutoff","depth":0.7})
        );
        assert_eq!(d.plain("matrix.16.depth"), Some(-0.5));
        populate(&mut d, 16, false).unwrap();
        assert!(d.patch()["set"].get("matrix.16.depth").is_none());
        assert_eq!(route(&d, 2), Some(&other));
        assert_eq!(d.plain("matrix.2.depth"), Some(1.));
        let deleted = d.patch().clone();
        assert!(cycle(&mut d, 16, "via", false).is_err());
        assert_eq!(d.patch(), &deleted);
        populate(&mut d, 16, true).unwrap();
        assert_eq!(d.plain("matrix.16.depth"), Some(0.));
        cycle(&mut d, 16, "via", true).unwrap();
        assert_eq!(route(&d, 16).unwrap()["via"], "macro8");
        cycle(&mut d, 16, "via", false).unwrap();
        assert!(route(&d, 16).unwrap().get("via").is_none());
    }
}
