//! Source-relative musical thumbnails. Add shapes to the existing clip batch
//! underneath its edit overlays. Never create widgets for individual events.

mod header;
#[cfg(test)]
mod tests;
pub(super) use header::{badge, description, hover};

use egui::{Color32, Rect, Shape, pos2, vec2};

use crate::model::visual::{ClipPreview, Music, NoteMark};
use crate::theme::{BG, lerp_color};

pub(super) struct Canvas {
    pub wave: Rect,
    pub viewport: Rect,
    /// Actual clip edge, before the inset for the border.
    pub start: f32,
    pub length: i64,
    pub ppt: f64,
    pub color: Color32,
    pub alpha: f32,
}

struct Plot<'a> {
    shapes: &'a mut Vec<Shape>,
    canvas: Canvas,
    bounds: Rect,
    offset: f64,
    end: f64,
}

pub(super) fn paint(shapes: &mut Vec<Shape>, preview: &ClipPreview, canvas: Canvas) {
    let bounds = canvas.wave.intersect(canvas.viewport);
    let end = (preview.offset + canvas.length as f64).min(preview.span);
    if !bounds.is_positive() || preview.offset >= end {
        return;
    }
    let mut plot = Plot {
        shapes,
        canvas,
        bounds,
        offset: preview.offset,
        end,
    };
    match preview.music.as_ref() {
        Music::Beat { steps, swing } => plot.steps(steps, *swing, preview.span / 16.),
        Music::Rhythm { rows, swing } => {
            if let Some(row) = rows.first().filter(|r| matches!(r.len(), 16 | 32 | 64))
                && rows.len() <= 16
                && rows.iter().all(|r| r.len() == row.len())
            {
                plot.steps(rows, *swing, preview.span / row.len() as f64);
            }
        }
        Music::Roll { notes, .. } => plot.roll(notes),
    }
}

impl Plot<'_> {
    fn x(&self, tick: f64) -> f32 {
        (f64::from(self.canvas.start) + (tick - self.offset) * self.canvas.ppt) as f32
    }

    fn fill(&mut self, rect: Rect, radius: u8, color: Color32) {
        let visible = rect.intersect(self.bounds);
        if visible.is_positive() {
            self.shapes.push(Shape::rect_filled(
                visible,
                radius,
                color.gamma_multiply(self.canvas.alpha),
            ));
        }
    }

    fn ink(&self, velocity: u8) -> Color32 {
        // Keep even pianissimo attacks distinct from the tinted bed.
        lerp_color(
            self.canvas.color,
            Color32::WHITE,
            0.29 + 0.28 * f32::from(velocity) / 127.,
        )
    }

    fn steps(&mut self, steps: &[impl AsRef<[u8]>], swing: u8, step: f64) {
        let area = self.canvas.wave;
        let row = area.height() / steps.len() as f32;
        let width = (step * self.canvas.ppt) as f32;
        let tiny = width < 5.;
        // Quarter bands and a recessed gutter stay readable even when a
        // whole bar is just 38 points and empty individual wells would blur.
        if width >= 1.5 {
            for beat in 0..(steps[0].as_ref().len() / 4) as i32 {
                let at = |n| self.x(f64::from(n * 4) * step).round();
                let (x, right) = (at(beat), at(beat + 1));
                if beat % 2 == 0 {
                    self.fill(
                        Rect::from_x_y_ranges(x..=right, area.y_range()),
                        0,
                        Color32::from_white_alpha(12),
                    );
                }
                if beat != 0 {
                    self.fill(Rect::from_x_y_ranges((x - 1.)..=x, area.y_range()), 0, BG);
                }
            }
        }
        let height = (row - (row * 0.21).clamp(1.5, 4.)).clamp(1., 24.);
        for (index, pad) in steps.iter().enumerate() {
            let pad = pad.as_ref();
            let center = area.top() + (index as f32 + 0.5) * row;
            let bottom = center + height * 0.5;
            if tiny {
                self.fill(
                    Rect::from_x_y_ranges(area.x_range(), (bottom - height)..=bottom),
                    0,
                    Color32::from_black_alpha(35),
                );
            }
            for (i, &velocity) in pad.iter().enumerate() {
                let tick = i as f64 * step;
                let x = self.x(tick).round().max(area.left());
                // Borrow the release gap before a rest at overview zoom;
                // adjacent hits retain one clear point of separation.
                let gap = if tiny && width >= 2. && i % 4 != 3 && pad[i + 1] == 0 {
                    0.
                } else {
                    (width * 0.13).clamp(1., 3.)
                };
                let right = (self.x(tick + step).round() - gap).max(x + 1.);
                if right <= self.bounds.left()
                    || x >= self.bounds.right()
                    || tick + step <= self.offset
                {
                    continue;
                }
                let mut cell = Rect::from_x_y_ranges(x..=right, (bottom - height)..=bottom);
                let radius = if tiny {
                    0
                } else if width < 10. {
                    1
                } else {
                    2
                };
                if !tiny {
                    self.fill(cell, radius, Color32::from_black_alpha(55));
                }
                // Swing delays the odd attack, not the grid. Test the actual
                // onset against the trim even at sub-step zoom levels.
                let onset = tick
                    + if i % 2 == 1 {
                        step * f64::from(swing) / 100.
                    } else {
                        0.
                    };
                if velocity == 0 || onset < self.offset || onset >= self.end {
                    continue;
                }
                cell.set_left(self.x(onset).round().min(right - 1.).max(x));
                cell.set_top(bottom - height * (0.43 + 0.57 * f32::from(velocity) / 127.));
                self.fill(cell, radius, self.ink(velocity));
            }
        }
    }

    fn roll(&mut self, notes: &[NoteMark]) {
        // Stable across pans and splits: use the source range, not just the
        // pitches in the window. The Studio recipe caps each source at 4096.
        let Some(first) = notes.first() else {
            return;
        };
        let (low, high) = notes.iter().fold((first.key, first.key), |(lo, hi), n| {
            (lo.min(n.key), hi.max(n.key))
        });
        let area = self.canvas.wave;
        let row = (area.height() / (f32::from(high - low) + 2.).max(7.)).min(14.);
        let mid = (f32::from(high) + f32::from(low)) * 0.5;
        let y = |key: u8| area.center().y + (mid - f32::from(key)) * row;
        if row >= 3. && high > low {
            for key in low.saturating_sub(2)..=high.saturating_add(2).min(127) {
                let cy = y(key);
                if matches!(key % 12, 1 | 3 | 6 | 8 | 10) {
                    self.fill(
                        Rect::from_x_y_ranges(area.x_range(), (cy - row * 0.5)..=(cy + row * 0.5)),
                        0,
                        Color32::from_black_alpha(42),
                    );
                } else if key % 12 == 0 && high - low >= 7 {
                    let edge = (cy + row * 0.5).round();
                    self.fill(
                        Rect::from_x_y_ranges(area.x_range(), (edge - 1.)..=edge),
                        0,
                        Color32::from_white_alpha(26),
                    );
                }
            }
        }
        self.time_grid();

        let height = (row * 0.8).clamp(2., 9.);
        // Pathological dense stutters shouldn't pile hundreds of identical
        // subpixel marks onto a single point in the overview.
        let mut last_stab = [f32::NEG_INFINITY; 128];
        for note in notes {
            let tick = f64::from(note.tick);
            let end = tick + f64::from(note.length);
            if tick >= self.end || end <= self.offset {
                continue;
            }
            let x = self.x(tick.max(self.offset));
            let right = self.x(end.min(self.end));
            if x >= self.canvas.viewport.right() || right <= self.canvas.viewport.left() {
                continue;
            }
            // A thin release gap separates repeated notes. Give short stabs
            // a visible footprint even at the first/last tick of the clip.
            let x = x.min(area.right() - 2.).max(area.left());
            let width = (right - x - 1.).max(2.);
            if width == 2.
                && let Some(last) = last_stab.get_mut(usize::from(note.key))
            {
                if *last == x.round() {
                    continue;
                }
                *last = x.round();
            }
            let rect =
                Rect::from_min_size(pos2(x, y(note.key) - height * 0.5), vec2(width, height));
            self.fill(rect, 1, self.ink(note.velocity));
            if tick >= self.offset && width >= 8. && height >= 3. {
                let mut attack = rect;
                attack.set_width(2.);
                self.fill(attack, 1, Color32::from_white_alpha(135));
            }
        }
    }

    fn time_grid(&mut self) {
        let ppt = self.canvas.ppt;
        let Some(step) = [240., 960., super::TICKS_PER_BAR]
            .into_iter()
            .find(|t| t * ppt >= 10.)
        else {
            return;
        };
        let tick = |x| self.offset + (f64::from(x) - f64::from(self.canvas.start)) / ppt;
        let first = (tick(self.bounds.left()) / step).ceil() as u32;
        let last = (tick(self.bounds.right()).min(self.end) / step).floor() as u32;
        for i in first..=last {
            let t = f64::from(i) * step;
            let alpha = if t % super::TICKS_PER_BAR == 0. {
                36
            } else if t % 960. == 0. {
                19
            } else {
                8
            };
            let x = self.x(t).round();
            self.fill(
                Rect::from_x_y_ranges(x..=(x + 1.), self.bounds.y_range()),
                0,
                Color32::from_white_alpha(alpha),
            );
        }
    }
}
