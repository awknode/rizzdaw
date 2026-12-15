use super::*;
use crate::vm::forge::modulation::{SOURCES, divisions};
use rizz_dsp::forge::params::{DESCRIPTORS, DESTINATIONS};
use serde_json::Value;

fn choice(ui: &mut Ui, label: &str, value: &mut Value, options: &[&str], help: &str) {
    let r = egui::ComboBox::from_label(label)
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
    r.ctx
        .accesskit_node_builder(r.id, |n| n.set_description(help));
    r.on_hover_text(help);
}

impl Editor {
    pub(super) fn modulation(&mut self, ui: &mut Ui, d: &mut Draft) {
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

    fn lfo_card(&mut self, ui: &mut Ui, d: &mut Draft) {
        card(ui, "LOW FREQUENCY OSCILLATOR", |ui| {
            ui.horizontal_wrapped(|ui| {
                for i in 0..4 {
                    ui.selectable_value(&mut self.lfo, i, format!("LFO {}", i + 1));
                }
            });
            let prefix = format!("lfo{}", self.lfo + 1);
            let key = |suffix: &str| format!("{prefix}.{suffix}");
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
            let k = key("pattern");
            let len = d.patch()["set"][&k]["steps"].as_array().map_or(0, Vec::len);
            ui.push_id(&k, |ui| {
                ui.collapsing(format!("Rate pattern  ·  {len} steps"), |ui| {
                    self.pattern_editor(ui, d, &k)
                });
            });
        });
    }

    fn pattern_editor(&mut self, ui: &mut Ui, d: &mut Draft, key: &str) {
        let old = &d.patch()["set"][key];
        let mut pattern = old.clone();
        if old.is_null() {
            if ui
                .button("Start pattern")
                .on_hover_text("Add four divisions, each lasting half a bar")
                .clicked()
            {
                let steps: Vec<_> = ["1/4", "1/8", "1/8T", "1/16"]
                    .iter()
                    .map(|rate| json!({"length":"1/2","rate":rate}))
                    .collect();
                self.error = d
                    .pattern(key, Some(json!({"mode":"reset","steps":steps})))
                    .err();
            }
            return;
        }
        let mut continuous = pattern["mode"] == "continuous";
        if ui
            .checkbox(&mut continuous, "Continuous phase")
            .on_hover_text("Keep phase across rate steps")
            .changed()
        {
            pattern["mode"] = json!(if continuous { "continuous" } else { "reset" });
        }
        let mut rates = divisions().to_vec();
        rates.push("hold");
        if let Some(steps) = pattern["steps"].as_array_mut() {
            let mut remove = None;
            for (i, step) in steps.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        choice(
                            ui,
                            "Length",
                            &mut step["length"],
                            divisions(),
                            "Duration of this rate step",
                        );
                        choice(
                            ui,
                            "Rate",
                            &mut step["rate"],
                            &rates,
                            "Beat division or hold",
                        );
                        if ui.button("Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = remove {
                steps.remove(i);
            }
            if ui
                .add_enabled(steps.len() < 32, egui::Button::new("Add step"))
                .clicked()
            {
                steps.push(json!({"length":"1/4","rate":"1/8"}));
            }
            if steps.is_empty()
                || ui
                    .button("Clear pattern")
                    .on_hover_text("Return to the oscillator's selected division")
                    .clicked()
            {
                self.error = d.pattern(key, None).err();
                return;
            }
        }
        if pattern != *old {
            self.error = d.pattern(key, Some(pattern)).err();
        }
    }

    fn envelope(&mut self, ui: &mut Ui, d: &mut Draft) {
        card(ui, "ENVELOPE", |ui| {
            ui.horizontal_wrapped(|ui| {
                for i in 0..3 {
                    ui.selectable_value(&mut self.env, i, format!("Env {}", i + 1));
                }
            });
            let prefix = format!("env{}", self.env + 1);
            self.control(ui, d, &format!("{prefix}.retrigger"), "Retrigger");
            for row in [
                &[
                    ("attack", "Attack"),
                    ("decay", "Decay"),
                    ("sustain", "Sustain"),
                    ("release", "Release"),
                ][..],
                &[
                    ("attack_curve", "Attack bend"),
                    ("decay_curve", "Decay bend"),
                    ("release_curve", "Release bend"),
                ],
            ] {
                ui.horizontal_wrapped(|ui| {
                    for (k, label) in row {
                        self.control(ui, d, &format!("{prefix}.{k}"), label);
                    }
                });
            }
        });
    }

    fn matrix(&mut self, ui: &mut Ui, d: &mut Draft) {
        let dest: Vec<_> = DESCRIPTORS[..DESTINATIONS].iter().map(|d| d.key).collect();
        let mut via = SOURCES.to_vec();
        via.push("None");
        for original in d.routes().to_vec() {
            let Some(slot) = original["slot"].as_u64() else {
                continue;
            };
            let mut route = original.clone();
            let mut delete = false;
            ui.push_id(slot, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(LILAC, format!("{slot:02}"));
                    choice(
                        ui,
                        "Source",
                        &mut route["source"],
                        &SOURCES,
                        "Choose the modulation signal",
                    );
                    choice(
                        ui,
                        "Via",
                        &mut route["via"],
                        &via,
                        "Optionally scale modulation by a second signal",
                    );
                    if (route["via"].is_null() || route["via"] == "None")
                        && let Some(m) = route.as_object_mut()
                    {
                        m.remove("via");
                    }
                    let help = route["dest"]
                        .as_str()
                        .and_then(V1::get)
                        .map_or("Continuous destination", |d| d.help);
                    choice(ui, "Destination", &mut route["dest"], &dest, help);
                    self.control(ui, d, &format!("matrix.{slot}.depth"), "Depth");
                    delete = ui
                        .button("Remove route")
                        .on_hover_text("Clear the route and its depth override")
                        .clicked();
                });
            });
            if delete || route != original {
                self.error = d.route(slot, (!delete).then_some(route)).err();
            }
        }
        if let Some(slot) = (1..=16).find(|&i| !d.routes().iter().any(|r| r["slot"] == i))
            && ui
                .button("Add route")
                .on_hover_text("Start a modulation route at zero depth")
                .clicked()
        {
            self.error = d
                .route(
                    slot,
                    Some(json!({"slot":slot,"source":"lfo1","dest":"filter1.cutoff","depth":0.})),
                )
                .err();
        }
    }
}
