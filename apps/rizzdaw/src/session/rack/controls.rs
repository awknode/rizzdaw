use super::*;
use egui::{ComboBox, DragValue, TextEdit, Ui};
use rizz_core::params::ParamDesc;

pub(super) fn edit(ui: &mut Ui, rack: &mut MusicRack, ranges: [Option<[f32; 3]>; 8]) {
    ui.horizontal_wrapped(|ui| {
        for (i, (value, label)) in rack.macros.iter_mut().zip(&mut rack.labels).enumerate() {
            let targets = rack
                .chains
                .iter()
                .flat_map(|c| &c.stages)
                .flat_map(|s| s.params.values())
                .filter(|c| c.mapping.is_some_and(|(n, _, _)| usize::from(n) == i))
                .count();
            ui.group(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.strong(format!("M{}", i + 1));
                        let name = ui.add(
                            TextEdit::singleline(label)
                                .desired_width(72.)
                                .char_limit(48),
                        );
                        ui.ctx().accesskit_node_builder(name.id, |n| {
                            n.set_label(format!("Macro {} name", i + 1))
                        });
                    });
                    macro_knob(ui, i, label, value, ranges[i]);
                    ui.small(format!("{targets} mapped"));
                });
            });
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.strong("Parallel chains");
        if ui
            .add_enabled(rack.chains.len() < 4, egui::Button::new("+ Chain"))
            .clicked()
        {
            rack.chains.push(factory::chain("New chain", Tone::SILK));
        }
        ui.small("Open any effect to assign targets. Reverse endpoints to invert.");
    });
    let count = rack.chains.len();
    let mut remove = None;
    let mut duplicate = None;
    for (i, chain) in rack.chains.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("{}", i + 1));
                ui.add(
                    TextEdit::singleline(&mut chain.name)
                        .desired_width(110.)
                        .char_limit(48),
                );
                ui.checkbox(&mut chain.mute, "Mute");
                ui.add(
                    DragValue::new(&mut chain.gain_db)
                        .range(-60.0..=6.)
                        .speed(0.1)
                        .suffix(" dB"),
                );
                ui.add(
                    DragValue::new(&mut chain.pan)
                        .range(-1.0..=1.)
                        .speed(0.01)
                        .prefix("Pan "),
                );
                ui.add(
                    DragValue::new(&mut chain.swing)
                        .range(-1.0..=1.)
                        .speed(0.01)
                        .prefix("Auto-pan "),
                );
                ui.add(
                    DragValue::new(&mut chain.beats)
                        .range(1..=16)
                        .suffix(" beats"),
                );
                if ui
                    .add_enabled(count < 4, egui::Button::new("Double"))
                    .clicked()
                {
                    duplicate = Some(i);
                }
                if ui
                    .add_enabled(count > 1, egui::Button::new("Drop chain"))
                    .clicked()
                {
                    remove = Some(i);
                }
            });
            if rack.instrument {
                zone(ui, chain);
            }
            stages(ui, chain, &rack.macros, &rack.labels);
        });
    }
    if let Some(i) = remove {
        rack.chains.remove(i);
    } else if let Some(i) = duplicate {
        rack.chains.push(rack.chains[i].clone());
    }
}

fn macro_knob(ui: &mut Ui, i: usize, label: &str, value: &mut f32, travel: Option<[f32; 3]>) {
    let mut percent = *value * 100.;
    let response = ui.add(
        rizz_ui::widgets::Knob::new(
            &mut percent,
            0.0..=100.,
            format!("Rack macro {}: {label}", i + 1),
        )
        .caption("Macro")
        .unit(rizz_core::params::ParamUnit::Percent)
        .default_value(0.)
        .format(|v| format!("{v:.1}%"))
        .travel(travel),
    );
    if response.changed() {
        *value = percent / 100.;
    }
    let mut help="Shift-drag for fine adjustment. Enter a percentage with Enter. Home or double-click resets to 0%. Apply rack commits the draft.".to_owned();
    if let Some([low, base, high]) = travel {
        help.push_str(&format!(
            " Applied base {:.1}%, possible travel {:.1}% to {:.1}%.",
            base * 100.,
            low * 100.,
            high * 100.
        ));
    }
    ui.ctx()
        .accesskit_node_builder(response.id, |n| n.set_description(help.clone()));
    response.on_hover_text(help);
}

#[cfg(test)]
#[test]
fn rack_macro_exact_percentage_and_reset_are_draft_edits() {
    use egui_kittest::{Harness, kittest::Queryable};
    let mut h = Harness::builder()
        .with_size(egui::vec2(240., 180.))
        .with_context_setup(rizz_ui::theme::install)
        .build_ui_state(
            |ui, r: &mut MusicRack| {
                macro_knob(
                    ui,
                    0,
                    &r.labels[0],
                    &mut r.macros[0],
                    Some([0.25, 0.75, 1.]),
                );
            },
            factory::example(0),
        );
    h.run_steps(3);
    h.get_by_label("Rack macro 1: Open")
        .click_modifiers(egui::Modifiers::COMMAND);
    h.run_steps(4);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.event(egui::Event::Text("37.5%".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().macros[0], 0.375);
    h.get_by_label("Rack macro 1: Open").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Home);
    h.run_steps(2);
    assert_eq!(h.state().macros[0], 0.);
}

fn zone(ui: &mut Ui, chain: &mut RackChain) {
    ui.horizontal_wrapped(|ui| {
        ComboBox::from_id_salt("tone")
            .selected_text(chain.tone.name())
            .show_ui(ui, |ui| {
                for tone in Tone::presets() {
                    ui.selectable_value(&mut chain.tone, tone, tone.name());
                }
            });
        for (label, pair, min) in [
            ("Key", &mut chain.keys, 0),
            ("Velocity", &mut chain.velocities, 1),
        ] {
            ui.label(label);
            let [lo, hi] = pair;
            ui.add(DragValue::new(lo).range(min..=*hi));
            ui.label("–");
            ui.add(DragValue::new(hi).range(*lo..=127));
        }
        ui.add(
            DragValue::new(&mut chain.transpose)
                .range(-24..=24)
                .suffix(" st"),
        );
    });
}

fn stages(ui: &mut Ui, chain: &mut RackChain, macros: &[f32; 8], labels: &[String; 8]) {
    let count = chain.stages.len();
    let mut remove = None;
    let mut swap = None;
    for (j, stage) in chain.stages.iter_mut().enumerate() {
        ui.push_id(j, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("→");
                ui.checkbox(&mut stage.enabled, "On");
                if ui.add_enabled(j > 0, egui::Button::new("↑")).clicked() {
                    swap = Some((j, j - 1));
                }
                if ui
                    .add_enabled(j + 1 < count, egui::Button::new("↓"))
                    .clicked()
                {
                    swap = Some((j, j + 1));
                }
                if ui.small_button("Drop").clicked() {
                    remove = Some(j);
                }
                ui.vertical(|ui| {
                    ui.collapsing(stage.kind.label(), |ui| {
                        for desc in stage.descriptors().collect::<Vec<_>>() {
                            let mut c =
                                stage.params.get(desc.key).copied().unwrap_or(RackControl {
                                    value: desc.default,
                                    mapping: None,
                                });
                            ui.push_id(desc.key, |ui| control(ui, desc, &mut c, macros, labels));
                            if c.value != desc.default || c.mapping.is_some() {
                                stage.params.insert(desc.key.into(), c);
                            } else {
                                stage.params.remove(desc.key);
                            }
                        }
                    });
                });
            });
        });
    }
    if let Some(j) = remove {
        chain.stages.remove(j);
    } else if let Some((a, b)) = swap {
        chain.stages.swap(a, b);
    }
    ui.add_enabled_ui(count < 8, |ui| {
        ui.menu_button("+ Serial FX", |ui| {
            for kind in rizz_dsp::available_builtins() {
                if ui.button(kind.label()).clicked() {
                    chain.stages.push(RackStage {
                        kind,
                        enabled: true,
                        params: Default::default(),
                    });
                    ui.close();
                }
            }
        });
    });
}

fn parameter(ui: &mut Ui, desc: &ParamDesc, v: &mut f32) {
    let step = if desc.is_discrete() {
        1.
    } else {
        (desc.max - desc.min) / 400.
    };
    ui.add(DragValue::new(v).speed(step).range(desc.min..=desc.max));
    *v = desc.clamp(*v);
    if let Some(choice) = desc.choices.get(*v as usize) {
        ui.small(*choice);
    }
}

fn control(
    ui: &mut Ui,
    d: &ParamDesc,
    c: &mut RackControl,
    macros: &[f32; 8],
    labels: &[String; 8],
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(d.name);
        let mut source = c.mapping.map(|m| m.0);
        ComboBox::from_id_salt("macro")
            .width(75.)
            .selected_text(source.map_or("Direct".into(), |i| format!("M{}", i + 1)))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut source, None, "Direct");
                for (i, label) in labels.iter().enumerate() {
                    ui.selectable_value(
                        &mut source,
                        Some(i as u8),
                        format!("M{} · {label}", i + 1),
                    );
                }
            });
        if let Some(i) = source {
            let (index, a, b) = c.mapping.get_or_insert((i, d.min, d.max));
            *index = i;
            parameter(ui, d, a);
            ui.label("→");
            parameter(ui, d, b);
            ui.small(format!("= {:.2}", c.resolve(d, macros)));
        } else {
            c.value = c.resolve(d, macros);
            c.mapping = None;
            parameter(ui, d, &mut c.value);
        }
    });
}
