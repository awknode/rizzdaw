use super::sound::contextual_destination_feedback;
use super::*;
use crate::vm::forge::{
    analysis::{LfoShape, RatePatternShape},
    modulation::{RatePatternEdit, SOURCES, destinations, divisions},
};
use serde_json::Value;

fn choice(ui: &mut Ui, owner: &str, label: &str, value: &mut Value, options: &[&str], help: &str) {
    ui.label(label);
    let r = egui::ComboBox::from_id_salt((owner, label))
        .width(112.)
        .selected_text(value.as_str().unwrap_or("None"))
        .show_ui(ui, |ui| {
            for &option in options {
                if ui.selectable_label(*value == option, option).clicked() {
                    *value = json!(option);
                }
            }
        })
        .response;
    describe(r, &format!("{owner} · {label}"), help);
}

fn source_choice(ui: &mut Ui, owner: &str, route: &mut Value, depth: &str) {
    choice(
        ui,
        owner,
        "Source",
        &mut route["source"],
        &SOURCES,
        &registry_help(depth, "Source selects the modulation signal."),
    );
}

fn via_choice(ui: &mut Ui, owner: &str, route: &mut Value, depth: &str) {
    let mut via = SOURCES.to_vec();
    via.push("None");
    choice(
        ui,
        owner,
        "Via",
        &mut route["via"],
        &via,
        &registry_help(
            depth,
            "Via optionally scales modulation by a second signal.",
        ),
    );
    if (route["via"].is_null() || route["via"] == "None")
        && let Some(m) = route.as_object_mut()
    {
        m.remove("via");
    }
}

fn destination_choice(ui: &mut Ui, owner: &str, route: &mut Value) {
    let help = registry_help(
        route["dest"].as_str().unwrap_or_default(),
        "Destination selects the control to modulate.",
    );
    let dest: Vec<_> = destinations().iter().map(|d| d.key).collect();
    choice(ui, owner, "Destination", &mut route["dest"], &dest, &help);
}

fn route_choices(ui: &mut Ui, owner: &str, route: &mut Value, depth: &str) {
    source_choice(ui, owner, route, depth);
    via_choice(ui, owner, route, depth);
    destination_choice(ui, owner, route);
}

fn pattern_strip(ui: &mut Ui, pattern: &RatePatternShape) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 42.), egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 6., theme::BG);
    let total = pattern.total_ticks().max(1) as f32;
    let mut x = rect.left();
    for (i, step) in pattern.steps.iter().enumerate() {
        let width = rect.width() * step.length_ticks as f32 / total;
        let end = if i + 1 == pattern.steps.len() {
            rect.right()
        } else {
            (x + width).min(rect.right())
        };
        let step_rect = egui::Rect::from_min_max(
            pos2(x, rect.top() + 4.),
            pos2(end.max(x + 1.), rect.bottom() - 4.),
        );
        let color = if i % 2 == 0 { AQUA } else { LILAC };
        p.rect_filled(step_rect, 3., color.gamma_multiply(0.17));
        p.rect_stroke(
            step_rect,
            3.,
            Stroke::new(1., color.gamma_multiply(0.55)),
            egui::StrokeKind::Inside,
        );
        if step_rect.width() >= 34. {
            p.text(
                step_rect.center(),
                egui::Align2::CENTER_CENTER,
                &step.rate,
                egui::FontId::proportional(11.),
                theme::TEXT,
            );
        }
        x = end;
    }
    response
}

impl Editor {
    pub(super) fn modulation(&mut self, ui: &mut Ui, d: &mut Draft) {
        if ui.available_width() >= 1240. {
            ui.columns(3, |cols| {
                self.lfo_card(&mut cols[0], d);
                self.envelope(&mut cols[1], d);
                card(&mut cols[2], "MODULATION MATRIX", |ui| self.matrix(ui, d));
            });
        } else {
            if ui.available_width() >= 1080. {
                ui.columns(2, |cols| {
                    self.lfo_card(&mut cols[0], d);
                    self.envelope(&mut cols[1], d);
                });
            } else {
                self.lfo_card(ui, d);
                self.envelope(ui, d);
            }
            card(ui, "MODULATION MATRIX", |ui| self.matrix(ui, d));
        }
    }

    fn lfo_card(&mut self, ui: &mut Ui, d: &mut Draft) {
        card(ui, "LOW FREQUENCY OSCILLATOR", |ui| {
            ui.horizontal_wrapped(|ui| {
                for i in 0..4 {
                    ui.selectable_value(&mut self.lfo, i, format!("LFO {}", i + 1));
                }
            });
            let prefix = format!("lfo{}", self.lfo + 1);
            let key = |suffix: &str| format!("{prefix}.{suffix}");
            if let Some(shape) = LfoShape::read(d, self.lfo + 1) {
                if let Some(samples) = shape.waveform(256) {
                    describe(
                        plot(ui, &samples, 76., AQUA),
                        &format!("{prefix} waveform preview"),
                        "Canonical modulation waveform preview at 120 BPM, limited to eight cycles for fast rates.",
                    );
                } else if let Some(pattern) = RatePatternShape::read(d, self.lfo + 1) {
                    let response = pattern_strip(ui, &pattern);
                    let steps = pattern
                        .steps
                        .iter()
                        .map(|step| format!("{} at {}", step.length, step.rate))
                        .collect::<Vec<_>>()
                        .join(", ");
                    describe(
                        response,
                        &format!("{prefix} rate pattern structure"),
                        &format!(
                            "Structural {} rate pattern with {} steps over {} ticks: {steps}.",
                            pattern.mode_label(),
                            pattern.steps.len(),
                            pattern.total_ticks(),
                        ),
                    );
                    ui.colored_label(
                        theme::TEXT_DIM,
                        format!(
                            "{} phase  ·  {} steps  ·  {:.2} bars",
                            pattern.mode_label(),
                            pattern.steps.len(),
                            pattern.total_ticks() as f32 / 3840.,
                        ),
                    );
                } else {
                    ui.colored_label(
                        theme::TEXT_DIM,
                        "Rate pattern active — fixed musical preview hidden",
                    );
                }
                if shape.has_gate_motion()
                    && let Some(gate) = shape.gate(128)
                {
                    describe(
                        plot_positive(ui, &gate, 18., LILAC),
                        &format!("{prefix} delay and fade preview"),
                        "Canonical modulation activation depth, including delay and fade.",
                    );
                }
            }
            ui.horizontal_wrapped(|ui| {
                for (suffix, label) in [
                    ("shape", "Shape"),
                    ("sync", "Division"),
                    ("origin", "Origin"),
                ] {
                    self.control(ui, d, &key(suffix), label);
                }
            });
            ui.horizontal_wrapped(|ui| {
                self.control(ui, d, &key("global"), "Global");
                self.control(ui, d, &key("bipolar"), "Bipolar");
            });
            ui.horizontal_wrapped(|ui| {
                for (suffix, label) in [
                    ("rate", "Free rate"),
                    ("fine", "Fine"),
                    ("phase", "Phase"),
                    ("width", "Width"),
                    ("delay", "Delay"),
                    ("fade", "Fade"),
                ] {
                    self.control(ui, d, &key(suffix), label);
                }
            });
            if d.value(&key("shape")) == Some(json!("steps")) {
                self.control(ui, d, &key("count"), "Step count");
                let count = d.value(&key("count")).and_then(|v| v.as_u64()).unwrap_or(2);
                ui.horizontal_wrapped(|ui| {
                    for n in 1..=count {
                        self.control(
                            ui,
                            d,
                            &key(&format!("step.{n}.value")),
                            &format!("Step {n}"),
                        );
                        self.control(
                            ui,
                            d,
                            &key(&format!("step.{n}.glide")),
                            &format!("Glide {n}"),
                        );
                    }
                });
            }
            source_feedback(ui, d, &prefix);
            let k = key("pattern");
            let len = d.patch()["set"][&k]["steps"].as_array().map_or(0, Vec::len);
            ui.push_id(&k, |ui| {
                let header = egui::CollapsingHeader::new(format!("Rate pattern  ·  {len} steps"))
                    .id_salt("pattern")
                    .show(ui, |ui| self.pattern_editor(ui, d, &k));
                describe(
                    header.header_response,
                    &format!("{k} · Rate pattern · {len} steps"),
                    &registry_help(&key("sync"), "Edit the repeating sequence of divisions."),
                );
            });
        });
    }

    fn pattern_editor(&mut self, ui: &mut Ui, d: &mut Draft, key: &str) {
        let sync = format!("{}.sync", key.trim_end_matches(".pattern"));
        let help = |detail: &str| registry_help(&sync, detail);
        let Some(mut pattern) = d.rate_pattern(key) else {
            if describe(
                ui.button("Start pattern"),
                &format!("{key} · Start pattern"),
                &help("Add four divisions, each lasting half a bar."),
            )
            .clicked()
            {
                self.error = d
                    .pattern(key, Some(RatePatternEdit::starter().into_value()))
                    .err();
            }
            return;
        };
        let original = pattern.clone();
        let mut continuous = pattern.mode() == "continuous";
        if describe(
            ui.checkbox(&mut continuous, "Continuous phase"),
            &format!("{key} · Continuous phase"),
            &registry_help(
                &key.replace(".pattern", ".phase"),
                "Keep phase across rate steps instead of resetting.",
            ),
        )
        .changed()
        {
            pattern.set_continuous(continuous);
        }
        let rates: Vec<_> = RatePatternEdit::rates().collect();
        let mut remove = None;
        for i in 0..pattern.len() {
            let Some(step) = pattern.step(i) else {
                continue;
            };
            let old_length = step.length.to_owned();
            let old_rate = step.rate.to_owned();
            let mut length = json!(step.length);
            let mut rate = json!(step.rate);
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let owner = format!("{key} · Step {}", i + 1);
                    choice(
                        ui,
                        &owner,
                        "Length",
                        &mut length,
                        divisions(),
                        &help("Length sets the duration of this step."),
                    );
                    choice(
                        ui,
                        &owner,
                        "Rate",
                        &mut rate,
                        &rates,
                        &help("Rate sets the beat division; hold freezes phase."),
                    );
                    if describe(
                        ui.button("Remove"),
                        &format!("{owner} · Remove"),
                        &help("Remove this step. Removing the last step clears the pattern."),
                    )
                    .clicked()
                    {
                        remove = Some(i);
                    }
                });
            });
            if let Some(value) = length.as_str().filter(|value| *value != old_length)
                && let Err(error) = pattern.set_step_length(i, value)
            {
                self.error = Some(error);
            }
            if let Some(value) = rate.as_str().filter(|value| *value != old_rate)
                && let Err(error) = pattern.set_step_rate(i, value)
            {
                self.error = Some(error);
            }
        }
        let mut empty = pattern.is_empty();
        if let Some(i) = remove {
            match pattern.remove_step(i) {
                Ok(became_empty) => empty = became_empty,
                Err(error) => self.error = Some(error),
            }
        }
        if describe(
            ui.add_enabled(
                pattern.len() < RatePatternEdit::MAX_STEPS,
                egui::Button::new("Add step"),
            ),
            &format!("{key} · Add step"),
            &help("Append a quarter-note step at eighth-note rate."),
        )
        .clicked()
        {
            self.error = pattern.add_step().err();
        }
        if empty
            || describe(
                ui.button("Clear pattern"),
                &format!("{key} · Clear pattern"),
                &help("Return to the oscillator's selected division."),
            )
            .clicked()
        {
            self.error = d.pattern(key, None).err();
            return;
        }
        if pattern != original {
            self.error = d.pattern(key, Some(pattern.into_value())).err();
        }
    }

    fn envelope(&mut self, ui: &mut Ui, d: &mut Draft) {
        card(ui, "ENVELOPE  /  ADSR", |ui| {
            ui.horizontal_wrapped(|ui| {
                for i in 0..3 {
                    ui.selectable_value(&mut self.env, i, format!("Env {}", i + 1));
                }
            });
            let number = self.env + 1;
            let prefix = format!("env{number}");
            let color = [AQUA, LILAC, theme::WARNING][self.env];
            let width = ui.available_width();
            if width < crate::vm::forge::envelope::ENVELOPE_ADSR_MINIMUM_WIDTH {
                ui.colored_label(
                    theme::WARNING,
                    "Envelope section requires at least 280 logical points",
                );
                return;
            }
            let compact = width < crate::vm::forge::envelope::ENVELOPE_ADSR_COMPACT_WIDTH;
            let height = envelope_adsr_required_height(compact);
            let Ok(view) = envelope_adsr_view(d, number, width, height) else {
                ui.colored_label(theme::WARNING, "Unavailable envelope ADSR contract");
                return;
            };
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(color, RichText::new(&view.title).strong());
                describe(
                    ui.colored_label(theme::TEXT_DIM, &view.status_text),
                    "Envelope ADSR status",
                    &view.accessibility_status,
                );
            });
            self.envelope_plot(ui, d, number, view.preview.bounds.height, color);
            ui.horizontal_wrapped(|ui| {
                describe(
                    ui.colored_label(theme::TEXT_DIM, &view.sustain_text),
                    "Envelope sustain feedback",
                    &view.accessibility_status,
                );
                describe(
                    ui.colored_label(theme::TEXT_DIM, &view.retrigger_text),
                    "Envelope retrigger feedback",
                    "Canonical envelope retrigger behavior. This controls how a new note gate enters the DSP envelope; it is not a visual-only setting.",
                );
            });
            ui.horizontal_wrapped(|ui| {
                for control in &view.adsr_controls {
                    self.control_sized(ui, d, &control.key, &control.caption, control.bounds.width);
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (index, control) in view.curve_controls.iter().enumerate() {
                    if index != 0 {
                        ui.add_space(6.);
                    }
                    self.control_sized(ui, d, &control.key, &control.caption, control.bounds.width);
                }
            });
            self.control(ui, d, &format!("{prefix}.retrigger"), "Retrigger");
            source_feedback(ui, d, &prefix);
            ui.horizontal_wrapped(|ui| {
                contextual_destination_feedback(ui, d, &format!("{prefix}."));
            });
        });
    }

    fn matrix_depth_and_remove(
        &mut self,
        ui: &mut Ui,
        d: &mut Draft,
        slot: u64,
        depth: &str,
    ) -> bool {
        self.control(ui, d, depth, "Depth");
        describe(
            ui.button("Remove route"),
            &format!("Matrix slot {slot} · Remove route"),
            &registry_help(depth, "Clear this route and its depth override."),
        )
        .clicked()
    }

    fn matrix(&mut self, ui: &mut Ui, d: &mut Draft) {
        for original in d.routes().to_vec() {
            let Some(slot) = original["slot"].as_u64() else {
                continue;
            };
            let mut route = original.clone();
            let mut delete = false;
            let owner = format!("Matrix slot {slot}");
            let depth = format!("matrix.{slot}.depth");
            ui.push_id(slot, |ui| {
                if ui.available_width() < 620. {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(LILAC, format!("{slot:02}"));
                        source_choice(ui, &owner, &mut route, &depth);
                    });
                    ui.horizontal_wrapped(|ui| {
                        via_choice(ui, &owner, &mut route, &depth);
                        destination_choice(ui, &owner, &mut route);
                    });
                    ui.horizontal_wrapped(|ui| {
                        delete = self.matrix_depth_and_remove(ui, d, slot, &depth);
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(LILAC, format!("{slot:02}"));
                        route_choices(ui, &owner, &mut route, &depth);
                        delete = self.matrix_depth_and_remove(ui, d, slot, &depth);
                    });
                }
            });
            if delete || route != original {
                self.error = d.route(slot, (!delete).then_some(route)).err();
            }
        }
        if let Some(slot) = d.first_free_route_slot()
            && describe(
                ui.button("Add route"),
                &format!("Matrix slot {slot} · Add route"),
                &registry_help(
                    &format!("matrix.{slot}.depth"),
                    "Start a modulation route at zero depth.",
                ),
            )
            .clicked()
        {
            self.error = d.set_route_present(slot, true).err();
        }
    }
}
