//! Cohesive ADSR envelope section: the shared host-neutral contract rendered
//! with Rune chrome. Status copy, focus order, preview geometry, samples and
//! drag transactions come from `rizz_vm::forge::envelope`; layout flow, pixels,
//! input routing and scrolling stay host-owned here.
use super::super::Studio;
use super::controls::{Cursor, tile};
use super::dock::{Dock, Gesture};
use super::edit;
use rizz_dsp::forge::params::{DESCRIPTORS, Descriptor};
use rizz_vm::forge::control::ScalarControl;
use rizz_vm::forge::envelope::{
    ENVELOPE_ADSR_COMPACT_WIDTH, ENVELOPE_ADSR_CURVE_SPACING, ENVELOPE_ADSR_SPACING, EnvelopeDrag,
    EnvelopeHandle, envelope_adsr_required_height, envelope_adsr_view,
};
use rizz_vm::forge::{Draft, Target};
use rizzdaw_rune::design::{CAPTION, LABEL, NUMBER, Tokens};
use rune::{El, Phase, Shape, canvas, col, el, row, text};

/// Deep-editor group indexes 5..=7 are envelopes 1..=3, matching the
/// canonical section ordering the pager already uses.
pub(super) fn envelope_number(section: usize) -> Option<usize> {
    (5..=7).contains(&section).then(|| section - 4)
}

/// Height the sound page must allocate for the cohesive section at this
/// width, including the pager navigation row the host adds above the
/// canonical section content.
pub(super) fn required_height(width: f32) -> f32 {
    let compact = width < ENVELOPE_ADSR_COMPACT_WIDTH;
    28. + 6. + envelope_adsr_required_height(compact)
}

fn descriptor(key: &str) -> Option<&'static Descriptor> {
    DESCRIPTORS.iter().find(|d| d.key == key)
}

/// Drag geometry for one junction: screen position plus the physical-unit
/// scales shared by every handle on the strip.
#[derive(Clone, Copy)]
struct HandleGeom {
    cx: f32,
    cy: f32,
    width: f32,
    strip_h: f32,
    total_s: f32,
}

/// One direct-manipulation junction. Handles are pointer affordances only:
/// the shared contract keeps them out of the keyboard order because every
/// mutation they perform is duplicated by a precise editable scalar lane.
fn handle(target: Target, which: EnvelopeHandle, n: usize, geom: HandleGeom, t: Tokens) -> El {
    let HandleGeom {
        cx,
        cy,
        width,
        strip_h,
        total_s,
    } = geom;
    let caption = which.accessibility_caption();
    let dot = el().size(7., 7.).radius(3.5).fill(t.text).child(
        el().size(5., 5.)
            .radius(2.5)
            .fill(t.accent)
            .absolute(1., 1.),
    );
    el().key(format!("forge-adsr-handle-{}", caption.replace(' ', "-")))
        .label(format!("Drag {}", caption))
        .help(
            "Drag horizontally for time, vertically for level where the shape has one. Escape cancels the drag.",
        )
        .size(18., 18.)
        .absolute(cx - 9., cy - 9.)
        .center()
        .cursor(rune::Cursor::Grab)
        .child(dot.a11y_hidden())
        .on_drag(move |s: &mut Studio, d, tx| {
            match d.phase {
                Phase::Down => {
                    s.forge.controls.env_drag = s
                        .forge
                        .editor
                        .as_ref()
                        .filter(|e| e.writable(s, target))
                        .and_then(|e| EnvelopeDrag::begin(&e.draft, which, n));
                }
                Phase::Move => {
                    let Some(mut drag) = s.forge.controls.env_drag.take() else {
                        return;
                    };
                    // Cumulative logical-point travel maps to physical units:
                    // the full strip width is the preview's total seconds and
                    // the full strip height is normalized amplitude. The
                    // shared transaction saturates at descriptor range ends.
                    let seconds = d.dx / width.max(1.) * total_s.max(0.05);
                    let level = -d.dy / strip_h.max(1.);
                    let seconds = if seconds.is_finite() { seconds } else { 0. } as f64;
                    let level = if level.is_finite() { level } else { 0. } as f64;
                    let mut stale = false;
                    edit(s, target, |draft| match drag.change(draft, seconds, level) {
                        Ok(_) => Ok(()),
                        Err(e) => {
                            stale = true;
                            Err(e)
                        }
                    });
                    if !stale {
                        s.forge.controls.env_drag = Some(drag);
                    }
                }
                Phase::Up => {
                    if let Some(drag) = s.forge.controls.env_drag.take() {
                        let cancelled = d.cancelled();
                        edit(s, target, move |draft| {
                            if cancelled {
                                drag.cancel(draft).map(|_| ())
                            } else {
                                drag.commit(draft).map(|_| ())
                            }
                        });
                        tx.instant();
                    }
                }
            }
        })
}

/// The canonical preview plus its direct-manipulation landmarks, with the
/// sustain hold region shaded so the cycle reads as gate-on, hold, gate-off
/// rather than a bare line.
fn preview_strip(
    view: &rizz_vm::forge::envelope::EnvelopeAdsrPreviewView,
    target: Target,
    n: usize,
    t: Tokens,
) -> El {
    let width = view.bounds.width;
    let height = view.bounds.height;
    let mut shape = Shape::new().rect([0., 0., width, height], t.text.alpha(0.16));
    shape = shape.rect([0., height * 0.5 - 0.5, width, 1.], t.text.alpha(0.4));
    // Sustain hold region: the level the gate carries between decay end and
    // gate off, shaded under the curve.
    let sx = view.sustain_start_x * width;
    let ex = view.sustain_end_x * width;
    if ex > sx {
        let sy = height - view.sustain_level.clamp(0., 1.) * (height - 4.) - 2.;
        shape = shape.rect(
            [sx, sy, (ex - sx).max(1.), height - sy],
            t.accent.alpha(0.12),
        );
    }
    if view.samples.len() >= 2 {
        let last = view.samples.len() - 1;
        let points: Vec<[f32; 2]> = view
            .samples
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                [
                    i as f32 / last as f32 * width,
                    height - v.clamp(0., 1.) * (height - 4.) - 2.,
                ]
            })
            .collect();
        shape = shape.stroke(points, 1.6, t.accent);
    }
    let base = canvas(shape.view_box(width, height)).size(width, height);
    let y = |level: f32| height - level.clamp(0., 1.) * (height - 4.) - 2.;
    let mut out = el()
        .size(width, height)
        .key(format!("forge-adsr{n}-preview"))
        .label(view.accessibility_label.clone())
        .help(view.accessibility_help.clone())
        .child(base.a11y_hidden());
    for layout in view.handles {
        out = out.child(handle(
            target,
            layout.handle,
            n,
            HandleGeom {
                cx: layout.x * width,
                cy: y(layout.level),
                width,
                strip_h: height,
                total_s: view.total_seconds,
            },
            t,
        ));
    }
    out
}

/// The retrigger choice lane: discrete stepping with the patch/DSP choice
/// names verbatim, because hosts must not invent aliases or parameter IDs.
fn retrigger_lane(
    draft: &Draft,
    view: &rizz_vm::forge::envelope::EnvelopeAdsrChoiceView,
    t: Tokens,
    cursor: Option<Cursor>,
    dock: &Dock,
) -> El {
    let target = draft.target();
    // The canonical key is a fixed static string per envelope; copying it
    // into the closures keeps them `Copy` so every input handler can fan out
    // the same step like the rotary lanes do.
    let key: &'static str = match view.key.as_str() {
        "env1.retrigger" => "env1.retrigger",
        "env2.retrigger" => "env2.retrigger",
        "env3.retrigger" => "env3.retrigger",
        _ => "env1.retrigger",
    };
    let step = move |s: &mut Studio, delta: f64| {
        edit(s, target, move |draft| {
            let control =
                ScalarControl::bind(draft, key).ok_or("Missing Forge retrigger control")?;
            let gesture = control.step_gesture(delta, false);
            control.apply(draft, gesture)?;
            Ok(())
        });
    };
    let elem_key = format!("forge-deep-{}", view.key);
    let face = row()
        .center_y()
        .gap(4.)
        .key(elem_key.clone())
        .role("slider")
        .label(view.accessibility_label.clone())
        .a11y_value(view.accessibility_value.clone())
        .help(format!(
            "{} Page Up/Down selects a control. Arrows step the choice.",
            view.accessibility_help
        ))
        .child(text("‹").font(LABEL).color(t.accent))
        .child(
            text(&view.value)
                .font(NUMBER)
                .color(t.text)
                .max_lines(1)
                .key(format!("{elem_key}-value")),
        )
        .child(text("›").font(LABEL).color(t.accent));
    let Some(cursor) = cursor else {
        return face.disabled(true);
    };
    let face = face
        .focus_ring(2., 1., t.text)
        .on_step(move |s: &mut Studio, delta, _| step(s, delta as f64))
        .on_key_preview(move |s: &mut Studio, ev, tx| {
            if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
                return false;
            }
            match ev.key {
                rune::Key::PageUp => cursor.move_by(s, tx, -1),
                rune::Key::PageDown => cursor.move_by(s, tx, 1),
                rune::Key::Left | rune::Key::Down => step(s, -1.),
                rune::Key::Right | rune::Key::Up => step(s, 1.),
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
        Gesture::Step(delta) => step(s, f64::from(delta)),
        Gesture::Page(delta) => cursor.move_by(s, tx, delta),
        _ => (),
    })
}

/// The cohesive ADSR section for envelope `n`, replacing the generic paged
/// grid for envelope groups. Every readout, caption, focus stop and drag
/// landmark is the shared view's; this host code owns only layout flow,
/// rasterization and input routing.
pub(super) fn view(
    s: &Studio,
    draft: &Draft,
    n: usize,
    t: Tokens,
    w: f32,
    enabled: bool,
    dock: &Dock,
) -> El {
    let width = w.max(280.);
    let height = envelope_adsr_required_height(width < ENVELOPE_ADSR_COMPACT_WIDTH);
    let Ok(view) = envelope_adsr_view(draft, n, width, height) else {
        return text("Envelope section unavailable")
            .font(LABEL)
            .color(t.secondary)
            .key("forge-adsr-error");
    };
    let state = &s.forge.controls;
    let target = draft.target();

    let title = text(view.title.clone())
        .font(LABEL)
        .color(t.accent)
        .key(format!("forge-adsr{n}-title"));
    let status = text(view.status_text.clone())
        .font(CAPTION)
        .color(t.secondary)
        .max_lines(1)
        .key(format!("forge-adsr{n}-status"))
        .label(view.accessibility_status.clone());
    let strip = preview_strip(&view.preview, target, n, t);

    let lane = |cv: &rizz_vm::forge::envelope::EnvelopeAdsrScalarView| -> El {
        let Some(d) = descriptor(&cv.key) else {
            return el().key(format!("forge-adsr-missing-{}", cv.key));
        };
        // Canonical focus order is descriptor order in the section table, so
        // the roving grid cursor indexes stay honest across both renderings.
        let index = cv.focus_order - 1;
        let cursor = enabled.then_some(Cursor {
            section: state.group,
            index,
            selected: index == state.anchor,
        });
        let entry = state
            .entry
            .as_ref()
            .filter(|(key, _)| *key == d.key)
            .map(|(_, edit)| edit);
        tile(
            draft,
            d,
            t,
            cv.bounds.width,
            cv.bounds.height,
            cursor,
            entry,
            dock,
        )
        .key(format!("forge-tile-{}", d.key))
    };

    let mut adsr_row = row()
        .gap(rizz_vm::forge::control::ROTARY_CONTROL_FLOW_SPACING)
        .key("forge-adsr-lanes");
    for cv in &view.adsr_controls {
        adsr_row = adsr_row.child(lane(cv));
    }
    let mut curve_row = row()
        .gap(ENVELOPE_ADSR_CURVE_SPACING)
        .key("forge-adsr-curve-lanes");
    for cv in &view.curve_controls {
        curve_row = curve_row.child(lane(cv));
    }

    let retrig = row()
        .center_y()
        .gap(8.)
        .key("forge-adsr-retrigger")
        .child(text("Retrigger").font(CAPTION).color(t.secondary))
        .child(retrigger_lane(
            draft,
            &view.retrigger,
            t,
            enabled.then_some(Cursor {
                section: state.group,
                index: 7,
                selected: state.anchor == 7,
            }),
            dock,
        ))
        .child(
            text(view.retrigger_text.clone())
                .font(CAPTION)
                .color(t.secondary)
                .max_lines(1),
        );

    col()
        .key(format!("forge-adsr{n}"))
        .size(width, height)
        .gap(ENVELOPE_ADSR_SPACING)
        .child(title)
        .child(strip)
        .child(status)
        .child(adsr_row)
        .child(el().h(ENVELOPE_ADSR_SPACING))
        .child(curve_row)
        .child(el().h(ENVELOPE_ADSR_SPACING))
        .child(retrig)
}
