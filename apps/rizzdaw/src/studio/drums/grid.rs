use super::Drums;
use egui::{
    Align2, Color32, EventFilter, FontId, Key, Pos2, Rect, Sense, StrokeKind, Ui, pos2, vec2,
};
use rizz_ui::theme::{BG, PANEL, STROKE, SUCCESS, TEXT, TEXT_DIM, TRACK_COLORS, WARNING};

pub(super) const COLORS: [Color32; 4] =
    [TRACK_COLORS[9], WARNING, TRACK_COLORS[4], TRACK_COLORS[7]];
pub(super) const HEADER: f32 = 21.;

struct Grid(Rect);

impl Grid {
    fn cell(&self, row: usize, step: usize) -> Rect {
        let group = self.0.width() / 4.;
        let pitch = (group - 6.) / 4.;
        let x = group * (step / 4) as f32 + pitch * (step % 4) as f32;
        let height = self.0.height() / 4.;
        Rect::from_min_size(
            self.0.min + vec2(x, row as f32 * height),
            vec2(pitch, height),
        )
        .shrink2(vec2(2., (height * 0.07).round()))
    }

    fn at(&self, pos: Pos2) -> Option<(usize, usize)> {
        let row = ((pos.y - self.0.top()) * 4. / self.0.height()) as usize;
        let step = (0..16).find(|&step| self.cell(row, step).contains(pos))?;
        (row < 4).then_some((row, step))
    }
}

impl Drums {
    fn navigate(&mut self, ui: &Ui) {
        ui.input(|i| {
            for (key, delta) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1)] {
                if i.key_pressed(key) {
                    self.step = self.step.saturating_add_signed(delta).min(15);
                }
            }
            for (key, delta) in [(Key::ArrowUp, -1), (Key::ArrowDown, 1)] {
                if i.key_pressed(key) {
                    self.row = self.row.saturating_add_signed(delta).min(3);
                }
            }
            let v = &mut self.rack.pads[self.row].steps[self.step];
            if i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals) {
                *v = (*v + 8).min(127);
            } else if i.key_pressed(Key::Minus) {
                *v = v.saturating_sub(8);
            }
        });
    }

    /// One tab stop for the sequencer. Enter/Space activate via Response::clicked.
    pub(super) fn grid(
        &mut self,
        ui: &mut Ui,
        playing: Option<usize>,
        height: f32,
        focused: bool,
    ) -> Option<usize> {
        let width = ui.available_width();
        ui.add_space(HEADER);
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
        let grid = Grid(rect);
        let hovered = response.hover_pos().and_then(|p| grid.at(p));
        let pointer =
            response.clicked_by(egui::PointerButton::Primary) || response.secondary_clicked();
        if !focused && response.has_focus() {
            response.surrender_focus();
        }
        if pointer || (focused && response.clicked()) {
            response.request_focus();
            if pointer && let Some(cell) = hovered {
                (self.row, self.step) = cell;
            }
            if response.clicked() && (!pointer || hovered.is_some()) {
                let v = &mut self.rack.pads[self.row].steps[self.step];
                *v = if *v == 0 { 100 } else { 0 };
            }
        }
        let mut hit = None;
        if focused && response.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                )
            });
            self.navigate(ui);
            hit = ui.input(|i| {
                [Key::Num1, Key::Num2, Key::Num3, Key::Num4]
                    .iter()
                    .position(|&k| i.key_pressed(k))
            });
        }
        let label = format!(
            "Pad {} step {} velocity {}",
            self.row + 1,
            self.step + 1,
            self.rack.pads[self.row].steps[self.step]
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        let painter = ui.painter();
        for step in 0..16 {
            let column = grid.cell(0, step);
            let x = column.center().x;
            let live = playing == Some(step);
            let beat = step % 4 == 0;
            let ink = if live {
                SUCCESS
            } else if beat {
                TEXT
            } else {
                TEXT_DIM
            };
            painter.text(
                pos2(x, rect.top() - HEADER / 2.),
                Align2::CENTER_CENTER,
                step + 1,
                FontId::monospace(13.),
                ink,
            );
            if live {
                painter.line_segment(
                    [
                        pos2(column.left(), rect.top()),
                        pos2(column.right(), rect.top()),
                    ],
                    (3., SUCCESS),
                );
            }
            for (row, &color) in COLORS.iter().enumerate() {
                let cell = grid.cell(row, step);
                let velocity = self.rack.pads[row].steps[step];
                let fill = if velocity > 0 {
                    color
                } else if beat {
                    Color32::from_rgb(53, 60, 76)
                } else {
                    STROKE
                };
                painter.rect_filled(cell, 6., fill);
                if velocity > 0 {
                    painter.text(
                        cell.center() - vec2(0., 3.),
                        Align2::CENTER_CENTER,
                        velocity,
                        FontId::monospace(13.),
                        BG,
                    );
                    let start = cell.left_bottom() + vec2(6., -4.);
                    painter.line_segment(
                        [
                            start,
                            start + vec2((cell.width() - 12.) * velocity as f32 / 127., 0.),
                        ],
                        (3., PANEL),
                    );
                }
                if (self.row, self.step) == (row, step) {
                    painter.rect_stroke(
                        cell.expand(1.),
                        7.,
                        (2., if response.has_focus() { TEXT } else { TEXT_DIM }),
                        StrokeKind::Outside,
                    );
                } else if hovered == Some((row, step)) {
                    painter.rect_stroke(cell, 6., (1.5, TEXT), StrokeKind::Inside);
                }
            }
        }
        hit
    }
}
