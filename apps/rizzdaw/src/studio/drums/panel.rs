use super::{
    Drums, Rack,
    grid::{COLORS, HEADER},
    import,
};
use crate::{Session, studio::Studio};
use egui::{
    Align, Button, ComboBox, DragValue, Frame, Key, Label, Layout, RichText, Slider, Ui, vec2,
};
use rizz_ui::{
    model::UiModel,
    theme::{BG, RAISED, SUCCESS, TEXT_DIM, WARNING},
};

impl Studio {
    pub(in crate::studio) fn drum_editor(
        &mut self,
        ui: &mut Ui,
        session: &Session,
        head: Option<u32>,
    ) {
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
            .button("Import JSON…")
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
            .button("Export JSON…")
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
            ui.label("Groove");
            for name in ["Pulse", "Breaks", "House", "Empty"] {
                if ui
                    .button(name)
                    .on_hover_text("Load a starting groove, sounds and swing")
                    .clicked()
                {
                    match Rack::preset(&name.to_ascii_lowercase()) {
                        Ok(rack) => self.rack = rack,
                        Err(e) => *status = e,
                    }
                }
            }
            ui.separator();
            ui.label("Swing");
            ui.add(Slider::new(&mut self.rack.swing, 0..=60).suffix("%"))
                .on_hover_text("Delay every second step for a looser feel");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                undo = ui
                    .add_enabled(!self.history.is_empty(), Button::new("Undo beat"))
                    .on_hover_text("Undo a rack edit · Ctrl+Z")
                    .clicked();
                if ui
                    .button("Clear steps")
                    .on_hover_text("Keep sounds, levels and swing")
                    .clicked()
                {
                    for pad in &mut self.rack.pads {
                        pad.steps.fill(0);
                    }
                }
            });
        });
        undo || (focused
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
                    let label = RichText::new(format!("▶ {}", index + 1)).strong().color(BG);
                    if ui
                        .add_sized(
                            [46., (row - 4.).min(36.)],
                            Button::new(label).fill(COLORS[index]),
                        )
                        .on_hover_text(format!("Audition pad {}", index + 1))
                        .clicked()
                    {
                        hit = Some(index);
                    }
                    ComboBox::from_id_salt(("drum_voice", index))
                        .width(98.)
                        .selected_text(sound_name(&pad.sound))
                        .show_ui(ui, |ui| {
                            for sound in ["kick", "snare", "hat", "clap", "perc"] {
                                ui.selectable_value(
                                    &mut pad.sound,
                                    sound.into(),
                                    sound_name(sound),
                                );
                            }
                            ui.separator();
                            for slice in 1..=16 {
                                ui.selectable_value(
                                    &mut pad.sound,
                                    format!("slice:{slice}"),
                                    format!("Slice {slice}"),
                                );
                            }
                        });
                    ui.add_sized(
                        [74., 28.],
                        DragValue::new(&mut pad.gain_db)
                            .speed(0.2)
                            .range(-60.0..=6.0)
                            .suffix(" dB"),
                    )
                    .on_hover_text("Drag to set pad level or click to type");
                },
            );
        }
        hit
    }

    fn velocity(&mut self, ui: &mut Ui, compact: bool) {
        let pad = &mut self.rack.pads[self.row];
        Frame::new()
            .fill(RAISED)
            .corner_radius(8)
            .inner_margin(if compact { 3 } else { 9 })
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
                    ui.add(Slider::new(velocity, 0..=127));
                    for (label, value) in
                        [("Off", 0), ("Soft", 48), ("Regular", 100), ("Accent", 127)]
                    {
                        ui.selectable_value(velocity, value, label);
                    }
                    if ui.available_width() > 260. {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.colored_label(TEXT_DIM, "Right-click to select without editing");
                        });
                    }
                });
            });
        ui.colored_label(TEXT_DIM, "On the grid: click or Space to toggle   ·   Arrow keys to move   ·   + / − for velocity   ·   1–4 to play pads");
    }

    fn slices(&mut self, ui: &mut Ui, rate: u32) {
        ui.separator();
        ui.horizontal(|ui| {
            if ui.add_enabled(self.loading.is_none(), Button::new("Load slice audio…"))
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
