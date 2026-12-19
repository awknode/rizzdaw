//! Cohesive filter-response section: the shared host-neutral contract
//! rendered with Rune chrome. Status copy, focus order, preview geometry,
//! samples and drag transactions come from `rizz_vm::forge::filter`; layout
//! flow, pixels, input routing and scrolling stay host-owned here.
use super::super::Studio;
use super::controls::{Cursor, tile};
use super::dock::Dock;
use super::{cohesive, edit};
use rizz_dsp::forge::params::{DESCRIPTORS, Descriptor};
use rizz_vm::forge::filter::{
    FILTER_RESPONSE_COMPACT_WIDTH, FILTER_RESPONSE_CONTROL_PAIR_SPACING, FILTER_RESPONSE_SPACING,
    FilterDrag, filter_response_required_height, filter_response_view,
};
use rizz_vm::forge::{Draft, Target};
use rizzdaw_rune::design::{CAPTION, LABEL, Tokens};
use rune::{El, Phase, Shape, canvas, col, el, row, text};

/// Deep-editor group indexes 3..=4 are filters 1..=2, matching the canonical
/// section ordering the pager already uses.
pub(super) fn filter_number(section: usize) -> Option<usize> {
    (3..=4).contains(&section).then(|| section - 2)
}

/// Height the sound page must allocate for the cohesive section at this
/// width, including the pager navigation row the host adds above the
/// canonical section content and the supplementary non-response lanes below.
pub(super) fn required_height(width: f32) -> f32 {
    let compact = width < FILTER_RESPONSE_COMPACT_WIDTH;
    // Navigation, canonical section, and one supplementary rotary row for
    // the drive/vowel lanes the response contract does not cover.
    let rotary = if compact { 94. } else { 110. };
    28. + 6. + filter_response_required_height(compact) + FILTER_RESPONSE_SPACING + rotary
}

fn descriptor(key: &str) -> Option<&'static Descriptor> {
    DESCRIPTORS.iter().find(|d| d.key == key)
}

/// The canonical small-signal frequency response with its drag handle. The
/// frequency axis is logarithmic 20 Hz – 20 kHz and exactly shares cutoff's
/// normalized wire taper; samples are normalized into the visible ±36 dB
/// range with peak metadata distinguishing extreme cascade gain truthfully.
fn response_strip(
    view: &rizz_vm::forge::filter::FilterResponsePreviewView,
    target: Target,
    n: usize,
    t: Tokens,
) -> El {
    let width = view.bounds.width;
    let height = view.bounds.height;
    let mut shape = Shape::new().rect([0., 0., width, height], t.text.alpha(0.16));
    // Center line: 0 dB, the unity reference for the bipolar gain curve.
    shape = shape.rect([0., height * 0.5 - 0.5, width, 1.], t.text.alpha(0.4));
    if view.samples.len() >= 2 {
        let last = view.samples.len() - 1;
        let points: Vec<[f32; 2]> = view
            .samples
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                [
                    i as f32 / last as f32 * width,
                    height * 0.5 - v.clamp(-1., 1.) * height * 0.46,
                ]
            })
            .collect();
        shape = shape.stroke(points, 1.6, t.accent);
    }
    let base = canvas(shape.view_box(width, height)).size(width, height);
    let mut out = el()
        .size(width, height)
        .key(format!("forge-filter{n}-response"))
        .label(view.accessibility_label.clone())
        .help(view.accessibility_help.clone())
        .child(base.a11y_hidden());
    if view.direct_manipulation_enabled {
        // The handle rides the response at cutoff x; vertical position is
        // host-owned visual feedback of normalized resonance, since response
        // gain depends on mode, cascade, drive and frequency.
        let cx = view.cutoff_x.clamp(0., 1.) * width;
        let cy = height * 0.5 - (view.resonance.clamp(0., 1.) * 2. - 1.) * height * 0.46;
        out = out.child(drag_handle(target, n, cx, cy, width, height, t));
    }
    out
}

/// The one direct-manipulation junction on the response: horizontal travel
/// is normalized movement on the canonical log-frequency axis, vertical is
/// normalized resonance amount. Pointer-only per the shared contract.
fn drag_handle(
    target: Target,
    n: usize,
    cx: f32,
    cy: f32,
    width: f32,
    height: f32,
    t: Tokens,
) -> El {
    let dot = el().size(7., 7.).radius(3.5).fill(t.text).child(
        el().size(5., 5.)
            .radius(2.5)
            .fill(t.accent)
            .absolute(1., 1.),
    );
    el().key(format!("forge-filter{n}-handle"))
        .label("Drag cutoff frequency and resonance")
        .help("Drag horizontally for cutoff, vertically for resonance. Escape cancels the drag.")
        .size(18., 18.)
        .absolute(cx - 9., cy - 9.)
        .center()
        .cursor(rune::Cursor::Grab)
        .child(dot.a11y_hidden())
        .on_drag(move |s: &mut Studio, d, tx| {
            match d.phase {
                Phase::Down => {
                    s.forge.controls.filter_drag = s
                        .forge
                        .editor
                        .as_ref()
                        .filter(|e| e.writable(s, target))
                        .and_then(|e| FilterDrag::begin(&e.draft, n));
                }
                Phase::Move => {
                    let Some(mut drag) = s.forge.controls.filter_drag.take() else {
                        return;
                    };
                    // Horizontal travel is normalized across the strip width;
                    // vertical is normalized resonance across the strip
                    // height, positive upward.
                    let x = d.dx / width.max(1.);
                    let y = -d.dy / height.max(1.);
                    let x = if x.is_finite() { x } else { 0. } as f64;
                    let y = if y.is_finite() { y } else { 0. } as f64;
                    let mut stale = false;
                    edit(s, target, |draft| match drag.change(draft, x, y) {
                        Ok(_) => Ok(()),
                        Err(e) => {
                            stale = true;
                            Err(e)
                        }
                    });
                    if !stale {
                        s.forge.controls.filter_drag = Some(drag);
                    }
                }
                Phase::Up => {
                    if let Some(drag) = s.forge.controls.filter_drag.take() {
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

fn static_key(key: &str) -> &'static str {
    match key {
        "filter1.mode" => "filter1.mode",
        "filter1.cascade" => "filter1.cascade",
        "filter1.negative" => "filter1.negative",
        "filter2.mode" => "filter2.mode",
        "filter2.cascade" => "filter2.cascade",
        "filter2.negative" => "filter2.negative",
        _ => "filter1.mode",
    }
}

/// The cohesive filter-response section for filter `n`. Canonical lanes are
/// the shared view's; the supplementary drive/vowel lanes of the filter
/// group the contract does not cover keep their rotary tiles below, in the
/// same roving keyboard order.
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
    let compact = width < FILTER_RESPONSE_COMPACT_WIDTH;
    let height = filter_response_required_height(compact);
    let Ok(view) = filter_response_view(draft, n, width, height) else {
        return text("Filter section unavailable")
            .font(LABEL)
            .color(t.secondary)
            .key("forge-filter-error");
    };
    let state = &s.forge.controls;
    let target = draft.target();

    let lane_cursor = |index: usize| {
        enabled.then_some(Cursor {
            section: state.group,
            index,
            selected: index == state.anchor,
            active: true,
        })
    };

    let title = text(view.title.clone())
        .font(LABEL)
        .color(t.accent)
        .key(format!("forge-filter{n}-title"));
    let status = text(view.status_text.clone())
        .font(CAPTION)
        .color(t.secondary)
        .max_lines(1)
        .key(format!("forge-filter{n}-status"))
        .label(view.accessibility_status.clone());

    // Choice lanes: mode, then the cascade/negative boolean lanes. Compact
    // layouts stack the lanes in two rows per the shared frame; expanded
    // keeps one row.
    let lane_h = rizz_vm::forge::filter::FILTER_RESPONSE_CHOICE_HEIGHT;
    let choice_row = |cv: &rizz_vm::forge::filter::FilterResponseChoiceView| {
        row()
            .center_y()
            .gap(8.)
            .child(
                text(cv.caption.clone())
                    .font(CAPTION)
                    .color(t.secondary)
                    .w(106.),
            )
            .child(cohesive::choice_lane(
                target,
                static_key(&cv.key),
                cohesive::LaneText {
                    label: cv.accessibility_label.clone(),
                    value: cv.accessibility_value.clone(),
                    help: cv.accessibility_help.clone(),
                    value_text: cv.value.clone(),
                },
                lane_cursor(cv.focus_order - 1),
                t,
                dock,
            ))
            .size(width, lane_h)
    };
    let toggle_row = |tv: &rizz_vm::forge::filter::FilterResponseToggleView| {
        row()
            .center_y()
            .gap(8.)
            .child(
                text(tv.caption.clone())
                    .font(CAPTION)
                    .color(t.secondary)
                    .w(106.),
            )
            .child(cohesive::toggle_lane(
                target,
                static_key(&tv.key),
                cohesive::LaneText {
                    label: tv.accessibility_label.clone(),
                    value: tv.accessibility_value.clone(),
                    help: tv.accessibility_help.clone(),
                    value_text: tv.value_text.clone(),
                },
                lane_cursor(tv.focus_order - 1),
                t,
                dock,
            ))
            .size(width, lane_h)
    };

    let strip = response_strip(&view.preview, target, n, t);
    let axis = text(view.axis_text.clone())
        .font(CAPTION)
        .color(t.secondary)
        .max_lines(1)
        .key(format!("forge-filter{n}-axis"));
    let gain = text(view.gain_text.clone())
        .font(CAPTION)
        .color(t.secondary)
        .max_lines(1)
        .key(format!("forge-filter{n}-gain"));

    let rotary = |cv: &rizz_vm::forge::filter::FilterResponseScalarView| -> El {
        let Some(d) = descriptor(&cv.key) else {
            return el().key(format!("forge-filter-missing-{}", cv.key));
        };
        let entry = state
            .entry
            .as_ref()
            .filter(|(key, _)| *key == d.key)
            .map(|(_, edit)| edit);
        tile(
            draft,
            d,
            &cv.caption,
            t,
            cv.bounds.width,
            cv.bounds.height,
            lane_cursor(cv.focus_order - 1),
            entry,
            dock,
        )
        .key(format!("forge-tile-{}", d.key))
    };
    let pair = row()
        .gap(FILTER_RESPONSE_CONTROL_PAIR_SPACING)
        .key(format!("forge-filter{n}-pair"))
        .child(rotary(&view.cutoff))
        .child(rotary(&view.resonance));

    // Supplementary group lanes the response contract does not cover: drive
    // and vowel keep the same rotary tiles in focus order after the five
    // canonical stops.
    let mut supplementary = row()
        .gap(FILTER_RESPONSE_CONTROL_PAIR_SPACING)
        .key(format!("forge-filter{n}-supplementary"));
    for suffix in [".drive", ".vowel"] {
        let full = format!("filter{n}{suffix}");
        if let Some(d) = descriptor(&full) {
            let index = super::controls::ordered_items(state.group)
                .iter()
                .position(|item| item.key == d.key)
                .unwrap_or(0);
            let entry = state
                .entry
                .as_ref()
                .filter(|(key, _)| *key == d.key)
                .map(|(_, edit)| edit);
            let size = if compact { 60. } else { 76. };
            let h = if compact { 94. } else { 110. };
            supplementary = supplementary.child(
                tile(
                    draft,
                    d,
                    &super::controls::concise_caption(d.key),
                    t,
                    size,
                    h,
                    lane_cursor(index),
                    entry,
                    dock,
                )
                .key(format!("forge-tile-{}", d.key)),
            );
        }
    }

    col()
        .key(format!("forge-filter{n}"))
        .size(
            width,
            height + FILTER_RESPONSE_SPACING + if compact { 94. } else { 110. },
        )
        .gap(FILTER_RESPONSE_SPACING)
        .child(title)
        .child(status)
        .child(choice_row(&view.mode))
        .child(toggle_row(&view.cascade))
        .child(toggle_row(&view.negative))
        .child(strip)
        .child(axis)
        .child(gain)
        .child(pair)
        .child(el().h(FILTER_RESPONSE_SPACING))
        .child(supplementary)
}
