//! Mix Map automation. While dragging, only the drawing changes; the
//! caller receives one patch on release and can reject it without rollback.

use egui::{Align2, Color32, FontId, PointerButton, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use rizz_engine::mix::{Patch, Point};
use rizz_ui::theme::{BG, STROKE, TEXT, TEXT_DIM, WARNING};

const BAR: i64 = 3840;
const STEP: i64 = 240;
const LIMIT: usize = 1024;
const AQUA: Color32 = Color32::from_rgb(79, 225, 204);

#[derive(Clone, Copy, Default, PartialEq)]
enum Lane {
    #[default]
    Volume,
    Pan,
    Filter,
}

impl Lane {
    fn range(self) -> (f32, f32) {
        match self {
            Self::Volume => (-60., 12.),
            Self::Pan => (-1., 1.),
            Self::Filter => (20., 20_000.),
        }
    }

    // Straight lines on the log axis match the engine's frequency ramps.
    fn height(self, value: f32) -> f32 {
        let (min, max) = self.range();
        match self {
            Self::Filter => (value / min).log10() / 3.,
            _ => (value - min) / (max - min),
        }
    }

    fn interpolate(self, a: f32, b: f32, t: f32) -> f32 {
        match self {
            Self::Filter => (a * (b / a).powf(t)).clamp(a.min(b), a.max(b)),
            _ => egui::lerp(a..=b, t),
        }
    }

    fn value(self, v: f32) -> String {
        match self {
            Self::Volume => format!("{v:+.1} dB"),
            Self::Filter => format!("{v:.0} Hz"),
            Self::Pan if v.abs() < 0.005 => "0% offset".into(),
            Self::Pan => format!(
                "{:.0}% {}",
                v.abs() * 100.,
                if v < 0. { "left" } else { "right" }
            ),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct State {
    lane: Lane,
    selected: usize,
    dragging: Option<Point>,
    adjusting: Option<Point>,
}

fn time(tick: i64) -> String {
    format!(
        "{}:{}:{:03}",
        tick / BAR + 1,
        tick % BAR / 960 + 1,
        tick % 960
    )
}

// Inserting at the playhead starts on the current curve, preserving its sound.
fn insert(lane: Lane, points: &mut Vec<Point>, tick: i64, value: Option<f32>) -> usize {
    let i = points.partition_point(|p| p.tick < tick);
    if points.get(i).is_some_and(|p| p.tick == tick) {
        if let Some(v) = value {
            points[i].value = v;
        }
    } else if points.len() < LIMIT {
        let value = value.unwrap_or_else(|| match (points[..i].last(), points.get(i)) {
            (Some(a), Some(b)) => lane.interpolate(
                a.value,
                b.value,
                (tick - a.tick) as f32 / (b.tick - a.tick) as f32,
            ),
            (Some(p), _) | (_, Some(p)) => p.value,
            _ if lane == Lane::Filter => 1000.,
            _ => 0.,
        });
        points.insert(i, Point { tick, value });
    }
    i.min(points.len().saturating_sub(1))
}

#[derive(Clone, Copy)]
struct Plot {
    rect: Rect,
    lane: Lane,
    end: i64,
}

impl Plot {
    fn pos(self, p: Point) -> Pos2 {
        pos2(
            self.rect.left() + self.rect.width() * (p.tick as f64 / self.end as f64) as f32,
            self.rect.bottom() - self.rect.height() * self.lane.height(p.value),
        )
    }

    fn point(self, pos: Pos2) -> Point {
        let (min, max) = self.lane.range();
        let x = ((pos.x - self.rect.left()) / self.rect.width()).clamp(0., 1.);
        let y = ((self.rect.bottom() - pos.y) / self.rect.height()).clamp(0., 1.);
        Point {
            tick: (f64::from(x) * self.end as f64).round() as i64,
            value: self.lane.interpolate(min, max, y),
        }
    }

    fn nearest(self, points: &[Point], pos: Pos2) -> Option<usize> {
        points
            .iter()
            .enumerate()
            .map(|(i, p)| (i, self.pos(*p).distance_sq(pos)))
            .filter(|(_, d)| *d <= 100.)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    fn tick_range(self, points: &[Point], i: usize) -> std::ops::RangeInclusive<i64> {
        let a = points[..i].last().map_or(0, |p| p.tick + 1);
        let b = points.get(i + 1).map_or(self.end, |p| p.tick - 1);
        a..=b
    }

    fn bounded(self, points: &[Point], i: usize, mut p: Point) -> Point {
        let (a, b) = self.tick_range(points, i).into_inner();
        p.tick = p.tick.clamp(a, b);
        let (min, max) = self.lane.range();
        p.value = p.value.clamp(min, max);
        p
    }

    fn draw(
        self,
        ui: &Ui,
        points: &[Point],
        selected: usize,
        preview: Option<Point>,
        playhead: i64,
    ) {
        let painter = ui.painter();
        let rect = self.rect;
        let guides: &[(f32, &str)] = match self.lane {
            Lane::Volume => &[(12., "+12"), (0., "0"), (-60., "−60")],
            Lane::Pan => &[(1., "R"), (0., "0"), (-1., "L")],
            Lane::Filter => &[(20000., "20k"), (2000., "2k"), (200., "200"), (20., "20")],
        };
        for i in 1..4 {
            painter.vline(
                rect.left() + rect.width() * i as f32 * 0.25,
                rect.y_range(),
                (1., STROKE),
            );
        }
        if playhead <= self.end {
            painter.vline(
                self.pos(Point {
                    tick: playhead,
                    value: self.lane.range().0,
                })
                .x,
                rect.y_range(),
                (1.5, WARNING),
            );
        }
        for &(value, label) in guides {
            let y = self.pos(Point { tick: 0, value }).y;
            if value == 0. {
                painter.hline(rect.x_range(), y, (1., TEXT_DIM));
            } else if self.lane == Lane::Filter {
                painter.hline(rect.x_range(), y, (1., STROKE));
            }
            painter.text(
                pos2(rect.left() - 9., y),
                Align2::RIGHT_CENTER,
                label,
                FontId::monospace(11.),
                TEXT_DIM,
            );
        }
        let mut last = None;
        for (i, p) in points.iter().enumerate() {
            let pos = self.pos(if i == selected {
                preview.unwrap_or(*p)
            } else {
                *p
            });
            let prev = last.unwrap_or(pos2(rect.left(), pos.y));
            painter.line_segment([prev, pos], (2., AQUA));
            painter.circle_filled(
                pos,
                if i == selected { 5.5 } else { 3.5 },
                if i == selected { TEXT } else { AQUA },
            );
            last = Some(pos);
        }
        if let Some(p) = last {
            painter.line_segment([p, pos2(rect.right(), p.y)], (2., AQUA));
        }
    }
}

// Match the exact tick/Hz point representation used by project automation.
// A numeric scrub previews on the plot and commits once, like a point drag.
fn filter_fields(
    ui: &mut Ui,
    plot: Plot,
    points: &mut [Point],
    i: usize,
    shown: Point,
    adjusting: &mut Option<Point>,
) {
    let mut draft = shown;
    ui.spacing_mut().item_spacing.x = 4.;
    ui.small(time(draft.tick))
        .on_hover_text("Bar : beat : tick (960 ticks per beat)");
    let tick = ui
        .add(
            egui::DragValue::new(&mut draft.tick)
                .range(plot.tick_range(points, i))
                .prefix("Tick ")
                .update_while_editing(false),
        )
        .on_hover_text("Absolute tick · Drag or type a position");
    let hz = ui
        .add(
            egui::DragValue::new(&mut draft.value)
                .speed(points[i].value / 100.)
                .range(20.0..=20000.)
                .suffix(" Hz")
                .max_decimals(1)
                .update_while_editing(false),
        )
        .on_hover_text("Cutoff frequency · Drag or type a value in Hz");
    if tick.dragged() || hz.dragged() {
        *adjusting = Some(draft);
    } else if (tick.changed() || tick.drag_stopped() || hz.changed() || hz.drag_stopped())
        && draft.value.is_finite()
    {
        points[i] = plot.bounded(points, i, draft);
    }
}

pub(super) fn editor(ui: &mut Ui, patch: &mut Patch, playhead_ticks: i64, end_ticks: i64) -> bool {
    let id = ui.make_persistent_id("automation");
    let mut state = ui.data_mut(|d| d.get_temp::<State>(id)).unwrap_or_default();
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        ui.strong("Automation");
        for (lane, label) in [
            (Lane::Volume, "Volume"),
            (Lane::Pan, "Pan"),
            (Lane::Filter, "Filter"),
        ] {
            if ui.selectable_label(state.lane == lane, label).clicked() {
                state = State {
                    lane,
                    ..Default::default()
                };
            }
        }
    });
    let lane = state.lane;
    let (points, explanation, presets, steps) = match lane {
        Lane::Volume => (
            &mut patch.volume,
            "Adds dB to the fader. 0 dB keeps your level.",
            [("Fade in", -60., 0.), ("Fade out", 0., -60.)],
            [("−1 dB", -1.), ("+1 dB", 1.)],
        ),
        Lane::Pan => (
            &mut patch.pan,
            "Moves left or right from your pan setting.",
            [("Left to right", -1., 1.), ("Right to left", 1., -1.)],
            [("5% left", -0.05), ("5% right", 0.05)],
        ),
        Lane::Filter => (
            &mut patch.cutoff,
            "Low-pass · Raise the cutoff for more treble.",
            [("Open up", 125., 16000.), ("Close down", 16000., 125.)],
            [("−1 oct", 0.5), ("+1 oct", 2.)],
        ),
    };
    let original = points.clone();
    let playhead = playhead_ticks.max(0);
    let end = end_ticks.max(1).max(points.last().map_or(0, |p| p.tick));
    state.selected = state.selected.min(points.len().saturating_sub(1));
    ui.small(explanation);
    if lane == Lane::Filter {
        let (status, color) = if points.is_empty() {
            ("Bypassed", TEXT_DIM)
        } else {
            ("Active", AQUA)
        };
        ui.horizontal(|ui| {
            ui.colored_label(color, status);
            ui.small("20–20,000 Hz · Log scale");
        });
    } else {
        ui.small("Click to add. Drag to move. Ends hold steady.");
    }
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width().max(60.), 112.),
        Sense::click_and_drag(),
    );
    let plot = Plot {
        rect: Rect::from_min_max(rect.min + vec2(38., 12.), rect.max - vec2(10., 12.)),
        lane,
        end,
    };
    ui.painter().rect_filled(rect, 5., BG);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            ui.is_enabled(),
            "Automation curve. Activate to add at playhead. Use the point buttons below to edit.",
        )
    });
    if response.clicked_by(PointerButton::Primary)
        && let Some(pos) = response.interact_pointer_pos()
    {
        state.selected = plot.nearest(points, pos).unwrap_or_else(|| {
            let p = plot.point(pos);
            insert(lane, points, p.tick, Some(p.value))
        });
    } else if response.clicked() {
        state.selected = insert(lane, points, playhead, None);
    }
    if response.drag_started_by(PointerButton::Primary)
        && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        && let Some(index) = plot.nearest(points, origin)
    {
        state.selected = index;
        state.dragging = Some(points[index]);
    }
    let mut preview = state.adjusting.take();
    if let Some(initial) = state.dragging
        && points.get(state.selected) == Some(&initial)
        && let Some(pos) = response.interact_pointer_pos()
    {
        let p = plot.bounded(points, state.selected, plot.point(pos));
        if response.drag_stopped_by(PointerButton::Primary) {
            points[state.selected] = p;
        } else if response.dragged_by(PointerButton::Primary) {
            preview = Some(p);
        }
    }
    if preview.is_none() {
        state.dragging = None;
    }
    if response.secondary_clicked()
        && let Some(pos) = response.interact_pointer_pos()
        && let Some(index) = plot.nearest(points, pos)
    {
        points.remove(index);
        state.selected = index.min(points.len().saturating_sub(1));
    }
    plot.draw(ui, points, state.selected, preview, playhead);
    if response.has_focus() {
        ui.painter()
            .rect_stroke(rect, 5., Stroke::new(1., AQUA), egui::StrokeKind::Inside);
    }
    response
        .on_hover_cursor(egui::CursorIcon::Crosshair)
        .on_hover_text(
            "Click to add. Drag to move. Right-click to delete. Tab to edit with buttons.",
        );
    ui.horizontal_wrapped(|ui| {
        ui.small(format!("1:1:000 → {}", time(end)));
        if ui.button("Add at playhead").clicked() {
            state.selected = insert(lane, points, playhead, None);
        }
    });
    if points.len() >= LIMIT {
        ui.small("Lane full. Delete a point before adding another.");
    }
    // All edits are also reachable with Tab and Enter/Space. No global
    // shortcut listener that could steal focus from another inspector field.
    if !points.is_empty() {
        let i = &mut state.selected;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            if ui
                .add_enabled(*i > 0, egui::Button::new("Previous"))
                .clicked()
            {
                *i -= 1;
            }
            ui.label(format!("{} / {}", *i + 1, points.len()));
            if ui
                .add_enabled(*i + 1 < points.len(), egui::Button::new("Next"))
                .clicked()
            {
                *i += 1;
            }
            if ui.button("Delete").clicked() {
                points.remove(*i);
            }
        });
        if let Some(p) = points.get(*i).copied() {
            let shown = preview.unwrap_or(p);
            ui.horizontal_wrapped(|ui| {
                if lane == Lane::Filter {
                    ui.push_id((*i, p.tick, p.value.to_bits()), |ui| {
                        filter_fields(ui, plot, points, *i, shown, &mut state.adjusting);
                    });
                } else {
                    ui.label(format!("Point at {}", time(shown.tick)))
                        .on_hover_text("Bar : beat : tick (960 ticks per beat)");
                    ui.label(lane.value(shown.value));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                for (label, dt) in [("Earlier", -STEP), ("Later", STEP)] {
                    if ui
                        .button(label)
                        .on_hover_text("Move by a sixteenth note")
                        .clicked()
                    {
                        points[*i] = plot.bounded(
                            points,
                            *i,
                            Point {
                                tick: p.tick.saturating_add(dt),
                                ..p
                            },
                        );
                    }
                }
                for (label, dv) in steps {
                    if ui.button(label).clicked() {
                        points[*i] = plot.bounded(
                            points,
                            *i,
                            Point {
                                value: if lane == Lane::Filter {
                                    p.value * dv
                                } else {
                                    p.value + dv
                                },
                                ..p
                            },
                        );
                    }
                }
            });
        }
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        for (label, a, b) in presets {
            if ui
                .button(label)
                .on_hover_text("Replace this curve across the displayed time range")
                .clicked()
            {
                *points = vec![
                    Point { tick: 0, value: a },
                    Point {
                        tick: end,
                        value: b,
                    },
                ];
                state.selected = 0;
            }
        }
        let clear = if lane == Lane::Filter {
            "Clear & bypass"
        } else {
            "Clear"
        };
        if ui
            .add_enabled(!points.is_empty(), egui::Button::new(clear))
            .on_hover_text("Clear this curve only")
            .clicked()
        {
            points.clear();
        }
    });
    ui.data_mut(|d| d.insert_temp(id, state));
    *points != original
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Event;
    use egui_kittest::{Harness, kittest::Queryable};

    fn inspector() -> Harness<'static, (Patch, usize)> {
        Harness::builder()
            .with_context_setup(rizz_ui::theme::install)
            .with_size(vec2(270., 600.))
            .build_ui_state(
                |ui, (patch, edits): &mut (Patch, usize)| {
                    if editor(ui, patch, 1920, 15360) {
                        patch.validate().unwrap();
                        *edits += 1;
                    }
                },
                (Patch::default(), 0),
            )
    }

    #[test]
    fn filter_log_scale_and_presets_work_in_a_narrow_inspector() {
        let mut h = inspector();
        for label in ["Fade in", "Filter", "Add at playhead"] {
            h.get_by_label(label).click();
            h.run_steps(3);
        }
        let volume = h.state().0.volume.clone();
        assert_eq!(h.state().0.cutoff[0].value, 1000.);
        for label in ["Open up", "Add at playhead", "+1 oct"] {
            h.get_by_label(label).click();
            h.run_steps(3);
        }
        // Seven octaves in four bars; insert at 1/8 of the range then double.
        assert!((h.state().0.cutoff[1].value - 458.502).abs() < 0.01);
        assert_eq!(h.state().1, 5);
        h.get_by_label("Close down").click();
        h.run_steps(3);
        assert_eq!(h.state().0.cutoff[0].value, 16000.);
        h.get_by_label("Clear & bypass").click();
        h.run_steps(3);
        assert!(h.state().0.cutoff.is_empty());
        h.get_by_label("Bypassed");
        assert_eq!(h.state().0.volume, volume);
        h.get_by_label_contains("Automation curve").click();
        h.run_steps(3);
        assert!((h.state().0.cutoff[0].value - 632.456).abs() < 0.01);
    }

    #[test]
    fn exact_filter_point_from_keyboard() {
        let mut h = inspector();
        for label in ["Filter", "Add at playhead"] {
            h.get_by_label(label).focus();
            h.run_steps(2);
            h.key_press(egui::Key::Enter);
            h.run_steps(3);
        }
        for (tabs, text) in [(1, "1234"), (2, "4321")] {
            h.get_by_label("Delete").focus();
            h.run_steps(2);
            for _ in 0..tabs {
                h.key_press(egui::Key::Tab);
                h.run_steps(2);
            }
            h.event(Event::Text(text.into()));
            h.run_steps(2);
            h.key_press(egui::Key::Enter);
            h.run_steps(3);
        }
        assert_eq!(
            h.state().0.cutoff,
            [Point {
                tick: 1234,
                value: 4321.
            }]
        );
        assert_eq!(h.state().1, 3);
    }

    #[test]
    fn inserts_on_ramp_edits_each_lane_independently() {
        let mut h = inspector();
        for label in ["Fade in", "Add at playhead"] {
            h.get_by_label(label).click();
            h.run_steps(3);
        }
        let volume = h.state().0.volume.clone();
        assert_eq!(
            volume[1],
            Point {
                tick: 1920,
                value: -52.5
            }
        );
        for label in [
            "Pan",
            "Left to right",
            "Add at playhead",
            "5% right",
            "Later",
        ] {
            h.get_by_label(label).click();
            h.run_steps(3);
        }
        assert_eq!(h.state().0.volume, volume);
        assert_eq!(
            h.state().0.pan[1],
            Point {
                tick: 2160,
                value: -0.7
            }
        );
        h.get_by_label("Delete").click();
        h.run_steps(3);
        assert_eq!(h.state().0.pan.len(), 2);
    }

    #[test]
    fn drag_previews_without_committing_until_release() {
        let mut h = inspector();
        let curve = h.get_by_label_contains("Automation curve");
        let start = curve.rect().center();
        curve.click();
        h.run_steps(3);
        let before = h.state().clone();
        assert_eq!(before.1, 1);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        h.event(button(start, true));
        h.run_steps(2);
        let end = start + vec2(40., -20.);
        h.event(Event::PointerMoved(end));
        h.run_steps(3);
        assert_eq!(h.state(), &before);
        h.event(button(end, false));
        h.run_steps(3);
        assert_eq!(h.state().1, 2);
        assert!(h.state().0.volume[0].tick > before.0.volume[0].tick);
        assert!(h.state().0.volume[0].value > before.0.volume[0].value);
    }
}
