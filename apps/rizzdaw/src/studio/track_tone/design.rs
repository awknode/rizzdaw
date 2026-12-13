//! Audition scratchpad. No document or roll mutation until explicitly applied.
use egui::{ComboBox, Sense, Shape, Slider, Ui, pos2, vec2};
use rizz_engine::inspire::{Arp, BANKS, Filter, Patch, Source, Target, Tone, Voice, Wave};
use rizz_ui::theme::{
    signal::{self, AQUA, LILAC},
    tokens::{BG, STROKE},
};

pub(super) fn editor(ui: &mut Ui, tone: &mut Tone, page: &mut usize, bpm: f64) -> bool {
    let mut play = false;
    ui.horizontal_wrapped(|ui| {
        for bank in BANKS {
            if ui.selectable_label(tone.bank() == bank, bank).clicked()
                && let Some(first) = Tone::presets().find(|p| p.bank() == bank)
            {
                *tone = first;
                play = true;
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        if tone.patch().is_none() {
            for t in [Tone::SILK, Tone::PRISM, Tone::HOLLOW] {
                if ui.selectable_value(tone, t, t.name()).clicked() {
                    play = true;
                }
            }
            ui.label(signal::hint(
                "Original voices · choose another bank to design a sound",
            ));
        } else {
            let bank = tone.bank();
            let presets = Tone::presets()
                .filter(|t| t.bank() == bank)
                .collect::<Vec<_>>();
            let i = presets
                .iter()
                .position(|p| p.name() == tone.name())
                .unwrap_or_default();
            if ui.button("‹").on_hover_text("Previous preset").clicked() {
                *tone = presets[(i + presets.len() - 1) % presets.len()];
                play = true;
            }
            ComboBox::from_id_salt("preset")
                .selected_text(format!("{tone:?}"))
                .width(180.)
                .show_ui(ui, |ui| {
                    for &p in &presets {
                        if ui.selectable_value(tone, p, p.name()).clicked() {
                            play = true;
                        }
                    }
                });
            if ui.button("›").on_hover_text("Next preset").clicked() {
                *tone = presets[(i + 1) % presets.len()];
                play = true;
            }
            if ui.add(signal::primary("Audition C4", AQUA)).clicked() {
                play = true;
            }
            if ui
                .add_enabled(tone.modified(), egui::Button::new("Reset patch"))
                .clicked()
            {
                *tone = presets[i];
            }
            ui.label(signal::hint(format!("{:02} / {}", i + 1, presets.len())));
        }
    });
    if let Some(mut p) = tone.patch() {
        scope(ui, *tone, bpm);
        ui.horizontal_wrapped(|ui| {
            for (i, name) in [
                "Macros",
                "Oscillators",
                "Filter + amp",
                "Mod matrix",
                "Arp + FX",
            ]
            .into_iter()
            .enumerate()
            {
                ui.selectable_value(page, i, name);
            }
        });
        signal::inset().show(ui, |ui| {
            ui.spacing_mut().slider_width = 115.;
            controls(ui, &mut p, *page);
        });
        if let Some(next) = tone.edited(p) {
            *tone = next;
        }
    }
    play
}

fn scope(ui: &mut Ui, tone: Tone, bpm: f64) {
    let Some(v) = Voice::prepare(tone, 60, 105, 48000, bpm) else {
        return;
    };
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 66.), Sense::hover());
    response.on_hover_text("Synth output · C4, velocity 105 · first 12 ms after attack");
    let painter = ui.painter_at(r);
    painter.rect_filled(r, 6., BG);
    for i in 1..16 {
        painter.vline(
            r.left() + r.width() * i as f32 / 16.,
            r.y_range(),
            (1., STROKE),
        );
    }
    painter.hline(r.x_range(), r.center().y, (1., STROKE));
    let start = tone.patch().map_or(0, |p| u64::from(p.attack) * 48);
    let points = (0..=288)
        .map(|i| {
            pos2(
                r.left() + r.width() * i as f32 / 288.,
                r.center().y - 155. * v.at(start + 2 * i, None, 0.),
            )
        })
        .collect::<Vec<_>>();
    painter.add(Shape::line(
        points.clone(),
        (5., LILAC.gamma_multiply(0.22)),
    ));
    painter.add(Shape::line(points, (1.5, AQUA)));
}

fn options<T: Copy + PartialEq + std::fmt::Debug>(
    ui: &mut Ui,
    label: &str,
    field: &mut T,
    values: &[T],
) {
    let l = ui.label(signal::field(label));
    ComboBox::from_id_salt(label)
        .selected_text(format!("{field:?}"))
        .width(94.)
        .show_ui(ui, |ui| {
            for &v in values {
                ui.selectable_value(field, v, format!("{v:?}"));
            }
        })
        .response
        .labelled_by(l.id);
}

fn controls(ui: &mut Ui, p: &mut Patch, page: usize) {
    macro_rules! fader {
        ($ui:ident,$field:ident,$range:expr,$text:expr) => {
            $ui.add(Slider::new(&mut p.$field, $range).text($text))
        };
    }
    match page {
        0 => {
            ui.horizontal_wrapped(|ui| {
                fader!(ui, brightness, -100..=100, "Brightness");
                fader!(ui, motion, -100..=100, "Motion");
            });
            ui.horizontal_wrapped(|ui| {
                fader!(ui, body, -100..=100, "Body");
                fader!(ui, space, -100..=100, "Space");
            });
            ui.label(signal::hint(
                "Shape cutoff · modulation depth · sub level · chorus and release",
            ));
        }
        1 => {
            ui.horizontal_wrapped(|ui| {
                options(ui, "A", &mut p.a, Wave::ALL);
                options(ui, "B", &mut p.b, Wave::ALL);
                fader!(ui, interval, -24..=24, "B semitones");
            });
            ui.horizontal_wrapped(|ui| {
                fader!(ui, blend, 0..=100, "A → B");
                fader!(ui, sub, 0..=100, "Sub");
            });
            ui.horizontal_wrapped(|ui| {
                fader!(ui, unison, 1..=5, "Unison A");
                fader!(ui, detune, 0..=50, "Cents");
            });
            fader!(ui, noise, 0..=100, "Noise");
        }
        2 => {
            ui.horizontal_wrapped(|ui| {
                options(ui, "Filter", &mut p.filter, Filter::ALL);
                fader!(ui, cutoff, 0..=100, "Cutoff");
                fader!(ui, resonance, 0..=100, "Resonance");
            });
            ui.horizontal_wrapped(|ui| {
                fader!(ui, attack, 1..=2000, "Attack ms");
                fader!(ui, decay, 1..=3000, "Decay ms");
            });
            ui.horizontal_wrapped(|ui| {
                fader!(ui, sustain, 0..=100, "Sustain");
                fader!(ui, release, 5..=2000, "Release ms");
            });
        }
        3 => {
            ui.horizontal_wrapped(|ui| {
                fader!(ui, rise, 0..=2000, "Rise ms");
                fader!(ui, fall, 1..=3000, "Fall ms");
            });
            ui.add(
                Slider::new(&mut p.lfo, 1..=200)
                    .text("LFO Hz")
                    .custom_formatter(|v, _| format!("{:.1}", v / 10.))
                    .custom_parser(|s| s.parse::<f64>().ok().map(|v| v * 10.)),
            );
            for (i, r) in p.matrix.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        options(ui, "Source", &mut r.source, Source::ALL);
                        options(ui, "Target", &mut r.target, Target::ALL);
                        ui.add(Slider::new(&mut r.depth, -100..=100).text("Depth"));
                    })
                });
            }
        }
        _ => {
            ui.horizontal_wrapped(|ui| {
                options(ui, "Arp", &mut p.arp, Arp::ALL);
                options(ui, "Steps / beat", &mut p.division, &[1, 2, 3, 4, 6, 8]);
                fader!(ui, gate, 10..=100, "Gate %");
            });
            ui.horizontal_wrapped(|ui| {
                fader!(ui, drive, 0..=100, "Drive");
                fader!(ui, ring, 0..=100, "Ring");
            });
            fader!(ui, chorus, 0..=100, "Chorus");
        }
    }
}
