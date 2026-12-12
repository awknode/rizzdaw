use super::{
    Drums, Rack,
    grid::{COLORS, HEADER, VELOCITIES},
    import,
};
use crate::{Session, studio::Studio};
use egui::{
    Align, Button, ComboBox, DragValue, Frame, Key, Label, Layout, RichText, Slider, Ui, vec2,
};
use rizz_ui::{
    model::UiModel,
    theme::{BG, RAISED, STROKE, SUCCESS, TEXT_DIM, TRACK_COLORS, WARNING},
};

fn control(label: &str) -> Button<'_> {
    Button::new(label).min_size(vec2(0., 23.)).corner_radius(5)
}

fn cluster() -> Frame {
    Frame::new()
        .fill(RAISED)
        .stroke((1., STROKE))
        .corner_radius(7)
        .inner_margin(3)
}

impl Studio {
    pub(in crate::studio) fn drum_editor(
        &mut self,
        ui: &mut Ui,
        session: &Session,
        head: Option<u32>,
    ) {
        if self.exclusive() {
            ui.disable();
        }
        let drums = &mut self.drums;
        if let Some(reason) = &drums.protected {
            ui.colored_label(
                WARNING,
                format!("Drum rack protected · {reason} · Original data retained"),
            );
            return;
        }
        let rate = session.engine().sample_rate;
        let before = drums.rack.clone();
        ui.set_min_width(820.);
        let compact = ui.available_height() < 420.;
        let undo = drums.toolbar(ui, &mut self.status, compact, self.editor_focus);
        let row = ((ui.available_height() - HEADER - 45.) / 4.)
            .floor()
            .clamp(30., 52.);
        let mut hit = None;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(246., HEADER + 4. * row),
                Layout::top_down(Align::Min),
                |ui| {
                    hit = drums.voices(ui, row);
                },
            );
            let step = head.map(|tick| tick as usize / (rizz_core::PPQ as usize / 4));
            ui.vertical(|ui| hit = drums.grid(ui, step, 4. * row, self.editor_focus).or(hit));
        });
        drums.velocity(ui, compact);
        drums.slices(ui, rate);
        drums.edited(before, ui.input(|i| i.pointer.primary_down()), undo);
        if let Some(row) = hit {
            let result = drums
                .rack
                .hit(row, rate, drums.sample(rate))
                .and_then(|frames| {
                    if session.audio.null {
                        Ok(())
                    } else {
                        self.keys.play(frames, rate, false)
                    }
                });
            if let Err(e) = result {
                self.status = e;
            }
        }
    }
}

impl Drums {
    pub(in crate::studio) fn files(&mut self, ui: &mut Ui, status: &mut String) {
        let dialog = || rfd::FileDialog::new().add_filter("Drum rack", &["json"]);
        if ui
            .add_enabled(self.protected.is_none(), control("Import JSON…"))
            .on_hover_text("Replace this rack · Undo to restore it")
            .clicked()
            && let Some(path) = dialog().pick_file()
        {
            match import(&path) {
                Ok(rack) => {
                    let before = std::mem::replace(&mut self.rack, rack);
                    self.edited(before, false, false);
                    *status = "Rack imported · Slice audio is separate".into();
                }
                Err(e) => *status = format!("Could not import rack · {e}"),
            }
        }
        if ui
            .add_enabled(self.protected.is_none(), control("Export JSON…"))
            .on_hover_text("Save this rack for the beat command · choose a new name")
            .clicked()
            && let Some(mut path) = dialog().set_file_name("beat.json").save_file()
        {
            if path.extension().is_none() {
                path.set_extension("json");
            }
            *status = match self.export(&path) {
                Ok(()) => format!("Rack exported · {}", path.display()),
                Err(e) => format!("Could not export rack · {e}"),
            };
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, status: &mut String, compact: bool, focused: bool) -> bool {
        let mut undo = false;
        if !compact {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Build a beat").size(21.).strong());
                ui.colored_label(
                    TEXT_DIM,
                    "Choose a groove or tap the grid, then preview your bar.",
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.monospace("4 BEATS   /   16 STEPS");
                });
            });
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            cluster().show(ui, |ui| {
                ui.colored_label(TRACK_COLORS[8], "Groove");
                for name in ["Pulse", "Breaks", "House", "Empty"] {
                    if ui
                        .add(control(name))
                        .on_hover_text("Replace the beat, sounds and swing · Undo beat to restore")
                        .clicked()
                    {
                        match Rack::preset(&name.to_ascii_lowercase()) {
                            Ok(rack) => self.rack = rack,
                            Err(e) => *status = e,
                        }
                    }
                }
            });
            cluster().show(ui, |ui| {
                ui.colored_label(TEXT_DIM, "Swing");
                ui.add(Slider::new(&mut self.rack.swing, 0..=60).suffix("%"))
                    .accessible_name("Swing (%)")
                    .on_hover_text("Delay every second step for a looser feel");
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                cluster().show(ui, |ui| {
                    undo = ui
                        .add_enabled(!self.history.is_empty(), control("Undo beat"))
                        .on_hover_text("Undo a rack edit · Ctrl+Z")
                        .on_disabled_hover_text("No beat edits to undo")
                        .clicked();
                    if ui
                        .add_enabled(
                            self.rack.pads.iter().any(|pad| pad.steps != [0; 16]),
                            control("Clear steps"),
                        )
                        .on_hover_text("Keep sounds, levels and swing")
                        .on_disabled_hover_text("All steps are already off")
                        .clicked()
                    {
                        for pad in &mut self.rack.pads {
                            pad.steps.fill(0);
                        }
                    }
                });
            });
        });
        undo || (focused
            && ui.is_enabled()
            && !egui::Popup::is_any_open(ui.ctx())
            && !ui.ctx().any_popup_open()
            && !ui.ctx().text_edit_focused()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Z)))
    }

    fn voices(&mut self, ui: &mut Ui, row: f32) -> Option<usize> {
        let mut hit = None;
        ui.spacing_mut().item_spacing.y = 0.;
        ui.allocate_ui_with_layout(
            vec2(246., HEADER),
            Layout::left_to_right(Align::Center),
            |ui| {
                for (width, text) in [(46., "PLAY"), (98., "SOUND"), (74., "LEVEL")] {
                    ui.add_sized(
                        [width, HEADER],
                        Label::new(RichText::new(text).color(TEXT_DIM)),
                    );
                }
            },
        );
        for (index, pad) in self.rack.pads.iter_mut().enumerate() {
            ui.allocate_ui_with_layout(
                vec2(246., row),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let number = index + 1;
                    let sound = sound_name(&pad.sound);
                    let label = RichText::new(format!("▶ {number}")).strong().color(BG);
                    if ui
                        .add_sized(
                            [46., (row - 4.).min(36.)],
                            Button::new(label).fill(COLORS[index]),
                        )
                        .accessible_name(format!("Audition pad {number}: {sound}"))
                        .on_hover_text(format!("Audition pad {number}"))
                        .clicked()
                    {
                        hit = Some(index);
                    }
                    ComboBox::from_id_salt(("drum_voice", index))
                        .width(98.)
                        .selected_text(sound)
                        .show_ui(ui, |ui| {
                            for sound in ["kick", "snare", "hat", "clap", "perc"] {
                                if ui
                                    .selectable_value(
                                        &mut pad.sound,
                                        sound.into(),
                                        sound_name(sound),
                                    )
                                    .clicked()
                                {
                                    ui.close();
                                }
                            }
                            ui.separator();
                            for slice in 1..=16 {
                                if ui
                                    .selectable_value(
                                        &mut pad.sound,
                                        format!("slice:{slice}"),
                                        format!("Slice {slice}"),
                                    )
                                    .clicked()
                                {
                                    ui.close();
                                }
                            }
                        })
                        .response
                        .accessible_name(format!("Pad {number} sound"));
                    ui.add_sized(
                        [74., 28.],
                        DragValue::new(&mut pad.gain_db)
                            .speed(0.2)
                            .range(-60.0..=6.0)
                            .suffix(" dB"),
                    )
                    .accessible_name(format!("Pad {number} level (dB)"))
                    .on_hover_text("Drag to set pad level or click to type");
                },
            );
        }
        hit
    }

    fn velocity(&mut self, ui: &mut Ui, compact: bool) {
        let pad = &mut self.rack.pads[self.row];
        cluster()
            .inner_margin(if compact { 3 } else { 6 })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_width(ui.available_width());
                    ui.colored_label(
                        COLORS[self.row],
                        format!(
                            "Pad {}  ·  {}  /  Step {:02}",
                            self.row + 1,
                            sound_name(&pad.sound),
                            self.step + 1
                        ),
                    );
                    ui.separator();
                    ui.label("Velocity");
                    let velocity = &mut pad.steps[self.step];
                    ui.add(Slider::new(velocity, 0..=127))
                        .accessible_name(format!(
                            "Velocity for pad {} step {}",
                            self.row + 1,
                            self.step + 1
                        ));
                    ui.separator();
                    for (label, value) in std::iter::once(("Off", 0)).chain(VELOCITIES) {
                        let button = if *velocity == value {
                            Button::new(RichText::new(label).color(BG).strong())
                                .min_size(vec2(0., 23.))
                                .corner_radius(5)
                                .selected(true)
                                .fill(TRACK_COLORS[8])
                        } else {
                            control(label)
                        };
                        if ui
                            .add(button)
                            .on_hover_text(format!("Set velocity to {value}"))
                            .clicked()
                        {
                            *velocity = value;
                        }
                    }
                    if ui.available_width() > 230. {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.colored_label(TEXT_DIM, "Right-click for step and row actions");
                        });
                    }
                });
            });
        ui.colored_label(TEXT_DIM, "Click or Space: toggle   ·   Arrows: move   ·   + / −: velocity   ·   1–4: play pads   ·   Right-click or Shift+F10: step menu");
    }

    fn slices(&mut self, ui: &mut Ui, rate: u32) {
        ui.separator();
        ui.horizontal(|ui| {
            if ui.add_enabled(self.loading.is_none(), control("Load slice audio…"))
                .on_hover_text("One shared file up to 16 MiB · choose a Slice in any sound menu")
                .clicked() && let Some(path) = rfd::FileDialog::new().add_filter("Audio", &["wav", "flac", "ogg", "mp3"]).pick_file() {
                self.load(path, rate);
            }
            if self.loading.is_some() {
                ui.spinner();
                ui.label("Preparing 16 slices…");
            } else if let Some(sample) = &self.sample && sample.rate == rate {
                ui.colored_label(SUCCESS, "16 slices ready · Reload audio after reopening");
                ui.add(Label::new(&sample.name).truncate()).on_hover_text(&sample.name);
            } else if self.rack.pads.iter().any(|p| p.sound.starts_with("slice:")) {
                ui.colored_label(WARNING, "This beat uses slices · Reload the original audio to hear them");
            } else {
                ui.colored_label(TEXT_DIM, "Optional · Load a sound, then pick Slice 1–16 on any pad. Reload audio after reopening.");
            }
        });
        if let Some(e) = &self.load_error {
            ui.colored_label(WARNING, format!("Audio unchanged · {e}"));
        }
    }
}

fn sound_name(sound: &str) -> String {
    let mut label = sound.replace(':', " ");
    if let Some(first) = label.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    label
}

#[test]
fn drum_pane_exposes_pad_and_step_controls_in_both_layouts() {
    use crate::studio::Tab;
    use egui::Role;
    use egui_kittest::{Harness, kittest::Queryable};

    for size in [vec2(960., 300.), vec2(1280., 720.)] {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let mut session = Session::new(&crate::AppOptions {
            paths: Some(crate::AppPaths::under(dir.path())),
            null_audio: true,
            ..Default::default()
        })
        .unwrap();
        let mut studio = Studio::default();
        studio.poll(&mut session);
        studio.switch(Some(Tab::Drums));
        let mut h = Harness::builder()
            .with_context_setup(rizz_ui::theme::install)
            .with_size(size)
            .build_ui_state(
                |ui, studio: &mut Studio| studio.ui(ui, &mut session),
                studio,
            );
        h.run_steps(3);
        h.get_by_label("Print audio");
        assert_eq!(h.query_by_label("Build a beat").is_some(), size.y > 300.);
        for (number, sound) in [(1, "Kick"), (2, "Snare"), (3, "Hat"), (4, "Perc")] {
            let name = format!("Pad {number} sound");
            let combo = h.get_by_role_and_label(Role::ComboBox, &name);
            assert_eq!(combo.value().as_deref(), Some(sound));
            h.get_by_role_and_label(Role::SpinButton, &format!("Pad {number} level (dB)"));
        }
        for role in [Role::Slider, Role::SpinButton] {
            h.get_by_role_and_label(role, "Swing (%)");
            h.get_by_role_and_label(role, "Velocity for pad 1 step 1");
        }
        h.get_by_role_and_label(Role::ComboBox, "Pad 2 sound")
            .click_accesskit();
        h.run_steps(3);
        h.get_by_label("Clap").click_accesskit();
        h.run_steps(3);
        h.get_by_label("Audition pad 2: Clap");
        h.get_by_label("Pad 1 step 1 velocity 121").focus();
        h.run_steps(2);
        h.key_press(Key::ArrowDown);
        h.key_press(Key::ArrowRight);
        h.run_steps(2);
        h.get_by_role_and_label(Role::Slider, "Velocity for pad 2 step 2");
        h.get_by_role_and_label(Role::Slider, "Swing (%)")
            .set_value_accesskit(32.);
        h.get_by_role_and_label(Role::SpinButton, "Pad 2 level (dB)")
            .set_value_accesskit(-6.);
        h.get_by_role_and_label(Role::SpinButton, "Velocity for pad 2 step 2")
            .set_value_accesskit(72.);
        h.run_steps(3);
        let rack = &h.state().drums.rack;
        assert_eq!(rack.swing, 32);
        assert_eq!(rack.pads[1].gain_db, -6.);
        assert_eq!(rack.pads[1].steps[1], 72);
        assert_eq!(rack.pads[0].steps[0], 121);
        h.get_by_label("Pad 2 step 2 velocity 72");
    }
}
