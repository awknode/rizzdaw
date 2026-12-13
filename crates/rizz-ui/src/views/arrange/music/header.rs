//! Purely visual source marks. All input still belongs to the clip and its grips.

use egui::{Color32, Painter, Rect, Response, pos2, vec2};

use crate::model::visual::Music;
use crate::theme::{BG, TEXT};

pub(in super::super) fn description(music: &Music) -> String {
    match music {
        Music::Roll { notes, tone } => format!(
            "MIDI piano roll · {tone} · {} {} in source\nClick to open in Studio",
            notes.len(),
            if notes.len() == 1 { "note" } else { "notes" }
        ),
        Music::Rhythm { rows, swing } => format!(
            "Drums · {} pads × {} steps · {swing}% swing\nClick to open in Studio",
            rows.len(),
            rows.first().map_or(0, Vec::len)
        ),
        Music::Beat { steps, swing } => {
            let hits = steps.iter().flatten().filter(|&&v| v > 0).count();
            let unit = if hits == 1 { "hit" } else { "hits" };
            format!(
                "Drums · 4 pads × 16 steps · {hits} {unit} in source · {swing}% swing\nClick to open in Studio"
            )
        }
    }
}

pub(in super::super) fn hover(name: &str, music: &Music, zones: [(&Response, &str); 6]) {
    if let Some((zone, action)) = zones.into_iter().find(|(r, _)| r.hovered()) {
        zone.clone().on_hover_ui_at_pointer(|ui| {
            ui.strong(name);
            ui.label(format!("{} · Drag to {action}", description(music)));
        });
    }
}

// Keep at least the original 26 pt text minimum. If the title is already
// tight, try the other side of the grip; on tiny clips use just the icon.
fn position(head: Rect, lanes: Rect, title: &mut Option<Rect>) -> Option<Rect> {
    let space = head
        .shrink2(vec2(super::super::FADE_W, 0.))
        .intersect(lanes);
    if space.height() < 12. {
        return None;
    }
    let tight = title.is_none_or(|s| s.width() < 84.);
    let x = if head.width() <= 60. {
        if title.is_some() {
            return None;
        }
        head.center().x
    } else if tight
        && title.is_none_or(|s| s.left() > head.center().x)
        && space.left() + 16. <= head.center().x - 12.
    {
        space.left() + 8.
    } else if tight
        && title.is_none_or(|s| s.right() < head.center().x)
        && space.right() - 16. >= head.center().x + 12.
    {
        space.right() - 8.
    } else if let Some(slot) = title
        && slot.width() >= 46.
    {
        let left = slot.left();
        slot.set_left(left + 20.);
        left + 8.
    } else {
        return None;
    };
    let badge = Rect::from_center_size(pos2(x, head.center().y), vec2(14., 12.));
    space.contains_rect(badge).then_some(badge)
}

pub(in super::super) fn badge(
    tp: &Painter,
    music: &Music,
    head: Rect,
    lanes: Rect,
    title: &mut Option<Rect>,
    alpha: f32,
) {
    let Some(rect) = position(head, lanes, title) else {
        return;
    };
    tp.rect_filled(rect, 3., BG.gamma_multiply(0.78));
    let ink = TEXT.gamma_multiply(alpha);
    let mark = |x, y, w, color: Color32| {
        tp.rect_filled(
            Rect::from_min_size(rect.min + vec2(x, y), vec2(w, 2.)),
            0.,
            color,
        );
    };
    match music {
        Music::Roll { .. } => {
            mark(2., 8., 4., ink);
            mark(5., 5., 3., ink);
            mark(8., 2., 4., ink);
        }
        Music::Beat { .. } | Music::Rhythm { .. } => {
            for row in 0..3 {
                for col in 0..3 {
                    let lit = matches!((row, col), (0, 0 | 2) | (1, 1) | (2, 0));
                    mark(
                        2. + 4. * col as f32,
                        2. + 3. * row as f32,
                        2.,
                        if lit { ink } else { ink.gamma_multiply(0.35) },
                    );
                }
            }
        }
    }
}
