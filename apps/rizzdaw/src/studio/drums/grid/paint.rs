use super::{COLORS, Drums, Grid, HEADER};
use egui::{Align2, Color32, FontId, Painter, Rect, StrokeKind, pos2, vec2};
use rizz_ui::theme::{BG, STROKE, SUCCESS, TEXT, TEXT_DIM, lerp_color};

impl Grid {
    pub(super) fn paint(
        &self,
        painter: &Painter,
        drums: &Drums,
        playing: Option<usize>,
        focused: bool,
        hovered: Option<(usize, usize)>,
    ) {
        for step in 0..16 {
            let downbeat = step % 4 == 0;
            let absolute = drums.step / 16 * 16 + step;
            let live = playing == Some(absolute);
            let column = self.slot(0, step).union(self.slot(3, step));
            let header = Rect::from_center_size(
                column.center_top() - vec2(0., HEADER / 2.),
                vec2(column.width() - 4., HEADER - 2.),
            );
            if live {
                // One continuous play rail behind all four pads, distinct from
                // the single-key focus ring even when both occupy the same step.
                painter.rect_filled(column.union(header), 6., SUCCESS);
            } else if downbeat {
                painter.rect_filled(header, 6., STROKE);
            }
            let count = match step % 4 {
                0 => ["1", "2", "3", "4"][step / 4],
                1 => "e",
                2 => "&",
                _ => "a",
            };
            painter.text(
                header.center(),
                Align2::CENTER_CENTER,
                count,
                FontId::monospace(if downbeat { 15. } else { 12. }),
                if live {
                    BG
                } else if downbeat {
                    TEXT
                } else {
                    TEXT_DIM
                },
            );

            for (offset, &color) in COLORS.iter().enumerate() {
                let row = drums.bank() + offset;
                let Some(pad) = drums.rack.pads.get(row) else {
                    break;
                };
                let cell = self.cell(offset, step);
                let velocity = pad.page(absolute / 16)[step];
                if velocity > 0 {
                    hit(painter, cell, color, velocity);
                    let expr = &pad.expression[absolute / 16];
                    if expr.ratchets[step] > 1
                        || expr.probability[step] != 100
                        || expr.shift[step] != 0
                    {
                        for i in 0..expr.ratchets[step] {
                            painter.circle_filled(
                                cell.left_top() + vec2(5. + 4. * f32::from(i), 4.),
                                1.5,
                                BG,
                            );
                        }
                    }
                } else if downbeat {
                    painter.rect_filled(cell, 6., lerp_color(STROKE, TEXT_DIM, 0.18));
                    painter.circle_filled(cell.center(), 2., TEXT_DIM);
                } else {
                    painter.rect_filled(cell, 6., STROKE);
                }
                if !drums.rack.audible(row) || (pad.cycle > 0 && absolute >= usize::from(pad.cycle))
                {
                    painter.rect_filled(cell, 6., Color32::from_black_alpha(145));
                }
                if (drums.row, drums.step) == (row, absolute) {
                    painter.rect_stroke(cell, 6., (2., BG), StrokeKind::Inside);
                    painter.rect_stroke(
                        cell,
                        6.,
                        (if focused { 2. } else { 1. }, TEXT),
                        StrokeKind::Outside,
                    );
                } else if hovered == Some((row, absolute)) {
                    painter.rect_stroke(cell, 6., (1.5, TEXT), StrokeKind::Inside);
                }
            }
        }
    }
}

fn hit_color(color: Color32, velocity: u8) -> Color32 {
    lerp_color(STROKE, color, 0.75 + 0.25 * f32::from(velocity) / 127.)
}

fn hit(painter: &Painter, cell: Rect, color: Color32, velocity: u8) {
    painter.rect_filled(cell, 6., hit_color(color, velocity));
    let font = ((cell.width() - 4.) / 1.8)
        .min(cell.height() * 0.46)
        .clamp(10., 18.);
    let gauge = cell.height() >= 22.;
    painter.text(
        cell.center() - vec2(0., if gauge { 2. } else { 0. }),
        Align2::CENTER_CENTER,
        velocity,
        FontId::monospace(font),
        BG,
    );
    if gauge {
        let height = (cell.height() * 0.08).clamp(2., 5.).round();
        let width = (cell.width() - 10.).max(1.);
        let mut bar = Rect::from_center_size(
            pos2(cell.center().x, cell.bottom() - height - 2.),
            vec2(width, height),
        );
        painter.rect_filled(bar, 2., Color32::from_black_alpha(55));
        bar.set_width((width * f32::from(velocity) / 127.).max(1.));
        painter.rect_filled(bar, 2., BG);
    }
}

#[test]
fn velocity_readouts_meet_text_contrast_at_every_level() {
    for color in COLORS {
        for velocity in 1..=127 {
            assert!(rizz_ui::theme::contrast_ratio(BG, hit_color(color, velocity)) >= 4.5);
        }
    }
}
