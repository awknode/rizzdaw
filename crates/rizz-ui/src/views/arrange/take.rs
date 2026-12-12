//! Recorder projection. The appended lane exists only for scrolling and paint.
use super::ArrangeView;
use crate::model::{
    DocView,
    take::{TakeTarget, TakeView},
};
use crate::theme::{self, BG, DANGER, PANEL, TEXT, lerp_color};
use egui::{Align2, Painter, Rect, Stroke, StrokeKind, Ui, pos2, vec2};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Focus {
    pub target: TakeTarget,
    pub index: usize,
    pub tail: f64,
    pub live: bool,
}

impl Focus {
    pub fn resolve(take: Option<&TakeView>, doc: &DocView) -> Option<Self> {
        let take = take?;
        let target = take.target;
        let index = match target.track {
            Some(id) => doc.track_index(id)?,
            None => doc.tracks.len(),
        };
        let live = take.phase != "Ready";
        let length = if live { take.length.max(0) } else { 0 };
        Some(Self {
            target,
            index,
            tail: target.at.saturating_add(length) as f64,
            live,
        })
    }
}

impl ArrangeView {
    /// After inertial zoom so the captured tail and the painted ticks use
    /// exactly the same scale. Ready is a one-shot reveal, not a scroll lock.
    pub(super) fn reveal_take(&mut self, focus: Option<Focus>, lanes: Rect, shrunk: bool) {
        let changed = self.last_take != focus;
        self.last_take = focus;
        let Some(focus) = focus else { return };
        if !lanes.is_positive() || !(changed || shrunk || focus.live) {
            return;
        }
        let top = focus.index as f32 * self.track_height;
        let spare = (lanes.height() - self.track_height).max(0.);
        self.scroll_y = self.scroll_y.clamp(top - spare, top);
        self.scroll_y_target = self.scroll_y;
        self.fling.y = 0.;

        let span = f64::from(lanes.width()) / self.px_per_tick();
        let offset = (focus.tail - self.scroll_x) / span;
        if !(0.0..=0.9).contains(&offset) {
            // Leave most of the take in view while recording; on a jump
            // back to the start (next pass) leave space to its right.
            let anchor = if focus.live && offset > 0. && focus.tail > focus.target.at as f64 {
                0.88
            } else {
                0.12
            };
            self.scroll_x = (focus.tail - span * anchor).max(0.);
            self.scroll_x_target = self.scroll_x;
            self.anchor = None;
            self.fling.x = 0.;
        }
    }
}

pub(super) fn paint(
    ui: &Ui,
    take: &TakeView,
    headers: Rect,
    lanes: Rect,
    row: Rect,
    start: f32,
    end: f32,
) {
    let visible = row.intersect(lanes);
    if !visible.is_positive() {
        return;
    }
    // The locked workspace dims its controls. Feedback must remain legible,
    // on the same layer and under the same scissor, with no hit targets.
    let painter = Painter::new(ui.ctx().clone(), ui.layer_id(), ui.clip_rect());
    let p = painter.with_clip_rect(visible);
    let hp = painter.with_clip_rect(headers);
    let header = Rect::from_x_y_ranges(headers.x_range(), visible.y_range());
    if take.target.track.is_none() {
        hp.rect_filled(header, 0, lerp_color(PANEL, DANGER, 0.12));
        hp.circle_stroke(
            pos2(header.left() + 20., header.center().y),
            6.,
            Stroke::new(2., DANGER),
        );
        hp.with_clip_rect(header).text(
            pos2(header.left() + 36., header.center().y),
            Align2::LEFT_CENTER,
            "New recording",
            theme::semibold(theme::FONT_BODY),
            TEXT,
        );
        p.hline(
            visible.x_range(),
            row.bottom() - 1.,
            Stroke::new(1., DANGER.gamma_multiply(0.45)),
        );
    }
    hp.vline(
        header.right() - 2.,
        header.y_range(),
        Stroke::new(3., DANGER),
    );
    p.rect_filled(visible, 0, DANGER.gamma_multiply(0.055));
    if start > visible.right() || end < visible.left() {
        return;
    }

    let body = visible.shrink2(vec2(0., 2.));
    if !body.is_positive() {
        return;
    }
    let ready = take.phase == "Ready";
    if end > start {
        let left = start.max(body.left());
        let right = end.min(body.right());
        let span = Rect::from_x_y_ranges(left..=right, body.y_range());
        p.rect_filled(span, 2, DANGER.gamma_multiply(0.31));
        p.hline(span.x_range(), span.bottom() - 0.5, Stroke::new(1., DANGER));
        let trace_top = if body.height() >= 48. {
            body.top() + 21.
        } else {
            body.top() + 2.
        };
        let trace = Rect::from_min_max(pos2(left, trace_top), pos2(right, body.bottom() - 2.));
        if trace.is_positive() {
            peaks(&p, trace, start, end, &take.peaks);
        }
    }
    p.vline(start, body.y_range(), Stroke::new(2., DANGER));
    if end > start {
        p.vline(end, body.y_range(), Stroke::new(2., DANGER));
        p.circle_filled(pos2(end, body.bottom() - 3.), 3., DANGER);
    }
    let label = p.layout_no_wrap(
        take.phase.to_owned(),
        theme::semibold(theme::FONT_SMALL),
        if ready { TEXT } else { BG },
    );
    let width = label.size().x + 25.;
    // On compact rows leave the trace clear by preferring space just
    // outside it. Otherwise pin the label to the first visible tick.
    let x = if body.height() < 48. && end + width + 8. < body.right() {
        end
    } else {
        start
    };
    let x = (x + 4.)
        .min(body.right() - width - 2.)
        .max(body.left() + 2.);
    let chip = Rect::from_min_size(pos2(x, body.top() + 1.), vec2(width, 18.));
    p.rect(
        chip,
        5,
        if ready { BG } else { DANGER },
        Stroke::new(1., DANGER),
        StrokeKind::Inside,
    );
    p.circle_filled(
        pos2(x + 9., chip.center().y),
        3.,
        if ready { DANGER } else { BG },
    );
    p.galley(
        pos2(x + 16., chip.center().y - label.size().y * 0.5),
        label,
        TEXT,
    );
}

fn peaks(p: &Painter, trace: Rect, start: f32, end: f32, values: &[f32]) {
    let color = lerp_color(DANGER, TEXT, 0.72);
    let mid = trace.center().y;
    p.hline(
        trace.x_range(),
        mid,
        Stroke::new(1., color.gamma_multiply(0.65)),
    );
    if values.is_empty() {
        return;
    }
    // Preserve timing when the take extends off screen; aggregate narrow
    // bins by maximum so transients survive at project-fit zoom.
    let count = values
        .len()
        .min(((end - start) / 2.).ceil() as usize)
        .max(1);
    for i in 0..count {
        let a = i * values.len() / count;
        let b = (i + 1) * values.len() / count;
        let at = |j| start + (end - start) * (j as f32 / values.len() as f32);
        let (x0, x1) = (at(a), at(b));
        if x1 <= trace.left() || x0 >= trace.right() {
            continue;
        }
        let peak = values[a..b].iter().copied().fold(0_f32, f32::max).min(1.);
        if peak > 0. {
            let h = trace.height() * 0.5 * peak;
            let gap = if x1 - x0 > 3. { 1. } else { 0. };
            let bar = Rect::from_min_max(pos2(x0, mid - h), pos2(x1 - gap, mid + h));
            let bar = bar.intersect(trace);
            if bar.is_positive() {
                p.rect_filled(bar, 1, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_shell::Intents;
    use crate::model::{MockModel, UiModel};
    use egui::{Context, FullOutput, Shape};

    fn recorder(phase: &'static str) -> TakeView {
        TakeView {
            target: TakeTarget {
                track: None,
                at: 960,
            },
            phase,
            length: 3840,
            peaks: [0., 0.5, 1., 0.].into(),
        }
    }

    fn frame(view: &mut ArrangeView, model: &MockModel, locked: bool) -> FullOutput {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            if locked {
                ui.disable();
            }
            let mut intents = Intents::default();
            let rect = Rect::from_min_size(pos2(0., 0.), vec2(1008., 158.));
            ui.set_clip_rect(rect);
            view.show_workspace(ui, rect, model, &mut intents, true);
            assert_eq!(intents, Intents::default());
        });
        output.textures_delta.clear();
        output
    }

    fn label(out: &FullOutput, text: &str) -> bool {
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == text))
    }

    fn bars(out: &FullOutput) -> Vec<Rect> {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Rect(r) if r.fill == lerp_color(DANGER, TEXT, 0.72) => {
                    assert!(s.clip_rect.contains_rect(r.rect));
                    Some(r.rect)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn empty_project_shows_marker_then_actual_peaks_even_when_locked() {
        let model = MockModel::empty();
        let mut view = ArrangeView::default();
        view.set_view(0.05, 0.);
        view.take = Some(recorder("Ready"));
        let ready = frame(&mut view, &model, false);
        assert!(label(&ready, "New recording") && label(&ready, "Ready"));
        assert!(bars(&ready).is_empty());
        view.take = Some(recorder("Recording"));
        let live = frame(&mut view, &model, true);
        assert!(label(&live, "Recording"));
        let bars = bars(&live);
        assert_eq!(bars.len(), 2);
        assert_eq!((bars[0].left(), bars[1].left()), (304., 352.));
        assert_eq!(bars[0].height() * 2., bars[1].height());
        view.take = None;
        let done = frame(&mut view, &model, false);
        assert!(!label(&done, "New recording") && !label(&done, "Recording"));
        assert!(model.doc().tracks.is_empty());
    }

    #[test]
    fn appended_row_reveals_once_and_live_tail_follows_beyond_project() {
        let model = MockModel::demo(4);
        let mut view = ArrangeView::default();
        view.set_view(0.05, 0.);
        view.take = Some(recorder("Ready"));
        assert!(label(&frame(&mut view, &model, false), "New recording"));
        assert_eq!(view.scroll_y, 192.);
        view.scroll_y = 0.;
        view.scroll_y_target = 0.;
        view.set_view(0.05, 10_000.);
        frame(&mut view, &model, false);
        assert_eq!((view.scroll_y, view.scroll_ticks()), (0., 10_000.));
        let mut take = recorder("Recording");
        take.length = 500_000;
        view.take = Some(take);
        for _ in 0..2 {
            let live = frame(&mut view, &model, true);
            assert!(label(&live, "Recording"));
            assert_eq!(view.scroll_y, 192.);
            let tail = (500_960. - view.scroll_ticks()) * view.px_per_tick();
            assert!((600.0..800.).contains(&tail));
        }
    }

    #[test]
    fn overdub_uses_existing_row_above_waveforms_and_never_redirects_stale_id() {
        let mut model = MockModel::demo(3);
        let mut view = ArrangeView::default();
        view.set_view(0.05, 0.);
        let mut take = recorder("Recording");
        take.target.track = Some(model.doc().tracks[2].id);
        view.take = Some(take);
        let live = frame(&mut view, &model, true);
        assert_eq!(view.scroll_y, 64.);
        assert!(!label(&live, "New recording"));
        assert!(bars(&live)[0].top() > 94.);
        let wave = live
            .shapes
            .iter()
            .rposition(|s| matches!(s.shape, Shape::Callback(_)))
            .unwrap();
        assert!(
            live.shapes[wave + 1..]
                .iter()
                .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == "Recording"))
        );
        model.doc_mut().tracks.pop();
        assert!(!label(&frame(&mut view, &model, true), "Recording"));
    }
}
