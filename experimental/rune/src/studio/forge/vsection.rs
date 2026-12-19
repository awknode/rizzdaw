//! Cohesive voice, routing and glide section: the shared host-neutral
//! contract rendered with Rune chrome. Copy, focus order, lane activity —
//! including modulated zero-base glide eligibility — and geometry come from
//! `rizz_vm::forge::voice`; layout flow, pixels, input routing and scrolling
//! stay host-owned here.
use super::super::Studio;
use super::cohesive::{LaneText, choice_lane};
use super::controls::{Cursor, tile};
use super::dock::Dock;
use rizz_dsp::forge::params::{DESCRIPTORS, Descriptor};
use rizz_vm::forge::voice::{
    VOICE_SECTION_COMPACT_WIDTH, VOICE_SECTION_ITEM_SPACING, VOICE_SECTION_SPACING,
    VoiceChoiceView, VoiceControlActivity, voice_section_required_height, voice_section_view,
};
use rizz_vm::forge::{Draft, Target};
use rizzdaw_rune::design::{CAPTION, Tokens};
use rune::{El, col, row, text};

/// Deep-editor group 0 is the voice section, matching the canonical section
/// ordering the pager already uses.
pub(super) fn voice_section(section: usize) -> bool {
    section == 0
}

/// Height the sound page must allocate for the cohesive section at this
/// width, including the pager navigation row the host adds above the
/// canonical section content.
pub(super) fn required_height(width: f32) -> f32 {
    28. + 6. + voice_section_required_height(width).unwrap_or(220.)
}

fn descriptor(key: &str) -> Option<&'static Descriptor> {
    DESCRIPTORS.iter().find(|d| d.key == key)
}

/// One canonical choice lane (voice mode, filter routing, glide trigger or
/// glide type). Chrome, stepping and keyboard behaviour all come from the
/// shared cohesive helper: voice choices carry no per-option invariants, so
/// generic canonical stepping is exactly right. Inactive lanes stay
/// keyboard-reachable in canonical order — they hold latent patch state the
/// musician may preconfigure — but render dimmed with the reason, never
/// implying an audible effect.
fn choice(
    view: &VoiceChoiceView,
    target: Target,
    cursor: Option<Cursor>,
    t: Tokens,
    dock: &Dock,
) -> El {
    let key: &'static str = match view.key.as_str() {
        "mode" => "mode",
        "routing" => "routing",
        "glide.trigger" => "glide.trigger",
        _ => "glide.type",
    };
    let mut help = view.accessibility_help.clone();
    let lane = choice_lane(
        target,
        key,
        LaneText {
            label: view.accessibility_label.clone(),
            value: view.accessibility_value.clone(),
            help: std::mem::take(&mut help),
            value_text: view.value.clone(),
        },
        cursor,
        t,
        dock,
    );
    if view.activity == VoiceControlActivity::Inactive {
        lane.opacity(0.45)
    } else {
        lane
    }
}

pub(super) fn view(s: &Studio, draft: &Draft, t: Tokens, w: f32, enabled: bool, dock: &Dock) -> El {
    let compact = w < VOICE_SECTION_COMPACT_WIDTH;
    let height = voice_section_required_height(w).unwrap_or(220.);
    let view = match voice_section_view(draft, w, height) {
        Ok(view) => view,
        Err(e) => {
            return col()
                .size(w, height)
                .key("forge-voice")
                .child(text(e).font(CAPTION).color(t.secondary));
        }
    };
    let state = &s.forge.controls;
    let section = state.group;
    let target = draft.target();
    let cursor = |focus_order: usize| {
        let index = focus_order - 1;
        if enabled {
            Some(Cursor {
                section,
                index,
                selected: state.anchor == index,
            })
        } else {
            None
        }
    };
    let mut body = col()
        .size(w, height)
        .key("forge-voice")
        .role("group")
        .label("Voice mode, routing and glide")
        .gap(VOICE_SECTION_SPACING);
    body = body.child(
        text(view.title.clone())
            .font(CAPTION)
            .color(t.accent)
            .key("forge-voice-title"),
    );
    // Choice lanes in canonical focus order: mode, then routing, then the
    // glide behavior pair. Their widths come from the shared frame so
    // compact surfaces wrap exactly as the contract lays out.
    let lanes = [
        (&view.mode, 1usize),
        (&view.routing, 3),
        (&view.glide_trigger, 5),
        (&view.glide_type, 6),
    ];
    let mut choices = row().gap(VOICE_SECTION_ITEM_SPACING);
    let mut rows: Vec<El> = Vec::new();
    for (lane, order) in lanes {
        let lane_el = choice(lane, target, cursor(order), t, dock);
        let width = lane.bounds.width;
        let captioned = col()
            .w(width)
            .gap(2.)
            .child(
                text(lane.caption.clone())
                    .font(CAPTION)
                    .color(t.secondary)
                    .max_lines(1),
            )
            .child(lane_el);
        if compact {
            rows.push(captioned);
        } else {
            choices = choices.child(captioned);
        }
    }
    if compact {
        let mut grid = col().gap(VOICE_SECTION_SPACING);
        let mut current = row().gap(VOICE_SECTION_ITEM_SPACING);
        let mut count = 0;
        for captioned in rows {
            if count == 2 {
                grid = grid.child(current);
                current = row().gap(VOICE_SECTION_ITEM_SPACING);
                count = 0;
            }
            current = current.child(captioned);
            count += 1;
        }
        if count > 0 {
            grid = grid.child(current);
        }
        body = body.child(grid.key("forge-voice-choices"));
    } else {
        body = body.child(choices.key("forge-voice-choices"));
    }
    // Scalar lanes: polyphony and glide time as canonical rotary tiles in
    // focus order 2 and 4, dimmed with their reason while inactive.
    let mut scalars = row().gap(rizz_vm::forge::control::ROTARY_CONTROL_FLOW_SPACING);
    for (lane, order) in [(&view.polyphony, 2usize), (&view.glide_time, 4)] {
        let Some(d) = descriptor(&lane.key) else {
            continue;
        };
        let size = lane.bounds;
        let mut tile_el = tile(
            draft,
            d,
            &lane.caption,
            t,
            size.width,
            size.height,
            cursor(order),
            None,
            dock,
        )
        .key(format!("forge-tile-{}", d.key));
        if lane.activity == VoiceControlActivity::Inactive {
            tile_el = tile_el.opacity(0.45).help(format!(
                "{} Currently {}.",
                lane.accessibility_help, lane.activity_text
            ));
        }
        scalars = scalars.child(tile_el);
    }
    body = body.child(scalars.key("forge-voice-scalars"));
    // The status line closes the section, matching the shared frame's
    // bottom placement: it reads the whole behavior sentence — mode, voice
    // count, glide state — in one glance.
    body = body.child(
        text(view.status_text.clone())
            .font(CAPTION)
            .color(t.secondary)
            .key("forge-voice-status")
            .label(view.accessibility_status.clone()),
    );
    body
}
