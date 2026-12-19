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
    VOICE_SECTION_SPACING, VoiceChoiceView, VoiceControlActivity, VoiceScalarView,
    voice_section_required_height, voice_section_view,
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
/// keyboard-reachable in canonical order for inspection, but render dimmed
/// and cannot change their latent patch state.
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
    // A latent lane keeps its place in the focus order, but the shared
    // contract disables all mutations independently of the editor's state.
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
    let mut body = col()
        .size(w, contract_height + TITLE_BLOCK)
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
    // The shared frame owns wrapping and item positions. Build both lane
    // kinds in focus order so registration in the dock follows it too.
    let choice_item = |lane: &VoiceChoiceView| {
        let lane_el = choice(
            lane,
            target,
            cursor(lane.focus_order, lane.enabled),
            t,
            dock,
        );
        col()
            .size(lane.bounds.width, lane.bounds.height)
            .gap(2.)
            .child(
                text(lane.caption.clone())
                    .font(CAPTION)
                    .color(t.secondary)
                    .max_lines(1),
            )
            .child(lane_el)
            .key(format!("forge-voice-item-{}", lane.key))
            .absolute(lane.bounds.x, lane.bounds.y)
    };
    let scalar_item = |lane: &VoiceScalarView| {
        let Some(d) = descriptor(&lane.key) else {
            return el().key(format!("forge-voice-missing-{}", lane.key));
        };
        let mut tile_el = tile(
            draft,
            d,
            &lane.caption,
            t,
            lane.bounds.width,
            lane.bounds.height,
            cursor(lane.focus_order, lane.enabled),
            state,
            dock,
        )
        .key(format!("forge-tile-{}", d.key));
        if lane.activity == VoiceControlActivity::Inactive {
            tile_el = tile_el.opacity(0.45).help(format!(
                "{} Currently {}.",
                lane.accessibility_help, lane.activity_text
            ));
        }
        el().key(format!("forge-voice-item-{}", lane.key))
            .size(lane.bounds.width, lane.bounds.height)
            .child(tile_el)
            .absolute(lane.bounds.x, lane.bounds.y)
    };
    let area = el()
        .size(w, contract_height)
        .key("forge-voice-items")
        .child(choice_item(&view.mode))
        .child(scalar_item(&view.polyphony))
        .child(choice_item(&view.routing))
        .child(scalar_item(&view.glide_time))
        .child(choice_item(&view.glide_trigger))
        .child(choice_item(&view.glide_type))
        .child(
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
