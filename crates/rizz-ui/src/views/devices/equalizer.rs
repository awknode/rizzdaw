//! Eight-band EQ editor. All changes (including presets) follow the ordinary
//! parameter command path. Only selection and visualization live in egui.

use std::sync::Arc;

use egui::{Align2, Color32, Id, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};
use rizz_core::{edit::EditCommand, params::ParamDesc};
use rizz_dsp::equalizer::{self, BANDS, Band, MODES, ROWS};

use super::{
    DeviceCardData, DeviceChainAction as Action, ParamKnob, freq_to_norm, norm_to_freq,
    visuals::filter_uses_gain,
};
use crate::app_shell::control_help::register;
use crate::theme::{self, BG, STROKE, TEXT, TEXT_DIM, WARNING};
use crate::views::visualizer::SPECTRUM_FLOOR_DB;

const SHAPES: [&str; 6] = [
    "Bell",
    "Low shelf",
    "High shelf",
    "Notch",
    "High pass",
    "Low pass",
];
const RANGE: f32 = 18.0;

#[derive(Clone)]
struct Spectrum {
    rate: u32,
    db: Arc<[f32]>,
}

fn spectrum_id() -> Id {
    Id::unique("eq-master-spectrum")
}

/// Supply the shared master FFT on the UI thread, in one-sided dBFS bins
/// (DC through Nyquist). Pass an empty slice when there is no live signal.
pub fn set_equalizer_spectrum(ctx: &egui::Context, sample_rate: u32, db: &[f32]) {
    let spectrum = Spectrum {
        rate: sample_rate.max(1),
        db: Arc::from(db),
    };
    ctx.data_mut(|d| d.insert_temp(spectrum_id(), spectrum));
}

impl Spectrum {
    // Interpolate the lows, but preserve narrow peaks when several bins
    // land within one screen pixel at the top end of the log scale.
    fn level(&self, hz: f32, next_hz: f32) -> f32 {
        let last = self.db.len() - 1;
        let scale = 2.0 * last as f32 / self.rate as f32;
        let x = hz * scale;
        if x >= last as f32 {
            return 0.0;
        }
        let i = x as usize;
        let end = ((next_hz * scale) as usize).min(last);
        let db = if end > i + 1 {
            self.db[i..end]
                .iter()
                .copied()
                .fold(SPECTRUM_FLOOR_DB, f32::max)
        } else {
            egui::lerp(self.db[i]..=self.db[i + 1], x.fract())
        };
        if db.is_finite() {
            (1.0 - db / SPECTRUM_FLOOR_DB).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

fn color(i: usize) -> Color32 {
    theme::track_color([4, 8, 2, 6, 3, 9, 7, 11][i])
}

fn shape(b: Band) -> usize {
    MODES.iter().position(|&m| m == b.mode).unwrap_or_default()
}

fn handle(plot: Rect, b: Band) -> Pos2 {
    let gain = if filter_uses_gain(b.mode) { b.db } else { 0.0 };
    pos2(
        plot.left() + freq_to_norm(b.hz) * plot.width(),
        plot.center().y - gain * plot.height() / (2.0 * RANGE),
    )
}

fn draw_plot(
    ui: &Ui,
    frame: Rect,
    plot: Rect,
    spectrum: &Spectrum,
    settings: &[Band; BANDS],
    enabled: bool,
) {
    let p = ui.painter_at(frame);
    p.rect_filled(frame, theme::RADIUS_CONTROL, BG);
    for (hz, label) in [
        (20., "20"),
        (50., "50"),
        (100., "100"),
        (200., "200"),
        (500., "500"),
        (1000., "1k"),
        (2000., "2k"),
        (5000., "5k"),
        (10000., "10k"),
        (20000., "20k"),
    ] {
        let x = plot.left() + plot.width() * freq_to_norm(hz);
        p.vline(x, plot.y_range(), Stroke::new(1., STROKE));
        p.text(
            pos2(x, frame.bottom() - 2.),
            Align2::CENTER_BOTTOM,
            label,
            theme::mono(9.),
            TEXT_DIM,
        );
    }
    for db in [-18, -9, 0, 9, 18] {
        let y = plot.center().y - db as f32 * plot.height() / (2. * RANGE);
        p.hline(
            plot.x_range(),
            y,
            Stroke::new(1., if db == 0 { TEXT_DIM } else { STROKE }),
        );
        if db % 18 == 0 || plot.height() > 75. {
            p.text(
                pos2(plot.left() - 13., y),
                Align2::RIGHT_CENTER,
                format!("{db:+}"),
                theme::mono(9.),
                TEXT_DIM,
            );
        }
    }
    let steps = plot.width().ceil() as usize;
    if spectrum.db.len() >= 2 {
        let mut fill = egui::Mesh::default();
        let mut line = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let x = plot.left() + plot.width() * t;
            let v = spectrum.level(norm_to_freq(t), norm_to_freq(t + 1.0 / steps as f32));
            let tip = pos2(x, plot.bottom() - plot.height() * v);
            line.push(tip);
            let c = theme::rizz_gradient(t);
            fill.colored_vertex(tip, c.gamma_multiply(0.48));
            fill.colored_vertex(pos2(x, plot.bottom()), c.gamma_multiply(0.08));
            if i > 0 {
                let n = i as u32 * 2;
                fill.add_triangle(n - 2, n - 1, n);
                fill.add_triangle(n, n - 1, n + 1);
            }
        }
        p.add(Shape::mesh(fill));
        p.add(Shape::line(
            line,
            Stroke::new(1., theme::track_color(7).gamma_multiply(0.6)),
        ));
    }

    let response = equalizer::Response::new(settings, spectrum.rate);
    let mut frequencies: Vec<_> = (0..=steps)
        .map(|i| norm_to_freq(i as f32 / steps as f32))
        .collect();
    // Always sample exact centres so even very narrow notches are visible.
    frequencies.extend(settings.iter().map(|b| b.hz));
    frequencies.sort_unstable_by(f32::total_cmp);
    let points = frequencies
        .into_iter()
        .map(|hz| {
            let db = if enabled {
                response.magnitude_db(hz).clamp(-RANGE, RANGE)
            } else {
                0.
            };
            pos2(
                plot.left() + freq_to_norm(hz) * plot.width(),
                plot.center().y - db * plot.height() / (2. * RANGE),
            )
        })
        .collect();
    p.add(Shape::line(
        points,
        Stroke::new(2., if enabled { TEXT } else { TEXT_DIM }),
    ));
}

fn set(device: &DeviceCardData, d: ParamDesc, value: f32, actions: &mut Vec<Action>) {
    let old = device.param(d.key).map_or(d.default, |p| p.value);
    let value = d.clamp(value);
    if old != value {
        actions.push(Action::Command(EditCommand::SetParam {
            device: device.id,
            key: d.key.into(),
            value,
        }));
    }
}

struct Preset {
    name: &'static str,
    changes: &'static [(&'static str, f32)],
}

const PRESETS: &[Preset] = &[
    Preset {
        name: "Flat",
        changes: &[],
    },
    Preset {
        name: "Voice • clear",
        changes: &[
            ("band1_mode", 4.),
            ("band1_freq_hz", 78.),
            ("band3_gain_db", -2.5),
            ("band6_gain_db", 2.),
            ("band8_gain_db", 1.5),
        ],
    },
    Preset {
        name: "Drums • snap",
        changes: &[
            ("band1_freq_hz", 82.),
            ("band1_gain_db", 3.),
            ("band4_gain_db", -3.5),
            ("band6_freq_hz", 3500.),
            ("band6_gain_db", 3.),
            ("band6_q", 1.2),
        ],
    },
    Preset {
        name: "Tape • mellow",
        changes: &[
            ("band2_gain_db", 2.),
            ("band7_gain_db", -2.),
            ("band8_mode", 5.),
            ("band8_freq_hz", 9800.),
        ],
    },
    Preset {
        name: "Thin radio",
        changes: &[
            ("band1_mode", 4.),
            ("band1_freq_hz", 420.),
            ("band5_gain_db", 4.),
            ("band5_q", 1.8),
            ("band8_mode", 5.),
            ("band8_freq_hz", 3200.),
        ],
    },
];

fn apply_preset(device: &DeviceCardData, preset: &Preset, actions: &mut Vec<Action>) {
    let start = actions.len();
    for &d in equalizer::params() {
        let value = preset
            .changes
            .iter()
            .find(|(k, _)| *k == d.key)
            .map_or(d.default, |&(_, v)| v);
        set(device, d, value, actions);
    }
    if actions.len() != start {
        actions.insert(start, Action::BeginGesture(format!("EQ • {}", preset.name)));
        actions.push(Action::EndGesture);
    }
}

fn handles(
    ui: &Ui,
    device: &DeviceCardData,
    plot: Rect,
    settings: &[Band; BANDS],
    selected: &mut usize,
    actions: &mut Vec<Action>,
) {
    let front = *selected;
    let listening = settings.iter().any(|b| b.enabled && b.solo);
    for i in (0..BANDS).filter(|&i| i != front).chain([front]) {
        let b = settings[i];
        let pos = handle(plot, b);
        let id = Id::unique(("eq-handle", device.id, i));
        let response = ui.interact(
            Rect::from_center_size(pos, vec2(24., 24.)),
            id,
            Sense::click_and_drag(),
        );
        let name = format!("Band {} • {}", i + 1, SHAPES[shape(b)]);
        response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(b.hz), &name));
        register(&response, device, ROWS[i][2].key, b.hz);
        if response.clicked() || response.drag_started() {
            *selected = i;
        }
        let [_, _, freq, gain, q, _] = ROWS[i];
        if response.double_clicked() {
            let start = actions.len();
            set(device, freq, freq.default, actions);
            if filter_uses_gain(b.mode) {
                set(device, gain, gain.default, actions);
            }
            if actions.len() != start {
                actions.insert(start, Action::BeginGesture(name.clone()));
                actions.push(Action::EndGesture);
            }
        }
        if response.drag_started() {
            actions.push(Action::BeginGesture(name.clone()));
        }
        if response.dragged() {
            // Both speeds use relative motion. Releasing Shift must not
            // snap the handle back to the pointer's absolute position.
            let speed = if ui.input(|input| input.modifiers.shift) {
                0.1
            } else {
                1.
            };
            let delta = response.drag_delta() * speed;
            if delta.x != 0. {
                let t = freq_to_norm(b.hz) + delta.x / plot.width();
                set(device, freq, norm_to_freq(t), actions);
            }
            if filter_uses_gain(b.mode) && delta.y != 0. {
                set(
                    device,
                    gain,
                    b.db - delta.y * (2. * RANGE) / plot.height(),
                    actions,
                );
            }
        }
        if response.drag_stopped() {
            actions.push(Action::EndGesture);
        }
        if response.hovered() {
            let scroll = ui.input_mut(|input| std::mem::take(&mut input.smooth_scroll_delta.y));
            if scroll != 0.0 {
                *selected = i;
                set(device, q, b.q * (scroll * 0.005).exp(), actions);
            }
        }
        let c = if !device.enabled || !b.enabled || (listening && !b.solo) {
            TEXT_DIM
        } else {
            color(i)
        };
        let active = i == *selected || response.hovered() || response.has_focus();
        let p = ui.painter();
        if device.enabled && b.enabled && active {
            let axis = |desc: ParamDesc, horizontal: bool| {
                let Some([low, base, high]) = device.param(desc.key).and_then(|p| p.modulation)
                else {
                    return;
                };
                if !crate::vm::parameter::valid_span(&desc, [low, base, high]) {
                    return;
                }
                let point = |v| {
                    if horizontal {
                        pos2(egui::lerp(plot.x_range(), v), pos.y)
                    } else {
                        pos2(pos.x, egui::lerp(plot.bottom()..=plot.top(), v))
                    }
                };
                p.line_segment(
                    [point(low), point(high)],
                    Stroke::new(2., theme::signal::AQUA),
                );
                p.circle_filled(point(base), 2.5, TEXT);
            };
            axis(freq, true);
            if filter_uses_gain(b.mode) {
                axis(gain, false);
            }
        }
        if active {
            p.circle_filled(pos, 13., c.gamma_multiply(0.23));
            p.circle_stroke(pos, 10.5, Stroke::new(1., TEXT));
        }
        p.circle(pos, 8.5, if b.enabled { c } else { BG }, Stroke::new(1., c));
        p.text(
            pos,
            Align2::CENTER_CENTER,
            (i + 1).to_string(),
            theme::semibold(10.5),
            if b.enabled { BG } else { TEXT_DIM },
        );
        response
            .on_hover_cursor(egui::CursorIcon::Grab)
            .on_hover_text(format!(
                "{name} • {:.0} Hz • Q {:.2}\nDrag to adjust • Shift for fine • Wheel for Q\nDouble-click to reset • Ctrl-click a dial to type",
                b.hz, b.q
            ));
    }
}

fn numeric(ui: &mut Ui, device: &DeviceCardData, d: ParamDesc, actions: &mut Vec<Action>) {
    let param = device.param(d.key);
    let mut value = param.map_or(d.default, |p| p.value);
    let r = ui.add(
        ParamKnob::new(&mut value, d)
            .inline()
            .enabled(device.enabled && ui.is_enabled())
            .modulation(param.and_then(|p| p.modulation)),
    );
    register(&r, device, d.key, value);
    if r.drag_started() {
        actions.push(Action::BeginGesture(d.name.into()));
    }
    if r.changed() {
        set(device, d, value, actions);
    }
    if r.drag_stopped() {
        actions.push(Action::EndGesture);
    }
}

fn controls(ui: &mut Ui, device: &DeviceCardData, i: usize, b: Band, actions: &mut Vec<Action>) {
    let [on, mode, freq, gain, q, solo] = ROWS[i];
    ui.horizontal(|ui| {
        let label = if b.enabled { "On" } else { "Off" };
        let enabled = ui.add_sized(vec2(42., 22.), egui::Button::new(label).selected(b.enabled));
        register(&enabled, device, on.key, f32::from(b.enabled));
        if enabled.clicked() {
            set(device, on, f32::from(!b.enabled), actions);
        }
        let label = RichText::new("Solo").color(if b.solo { WARNING } else { TEXT });
        let solo_button = ui.add_enabled(
            b.enabled,
            egui::Button::new(label)
                .selected(b.solo)
                .min_size(vec2(48., 22.)),
        );
        register(&solo_button, device, solo.key, f32::from(b.solo));
        if solo_button.clicked() {
            set(device, solo, f32::from(!b.solo), actions);
        }
        let menu = egui::ComboBox::from_id_salt("shape")
            .width(102.)
            .selected_text(SHAPES[shape(b)])
            .show_ui(ui, |ui| {
                for (index, name) in SHAPES.iter().enumerate() {
                    if ui.selectable_label(shape(b) == index, *name).clicked() {
                        set(device, mode, index as f32, actions);
                    }
                }
            });
        register(&menu.response, device, mode.key, shape(b) as f32);
        ui.ctx().accesskit_node_builder(menu.response.id, |node| {
            node.set_label(format!("Band {} shape: {}", i + 1, SHAPES[shape(b)]));
        });
        numeric(ui, device, freq, actions);
        ui.add_enabled_ui(filter_uses_gain(b.mode), |ui| {
            numeric(ui, device, gain, actions)
        });
        numeric(ui, device, q, actions);
    });
}

pub(super) fn show(ui: &mut Ui, device: &DeviceCardData, actions: &mut Vec<Action>) {
    let id = Id::unique(("eq-selection", device.id));
    let mut selected = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or(4);
    let settings = equalizer::bands(|_, d| device.param(d.key).map(|p| p.value));
    let spectrum = ui
        .data(|d| d.get_temp::<Spectrum>(spectrum_id()))
        .unwrap_or(Spectrum {
            rate: 48000,
            db: Arc::default(),
        });
    ui.push_id(device.id, |ui| {
        let height = (ui.available_height() - 24.).clamp(140., 198.);
        ui.spacing_mut().item_spacing = vec2(4., 4.);
        ui.spacing_mut().interact_size.y = 22.;
        ui.horizontal(|ui| {
            for (i, b) in settings.iter().enumerate() {
                let label = RichText::new((i + 1).to_string())
                    .font(theme::mono(11.))
                    .color(if b.enabled { color(i) } else { TEXT_DIM });
                let button = egui::Button::new(label).selected(i == selected);
                let r = ui.add_sized(vec2(28., 22.), button);
                if b.enabled && b.solo {
                    ui.painter()
                        .circle_filled(r.rect.right_top() + vec2(-4., 4.), 2., WARNING);
                }
                if r.on_hover_text(format!(
                    "Band {} • {} • {:.0} Hz",
                    i + 1,
                    SHAPES[shape(*b)],
                    b.hz
                ))
                .clicked()
                {
                    selected = i;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button("Presets", |ui| {
                    for preset in PRESETS {
                        if ui.button(preset.name).clicked() {
                            apply_preset(device, preset, actions);
                            ui.close();
                        }
                    }
                });
                ui.add_space(4.);
                let status = if !device.enabled {
                    "BYPASS"
                } else if settings.iter().any(|b| b.solo && b.enabled) {
                    "SOLO"
                } else {
                    "Wheel: Q"
                };
                ui.label(
                    RichText::new(status)
                        .font(theme::mono(10.))
                        .color(if status == "SOLO" { WARNING } else { TEXT_DIM }),
                );
                ui.separator();
                let live = spectrum.db.len() >= 2;
                ui.label(
                    RichText::new(if live { "MASTER FFT" } else { "FFT idle" })
                        .font(theme::mono(10.))
                        .color(if live { color(6) } else { TEXT_DIM }),
                )
                .on_hover_text("Master spectrum • -84 to 0 dBFS • white line: EQ response");
            });
        });
        let (frame, _) = ui.allocate_exact_size(
            vec2(ui.available_width().max(560.), height - 52.),
            Sense::hover(),
        );
        let plot = Rect::from_min_max(frame.min + vec2(36., 12.), frame.max - vec2(16., 23.));
        if ui.is_rect_visible(frame) {
            draw_plot(ui, frame, plot, &spectrum, &settings, device.enabled);
        }
        handles(ui, device, plot, &settings, &mut selected, actions);
        ui.push_id(selected, |ui| {
            controls(ui, device, selected, settings[selected], actions)
        });
    });
    ui.data_mut(|d| d.insert_temp(id, selected));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, RawInput};
    use rizz_core::ids::DeviceId;

    fn card() -> DeviceCardData {
        DeviceCardData {
            id: DeviceId::from_u128(42),
            type_id: "builtin.equalizer".into(),
            title: "Equalizer".into(),
            enabled: true,
            compressor: None,
            key_peak: None,
            plugin_key_refusal: None,
            latency_samples: 0,
            params: equalizer::params()
                .iter()
                .map(|&desc| super::super::DeviceParamData {
                    desc,
                    value: desc.default,
                    modulation: None,
                })
                .collect(),
        }
    }

    #[test]
    fn preset_is_one_gesture_and_clears_previous_solo() {
        let mut device = card();
        device.param_mut("band2_solo").unwrap().value = 1.;
        let mut out = Vec::new();
        apply_preset(&device, &PRESETS[1], &mut out);
        assert!(matches!(out.first(), Some(Action::BeginGesture(_))));
        assert_eq!(out.last(), Some(&Action::EndGesture));
        assert!(out.iter().any(|a| matches!(a, Action::Command(EditCommand::SetParam{key,value,..}) if key == "band2_solo" && *value == 0.)));
        for preset in PRESETS {
            for &(key, value) in preset.changes {
                assert_eq!(device.param(key).unwrap().desc.clamp(value), value);
            }
        }
    }

    #[test]
    fn band_knobs_report_travel_and_honor_exact_entry_and_reset() {
        use egui_kittest::{Harness, kittest::Queryable};
        let mut device = card();
        let freq = device.param_mut("band5_freq_hz").unwrap();
        freq.value = 200.;
        freq.modulation = Some([0., 1., 1.]);
        let mut h = Harness::builder()
            .with_size(vec2(580., 245.))
            .with_step_dt(1. / 60.)
            .with_context_setup(theme::install)
            .build_ui_state(
                |ui, state: &mut (DeviceCardData, Vec<Action>)| {
                    let mut actions = vec![];
                    show(ui, &state.0, &mut actions);
                    for action in actions {
                        if let Action::Command(EditCommand::SetParam { key, value, .. }) = &action {
                            state.0.param_mut(key).unwrap().value = *value;
                        }
                        state.1.push(action);
                    }
                },
                (device, vec![]),
            );
        h.run_steps(3);
        assert!(
            h.query_by_value("200 Hz, modulation base 20.00 kHz, range 20 Hz to 20.00 kHz")
                .is_some()
        );
        assert!(h.get_by_label("Band 5 Q").rect().right() <= 580.);
        for _ in 0..2 {
            h.get_by_label("Band 5 frequency").click();
            h.run_steps(3);
        }
        assert_eq!(h.state().0.param("band5_freq_hz").unwrap().value, 1000.);
        h.get_by_label("Band 5 gain")
            .click_modifiers(egui::Modifiers::COMMAND);
        h.run_steps(4);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(3);
        h.event(Event::Text("-6dB".into()));
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert_eq!(h.state().0.param("band5_gain_db").unwrap().value, -6.);
        assert_eq!(h.state().1.len(), 2);
    }

    #[test]
    fn live_master_spectrum_and_drag_emit_expected_actions() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let device = card();
        let mut db = [-84.; 2049];
        db[128] = -21.;
        set_equalizer_spectrum(&ctx, 48000, &db);
        let spectrum = ctx.data(|d| d.get_temp::<Spectrum>(spectrum_id())).unwrap();
        assert_eq!(spectrum.level(1500., 1525.), 0.75);
        let frame = |mut events: Vec<Event>, scroll, shift| {
            let mut actions = Vec::new();
            events.push(Event::ModifiersChanged(egui::Modifiers {
                shift,
                ..Default::default()
            }));
            let input = RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(576., 240.))),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                ui.input_mut(|i| i.smooth_scroll_delta.y = scroll);
                show(ui, &device, &mut actions);
                assert!(ui.min_rect().width() <= 577.);
            });
            output.textures_delta.clear();
            actions
        };
        frame(vec![], 0., false);
        let id = Id::unique(("eq-handle", device.id, 4_usize));
        let pos = ctx.read_response(id).unwrap().rect.center();
        let end = pos + vec2(24., -10.);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Default::default(),
        };
        frame(vec![Event::PointerMoved(pos), button(pos, true)], 0., false);
        let actions = frame(vec![Event::PointerMoved(end)], 0., false);
        assert!(matches!(actions.first(), Some(Action::BeginGesture(_))));
        assert!(actions.iter().any(|a| matches!(a, Action::Command(EditCommand::SetParam{key,value,..}) if key == "band5_gain_db" && *value > 0.)));
        assert!(actions.iter().any(|a| matches!(a, Action::Command(EditCommand::SetParam{key,value,..}) if key == "band5_freq_hz" && *value > 1000.)));
        assert_eq!(
            frame(vec![button(end, false)], 0., false),
            [Action::EndGesture]
        );
        let wheel = frame(vec![Event::PointerMoved(pos)], 5., false);
        assert!(wheel.iter().any(|a| matches!(a, Action::Command(EditCommand::SetParam{key,value,..}) if key == "band5_q" && *value > 0.71)));
        frame(vec![Event::PointerMoved(pos), button(pos, true)], 0., true);
        let fine = frame(vec![Event::PointerMoved(end)], 0., true);
        let gain = |events: &[Action]| {
            events
                .iter()
                .find_map(|a| match a {
                    Action::Command(EditCommand::SetParam { key, value, .. })
                        if key == "band5_gain_db" =>
                    {
                        Some(*value)
                    }
                    _ => None,
                })
                .unwrap()
        };
        assert!((gain(&fine) - 0.1 * gain(&actions)).abs() < 1e-5);
        assert!(frame(vec![Event::PointerMoved(end)], 0., false).is_empty());
        assert_eq!(
            frame(vec![button(end, false)], 0., false),
            [Action::EndGesture]
        );
    }
}
