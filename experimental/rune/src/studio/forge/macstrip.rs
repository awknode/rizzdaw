//! Cohesive performance macro strip: the shared host-neutral contract
//! rendered with Rune chrome. Lane state, mapping summaries, endpoint math
//! and focus order come from `rizz_vm::forge::macro_strip`; layout flow,
//! pixels, input routing and scrolling stay host-owned here.
use super::super::Studio;
use super::controls::{Cursor, tile};
use super::dock::Dock;
use rizz_dsp::forge::params::{DESCRIPTORS, Descriptor};
use rizz_vm::forge::Draft;
use rizz_vm::forge::control::ROTARY_CONTROL_FLOW_SPACING;
use rizz_vm::forge::macro_strip::{
    MACRO_STRIP_COMPACT_WIDTH, MACRO_STRIP_SPACING, MacroStripItemView,
    macro_strip_required_height, macro_strip_view,
};
use rizzdaw_rune::design::{CAPTION, LABEL, Tokens};
use rune::{El, col, row, text};

/// Deep-editor group 16 is the performance macros section, matching the
/// canonical section ordering the pager already uses.
pub(super) fn macro_section(section: usize) -> bool {
    section == 16
}

/// Height the sound page must allocate for the cohesive macro strip at this
/// width, including the pager navigation row the host adds above the
/// canonical section content.
pub(super) fn required_height(width: f32) -> f32 {
    let strip = macro_strip_required_height(width).unwrap_or(300.);
    28. + 6. + strip
}

fn descriptor(key: &str) -> Option<&'static Descriptor> {
    DESCRIPTORS.iter().find(|d| d.key == key)
}

/// One macro lane: the canonical rotary control above its read-only mapping
/// detail. The detail text is patch topology feedback, never part of the
/// scalar hit target — exactly as the shared hit-geometry contract requires.
fn item(
    s: &Studio,
    draft: &Draft,
    view: &MacroStripItemView,
    compact: bool,
    t: Tokens,
    enabled: bool,
    dock: &Dock,
) -> El {
    let state = &s.forge.controls;
    let Some(d) = descriptor(&view.key) else {
        return text("macro lane unavailable")
            .font(CAPTION)
            .color(t.secondary)
            .key(format!("forge-macro-missing-{}", view.index + 1));
    };
    let index = view.focus_order - 1;
    let cursor = enabled.then_some(Cursor {
        section: state.group,
        index,
        selected: index == state.anchor,
        active: true,
    });
    let entry = state
        .entry
        .as_ref()
        .filter(|(key, _)| *key == d.key)
        .map(|(_, edit)| edit);
    let width = if compact { 136. } else { 144. };
    let rotary = tile(draft, d, &view.caption, t, width, 98., cursor, entry, dock)
        .key(format!("forge-tile-{}", d.key));

    let mut detail = col()
        .gap(1.)
        .key(format!("forge-macro-detail-{}", view.index + 1))
        .label(view.accessibility_label.clone());
    let state_color = if view.unmapped { t.secondary } else { t.accent };
    detail = detail.child(
        text(view.state_text.clone())
            .font(CAPTION)
            .color(state_color)
            .max_lines(1)
            .key(format!("forge-macro-state-{}", view.index + 1)),
    );
    for (line_index, line) in view.summary_lines.iter().enumerate() {
        let text_line = if compact {
            view.routes
                .get(line_index)
                .map(|r| r.compact_summary.clone())
                .unwrap_or_else(|| line.clone())
        } else {
            line.clone()
        };
        detail = detail.child(
            text(text_line)
                .font(CAPTION)
                .color(t.secondary)
                .max_lines(1)
                .key(format!("forge-macro-{}-route-{line_index}", view.index + 1)),
        );
    }

    col()
        .gap(2.)
        .key(format!("forge-macro-item-{}", view.index + 1))
        .child(rotary)
        .child(detail)
}

/// Render the cohesive macro strip at width `w`. The eight canonical lanes
/// flow in rows; unmapped lanes stay fully operable because editing prepares
/// patch state even before a matrix route exists.
pub(super) fn view(s: &Studio, draft: &Draft, t: Tokens, w: f32, enabled: bool, dock: &Dock) -> El {
    let width = w.max(280.);
    let compact = width < MACRO_STRIP_COMPACT_WIDTH;
    let height = macro_strip_required_height(width).unwrap_or(300.);
    let Ok(view) = macro_strip_view(draft, width, height) else {
        return text("Macro strip unavailable")
            .font(LABEL)
            .color(t.secondary)
            .key("forge-macro-error");
    };
    let title = text("Performance macros")
        .font(LABEL)
        .color(t.accent)
        .key("forge-macro-title");
    let status = text(if compact {
        "Macro lanes · compact strip"
    } else {
        "Macro lanes · every matrix source and via use shown per lane"
    })
    .font(CAPTION)
    .color(t.secondary)
    .max_lines(1)
    .key("forge-macro-status");

    let per_row = if compact { 2 } else { 4 };
    let mut strip = col().gap(MACRO_STRIP_SPACING);
    let mut current = row().gap(ROTARY_CONTROL_FLOW_SPACING);
    let mut count = 0;
    for item_view in &view.items {
        if count == per_row {
            strip = strip.child(current);
            current = row().gap(ROTARY_CONTROL_FLOW_SPACING);
            count = 0;
        }
        current = current.child(item(s, draft, item_view, compact, t, enabled, dock));
        count += 1;
    }
    if count > 0 {
        strip = strip.child(current);
    }

    col()
        .key("forge-macrostrip")
        .size(width, height)
        .gap(MACRO_STRIP_SPACING)
        .child(title)
        .child(status)
        .child(strip)
}
