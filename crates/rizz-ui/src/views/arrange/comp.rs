//! Take lanes share the arrangement's time transform, peak atlas and GPU batch.
use super::*;
use crate::model::{
    ClipView, PeakAtlas, TrackView,
    comp::{Edit, Stack},
};
use egui::{pos2, vec2};

pub(super) struct Canvas<'a> {
    pub lanes: Rect,
    pub x_of: &'a dyn Fn(f64) -> f32,
    pub tick_at: &'a dyn Fn(f32) -> f64,
    pub atlas: &'a PeakAtlas,
    pub samples_scale: f64,
}

impl Canvas<'_> {
    fn area(&self, row: Rect, start: i64, end: i64) -> Rect {
        Rect::from_x_y_ranges(
            (self.x_of)(start as f64)..=(self.x_of)(end as f64),
            row.y_range(),
        )
    }

    fn wave(&self, batch: &mut WaveformBatch, rect: Rect, clip: &ClipView, color: Color32) {
        let Some(media) = clip.media else { return };
        let Some(source) = self.atlas.media.get(media) else {
            return;
        };
        let samples_per_point = self.samples_scale * f64::from(source.native_rate);
        batch.push(
            &WaveformClip {
                rect,
                color,
                media,
                samples_per_point,
                sample_at_x0: clip.source_offset as f64
                    + f64::from(rect.left() - (self.x_of)(clip.start as f64)) * samples_per_point,
                gain: 10f32.powf(clip.gain_db / 20.),
                opacity: 0.9,
            },
            self.lanes,
        );
    }
}

fn tint(i: usize) -> Color32 {
    let colors = [
        theme::signal::AQUA,
        ACCENT_B,
        ACCENT_A,
        Color32::from_rgb(250, 180, 96),
    ];
    colors[i % colors.len()]
}

impl ArrangeView {
    pub(super) fn comp_summary(
        &mut self,
        ui: &mut Ui,
        row: Rect,
        track: &TrackView,
        stack: &Stack,
        canvas: &Canvas<'_>,
        batch: &mut WaveformBatch,
    ) {
        let first = &track.clips[stack.sources.start];
        let body = canvas.area(row, first.start, first.end());
        if !ui.is_rect_visible(body) {
            return;
        }
        let folded = self.folded_takes.contains(&first.id);
        let hit = ui.interact(body, ui.scope_id().with(("comp", first.id)), Sense::click());
        if hit.clicked() && !self.folded_takes.remove(&first.id) {
            self.folded_takes.insert(first.id);
        }
        let verb = if folded { "Show" } else { "Hide" };
        let label = format!("{verb} {} take lanes · {}", stack.sources.len(), track.name);
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &label));
        hit.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(label);
        let p = ui.painter_at(body);
        for run in &stack.runs {
            let area = canvas.area(row, run.span.start, run.span.end);
            if !area.intersects(canvas.lanes) {
                continue;
            }
            let i = run.take - stack.sources.start;
            let color = tint(i);
            p.rect_filled(area, 2, lerp_color(BG, color, 0.22));
            p.vline(area.left(), area.y_range(), Stroke::new(1., color));
            let visible = area.intersect(canvas.lanes);
            if visible.width() > 25. {
                let text = if visible.width() > 104. {
                    format!("{} Comp · Take {}", if folded { "+" } else { "−" }, i + 1)
                } else {
                    format!("T{}", i + 1)
                };
                p.with_clip_rect(visible.intersect(p.clip_rect())).text(
                    visible.min + vec2(5., 1.),
                    Align2::LEFT_TOP,
                    text,
                    theme::semibold(theme::FONT_SMALL),
                    TEXT,
                );
            }
            let mut wave = area;
            wave.min.y += 15.;
            canvas.wave(batch, wave, &track.clips[run.take], color);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn take_lane(
        &mut self,
        ui: &mut Ui,
        row: Rect,
        track: &TrackView,
        stack: &Stack,
        pass: usize,
        canvas: &Canvas<'_>,
        batch: &mut WaveformBatch,
        intents: &mut Intents,
    ) {
        let c = &track.clips[pass];
        let body = canvas.area(row, c.start, c.end());
        let i = pass - stack.sources.start;
        let color = tint(i);
        let p = ui.painter_at(body);
        p.rect_filled(body, 2, PANEL);
        for run in stack.runs.iter().filter(|r| r.take == pass) {
            let area = canvas.area(row, run.span.start, run.span.end);
            p.rect_filled(area, 0, lerp_color(PANEL, color, 0.23));
            p.hline(area.x_range(), area.top() + 1., Stroke::new(3., color));
        }
        canvas.wave(batch, body.shrink2(vec2(0., 4.)), c, color);
        let hit = ui.interact(
            body,
            ui.scope_id().with(("take", c.id)),
            Sense::click_and_drag(),
        );
        hit.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Canvas,
                ui.is_enabled(),
                format!("Take {} waveform: {}", i + 1, c.name),
            )
        });
        let primary = egui::PointerButton::Primary;
        let tick = |x| (canvas.tick_at)(x).clamp(c.start as f64, c.end() as f64);
        if hit.clicked()
            && let Some(pos) = hit.interact_pointer_pos()
        {
            self.audition = Some((c.id, (tick(pos.x).round() as i64).min(c.end() - 1)));
        }
        if hit.drag_started_by(primary)
            && let Some(pos) = ui.input(|i| i.pointer.press_origin())
        {
            self.comp_drag = Some((c.id, tick(pos.x)));
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.comp_drag = None;
        }
        let released = hit.drag_stopped_by(primary);
        if (released || hit.dragged_by(primary))
            && let Some((id, from)) = self.comp_drag
            && id == c.id
            && let Some(pos) = hit.interact_pointer_pos()
        {
            let alt = ui.input(|i| i.modifiers.alt);
            let snap = |v| (self.snap_tick(v, alt) as i64).clamp(c.start, c.end());
            let (a, b) = (snap(from), snap(tick(pos.x)));
            let range = a.min(b)..a.max(b);
            if !range.is_empty() {
                p.rect(
                    canvas.area(row, range.start, range.end),
                    2,
                    Color32::from_white_alpha(48),
                    Stroke::new(2., TEXT),
                    StrokeKind::Inside,
                );
                if released {
                    intents.action(ModelAction::Comp(Edit {
                        take: c.id,
                        range: Some(range),
                    }));
                }
            }
            if released {
                self.comp_drag = None;
            }
        }
        hit.on_hover_cursor(CursorIcon::Crosshair)
            .on_hover_text(format!(
                "{} · Click to audition here · Drag to comp · Alt bypasses snap",
                c.name
            ));
    }

    pub(super) fn take_header(
        &mut self,
        ui: &mut Ui,
        row: Rect,
        track: &TrackView,
        stack: &Stack,
        pass: usize,
        intents: &mut Intents,
    ) {
        let c = &track.clips[pass];
        let i = pass - stack.sources.start;
        let color = tint(i);
        let p = ui.painter_at(row);
        p.rect_filled(row, 0, lerp_color(BG, color, 0.08));
        p.vline(row.left() + 7., row.y_range(), Stroke::new(2., color));
        let y = if row.height() >= 52. {
            row.center().y - 9.
        } else {
            row.center().y
        };
        p.text(
            pos2(row.left() + 15., y),
            Align2::LEFT_CENTER,
            format!("Take {}", i + 1),
            theme::semibold(theme::FONT_SMALL),
            color,
        );
        if row.height() >= 52. {
            p.text(
                pos2(row.left() + 15., y + 22.),
                Align2::LEFT_CENTER,
                &c.name,
                theme::medium(theme::FONT_SMALL),
                TEXT_DIM,
            );
        }
        let button = |x, label: &str, help: &str, ui: &mut Ui| {
            let rect = Rect::from_center_size(pos2(row.left() + x, y), vec2(64., 22.));
            ui.put(
                rect,
                Button::new(label)
                    .min_size(rect.size())
                    .tooltip(help)
                    .full_name(format!("{help} · Take {} · {}", i + 1, c.name)),
            )
            .clicked()
        };
        let playing = self.auditioning == Some(c.id);
        if button(
            100.,
            if playing { "Stop" } else { "Listen" },
            if playing {
                "Stop preview"
            } else {
                "Audition take"
            },
            ui,
        ) {
            self.audition = Some((c.id, c.start));
        }
        if pass + 1 == stack.sources.end {
            if button(
                170.,
                "Revert",
                "Clear edits and restore the latest pass",
                ui,
            ) {
                intents.action(ModelAction::Comp(Edit {
                    take: c.id,
                    range: None,
                }));
            }
        } else if button(170., "Use all", "Use this entire pass", ui) {
            intents.action(ModelAction::Comp(Edit {
                take: c.id,
                range: Some(c.start..c.end()),
            }));
        }
    }
}
