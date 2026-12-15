//! Resolve the current hover/focus only after all device rows have painted.
use crate::{views::devices::DeviceCardData, vm::help};
use egui::{Context, Id, Key, Modifiers, Response};
use rizz_core::BuiltinKind;
use std::time::Duration;

#[derive(Clone)]
struct Target {
    id: Id,
    layer: egui::LayerId,
    rect: egui::Rect,
    kind: BuiltinKind,
    key: &'static str,
    value: f32,
    hovered: bool,
    frame: u64,
}

fn slot(ctx: &Context) -> Id {
    Id::unique(("device help", ctx.viewport_id()))
}

pub(crate) fn register(r: &Response, d: &DeviceCardData, key: &'static str, value: f32) {
    if !(r.hovered() || r.has_focus()) || !r.enabled() {
        return;
    }
    let Some(kind) = BuiltinKind::from_type_str(&d.type_id) else {
        return;
    };
    let ctx = &r.ctx;
    let slot = slot(ctx);
    let frame = ctx.cumulative_pass_nr();
    let target = Target {
        id: r.id.with((d.id, key)),
        layer: r.layer_id,
        rect: r.rect,
        kind,
        key,
        value,
        hovered: r.hovered(),
        frame,
    };
    ctx.data_mut(|m| {
        if target.hovered
            || !m
                .get_temp::<Target>(slot)
                .is_some_and(|t| t.frame == frame && t.hovered)
        {
            m.insert_temp(slot, target);
        }
    });
}

fn section(anchor: &str) -> Option<&'static str> {
    let (path, slug) = anchor.split_once('#')?;
    let doc = match path {
        "docs/sound.md" => include_str!("../../../../docs/sound.md"),
        "docs/sound-color.md" => include_str!("../../../../docs/sound-color.md"),
        "docs/sound-space.md" => include_str!("../../../../docs/sound-space.md"),
        "docs/sound-eq.md" => include_str!("../../../../docs/sound-eq.md"),
        "docs/sound-bass.md" => include_str!("../../../../docs/sound-bass.md"),
        "docs/sound-dynamics.md" => include_str!("../../../../docs/sound-dynamics.md"),
        _ => return None,
    };
    doc.split("\n## ").find(|part| {
        part.lines().next().is_some_and(|title| {
            title
                .trim_start_matches("# ")
                .to_ascii_lowercase()
                .replace(',', "")
                .replace(' ', "-")
                == slug
        })
    })
}

pub(super) fn finish(ctx: &Context, blocked: bool) {
    let id = slot(ctx);
    let timer = id.with("timer");
    let guide = id.with("guide");
    if blocked
        || ctx.text_edit_focused()
        || ctx.any_popup_open()
        || egui::Popup::is_any_open(ctx)
        || ctx.memory(|m| m.top_modal_layer().is_some())
        || !ctx.input(|i| i.focused)
    {
        ctx.data_mut(|m| m.remove::<(Id, f64)>(timer));
        return;
    }
    let frame = ctx.cumulative_pass_nr();
    let target = ctx
        .data(|m| m.get_temp::<Target>(id))
        .filter(|t| t.frame == frame);
    let now = ctx.input(|i| i.time);
    let hover = target
        .as_ref()
        .filter(|t| t.hovered && !ctx.input(|i| i.pointer.any_down()));
    let elapsed = ctx.data_mut(|m| {
        let Some(t) = hover else {
            m.remove::<(Id, f64)>(timer);
            return Duration::ZERO;
        };
        let start = m
            .get_temp::<(Id, f64)>(timer)
            .filter(|(key, _)| *key == t.id)
            .map_or(now, |v| v.1);
        m.insert_temp(timer, (t.id, start));
        Duration::from_secs_f64((now - start).max(0.))
    });
    if let Some(t) = target.as_ref()
        && ctx.input(|i| i.key_pressed(Key::F1) && i.modifiers.is_none())
        && let Some(card) = help::card(t.kind, t.key, t.value)
        && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1))
    {
        ctx.data_mut(|m| m.insert_temp(guide, card.anchor));
    }
    if let Some(anchor) = ctx.data(|m| m.get_temp::<&'static str>(guide))
        && let Some(text) = section(anchor)
    {
        let mut open = true;
        egui::Window::new("Sound guide")
            .id(guide)
            .open(&mut open)
            .vscroll(true)
            .default_width(430.)
            .show(ctx, |ui| {
                ui.small(anchor);
                let (title, body) = text.split_once('\n').unwrap_or((text, ""));
                ui.heading(title.trim_start_matches("# "));
                ui.label(body.trim().replace("**", ""));
            });
        if !open {
            ctx.data_mut(|m| m.remove::<&'static str>(guide));
        }
    } else if let Some(t) = hover {
        if elapsed < help::HOVER_DELAY {
            ctx.request_repaint_after(help::HOVER_DELAY - elapsed);
            return;
        }
        if let Some(card) = help::hover(t.kind, t.key, t.value, elapsed) {
            egui::Tooltip::always_open(ctx.clone(), t.layer, t.id, t.rect).show(|ui| {
                ui.strong(format!("{} · {}", card.device, card.name));
                ui.label(format!("{}   ({})", card.value, card.range));
                ui.label(card.explanation);
                ui.label(format!("Try: {}", card.tip));
                ui.small("F1 · Sound guide");
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};
    #[test]
    fn every_registered_anchor_resolves_offline() {
        for k in rizz_dsp::available_builtins() {
            let p = &rizz_dsp::builtin_params(k)[0];
            let c = help::card(k, p.key, p.default).unwrap();
            assert!(section(c.anchor).is_some(), "{}", c.anchor);
        }
    }
    #[test]
    fn delayed_card_and_blocked_then_active_f1() {
        let d = DeviceCardData::builtin(rizz_core::DeviceId::new(), BuiltinKind::Pump, &[]);
        let mut h = Harness::builder()
            .with_step_dt(0.1)
            .with_size(egui::vec2(800., 600.))
            .with_context_setup(crate::theme::install)
            .build_ui_state(
                move |ui, blocked| {
                    let r = ui.button("Depth");
                    register(&r, &d, "depth", 25.);
                    finish(ui.ctx(), *blocked);
                },
                false,
            );
        h.get_by_label("Depth").hover();
        h.run_steps(4);
        assert!(h.query_by_label("F1 · Sound guide").is_none());
        h.run_steps(6);
        assert!(h.query_by_label("F1 · Sound guide").is_some());
        *h.state_mut() = true;
        h.key_press(Key::F1);
        h.run_steps(4);
        assert!(h.query_by_label("docs/sound-bass.md#pump").is_none());
        *h.state_mut() = false;
        h.key_press(Key::F1);
        h.run_steps(4);
        assert!(h.query_by_label("docs/sound-bass.md#pump").is_some());
    }
}
