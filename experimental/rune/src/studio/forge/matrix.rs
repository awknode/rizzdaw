//! Cohesive modulation-matrix section: every occupied route in canonical
//! slot order, consuming `rizz_vm::forge::matrix` for geometry, copy and
//! focus order. Mutations go through the shared draft (`cycle_route`,
//! `set_route_present`, `set_plain`); chrome and input routing stay
//! host-owned here.
use super::super::{Studio, fx};
use super::dock::{self, Dock, Gesture};
use rizz_dsp::forge::params::V1;
use rizz_vm::forge::matrix::{
    MATRIX_SECTION_COMPACT_WIDTH, MATRIX_SECTION_CONTROL_SPACING, MATRIX_SECTION_SPACING,
    MatrixSectionView, matrix_row_height, matrix_section_required_height, matrix_section_view,
};
use rizz_vm::forge::modulation::RouteField;
use rizz_vm::forge::{Draft, Target};
use rizzdaw_rune::design::{CAPTION, LABEL, NUMBER, Tokens};
use rune::{El, Phase, col, el, row, text};
use serde_json::Value;

fn route(draft: &Draft, slot: u64) -> Option<&Value> {
    draft.routes().iter().find(|r| r["slot"] == slot)
}

fn populate(draft: &mut Draft, slot: u64, add: bool) -> Result<(), String> {
    // Canonical topology: neutral route contents and the changed-slot guard
    // live in the shared layer, never in a consumer copy.
    draft.set_route_present(slot, add)
}

fn cycle(draft: &mut Draft, slot: u64, field: &str, backwards: bool) -> Result<(), String> {
    let field = match field {
        "source" => RouteField::Source,
        "via" => RouteField::Via,
        "dest" => RouteField::Destination,
        _ => return Err("Unknown matrix column".into()),
    };
    draft.cycle_route(slot, field, backwards)
}

/// Height the editor must allocate for the cohesive matrix at this width,
/// including every occupied row and the add button.
pub(super) fn required_height(draft: &Draft, width: f32) -> f32 {
    let compact = width < MATRIX_SECTION_COMPACT_WIDTH;
    let rows = draft.routes().len();
    let can_add = draft.first_free_route_slot().is_some();
    matrix_section_required_height(compact, rows, can_add)
}

#[derive(Clone, Copy)]
struct Row {
    target: Target,
    slot: u64,
    t: Tokens,
    enabled: bool,
}

impl Row {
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

    /// Signed-depth slider. Reads and writes the canonical override scalar:
    /// the route's stored depth applies until the musician edits, then the
    /// override replaces it — `Draft::set_plain` owns that representation.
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
        let overridden = draft.patch()["set"].get(&key).is_some();
        let face = el()
            .key(control.clone())
            .role("slider")
            .label(format!("Matrix slot {slot} signed depth"))
            .range_value(value, min, max)
            .a11y_value(readout.clone())
            .help(format!(
                "{} Drag horizontally, {} step 1%, Delete or double press resets. {}",
                desc.help,
                if dock.enabled() { "Up/Down" } else { "arrows" },
                if overridden {
                    "This override replaces the route's stored depth."
                } else {
                    "The route's stored depth is used until edited."
                }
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

/// Render the cohesive matrix section: canonical title and status, every
/// occupied route row in matrix-slot order, then the add button for the
/// first free slot. Rows keep the canonical five-stop focus order — source,
/// via, destination, depth, remove — which the row-major element order
/// hands to both Tab traversal and the docked ring.
pub(super) fn view(
    s: &Studio,
    draft: &Draft,
    t: Tokens,
    w: f32,
    h: f32,
    enabled: bool,
    dock: &Dock,
) -> El {
    let _ = h;
    let compact = w < MATRIX_SECTION_COMPACT_WIDTH;
    let target = draft.target();
    let height = matrix_section_required_height(
        compact,
        draft.routes().len(),
        draft.first_free_route_slot().is_some(),
    );
    let view: MatrixSectionView = match matrix_section_view(draft, w, height) {
        Ok(view) => view,
        Err(e) => {
            return col()
                .size(w, height)
                .key("forge-matrix-section")
                .child(text(e).font(CAPTION).color(t.secondary));
        }
    };
    let mut body = col()
        .size(w, height)
        .key("forge-matrix-section")
        .role("group")
        .label("Modulation matrix")
        .gap(MATRIX_SECTION_SPACING);
    body = body.child(
        text(view.title.clone())
            .font(CAPTION)
            .color(t.accent)
            .key("forge-matrix-title"),
    );
    body = body.child(
        text(view.status_text.clone())
            .font(CAPTION)
            .color(t.secondary)
            .key("forge-matrix-status")
            .label(view.accessibility_status.clone()),
    );
    let row_height = matrix_row_height(compact);
    for row_view in &view.rows {
        let slot = row_view.slot;
        let r = Row {
            target,
            slot,
            t,
            enabled,
        };
        let Some(route_value) = route(draft, slot).cloned() else {
            continue;
        };
        let slot_label = text(format!("{slot:02}"))
            .font(LABEL)
            .color(t.secondary)
            .key(format!("forge-matrix-{slot}-label"));
        // Ring order is registration order, so every row control is
        // constructed in the canonical focus order — source, via,
        // destination, depth, remove — before the visual layout composes
        // them. The compact layout places remove beside source visually;
        // construction order must not follow that placement.
        let (source_w, via_w, dest_w, depth_w) = if compact {
            let choice_width = (w - 28. - MATRIX_SECTION_CONTROL_SPACING * 2.).max(0.) / 2.;
            (choice_width, choice_width, choice_width, w)
        } else {
            let spacing = MATRIX_SECTION_CONTROL_SPACING;
            let fixed = 28. + 64. + 220. + spacing * 4.;
            let fluid = (w - fixed).max(120.);
            (fluid * 0.32, fluid * 0.28, fluid * 0.40, 220.)
        };
        let source = r.choice(&route_value, "source", "Source", source_w, dock);
        let via = r.choice(&route_value, "via", "Via", via_w, dock);
        let dest = r.choice(&route_value, "dest", "To", dest_w, dock);
        let depth = r.depth(draft, depth_w, dock);
        let remove_key = format!("forge-matrix-{slot}-route");
        let remove_face = fx::button(t, remove_key.clone(), "Remove", 64., false, enabled, |_| {})
            .label(format!("Remove route in matrix slot {slot}"))
            .help("Remove this route and its depth override.");
        let remove = if enabled {
            dock.button(remove_face, remove_key, move |s, _| {
                super::edit(s, target, |d| populate(d, slot, false));
                // The removed control unmounts with the row: hand the ring
                // cursor to the add button so keyboard focus never strands
                // on a dead key. The reveal that follows the action then
                // keeps the hand-off target visible through the collapse.
                s.forge.dock_cursor = Some("forge-matrix-add".to_owned());
            })
        } else {
            remove_face
        };
        let row_el = if compact {
            col()
                .gap(MATRIX_SECTION_CONTROL_SPACING)
                .child(
                    row()
                        .gap(MATRIX_SECTION_CONTROL_SPACING)
                        .items_center()
                        .child(slot_label)
                        .child(source)
                        .child(remove),
                )
                .child(
                    row()
                        .gap(MATRIX_SECTION_CONTROL_SPACING)
                        .child(via)
                        .child(dest),
                )
                .child(depth)
        } else {
            row()
                .gap(MATRIX_SECTION_CONTROL_SPACING)
                .items_center()
                .child(slot_label)
                .child(source)
                .child(via)
                .child(dest)
                .child(depth)
                .child(remove)
        };
        body = body.child(row_el.key(format!("forge-matrix-row-{slot}")).h(row_height));
    }
    if let Some(add) = &view.add_route {
        let slot = add.slot;
        // The add button keeps one stable key distinct from the per-slot
        // remove keys: sharing a slot key would collide with the exiting
        // remove button during the add/remove transition, confusing both
        // keyboard focus and scroll reveals.
        let add_key = "forge-matrix-add";
        let add_face = fx::button(t, add_key, "Add route", 96., false, enabled, |_| {})
            .label(format!("Add route in matrix slot {slot}"))
            .help("Start a modulation route at zero depth in this matrix slot.");
        let add_button = if enabled {
            dock.button(add_face, add_key, move |s, _| {
                super::edit(s, target, |d| populate(d, slot, true));
            })
        } else {
            add_face
        };
        body = body.child(add_button);
    }
    if view.row_count == 0 {
        body = body.child(
            text("No routes yet · Add a route, then set its signed depth.")
                .key("forge-matrix-empty")
                .font(CAPTION)
                .color(t.secondary),
        );
    }
    let _ = s;
    body
}

#[cfg(test)]
mod tests {
    use serde_json::json;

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
