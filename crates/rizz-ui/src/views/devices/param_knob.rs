//! Parameter knob honouring `ParamDesc` units and scales (R-UI-04).
//!
//! The shared `Knob` widget is deliberately generic and linear. Device
//! parameters need the descriptor's taper (notably log-frequency), so this
//! control implements the same interaction contract around normalized values
//! while reusing the shared knob painting and exact-entry machinery.

use egui::{Align2, CursorIcon, Key, Pos2, Rect, Response, Sense, Ui, Vec2, Widget, WidgetInfo};
use rizz_core::params::{ParamDesc, ParamUnit};

use crate::theme::{self, TEXT, TEXT_DIM};
use crate::widgets::InteractState;
use crate::widgets::knob::paint_knob;
use crate::widgets::value_field::{begin_exact_entry, entry_with, exact_entry_active};

/// A descriptor-aware rotary parameter control.
///
/// - vertical dragging follows `desc.scale` (`freq_hz` moves in log Hz);
/// - Shift is fine control;
/// - double-click resets to `desc.default`; wheel steps in normalized space;
/// - Ctrl+click (or Enter when focused) types a value with units;
/// - enumerated parameters step through their stable choices.
#[must_use = "add it with `ui.add(...)`"]
pub struct ParamKnob<'a> {
    inline: bool,
    modulation: Option<[f32; 3]>,
    value: &'a mut f32,
    desc: ParamDesc,
    diameter: f32,
    enabled: bool,
}

impl<'a> ParamKnob<'a> {
    /// A knob editing the plain `value` described by `desc`.
    pub fn new(value: &'a mut f32, desc: ParamDesc) -> Self {
        Self {
            inline: false,
            value,
            desc,
            modulation: None,
            diameter: 40.0,
            enabled: true,
        }
    }

    /// Display the active plan's normalized range without moving the editable base.
    pub fn modulation(mut self, range: Option<[f32; 3]>) -> Self {
        self.modulation = range;
        self
    }

    /// Knob diameter in points.
    pub fn diameter(mut self, diameter: f32) -> Self {
        self.diameter = diameter;
        self
    }

    /// Compact EQ strip: keep the taper, gestures and accessible name of
    /// the full control, but put the editable readout beside the dial.
    pub(super) fn inline(mut self) -> Self {
        self.inline = true;
        self.diameter = 20.;
        self
    }

    /// Enables or disables the control (a bypassed device dims its knobs).
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

fn exact_decimals(desc: &ParamDesc) -> usize {
    match desc.unit {
        ParamUnit::Hz | ParamUnit::Ms => 2,
        ParamUnit::Db | ParamUnit::Ratio => 2,
        ParamUnit::Percent | ParamUnit::Pan | ParamUnit::None => 3,
    }
}

impl Widget for ParamKnob<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let d = self.diameter;
        // Preserve the full descriptor name for keyboard users and AccessKit.
        // The high-pass title is wider than the default 56-point knob cell.
        let min_width = match self.desc.key {
            "key_hp" => 84.0,
            "key_hp_hz" => 66.0,
            _ => 56.0,
        };
        let size = if self.inline {
            Vec2::new(98., 24.)
        } else {
            Vec2::new(d.max(min_width), d + 34.0)
        };
        let sense = if self.enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let (rect, mut response) = ui.allocate_exact_size(size, sense);
        let id = response.id;
        let desc = self.desc;
        let old = *self.value;
        let readout_rect = if self.inline {
            Rect::from_min_max(
                rect.min + Vec2::new(d + 5., 3.),
                rect.max - Vec2::new(0., 3.),
            )
        } else {
            Rect::from_min_size(
                Pos2::new(rect.left(), rect.bottom() - 16.0),
                Vec2::new(rect.width(), 16.0),
            )
        };

        if exact_entry_active(ui, id) {
            let range = f64::from(desc.min)..=f64::from(desc.max);
            if let Some(v) = entry_with(
                ui,
                id,
                readout_rect.expand2(Vec2::new(0.0, 2.0)),
                &range,
                |s| crate::widgets::units::parameter(&desc, s).map(f64::from),
            ) && self.enabled
            {
                *self.value = desc.clamp(v as f32);
            }
        } else if self.enabled {
            let ctrl = ui.input(|i| i.modifiers.command || i.modifiers.ctrl);
            if response.double_clicked() {
                *self.value = desc.default;
            } else if response.clicked() && ctrl {
                begin_exact_entry(ui, id, f64::from(*self.value), exact_decimals(&desc));
                ui.ctx().request_repaint();
            } else if response.dragged() {
                let fine = if ui.input(|i| i.modifiers.shift) {
                    0.1
                } else {
                    1.0
                };
                let mut n = desc.normalize(*self.value);
                n -= response.drag_delta().y / 200.0 * fine;
                *self.value = desc.denormalize(n);
            } else {
                let steps = crate::widgets::knob::wheel(ui, &response);
                if steps != 0. {
                    *self.value = if desc.is_discrete() {
                        desc.clamp(*self.value + steps)
                    } else {
                        desc.denormalize(desc.normalize(*self.value) + steps / 50.)
                    };
                }
            }
            if response.has_focus() {
                crate::widgets::lock_arrows(ui, id);
                ui.input(|i| {
                    if desc.is_discrete() {
                        if i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowRight) {
                            *self.value = desc.clamp(*self.value + 1.0);
                        }
                        if i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowLeft) {
                            *self.value = desc.clamp(*self.value - 1.0);
                        }
                    } else {
                        let step = 1.0 / 50.0;
                        if i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowRight) {
                            *self.value = desc.denormalize(desc.normalize(*self.value) + step);
                        }
                        if i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowLeft) {
                            *self.value = desc.denormalize(desc.normalize(*self.value) - step);
                        }
                    }
                    if i.key_pressed(Key::Home) {
                        *self.value = desc.default;
                    }
                });
                if ui.input(|i| i.key_pressed(Key::Enter)) {
                    begin_exact_entry(ui, id, f64::from(*self.value), exact_decimals(&desc));
                }
            }
            response = response.on_hover_cursor(CursorIcon::ResizeVertical);
        }

        *self.value = desc.clamp(*self.value);
        if (*self.value - old).abs() > f32::EPSILON {
            response.mark_changed();
        }
        let value = *self.value;
        let text = if self.inline && desc.key.ends_with("_q") {
            format!("Q {value:.2}")
        } else {
            format_param_value(&desc, value)
        };
        let label = desc.name.to_owned();
        let enabled = self.enabled;
        let span = self.modulation.filter(|&[low, base, high]| {
            enabled && !desc.is_discrete() && 0. <= low && low <= base && base <= high && high <= 1.
        });
        response.widget_info(|| {
            let mut i = WidgetInfo::slider(enabled, f64::from(value), &label);
            i.current_text_value = Some(if let Some(range) = span {
                let [low, base, high] =
                    range.map(|x| format_param_value(&desc, desc.denormalize(x)));
                format!("{text}, modulation base {base}, range {low} to {high}")
            } else {
                text.clone()
            });
            i
        });

        if ui.is_rect_visible(rect) {
            let st = InteractState::new(ui, &response, self.enabled);
            let n = desc.normalize(value);
            let anim_t = theme::animate(ui.ctx(), id.with("t"), n, 0.06);
            let center = if self.inline {
                rect.left_center() + Vec2::new(d * 0.5 + 2., 0.)
            } else {
                Pos2::new(rect.center().x, rect.top() + 14.0 + d * 0.5)
            };
            let bipolar = desc.min < 0.0 && desc.max > 0.0;
            paint_knob(ui, center, d, anim_t, bipolar, &st);
            if let Some(range) = span {
                crate::widgets::knob::paint_range(ui, center, d, range);
            }
            let p = ui.painter();
            let dim = if st.enabled {
                TEXT_DIM
            } else {
                TEXT_DIM.gamma_multiply(0.5)
            };
            if !self.inline {
                p.text(
                    Pos2::new(rect.center().x, rect.top()),
                    Align2::CENTER_TOP,
                    desc.name,
                    theme::medium(theme::FONT_SMALL),
                    dim,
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

/// Formats a plain parameter value using its descriptor unit and choices.
///
/// Examples: log-frequency values read as `440 Hz` or `1.25 kHz`, ratios as
/// `4.00:1`, percentages as `85%`, and pan as `C`/`25L`/`25R`.
#[must_use]
pub fn format_param_value(desc: &ParamDesc, value: f32) -> String {
    if desc.is_discrete() {
        let i = desc.clamp(value).round().clamp(0.0, desc.max) as usize;
        return match desc.choices.get(i).copied().unwrap_or("unknown") {
            "db_12" => "12 dB/oct".into(),
            "db_24" => "24 dB/oct".into(),
            choice => choice.replace('_', " "),
        };
    }
    match desc.unit {
        ParamUnit::Db => format!("{value:+.1} dB").replace('-', "−"),
        ParamUnit::Hz => {
            if value.abs() >= 1000.0 {
                format!("{:.2} kHz", value / 1000.0)
            } else {
                format!("{value:.0} Hz")
            }
        }
        ParamUnit::Ratio => format!("{value:.1}:1"),
        ParamUnit::Ms => {
            if value < 10.0 {
                format!("{value:.1} ms")
            } else {
                format!("{value:.0} ms")
            }
        }
        ParamUnit::Percent => format!("{value:.0}%"),
        ParamUnit::Pan => {
            if value.abs() < 0.005 {
                "C".to_owned()
            } else if value < 0.0 {
                format!("{:.0}L", -value * 100.0)
            } else {
                format!("{:.0}R", value * 100.0)
            }
        }
        ParamUnit::None => format!("{value:.2}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};
    use rizz_core::params::ParamScale;

    fn freq() -> ParamDesc {
        rizz_dsp::filter_params()[1]
    }

    fn scroll() -> egui::Event {
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0., 1.),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn modulation_readout_keeps_the_manual_control_and_rejects_bad_ranges() {
        let desc = freq();
        let mut h = Harness::builder()
            .with_size(egui::vec2(240., 180.))
            .with_context_setup(theme::install)
            .build_ui_state(
                move |ui, state: &mut (f32, [f32; 3])| {
                    assert!(
                        !ui.add(ParamKnob::new(&mut state.0, desc).modulation(Some(state.1)))
                            .changed()
                    );
                },
                (200., [0., 1., 1.]),
            );
        h.run_steps(3);
        assert!(
            h.query_by_value("200 Hz, modulation base 20.00 kHz, range 20 Hz to 20.00 kHz")
                .is_some()
        );
        h.state_mut().1 = [0., f32::NAN, 1.];
        h.run_steps(3);
        assert!(h.query_by_value("200 Hz").is_some());
        assert_eq!(h.state().0, 200.);
    }

    #[test]
    fn parameter_wheel_and_reset_each_commit_once() {
        let desc = freq();
        let mut h = Harness::builder()
            .with_step_dt(1. / 60.)
            .with_size(egui::vec2(240., 180.))
            .with_context_setup(crate::theme::install)
            .build_ui_state(
                move |ui, state: &mut (f32, usize)| {
                    if ui.add(ParamKnob::new(&mut state.0, desc)).changed() {
                        state.1 += 1;
                    }
                },
                (200., 0),
            );
        h.get_by_label(desc.name).hover();
        h.run_steps(3);
        h.event(scroll());
        h.run_steps(4);
        assert!((h.state().0 - 229.6307).abs() < 0.01);
        assert_eq!(h.state().1, 1);
        for _ in 0..2 {
            h.get_by_label(desc.name).click();
            h.run_steps(3);
        }
        assert_eq!(*h.state(), (desc.default, 2));
    }

    #[test]
    fn typed_frequency_ignores_wheel_and_commits_once() {
        let desc = freq();
        let mut h = Harness::builder()
            .with_step_dt(1. / 60.)
            .with_size(egui::vec2(240., 180.))
            .with_context_setup(crate::theme::install)
            .build_ui_state(
                move |ui, state: &mut (f32, usize)| {
                    if ui.add(ParamKnob::new(&mut state.0, desc)).changed() {
                        state.1 += 1;
                    }
                },
                (200., 0),
            );
        h.get_by_label(desc.name)
            .click_modifiers(egui::Modifiers::COMMAND);
        h.run_steps(5);
        h.event(scroll());
        h.run_steps(2);
        assert_eq!(*h.state(), (200., 0));
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
        h.run_steps(3);
        h.event(egui::Event::Text("1.2k".into()));
        h.run_steps(2);
        h.key_press(Key::Enter);
        h.run_steps(3);
        assert_eq!(*h.state(), (1200., 1));
    }

    #[test]
    fn hz_format_uses_hz_and_khz() {
        let d = freq();
        assert_eq!(format_param_value(&d, 440.0), "440 Hz");
        assert_eq!(format_param_value(&d, 1250.0), "1.25 kHz");
    }

    #[test]
    fn descriptor_scale_is_logarithmic() {
        let d = freq();
        assert_eq!(d.scale, ParamScale::Log);
        assert!((d.normalize(632.455_5) - 0.5).abs() < 1e-3);
        assert!((d.denormalize(0.5) - 632.455_5).abs() < 0.2);
    }

    #[test]
    fn discrete_format_uses_choice_names() {
        let d = rizz_dsp::filter_params()[0];
        assert_eq!(format_param_value(&d, 4.0), "peak");
        assert_eq!(format_param_value(&d, 1.0), "high pass");
        let slope = rizz_dsp::filter_params()
            .iter()
            .find(|d| d.key == "slope")
            .unwrap();
        assert_eq!(format_param_value(slope, 0.0), "12 dB/oct");
        assert_eq!(format_param_value(slope, 1.0), "24 dB/oct");
    }
}
