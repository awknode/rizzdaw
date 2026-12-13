//! Control-rate illustrations. Don't label modeled shapes as measured meters.
use super::{BuiltinKind as K, DeviceCardData, DeviceChainAction as Action, EditCommand, theme};
use egui::{Sense, Shape, Stroke, Ui, pos2, vec2};

pub(super) fn presets(ui: &mut Ui, kind: K, device: &DeviceCardData, out: &mut Vec<Action>) {
    ui.menu_button("Presets…", |ui| {
        let mut choice = None;
        if ui.button("Reset to defaults").clicked() {
            choice = Some(&[][..]);
        }
        for &(_, name, stages) in rizz_dsp::chains::FACTORY {
            for &(k, settings) in stages {
                if k == kind && !settings.is_empty() && ui.button(name).clicked() {
                    choice = Some(settings);
                }
            }
        }
        if let Some(values) = choice {
            out.push(Action::BeginGesture(format!("{} preset", device.title)));
            for p in &device.params {
                let value = values
                    .iter()
                    .find(|(k, _)| *k == p.desc.key)
                    .map_or(p.desc.default, |&(_, v)| v);
                if p.value != value {
                    out.push(Action::Command(EditCommand::SetParam {
                        device: device.id,
                        key: p.desc.key.into(),
                        value,
                    }));
                }
            }
            out.push(Action::EndGesture);
            ui.close();
        }
    });
}

pub(super) fn panel(ui: &mut Ui, d: &DeviceCardData, k: K, w: f32) -> Vec<usize> {
    if k == K::Multiband {
        let id = ui.scope_id().with(("multiband", d.id));
        let mut page = ui.data_mut(|m| m.get_temp::<usize>(id).unwrap_or(0));
        ui.horizontal(|ui| {
            for (i, label) in ["Crossovers", "Low", "Mid", "High"].into_iter().enumerate() {
                ui.selectable_value(&mut page, i, label);
            }
        });
        ui.data_mut(|m| m.insert_temp(id, page));
        let low = d.param("low_hz").map_or(160., |p| p.value);
        let high = d.param("high_hz").map_or(3200., |p| p.value);
        let (r, _) = ui.allocate_exact_size(vec2(w, 26.), Sense::hover());
        let x = |hz: f32| r.left() + w * (hz / 20.).log10() / 3.;
        for (i, edge) in [20., low, high, 20000.].windows(2).enumerate() {
            let rect = egui::Rect::from_x_y_ranges(x(edge[0])..=x(edge[1]), r.y_range()).shrink(1.);
            let ink = theme::TRACK_COLORS[[4, 7, 9][i]];
            ui.painter().rect_filled(
                rect,
                3,
                ink.gamma_multiply(if page == i + 1 { 0.42 } else { 0.17 }),
            );
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("{:.0}–{:.0} Hz", edge[0], edge[1]),
                theme::mono(10.),
                ink,
            );
        }
        return if page == 0 {
            vec![0, 1]
        } else {
            let start = 2 + (page - 1) * 7;
            (start..start + 7).collect()
        };
    }
    let get = |key: &str| d.param(key).map_or(0., |p| p.value);
    let (r, resp) = ui.allocate_exact_size(vec2(w, 47.), Sense::hover());
    resp.on_hover_text("Schematic · follows parameter settings");
    let paint = ui.painter_at(r);
    paint.rect_filled(r, 4, theme::BG);
    let ink = if d.enabled {
        theme::signal::AQUA
    } else {
        theme::TEXT_DIM
    };
    let pt = |x: f32, y: f32| pos2(r.left() + x * w, r.center().y - y * 20.);
    paint.line_segment([pt(0., 0.), pt(1., 0.)], Stroke::new(1., theme::STROKE));
    if matches!(k, K::Delay | K::Reverb) {
        let n = if k == K::Delay { 10 } else { 120 };
        for i in 0..n {
            let t = i as f32 / n as f32;
            let (x, y) = if k == K::Delay {
                let sign = if get("ping_pong") > 0.5 && i % 2 == 1 {
                    -1.
                } else {
                    1.
                };
                (t + 0.05, sign * (get("feedback") * 0.01).powi(i))
            } else {
                (
                    0.02 + t * 0.83 + get("predelay_ms") / 2000.,
                    (i as f32 * 1.41).sin() * (-t * 4500. / get("decay_ms").max(150.)).exp(),
                )
            };
            paint.line_segment([pt(x, 0.), pt(x, y)], Stroke::new(2., ink));
        }
    } else {
        let curves = if matches!(k, K::Chorus | K::Flanger | K::Phaser | K::Imager) {
            2
        } else {
            1
        };
        for channel in 0..curves {
            let points = (0..=160)
                .map(|i| {
                    let x = i as f32 / 160.;
                    let s = x * 2. - 1.;
                    let y = match k {
                        K::Chorus | K::Flanger | K::Phaser => {
                            (std::f32::consts::TAU
                                * (x * (0.8 + get("rate_hz"))
                                    + channel as f32 * get("stereo") / 200.))
                                .sin()
                                * get("depth")
                                / 100.
                        }
                        K::Imager => {
                            (x * 14. + channel as f32 * get("width") / 100.).sin()
                                * (1.
                                    - (get("balance") * if channel == 0 { 1. } else { -1. })
                                        .max(0.))
                        }
                        K::Saturation | K::Distortion => {
                            (s * 10f32.powf(get("drive_db") / 20.)).tanh()
                        }
                        K::Limiter => {
                            ((x * 60. - 60. + get("drive_db")).min(get("ceiling_db")) + 30.) / 30.
                        }
                        K::Gate => {
                            s - if x * 90. - 90. < get("threshold_db") {
                                get("range_db") / 45.
                            } else {
                                0.
                            }
                        }
                        K::DeEsser => {
                            -get("range_db") / 24.
                                * (-((x * 14000. - get("freq_hz")) / 1700.).powi(2)).exp()
                        }
                        _ => 0.,
                    };
                    pt(x, y.clamp(-1., 1.))
                })
                .collect();
            paint.add(Shape::line(
                points,
                Stroke::new(
                    1.5,
                    if channel == 0 {
                        ink
                    } else {
                        theme::signal::LILAC
                    },
                ),
            ));
        }
    }
    (0..d.params.len()).collect()
}
