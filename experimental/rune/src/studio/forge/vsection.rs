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
    VOICE_SECTION_SPACING, VoiceChoiceView, VoiceControlActivity, voice_section_required_height,
    voice_section_view,
};
use rizz_vm::forge::{Draft, Target};
use rizzdaw_rune::design::{CAPTION, Tokens};
use rune::{El, col, el, text};

/// Deep-editor group 0 is the voice section, matching the canonical section
/// ordering the pager already uses.
pub(super) fn voice_section(section: usize) -> bool {
    section == 0
}

/// Host chrome above the shared frame: the section title line plus the
/// flow gap separating it from the contract area.
const TITLE_BLOCK: f32 = 18. + VOICE_SECTION_SPACING;

/// Height the sound page must allocate for the cohesive section at this
/// width, including the pager navigation row and section title the host
/// adds above the canonical frame content.
pub(super) fn required_height(width: f32) -> f32 {
    28. + 6. + TITLE_BLOCK + voice_section_required_height(width).unwrap_or(220.)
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
    let contract_height = voice_section_required_height(w).unwrap_or(220.);
    let view = match voice_section_view(draft, w, contract_height) {
        Ok(view) => view,
        Err(e) => {
            return col()
                .size(w, contract_height)
                .key("forge-voice")
                .child(text(e).font(CAPTION).color(t.secondary));
        }
    };
    let state = &s.forge.controls;
    let section = state.group;
    let target = draft.target();
    // Per-lane mutation state comes from the shared view: active lanes edit
    // exactly as before, while inactive lanes keep inspection focus and
    // navigation but swallow no input — the helpers gate every mutation
    // path on this flag.
    let cursor = |focus_order: usize, active: bool| {
        let index = focus_order - 1;
        if enabled {
            Some(Cursor {
                section,
                index,
                selected: state.anchor == index,
                active,
            })
        } else {
            None
        }
    };
    // Host chrome above the shared frame: the title line plus the flow gap.
    let total = contract_height + TITLE_BLOCK;
    let mut body = col()
        .size(w, total)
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
    // The shared frame owns item positions: every lane lands at its
    // contract x/y in canonical focus order, choices and scalars
    // interleaved exactly as width-dependent wrapping dictates. The host
    // owns only the interior of each item box.
    let mut area = el().size(w, contract_height).key("forge-voice-items");
    for (lane, order) in [
        (&view.mode, 1usize),
        (&view.routing, 3),
        (&view.glide_trigger, 5),
        (&view.glide_type, 6),
    ] {
        let lane_el = choice(lane, target, cursor(order, lane.enabled), t, dock);
        let captioned = col()
            .w(lane.bounds.width)
            .gap(2.)
            .child(
                text(lane.caption.clone())
                    .font(CAPTION)
                    .color(t.secondary)
                    .max_lines(1),
            )
            .child(lane_el);
        area = area.child(
            captioned
                .h(lane.bounds.height)
                .key(format!("forge-voice-item-{}", lane.key))
                .absolute(lane.bounds.x, lane.bounds.y),
        );
    }
    for (lane, order) in [(&view.polyphony, 2usize), (&view.glide_time, 4)] {
        let Some(d) = descriptor(&lane.key) else {
            continue;
        };
        let mut tile_el = tile(
            draft,
            d,
            &lane.caption,
            t,
            lane.bounds.width,
            lane.bounds.height,
            cursor(order, lane.enabled),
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
        area = area.child(
            el().key(format!("forge-voice-item-{}", lane.key))
                .size(lane.bounds.width, lane.bounds.height)
                .child(tile_el)
                .absolute(lane.bounds.x, lane.bounds.y),
        );
    }
    // The status line sits where the frame places it: the bottom strip of
    // the contract area, reading the whole behavior sentence in one glance.
    area = area.child(
        text(view.status_text.clone())
            .font(CAPTION)
            .color(t.secondary)
            .key("forge-voice-status")
            .label(view.accessibility_status.clone())
            .max_lines(1)
            .absolute(view.frame.status_bounds.x, view.frame.status_bounds.y),
    );
    body.child(area)
}
