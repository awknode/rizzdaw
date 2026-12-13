//! Native song navigator. Its scale belongs to the song, not to the viewport:
//! the material under the pointer stays still as the window moves or resizes.
use super::{ArrangeView, HEADER_WIDTH, RULER_HEIGHT, TICKS_PER_BAR};
use crate::app_shell::Intents;
use crate::keymap::CommandId;
use crate::model::{DocView, ModelAction, TransportCmd, UiModel};
use crate::theme::{self, ACCENT_B, BG, Icon, PANEL, STROKE, TEXT, TEXT_DIM, signal::AQUA};
use crate::widgets::Button;
use egui::{Align2, CursorIcon, PointerButton, Rect, Sense, StrokeKind, Ui, pos2, vec2};
use rizz_core::Ticks;

#[cfg(test)]
mod tests;

pub(super) fn fit_span(end: f64) -> f64 {
    end.max(8. * TICKS_PER_BAR) + 2. * TICKS_PER_BAR
}

pub(super) fn layout(mut area: Rect, open: bool) -> (Rect, Option<Rect>) {
    // Leave two normal-height rows for the take lane and its neighbour.
    let height = if area.height() >= 240. { 52. } else { 36. };
    if !open || area.width() < HEADER_WIDTH + 120. || area.height() < RULER_HEIGHT + 128. + height {
        return (area, None);
    }
    let mut footer = area;
    footer.min.y = area.bottom() - height;
    area.max.y = footer.top();
    (area, Some(footer))
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Drag {
    Pan { offset: f64, span: f64 },
    Left { right: f64 },
    Right { left: f64 },
}

#[derive(Clone, Copy)]
struct Map {
    rect: Rect,
    end: f64,
}

impl Map {
    fn tick(self, x: f32) -> f64 {
        f64::from((x - self.rect.left()) / self.rect.width()).clamp(0., 1.) * self.end
    }

    fn x(self, tick: f64) -> f32 {
        self.rect.left() + (tick / self.end) as f32 * self.rect.width()
    }

    fn window(self, view: &ArrangeView) -> (f64, f64) {
        let span = f64::from(view.view_width) / view.px_per_tick();
        (view.scroll_x, view.scroll_x + span)
    }

    fn grab(self, view: &ArrangeView, x: f32) -> Drag {
        let (left, right) = self.window(view);
        let width = self.x(right) - self.x(left);
        // Even when the viewport is only a pixel wide, leave its middle
        // available for panning and its two outside shoulders for resizing.
        let grip = (width * 0.3).min(7.);
        if (-7.0..grip).contains(&(x - self.x(left))) {
            Drag::Left { right }
        } else if (-7.0..grip).contains(&(self.x(right) - x)) {
            Drag::Right { left }
        } else {
            let tick = self.tick(x);
            let span = right - left;
            let offset = if (left..=right).contains(&tick) {
                tick - left
            } else {
                span * 0.5
            };
            Drag::Pan { offset, span }
        }
    }
}

impl ArrangeView {
    pub(super) fn overview_toggle(&self, ui: &mut Ui, rect: Rect, intents: &mut Intents) {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        if child
            .put(
                rect,
                Button::icon(Icon::PanelBottom, "Toggle arrangement overview")
                    .min_size(rect.size())
                    .selected(self.overview_open)
                    .accent(AQUA)
                    .tooltip("Arrangement overview · shown below tracks when space allows"),
            )
            .clicked()
        {
            intents.command(CommandId::ToggleOverview);
        }
    }

    fn navigate(&mut self, drag: Drag, tick: f64, limits: (f64, f64), playing: bool) {
        let width = f64::from(self.view_width);
        let clamp = |span: f64| span.clamp(width / limits.1, width / limits.0);
        let (start, span) = match drag {
            Drag::Pan { offset, span } => (tick - offset, span),
            Drag::Left { right } => {
                let span = clamp(right - tick);
                (right - span, span)
            }
            Drag::Right { left } => (left, clamp(tick - left)),
        };
        self.fling.x = 0.;
        self.set_view(width / span, start.max(0.));
        if playing {
            self.follow = false;
        }
    }

    pub(super) fn overview(
        &mut self,
        ui: &mut Ui,
        footer: Rect,
        model: &dyn UiModel,
        intents: &mut Intents,
        play: f64,
        limits: (f64, f64),
    ) {
        let doc = model.doc();
        let playing = model.engine().playing;
        let map = Map {
            rect: Rect::from_min_max(
                footer.min + vec2(HEADER_WIDTH, 5.),
                footer.max - vec2(8., 5.),
            ),
            end: fit_span(doc.end_ticks() as f64),
        };
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt("overview").max_rect(footer));
        let ui = &mut child;
        if self.shell_modal_open || ui.ctx().any_popup_open() {
            ui.disable();
        }
        let p = ui.painter();
        p.rect_filled(footer, 0, PANEL);
        p.hline(footer.x_range(), footer.top() + 0.5, (1., STROKE));
        let y = footer.center().y;
        p.rect_filled(
            Rect::from_center_size(pos2(footer.left() + 10., y), vec2(3., 14.)),
            2,
            AQUA,
        );
        p.text(
            pos2(footer.left() + 18., y),
            Align2::LEFT_CENTER,
            "OVERVIEW",
            theme::semibold(theme::FONT_SMALL),
            AQUA,
        );
        let control = |x, w| Rect::from_center_size(pos2(footer.left() + x, y), vec2(w, 24.));
        if ui
            .put(
                control(112., 44.),
                Button::new("Fit")
                    .min_size(vec2(44., 24.))
                    .tooltip("Zoom to fit")
                    .shortcut(Some("Ctrl+0".into())),
            )
            .clicked()
        {
            intents.command(CommandId::ZoomReset);
        }
        if ui
            .put(
                control(168., 64.),
                Button::new("Follow")
                    .min_size(vec2(64., 24.))
                    .selected(self.follow)
                    .accent(AQUA)
                    .tooltip("Follow the playhead during playback"),
            )
            .clicked()
        {
            self.follow = !self.follow;
        }

        let hit = ui.interact(map.rect, ui.scope_id().with("map"), Sense::click_and_drag());
        hit.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Canvas, hit.enabled(), "Arrangement overview")
        });
        let pointer = hit.interact_pointer_pos().or_else(|| hit.hover_pos());
        if hit.enabled()
            && let Some(pos) = pointer
        {
            let tick = map.tick(pos.x);
            if hit.clicked() {
                let seek = self.snap_tick(tick, ui.input(|i| i.modifiers.alt));
                intents.action(ModelAction::Transport(TransportCmd::Seek(Ticks(
                    seek as i64,
                ))));
                let (left, right) = map.window(self);
                if !(left..right).contains(&seek) {
                    self.fling.x = 0.;
                    self.set_view(self.px_per_tick(), (seek - (right - left) * 0.5).max(0.));
                }
            }
            if hit.drag_started_by(PointerButton::Primary) {
                let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                self.overview_drag = Some(map.grab(self, origin.x));
            }
            if let Some(drag) = self.overview_drag {
                self.navigate(drag, tick, limits, playing);
            } else if hit.hovered() {
                let zoom = ui.input(|i| i.zoom_delta().ln() * 2. + i.smooth_scroll_delta.y * 0.008);
                if zoom.abs() > 1e-5 {
                    let (left, right) = map.window(self);
                    let anchor = if (left..right).contains(&tick) {
                        (tick - left) / (right - left)
                    } else {
                        0.5
                    };
                    let ppt =
                        (self.px_per_tick() * f64::from(zoom).exp()).clamp(limits.0, limits.1);
                    let span = f64::from(self.view_width) / ppt;
                    self.navigate(
                        Drag::Pan {
                            offset: span * anchor,
                            span,
                        },
                        tick,
                        limits,
                        playing,
                    );
                }
            }
            let cursor = match self.overview_drag.unwrap_or_else(|| map.grab(self, pos.x)) {
                Drag::Pan { .. } if hit.dragged() => CursorIcon::Grabbing,
                Drag::Pan { .. } => CursorIcon::Grab,
                _ => CursorIcon::ResizeHorizontal,
            };
            ui.ctx().set_cursor_icon(cursor);
        }
        if !hit.dragged_by(PointerButton::Primary) {
            self.overview_drag = None;
        }
        map.paint(ui, doc, self, play, &hit);
        hit.on_hover_text(
            "Click to seek · Alt ignores snap\nDrag to pan · Drag either edge or scroll to zoom",
        );
    }
}

impl Map {
    fn paint(self, ui: &Ui, doc: &DocView, view: &ArrangeView, play: f64, hit: &egui::Response) {
        let r = self.rect;
        let p = ui.painter_at(r);
        p.rect_filled(r, 4, BG);
        let mut step = 4. * TICKS_PER_BAR;
        while self.x(step) - r.left() < 28. {
            step *= 2.;
        }
        let mut t = step;
        while t < self.end {
            p.vline(theme::snap(&p, self.x(t)), r.y_range(), (1., STROKE));
            t += step;
        }
        let count = doc.tracks.len() as f32;
        let spacing = ((r.height() - 10.) / count).min(10.);
        let height = (spacing - 1.).max(1.);
        let top = r.center().y - count * spacing * 0.5;
        for (i, track) in doc.tracks.iter().enumerate() {
            let y = top + i as f32 * spacing;
            for clip in &track.clips {
                let x = self.x(clip.start as f64);
                let w = (self.x(clip.end() as f64) - x - 1.).max(1.);
                let color = clip.color.unwrap_or(track.color);
                let body = Rect::from_min_size(pos2(x, y), vec2(w, height));
                p.rect_filled(
                    body,
                    if height >= 4. { 1 } else { 0 },
                    color.gamma_multiply(if track.mute { 0.3 } else { 0.85 }),
                );
            }
        }
        if let Some((a, b)) = doc.loop_range {
            let loop_rect = Rect::from_min_max(
                pos2(self.x(a as f64), r.top() + 2.),
                pos2(self.x(b as f64), r.top() + 4.),
            );
            theme::paint_gradient(&p, loop_rect, 1, if doc.loop_enabled { 1. } else { 0.35 });
        }

        let (left, right) = self.window(view);
        let x0 = self.x(left).clamp(r.left(), r.right() - 3.);
        let x1 = self.x(right).clamp(x0 + 3., r.right());
        let lens = Rect::from_x_y_ranges(x0..=x1, r.y_range());
        let shade = BG.gamma_multiply(0.5);
        p.rect_filled(Rect::from_min_max(r.min, lens.left_bottom()), 0, shade);
        p.rect_filled(Rect::from_min_max(lens.right_top(), r.max), 0, shade);
        let active = hit.hovered() || hit.dragged() || hit.has_focus();
        let edge = if active {
            AQUA
        } else {
            AQUA.gamma_multiply(0.7)
        };
        p.rect(
            lens,
            4,
            AQUA.gamma_multiply(if active { 0.08 } else { 0.035 }),
            (1., edge),
            StrokeKind::Inside,
        );
        if lens.width() >= 12. {
            for x in [x0 + 1.5, x1 - 1.5] {
                p.rect_filled(
                    Rect::from_center_size(pos2(x, r.center().y), vec2(3., 14.)),
                    1,
                    edge,
                );
            }
        }
        if let Some(pos) = hit.hover_pos() {
            p.vline(theme::snap(&p, pos.x), r.y_range(), (1., TEXT_DIM));
        }
        let x = theme::snap(&p, self.x(play));
        p.vline(x, r.y_range(), (3., ACCENT_B.gamma_multiply(0.6)));
        p.vline(x, r.y_range(), (1., TEXT));
        p.circle_filled(pos2(x, r.top() + 3.), 3., ACCENT_B);
    }
}
