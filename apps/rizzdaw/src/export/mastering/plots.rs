use super::Take;
use egui::{Align2, Color32, FontId, Sense, Ui, pos2, vec2};
use rizz_ui::{
    theme::{
        BG, STROKE, TEXT_DIM, WARNING,
        signal::{self, AQUA, LILAC},
    },
    views::visualizer::{FFT_SIZE, SpectrumAnalyzer},
};

#[derive(Default)]
pub(super) struct Plots {
    fft: SpectrumAnalyzer,
}

impl Plots {
    pub fn show(&mut self, ui: &mut Ui, take: &Take, cursor: f64, reference: bool) {
        let color = if reference { LILAC } else { AQUA };
        let levels = &take.levels;
        let window = take.at(cursor);
        let end = ((cursor * f64::from(levels.sample_rate)) as usize)
            .clamp(FFT_SIZE.min(take.samples.len()), take.samples.len());
        let data = &take.samples[end.saturating_sub(FFT_SIZE)..end];
        signal::inset().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                signal::section(
                    ui,
                    if reference {
                        "B · SOURCE"
                    } else {
                        "A · SOURCE"
                    },
                    color,
                );
                ui.label(signal::value(format!("{:.2} s", levels.duration_seconds)));
                ui.label(signal::hint("Before trim · LUFS windows end at cursor"));
            });
            ui.horizontal_wrapped(|ui| {
                for (label, value, tip) in [
                    (
                        "Integrated",
                        levels.integrated_lufs,
                        "Gated loudness · whole file",
                    ),
                    ("Short-term", window.short, "3 s · ungated"),
                    ("Momentary", window.momentary, "400 ms · ungated"),
                    (
                        "True peak",
                        take.peak,
                        "4× interpolated estimate · whole file",
                    ),
                    (
                        "L/R correlation",
                        levels.stereo_correlation,
                        "Whole file · negative values can indicate mono cancellation",
                    ),
                ] {
                    ui.vertical(|ui| {
                        ui.set_width(126.);
                        ui.label(signal::hint(label)).on_hover_text(tip);
                        let warn = value.is_some_and(|v| match label {
                            "True peak" => v > -1.,
                            "L/R correlation" => v < 0.,
                            _ => false,
                        });
                        let text = value.map_or_else(
                            || "—".into(),
                            |v| match label {
                                "True peak" => format!("{v:.1} dBTP"),
                                "L/R correlation" => format!("{v:+.2}"),
                                _ => format!("{v:.1} LUFS"),
                            },
                        );
                        ui.label(signal::value(text).size(15.).color(if warn {
                            WARNING
                        } else {
                            color
                        }));
                    });
                }
            });
            if ui.available_width() >= 440. {
                ui.horizontal(|ui| {
                    self.spectrum(
                        ui,
                        data,
                        levels.sample_rate,
                        ui.available_width() - 174.,
                        color,
                    );
                    scope(ui, data, color);
                });
            } else {
                self.spectrum(ui, data, levels.sample_rate, ui.available_width(), color);
                scope(ui, data, color);
            }
        });
    }

    // Combine the channels in the frequency domain to retain anti-phase content.
    fn bins(&mut self, data: &[[f32; 2]]) -> Vec<f32> {
        let mut db = vec![-84_f32; FFT_SIZE / 2 + 1];
        for ch in 0..2 {
            self.fft.reset();
            let samples: Vec<_> = data.iter().map(|s| s[ch].clamp(-1e6, 1e6)).collect();
            for (v, &x) in db.iter_mut().zip(self.fft.analyze(&samples)) {
                *v = v.max(x);
            }
        }
        db
    }

    fn spectrum(&mut self, ui: &mut Ui, data: &[[f32; 2]], rate: u32, width: f32, color: Color32) {
        let (rect, response) = ui.allocate_exact_size(vec2(width, 134.), Sense::hover());
        response.on_hover_text("Spectrum · louder channel per bin · Hann 4096 · –84 to 0 dBFS");
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 6., BG);
        let area = rect.shrink2(vec2(13., 20.));
        let font = FontId::monospace(11.);
        p.text(
            rect.min + vec2(8., 4.),
            Align2::LEFT_TOP,
            "SPECTRUM   ·   dBFS",
            font.clone(),
            TEXT_DIM,
        );
        let top = (rate as f32 * 0.5).min(20_000.);
        let x = |f: f32| area.left() + area.width() * (f / 20.).ln() / (top / 20.).ln();
        for (f, label) in [(20., "20"), (100., "100"), (1000., "1k"), (10000., "10k")] {
            if f <= top {
                p.vline(x(f), area.y_range(), (1., STROKE));
                p.text(
                    pos2(x(f), area.bottom() + 3.),
                    Align2::CENTER_TOP,
                    label,
                    font.clone(),
                    TEXT_DIM,
                );
            }
        }
        for i in 0..=4 {
            p.hline(
                area.x_range(),
                area.top() + area.height() * i as f32 / 4.,
                (1., STROKE),
            );
        }
        let mut bars = [0_f32; 120];
        for (bin, db) in self.bins(data).into_iter().enumerate().skip(1) {
            let f = bin as f32 * rate as f32 / FFT_SIZE as f32;
            if !(20.0..=top).contains(&f) {
                continue;
            }
            let i = (((x(f) - area.left()) / area.width() * 120.) as usize).min(119);
            bars[i] = bars[i].max((1. + db / 84.).clamp(0., 1.));
        }
        let step = area.width() / 120.;
        for (i, h) in bars.into_iter().enumerate() {
            p.vline(
                area.left() + (i as f32 + 0.5) * step,
                area.bottom() - area.height() * h..=area.bottom(),
                (step * 0.75, color),
            );
        }
    }
}

fn scope(ui: &mut Ui, data: &[[f32; 2]], color: Color32) {
    let (rect, response) = ui.allocate_exact_size(vec2(158., 134.), Sense::hover());
    response
        .on_hover_text("Vectorscope · vertical is mono, horizontal is out of phase · auto-scaled");
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 6., BG);
    p.text(
        rect.center_top() + vec2(0., 4.),
        Align2::CENTER_TOP,
        "VECTORSCOPE",
        FontId::monospace(11.),
        TEXT_DIM,
    );
    let c = rect.center() + vec2(0., 8.);
    p.circle_stroke(c, 50., (1., STROKE));
    for dir in [
        vec2(0., 50.),
        vec2(50., 0.),
        vec2(35., 35.),
        vec2(-35., 35.),
    ] {
        p.line_segment([c - dir, c + dir], (1., STROKE));
    }
    let peak = data.iter().flatten().fold(0.001_f32, |m, v| m.max(v.abs()));
    for &[l, r] in data.iter().rev().take(1024) {
        let (l, r) = (l / peak, r / peak);
        p.circle_filled(c + vec2(r - l, -l - r) * 25., 1., color.gamma_multiply(0.5));
    }
}
