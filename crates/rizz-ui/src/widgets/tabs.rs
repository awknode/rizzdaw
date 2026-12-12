//! Segmented tab control with an animated selection pill.

use egui::{Align2, Id, Pos2, Rect, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo};

use crate::theme::{
    self, ACCENT_A, BG, RADIUS_CONTROL, RAISED, STROKE, TEXT, TEXT_DIM, lerp_color,
};

/// Shows a segmented control. Returns `true` if the selection changed.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    let font = theme::medium(theme::FONT_SMALL + 1.0);
    let widths: Vec<f32> = options
        .iter()
        .map(|(_, l)| {
            ui.painter()
                .layout_no_wrap((*l).to_owned(), font.clone(), TEXT)
                .size()
                .x
                + 20.0
        })
        .collect();
    let total: f32 = widths.iter().sum::<f32>() + 4.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total, 26.0), Sense::hover());
    let id = ui.make_persistent_id(id_salt);
    let p = ui.painter().clone();
    p.rect(
        rect,
        RADIUS_CONTROL,
        BG,
        Stroke::new(1.0, STROKE),
        StrokeKind::Inside,
    );
    let mut x = rect.left() + 2.0;
    let mut changed = false;
    let mut sel_x = (x, widths.first().copied().unwrap_or(0.0));
    let mut rects = Vec::new();
    for ((v, _), w) in options.iter().zip(&widths) {
        let r = Rect::from_min_size(
            Pos2::new(x, rect.top() + 2.0),
            Vec2::new(*w, rect.height() - 4.0),
        );
        if *v == *value {
            sel_x = (x, *w);
        }
        rects.push(r);
        x += w;
    }
    // Animated pill.
    let ax = theme::animate(ui.ctx(), id.with("x"), sel_x.0, theme::ANIM_PANEL);
    let aw = theme::animate(ui.ctx(), id.with("w"), sel_x.1, theme::ANIM_PANEL);
    let pill = Rect::from_min_size(
        Pos2::new(ax, rect.top() + 2.0),
        Vec2::new(aw, rect.height() - 4.0),
    );
    p.rect(
        pill,
        RADIUS_CONTROL - 2,
        RAISED,
        Stroke::new(1.0, lerp_color(STROKE, ACCENT_A, 0.35)),
        StrokeKind::Inside,
    );
    for (i, ((v, label), r)) in options.iter().zip(&rects).enumerate() {
        let resp = ui.interact(*r, id.with(i), Sense::click());
        let selected = *v == *value;
        let l = (*label).to_owned();
        resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, &l));
        if resp.clicked() && !selected {
            *value = *v;
            changed = true;
        }
        let hover = theme::animate_bool(ui.ctx(), id.with(("h", i)), resp.hovered());
        let col = if selected {
            TEXT
        } else {
            lerp_color(TEXT_DIM, TEXT, hover)
        };
        p.text(r.center(), Align2::CENTER_CENTER, *label, font.clone(), col);
        if resp.has_focus() {
            theme::paint_focus_ring(&p, *r, RADIUS_CONTROL - 2);
        }
    }
    let _ = Id::NULL;
    changed
}
