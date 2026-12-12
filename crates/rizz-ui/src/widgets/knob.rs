//! Rotary knob with a rizz-gradient value arc (R-UI-03, R-UI-04).

use std::ops::RangeInclusive;

use egui::{
    Align2, CursorIcon, Key, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, Widget, WidgetInfo,
};

use super::InteractState;
use super::value_field::{begin_exact_entry, exact_entry, exact_entry_active};
use crate::theme::paint_gradient_polyline;
use crate::theme::{self, ACCENT_A, BG, RAISED, STROKE, TEXT, TEXT_DIM, lerp_color};

/// What a double-click does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DoubleClick {
    /// Type an exact value (device parameters, R-UI-04).
    #[default]
    ExactEntry,
    /// Reset to the default (mixer pan, R-UI-03).
    Reset,
}

/// A rotary knob.
///
/// - Drag vertically to change it (hold Shift for fine control).
/// - Ctrl+click resets it to the default.
/// - A double-click types an exact value or resets, see [`DoubleClick`].
/// - When focused, the arrow keys step it and Home resets it.
#[must_use = "add it with `ui.add(...)`"]
pub struct Knob<'a> {
    value: &'a mut f32,
    range: RangeInclusive<f32>,
    default: f32,
    label: String,
    caption: Option<&'a str>,
    format: Box<dyn Fn(f32) -> String + 'a>,
    diameter: f32,
    inline: bool,
    bipolar: bool,
    double_click: DoubleClick,
    enabled: bool,
}

impl<'a> Knob<'a> {
    /// A knob for `value` in `range`.
    pub fn new(value: &'a mut f32, range: RangeInclusive<f32>, label: impl Into<String>) -> Self {
        let default = *range.start();
        Self {
            value,
            range,
            default,
            label: label.into(),
            caption: None,
            format: Box::new(|v| format!("{v:.2}")),
            diameter: 40.0,
            inline: false,
            bipolar: false,
            double_click: DoubleClick::ExactEntry,
            enabled: true,
        }
    }
    /// Short visual caption; keep the full label for hover and AccessKit.
    pub(crate) fn caption(mut self, caption: &'a str) -> Self {
        self.caption = Some(caption);
        self
    }
    /// Default value (reset target).
    pub fn default_value(mut self, d: f32) -> Self {
        self.default = d;
        self
    }
    /// Readout formatter.
    pub fn format(mut self, f: impl Fn(f32) -> String + 'a) -> Self {
        self.format = Box::new(f);
        self
    }
    /// Knob diameter in points.
    pub fn diameter(mut self, d: f32) -> Self {
        self.diameter = d;
        self
    }
    /// Put the value beside the knob instead of repeating the channel name.
    /// The full label remains available on hover and to assistive technology.
    pub(crate) fn inline(mut self, inline: bool) -> Self {
        self.inline = inline;
        self
    }
    /// Draw the arc from the centre (pan).
    pub fn bipolar(mut self, b: bool) -> Self {
        self.bipolar = b;
        self
    }
    /// Double-click behaviour.
    pub fn double_click(mut self, d: DoubleClick) -> Self {
        self.double_click = d;
        self
    }
    /// Enables or disables the knob.
    pub fn enabled(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }
}

const START: f32 = std::f32::consts::PI * 0.75;
const SWEEP: f32 = std::f32::consts::PI * 1.5;

impl Widget for Knob<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let d = self.diameter;
        let size = if self.inline {
            Vec2::new(d + 36.0, d)
        } else {
            Vec2::new(d.max(56.0), d + 34.0)
        };
        let sense = if self.enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let (rect, mut response) = ui.allocate_exact_size(size, sense);
        let id = response.id;
        let (lo, hi) = (*self.range.start(), *self.range.end());
        let old = *self.value;
        let span = (hi - lo).max(f32::EPSILON);
        let readout_rect = if self.inline {
            Rect::from_center_size(
                rect.right_center() - Vec2::new(16.0, 0.0),
                Vec2::new(32.0, 16.0),
            )
        } else {
            Rect::from_min_size(
                Pos2::new(rect.left(), rect.bottom() - 16.0),
                Vec2::new(rect.width(), 16.0),
            )
        };

        if exact_entry_active(ui, id) {
            let r = f64::from(lo)..=f64::from(hi);
            let entry = if self.inline {
                rect
            } else {
                readout_rect.expand2(Vec2::new(0.0, 2.0))
            };
            if let Some(v) = exact_entry(ui, id, entry, &r) {
                *self.value = v as f32;
            }
        } else if self.enabled {
            let ctrl = ui.input(|i| i.modifiers.command);
            if response.double_clicked() {
                match self.double_click {
                    DoubleClick::Reset => *self.value = self.default,
                    DoubleClick::ExactEntry => {
                        begin_exact_entry(ui, id, f64::from(*self.value), 2);
                        ui.ctx().request_repaint();
                    }
                }
            } else if response.clicked() && ctrl {
                *self.value = self.default;
            } else if response.dragged() {
                let fine = if ui.input(|i| i.modifiers.shift) {
                    0.1
                } else {
                    1.0
                };
                *self.value -= response.drag_delta().y / 200.0 * span * fine;
            }
            if response.has_focus() {
                super::lock_arrows(ui, id);
                ui.input(|i| {
                    let step = span / 50.0;
                    if i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowRight) {
                        *self.value += step;
                    }
                    if i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowLeft) {
                        *self.value -= step;
                    }
                    if i.key_pressed(Key::Home) {
                        *self.value = self.default;
                    }
                });
                if ui.input(|i| i.key_pressed(Key::Enter)) {
                    begin_exact_entry(ui, id, f64::from(*self.value), 2);
                }
            }
            response = response.on_hover_cursor(CursorIcon::ResizeVertical);
        }
        *self.value = self.value.clamp(lo, hi);
        if (*self.value - old).abs() > f32::EPSILON {
            response.mark_changed();
        }
        let value = *self.value;
        let text = (self.format)(value);
        let label = self.label.clone();
        let enabled = self.enabled;
        response.widget_info(|| {
            let mut i = WidgetInfo::slider(enabled, f64::from(value), &label);
            i.current_text_value = Some(text.clone());
            i
        });

        if self.inline || self.caption.is_some() {
            response = response.on_hover_text(&self.label);
        }
        if ui.is_rect_visible(rect) && !(self.inline && exact_entry_active(ui, id)) {
            let st = InteractState::new(ui, &response, self.enabled);
            let t = (value - lo) / span;
            let anim_t = theme::animate(ui.ctx(), id.with("t"), t, 0.06);
            let center = if self.inline {
                rect.left_center() + Vec2::new(d * 0.5, 0.0)
            } else {
                Pos2::new(rect.center().x, rect.top() + 14.0 + d * 0.5)
            };
            paint_knob(ui, center, d, anim_t, self.bipolar, &st);
            let p = ui.painter();
            if !self.inline {
                p.text(
                    Pos2::new(rect.center().x, rect.top()),
                    Align2::CENTER_TOP,
                    self.caption.unwrap_or(&self.label),
                    theme::medium(theme::FONT_SMALL),
                    if st.enabled {
                        TEXT_DIM
                    } else {
                        TEXT_DIM.gamma_multiply(0.5)
                    },
                );
            }
            if !exact_entry_active(ui, id) {
                p.text(
                    readout_rect.center(),
                    Align2::CENTER_CENTER,
                    &text,
                    theme::mono(theme::FONT_SMALL),
                    if st.enabled {
                        TEXT
                    } else {
                        TEXT_DIM.gamma_multiply(0.5)
                    },
                );
            }
            if st.focused {
                theme::paint_focus_ring(
                    p,
                    Rect::from_center_size(center, Vec2::splat(d)),
                    (d * 0.5) as u8,
                );
            }
        }
        response
    }
}

/// Paints a knob at `center` showing normalized value `t` in state `st`.
pub fn paint_knob(ui: &Ui, center: Pos2, d: f32, t: f32, bipolar: bool, st: &InteractState) {
    let p = ui.painter();
    let r_arc = d * 0.5;
    let arc = |a0: f32, a1: f32, r: f32| -> Vec<Pos2> {
        let n = ((a1 - a0).abs() / 0.08).ceil().max(2.0) as usize;
        (0..=n)
            .map(|i| {
                let a = a0 + (a1 - a0) * i as f32 / n as f32;
                center + Vec2::angled(a) * r
            })
            .collect()
    };
    // Track.
    p.add(egui::Shape::line(
        arc(START, START + SWEEP, r_arc - 2.0),
        Stroke::new(3.0, lerp_color(BG, STROKE, 1.0)),
    ));
    // Value arc.
    let (a0, a1) = if bipolar {
        let mid = START + SWEEP * 0.5;
        (mid, START + SWEEP * t)
    } else {
        (START, START + SWEEP * t)
    };
    if (a1 - a0).abs() > 0.01 {
        let (a0, a1) = if a1 < a0 { (a1, a0) } else { (a0, a1) };
        let alpha = if st.enabled { 1.0 } else { 0.35 };
        paint_gradient_polyline(p, &arc(a0, a1, r_arc - 2.0), 3.0, alpha);
    }
    // Body.
    let body_r = r_arc - 7.0;
    p.circle_filled(
        center + Vec2::new(0.0, 1.5),
        body_r,
        egui::Color32::from_black_alpha(90),
    );
    let fill = lerp_color(
        RAISED,
        TEXT,
        0.04 + 0.05 * st.hover + if st.pressed { 0.05 } else { 0.0 },
    );
    p.circle(
        center,
        body_r,
        fill,
        Stroke::new(1.0, lerp_color(STROKE, ACCENT_A, 0.5 * st.hover)),
    );
    // Indicator.
    let a = START + SWEEP * t;
    let col = if st.enabled {
        TEXT
    } else {
        TEXT_DIM.gamma_multiply(0.5)
    };
    p.line_segment(
        [
            center + Vec2::angled(a) * (body_r * 0.35),
            center + Vec2::angled(a) * (body_r - 2.0),
        ],
        Stroke::new(2.0, col),
    );
}
