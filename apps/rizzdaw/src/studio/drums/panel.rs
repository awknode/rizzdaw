use super::{
    Drums, Rack,
    grid::{COLORS, HEADER, VELOCITIES},
    import,
};
use crate::{Session, studio::Studio};
use egui::{
    Align, Align2, Button, ComboBox, DragValue, FontId, Frame, Key, Label, Layout, Rect, RichText,
    Slider, Ui, vec2,
};
use rizz_ui::{
    model::UiModel,
    theme::{self, BG, Icon, RAISED, STROKE, SUCCESS, TEXT_DIM, TRACK_COLORS, WARNING},
};

fn control(label: &str) -> Button<'_> {
    Button::new(label).min_size(vec2(0., 23.)).corner_radius(5)
}

fn strip(padding: i8) -> Frame {
    Frame::new()
        .fill(RAISED)
        .stroke((1., STROKE))
        .corner_radius(7)
        .inner_margin(padding)
}

const KEYS: &str = "Space: toggle   ·   Arrows: move   ·   + / −: velocity   ·   1–4: play pads   ·   Right-click or Shift+F10: menu";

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
        if let Some(row) = drums.sequencer(ui, &mut self.status, rate, head, self.editor_focus) {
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
    fn sequencer(
        &mut self,
        ui: &mut Ui,
        status: &mut String,
        rate: u32,
        head: Option<u32>,
        focused: bool,
    ) -> Option<usize> {
        let before = self.rack.clone();
        self.clamp_selection();
        // Keep a usable step target even at the floating window's smallest size.
        ui.set_min_width(680.);
        let width = ui.available_width();
        let height = ui.available_height();
        let expanded = height >= 420.;
        let single_strip = height < 200. && width >= 1240.;
        let separate_sample = width < 880.;
        let padding = if height < 230. {
            1
        } else if expanded {
            6
        } else {
            3
        };
        ui.spacing_mut().item_spacing = vec2(4., 3.);
        if expanded {
            self.summary(ui);
        }
        let mut undo = false;
        if !single_strip {
            strip(padding).show(ui, |ui| {
                ui.horizontal(|ui| {
                    undo = self.toolbar(ui, status, focused, false);
                });
            });
        }
        // Budget the velocity strip and sample state before dividing the *remaining*
        // space equally. The two columns must always use the same row pitch.
        let control = ui.spacing().interact_size.y;
        let footer = control + 2. * (f32::from(padding) + 1.) + ui.spacing().item_spacing.y;
        let extra = if separate_sample {
            control + ui.spacing().item_spacing.y
        } else {
            0.
        };
        let row = ((ui.available_height() - HEADER - footer - extra) / 4.)
            .floor()
            .clamp(26., 210.);
        let voices = (width * 0.22).clamp(216., 324.).round();
        let mut hit = None;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(voices, HEADER + 4. * row),
                Layout::top_down(Align::Min),
                |ui| {
                    hit = self.voices(ui, voices, row);
                },
            );
            let step = head.map(|tick| tick as usize / (rizz_core::PPQ as usize / 4));
            ui.vertical(|ui| hit = self.grid(ui, step, 4. * row, focused).or(hit));
        });
        strip(padding).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_width(ui.available_width());
                if single_strip {
                    undo = self.toolbar(ui, status, focused, true);
                    ui.separator();
                }
                self.velocity(ui, single_strip);
                if !separate_sample {
                    ui.separator();
                    self.slices(ui, rate, status);
                }
            });
        });
        if separate_sample {
            ui.horizontal(|ui| self.slices(ui, rate, status));
        }
        self.edited(before, ui.input(|i| i.pointer.primary_down()), undo);
        hit
    }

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

    fn summary(&self, ui: &mut Ui) {
        let hits = self
            .rack
            .pads
            .iter()
            .flat_map(|p| (0..self.rack.bars() as usize).flat_map(|i| *p.page(i)))
            .filter(|&v| v > 0)
            .count();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Build a beat").size(20.).strong());
            ui.separator();
            ui.monospace(format!(
                "{} PADS   /   {} STEPS   /   {hits} HITS",
                self.rack.pads.len(),
                self.rack.steps()
            ));
            if ui.available_width() >= 640. {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.colored_label(TEXT_DIM, KEYS);
                });
            }
        });
    }

    fn toolbar(&mut self, ui: &mut Ui, status: &mut String, focused: bool, shared: bool) -> bool {
        let width = ui.available_width();
        if shared || width < 800. {
            ui.spacing_mut().button_padding.x = 4.;
            ui.spacing_mut().slider_width = 76.;
        } else {
            ui.spacing_mut().slider_width = (width * 0.2).min(320.);
            ui.colored_label(TRACK_COLORS[8], "Groove");
        }
        for name in ["Pulse", "Breaks", "House", "Empty"] {
            if ui
                .add(control(name))
                .on_hover_text("Replace the beat, sounds and swing · Undo beat to restore")
                .clicked()
            {
                match Rack::preset(&name.to_ascii_lowercase()) {
                    Ok(rack) => {
                        self.rack = rack;
                        self.clamp_selection();
                    }
                    Err(e) => *status = e,
                }
            }
        }
        ui.menu_button("Rhythm", |ui| self.rhythm(ui, status))
            .response
            .on_hover_text("Length, pad banks, groove, expression, fill and variation");
        ui.separator();
        ui.colored_label(TEXT_DIM, "Swing");
        ui.add(Slider::new(&mut self.rack.swing, 0..=60).suffix("%"))
            .accessible_name("Swing (%)")
            .on_hover_text("Delay every second step for a looser feel");
        let actions = |ui: &mut Ui| {
            if ui
                .add_enabled(
                    self.rack.pads.iter().any(|pad| {
                        pad.steps != [0; 16]
                            || pad.extra != [[0; 16]; 3]
                            || pad.expression != [rizz_engine::rack::Expression::default(); 4]
                    }),
                    control("Clear steps"),
                )
                .on_hover_text("Keep sounds, levels and swing")
                .on_disabled_hover_text("All steps are already off")
                .clicked()
            {
                for pad in &mut self.rack.pads {
                    pad.clear();
                }
            }
            ui.add_enabled(!self.history.is_empty(), control("Undo beat"))
                .on_hover_text("Undo a rack edit · Ctrl+Z")
                .on_disabled_hover_text("No beat edits to undo")
                .clicked()
        };
        let undo = if shared {
            ui.separator();
            ui.scope(actions).inner
        } else {
            if ui.available_width() > 440. {
                ui.separator();
                ui.colored_label(TEXT_DIM, "Right-click a step for row actions")
                    .on_hover_text(KEYS);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), actions)
                .inner
        };
        undo || (focused
            && ui.is_enabled()
            && !egui::Popup::is_any_open(ui.ctx())
            && !ui.ctx().any_popup_open()
            && !ui.ctx().text_edit_focused()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Z)))
    }

    fn voices(&mut self, ui: &mut Ui, width: f32, row: f32) -> Option<usize> {
        let mut hit = None;
        ui.spacing_mut().item_spacing = vec2(4., 0.);
        let play = (width * 0.2).round();
        let level = (width * 0.3).round().max(72.);
        let voice = width - play - level - 16.;
        if self.rack.steps() > 16 || self.rack.pads.len() > 4 {
            self.pages(ui, width);
        } else {
            let mut x = ui.next_widget_position().x + 4.;
            for (size, text) in [(play, "PLAY"), (voice, "SOUND"), (level, "LEVEL")] {
                ui.painter().text(
                    egui::pos2(x + size / 2., ui.next_widget_position().y + HEADER / 2.),
                    Align2::CENTER_CENTER,
                    text,
                    FontId::monospace(11.),
                    TEXT_DIM,
                );
                x += size + 4.;
            }
            ui.add_space(HEADER);
        }
        let bank = self.bank();
        for (index, pad) in self.rack.pads.iter_mut().enumerate().skip(bank).take(4) {
            let bounds = Rect::from_min_size(ui.next_widget_position(), vec2(width, row));
            let color = COLORS[index % 4];
            let surface = bounds.shrink2(vec2(0., (row * 0.07).round()));
            let fill = if self.row == index {
                theme::lerp_color(RAISED, color, 0.14)
            } else {
                RAISED
            };
            ui.painter().rect_filled(surface, 6, fill);
            ui.allocate_ui_with_layout(bounds.size(), Layout::left_to_right(Align::Center), |ui| {
                ui.add_space(4.);
                ui.spacing_mut().button_padding.x = 4.;
                ui.spacing_mut().interact_size.y = (row * 0.65).clamp(24., 36.);
                let number = index + 1;
                let sound = sound_name(&pad.sound);
                let label = RichText::new(if pad.mute {
                    format!("M{number}")
                } else if pad.solo {
                    format!("S{number}")
                } else {
                    number.to_string()
                })
                .strong()
                .color(BG);
                if ui
                    .add_sized(
                        [play, (surface.height() - 6.).clamp(24., 56.)],
                        Button::image_and_text(Icon::Play.image(13., BG), label)
                            .gap(3.)
                            .fill(color),
                    )
                    .accessible_name(format!("Audition pad {number}: {sound}"))
                    .on_hover_text(format!(
                        "Audition {sound} · {} with grid focused",
                        index % 4 + 1
                    ))
                    .clicked()
                {
                    hit = Some(index);
                    self.row = index;
                }
                ComboBox::from_id_salt(("drum_voice", index))
                    .width(voice)
                    .selected_text(sound)
                    .show_ui(ui, |ui| {
                        ui.spacing_mut().interact_size.y = 24.;
                        for sound in ["kick", "snare", "hat", "clap", "perc"] {
                            if ui
                                .selectable_value(&mut pad.sound, sound.into(), sound_name(sound))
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
                    [level, ui.spacing().interact_size.y],
                    DragValue::new(&mut pad.gain_db)
                        .speed(0.2)
                        .range(-60.0..=6.0)
                        .suffix(" dB"),
                )
                .accessible_name(format!("Pad {number} level (dB)"))
                .on_hover_text("Drag to set pad level or click to type");
            });
        }
        hit
    }

    fn velocity(&mut self, ui: &mut Ui, shared: bool) {
        let pad = &mut self.rack.pads[self.row];
        let width = ui.available_width();
        ui.spacing_mut().slider_width = if shared {
            76.
        } else {
            (width * 0.18).clamp(100., 300.)
        };
        ui.colored_label(
            COLORS[self.row % 4],
            if shared {
                format!("Pad {} · {:02}", self.row + 1, self.step + 1)
            } else {
                format!(
                    "Pad {}  ·  {}  /  Step {:02}",
                    self.row + 1,
                    sound_name(&pad.sound),
                    self.step + 1
                )
            },
        )
        .on_hover_text(KEYS);
        ui.separator();
        ui.label("Velocity");
        let velocity = &mut pad.page_mut(self.step / 16)[self.step % 16];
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
    }

    fn slices(&mut self, ui: &mut Ui, rate: u32, status: &mut String) {
        if ui
            .add_enabled(
                self.loading.is_none() && self.pad_job.is_none(),
                control("Load slice audio…"),
            )
            .on_hover_text("One shared file up to 16 MiB · choose a Slice in any sound menu")
            .clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Audio", &["wav", "flac", "ogg", "mp3"])
                .pick_file()
        {
            self.load(path, rate);
        }
        if let Some(sample) = &self.sample
            && self.loading.is_none()
            && self.pad_job.is_none()
            && sample.frames.len() <= 131_071 * 16
            && ui
                .add(control("Save bank…"))
                .on_hover_text(
                    "Export all 16 slices as one stereo WAV for reloading with this rack",
                )
                .clicked()
            && let Some(mut path) = rfd::FileDialog::new()
                .add_filter("Wave audio", &["wav"])
                .set_file_name("pad-bank.wav")
                .save_file()
        {
            path.set_extension("wav");
            *status = match crate::studio::write_print(&path, &sample.frames, sample.rate) {
                Ok(()) => format!("Pad bank saved · {}", path.display()),
                Err(e) => format!("Could not save bank · {e}"),
            };
        }
        let (color, info) = if self.pad_job.is_some() {
            (TEXT_DIM, "Preparing pad…".to_owned())
        } else if let Some(e) = &self.load_error {
            (WARNING, format!("Audio unchanged · {e}"))
        } else if self.loading.is_some() {
            (TEXT_DIM, "Preparing 16 slices…".to_owned())
        } else if let Some(sample) = &self.sample
            && sample.rate == rate
        {
            (
                SUCCESS,
                format!("16 slices · {} · Reload audio after reopening", sample.name),
            )
        } else if self.rack.pads.iter().any(|p| p.sound.starts_with("slice:")) {
            (
                WARNING,
                "Reload the original audio to hear slices".to_owned(),
            )
        } else {
            (
                TEXT_DIM,
                "Drop a WAV on a drum row or load 16 slices".to_owned(),
            )
        };
        ui.add(Label::new(RichText::new(&info).color(color)).truncate())
            .on_hover_text(info);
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
fn rhythm_menu_pages_and_undo_work_beyond_the_first_bank() {
    use egui_kittest::{Harness, kittest::Queryable};
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(vec2(960., 590.))
        .build_ui_state(
            |ui, drums: &mut Drums| {
                drums.sequencer(ui, &mut String::new(), 48000, None, true);
            },
            Drums::default(),
        );
    h.run_steps(3);
    h.get_by_label("Rhythm").click();
    h.run_steps(3);
    h.get_by_label("Pad count").set_value_accesskit(5.);
    h.run_steps(3);
    h.get_by_label("32 steps").click();
    h.run_steps(3);
    h.key_press(Key::Escape);
    h.run_steps(3);
    h.get_by_label("Pads 1–4 ›").click();
    h.run_steps(3);
    h.get_by_label("Bar 1/2 ›").click();
    h.run_steps(3);
    h.get_by_label("Pad 5 step 17 velocity 0").focus();
    h.run_steps(2);
    h.key_press(Key::Space);
    h.run_steps(3);
    h.get_by_label("Pad 5 step 17 velocity 100");
    h.get_by_label("Rhythm").click();
    h.run_steps(3);
    h.get_by_label("Step ratchets").set_value_accesskit(3.);
    h.run_steps(3);
    assert_eq!(h.state().rack.pads[4].expression[1].ratchets[0], 3);
    let before = h.state().rack.clone();
    h.get_by_label("Fill lane").click();
    h.run_steps(3);
    assert_eq!(h.state().rack.pads[4].page(1)[15], 119);
    assert_eq!(h.state().render(120., 8000).unwrap().len(), 32000);
    h.get_by_label("Undo beat").click();
    h.run_steps(3);
    assert_eq!(h.state().rack, before);
    h.get_by_label("Pulse").click();
    h.run_steps(3);
    h.get_by_label("Pad 4 step 16 velocity 0");
}

#[test]
fn drums_fit_drawers_and_align_pads_with_rows() {
    use egui::Role;
    use egui_kittest::{Harness, kittest::Queryable};
    // Editor area after Studio chrome, including a minimum-height docked drawer.
    for (width, height) in [
        (680., 300.),
        (880., 204.),
        (960., 216.),
        (1240., 158.),
        (1280., 236.),
        (1440., 490.),
        (1920., 720.),
    ] {
        let mut h = Harness::builder()
            .with_context_setup(rizz_ui::theme::install)
            .with_size(vec2(width + 16., height + 16.)) // 8pt harness margin
            .build_ui_state(
                |ui, drums: &mut Drums| {
                    ui.spacing_mut().interact_size.y = 24.;
                    ui.spacing_mut().button_padding = vec2(6., 2.);
                    drums.sequencer(ui, &mut String::new(), 48000, None, true);
                },
                Drums::default(),
            );
        h.run_steps(3);
        let grid = h.get_by_label("Pad 1 step 1 velocity 121").rect();
        let row = grid.height() / 4.;
        assert!(
            grid.right() <= width + 8. && grid.width() >= 450.,
            "{width}: {grid:?}"
        );
        assert!(
            row >= 26. && (height < 450. || row >= 80.),
            "{width}: {grid:?}"
        );
        for index in 0..4 {
            let sound = h
                .get_by_role_and_label(Role::ComboBox, &format!("Pad {} sound", index + 1))
                .rect();
            let level = h
                .get_by_role_and_label(Role::SpinButton, &format!("Pad {} level (dB)", index + 1))
                .rect();
            let y = grid.top() + row * (index as f32 + 0.5);
            assert!(
                (sound.center().y - y).abs() <= 1. && (level.center().y - y).abs() <= 1.,
                "{width}: {sound:?} {level:?} vs {grid:?}"
            );
            assert!(sound.right() < level.left() && level.right() < grid.left());
        }
        for label in ["Pulse", "Undo beat", "Accent", "Load slice audio…"] {
            let rect = h.get_by_label(label).rect();
            assert!(
                rect.bottom() <= height + 8. && rect.right() <= width + 8.,
                "{width}x{height} {label}: {rect:?}"
            );
        }
    }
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
