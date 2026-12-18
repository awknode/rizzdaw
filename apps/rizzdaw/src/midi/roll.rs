use super::{BAR, MAX_BARS, MAX_NOTES, MidiStudio, Note, Pattern, STEPS, Scale, Tone, nearest};
use egui::{
    Align2, Button, Color32, ComboBox, CursorIcon, FontId, Painter, Pos2, Rect, Sense, Stroke, Ui,
    pos2, vec2,
};
use rizz_ui::theme::tokens::*;

pub(super) mod groove;
mod note_menu;
mod scale;
#[cfg(test)]
mod tests;

pub(super) const NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
const ROWS: u8 = 18;
pub(super) const MINT: Color32 = Color32::from_rgb(101, 232, 203);
pub(super) const LILAC: Color32 = Color32::from_rgb(179, 163, 255);

pub(super) fn pitch(key: u8) -> String {
    format!("{}{}", NAMES[key as usize % 12], (key / 12) as i8 - 1)
}

enum Action {
    Move,
    Resize,
    Velocity,
    Draw,
}
struct Drag {
    before: Pattern,
    gesture: Gesture,
}
enum Gesture {
    Paint {
        last: Pos2,
    },
    Note {
        original: Note,
        origin: Pos2,
        action: Action,
        index: usize,
    },
}

pub(super) struct View {
    pub(super) lock: bool,
    fold: bool,
    low: u8,
    rows: u8,
    bar: u32,
    zoom: bool,
    velocity: u8,
    paint_velocity: bool,
    selected: Option<usize>,
    drag: Option<Drag>,
    menu: Option<note_menu::Target>,
    erase: Option<note_menu::Target>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            low: 57,
            lock: false,
            fold: false,
            rows: ROWS,
            bar: 0,
            zoom: false,
            velocity: 100,
            paint_velocity: false,
            selected: None,
            drag: None,
            menu: None,
            erase: None,
        }
    }
}

struct Grid {
    rect: Rect,
    lane: Rect,
    start: u32,
    ticks: u32,
    pitches: Vec<u8>,
}

impl Grid {
    fn x(&self, tick: u32) -> f32 {
        self.rect.left() + (tick as f32 - self.start as f32) * self.rect.width() / self.ticks as f32
    }
    fn tick(&self, x: f32) -> u32 {
        (self.start as f32 + (x - self.rect.left()) * self.ticks as f32 / self.rect.width())
            .clamp(0., (MAX_BARS * BAR) as f32) as u32
    }
    fn height(&self) -> f32 {
        self.rect.height() / self.pitches.len() as f32
    }
    fn y(&self, key: u8) -> f32 {
        let row = self
            .pitches
            .binary_search(&key)
            .unwrap_or(self.pitches.len() + 1);
        self.rect.bottom() - (row as f32 + 1.) * self.height()
    }
    fn key(&self, y: f32) -> u8 {
        self.pitches
            [(((self.rect.bottom() - y) / self.height()) as usize).min(self.pitches.len() - 1)]
    }
    fn bounds(&self, note: Note) -> Rect {
        let left = self.x(note.start);
        Rect::from_min_size(
            pos2(left, self.y(note.key)),
            vec2(
                (self.x(note.start + note.duration) - left).max(6.),
                self.height(),
            ),
        )
    }
    fn hit(&self, p: Pos2, notes: &[Note]) -> Option<usize> {
        notes
            .iter()
            .rposition(|&n| n.key == self.key(p.y) && self.bounds(n).contains(p))
    }
    fn resize(&self, p: Pos2, note: Note) -> bool {
        let r = self.bounds(note);
        p.x > r.right() - 7f32.min(r.width() * 0.4)
    }

    fn velocity(&self, y: f32) -> u8 {
        ((self.lane.bottom() - y) / self.lane.height() * 127.)
            .round()
            .clamp(1., 127.) as u8
    }

    fn stroke(&self, notes: &mut [Note], last: Pos2, p: Pos2) -> bool {
        // Interpolate between pointer samples; fast sweeps must not skip notes.
        let mut changed = false;
        for note in notes {
            if !(self.start..self.start + self.ticks).contains(&note.start) {
                continue;
            }
            let x = self.x(note.start);
            if x < last.x.min(p.x) - 3. || x > last.x.max(p.x) + 3. {
                continue;
            }
            let t = if last.x == p.x {
                1.
            } else {
                ((x - last.x) / (p.x - last.x)).clamp(0., 1.)
            };
            let velocity = self.velocity(last.y + (p.y - last.y) * t);
            changed |= note.velocity != velocity;
            note.velocity = velocity;
        }
        changed
    }
}

impl MidiStudio {
    pub(super) fn input_pitch(&self, key: u8) -> u8 {
        scale::place(&self.pattern, key, self.view.lock)
    }

    pub(super) fn keys_ready(&self) -> bool {
        self.generator.is_none() && self.groove.is_none() && self.view.drag.is_none()
    }

    pub(super) fn play_keys(&mut self, ui: &Ui) {
        self.keyboard(
            ui,
            self.view.low.div_ceil(12).min(9) * 12,
            self.view.velocity,
        );
    }

    pub(super) fn focus_notes(&mut self) {
        self.view.selected = None;
        if let Some(n) = self.pattern.notes.iter().min_by_key(|n| n.start) {
            self.view.bar = n.start / BAR;
            let end = (self.view.bar + if self.view.zoom { 1 } else { 2 }) * BAR;
            let (low, high) = self
                .pattern
                .notes
                .iter()
                .filter(|note| note.start < end)
                .fold((n.key, n.key), |(lo, hi), note| {
                    (lo.min(note.key), hi.max(note.key))
                });
            // Keep the entire visible voicing in reach when it fits the roll.
            let rows = self.view.rows;
            self.view.low = if high - low < rows {
                low.saturating_sub((rows - 1 - (high - low)) / 2)
            } else {
                n.key.saturating_sub(5)
            }
            .min(128 - rows);
        }
    }

    /// Pass a pattern-relative preview tick. The host owns transport and audio output.
    pub fn ui(&mut self, ui: &mut Ui, bpm: f64, playhead: Option<u32>) {
        self.ui_with_song(ui, bpm, playhead, None);
    }

    /// The arrangement is a visual fallback only. Overdub still starts at the
    /// preview position (or beat one), even when a song cursor is visible.
    pub(crate) fn ui_with_song(
        &mut self,
        ui: &mut Ui,
        bpm: f64,
        playhead: Option<u32>,
        song: Option<u32>,
    ) {
        egui::ScrollArea::both()
            .id_salt((
                "piano_roll",
                self.generator.is_some(),
                self.groove.is_some(),
            ))
            .min_scrolled_height(0.)
            .min_scrolled_width(0.)
            .scroll_source(egui::scroll_area::ScrollSource {
                mouse_wheel: true,
                ..egui::scroll_area::ScrollSource::SCROLL_BAR
            })
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(5., 4.);
                ui.spacing_mut().button_padding = vec2(6., 3.);
                ui.spacing_mut().interact_size.y = 24.;
                if self.groove.is_some() {
                    self.groove_panel(ui, playhead.or(song));
                    return;
                }
                if self.generator.is_some() {
                    ui.set_min_width(820.);
                    self.generator_panel(ui);
                    return;
                }
                let popup_open = egui::Popup::is_any_open(ui.ctx());
                let compact = ui.available_height() < 380. || ui.available_width() < 920.;
                if compact {
                    ui.spacing_mut().button_padding = vec2(4., 2.);
                    ui.spacing_mut().item_spacing.x = 4.;
                    let width = ui.available_width();
                    // Keep the short dock's single toolbar and the narrow
                    // dock's velocity lane visible. Edit carries the tools there.
                    let inline_groove = width >= 720. && ui.available_height() >= 245.;
                    // A tall dock can wrap generation tools onto a second row.
                    let inline_generate =
                        width >= 1100. || (width >= 800. && ui.available_height() >= 380.);
                    ui.horizontal_wrapped(|ui| {
                        self.input_bar(ui, bpm, playhead);
                        ui.menu_button("MIDI", |ui| {
                            if !inline_generate {
                                self.generate_button(ui);
                            }
                            ui.horizontal(|ui| self.devices(ui));
                            ui.horizontal(|ui| self.voice_and_files(ui, bpm));
                        })
                        .response
                        .on_hover_text("Generation, steps, device, synth voice, import and export");
                        if inline_generate {
                            self.generate_button(ui);
                        }
                        if width < 560. {
                            ui.end_row();
                        } else {
                            ui.separator();
                        }
                        ui.add_enabled_ui(!self.recording(), |ui| {
                            self.tools(ui, true, inline_groove, bpm)
                        });
                        if width < 940. {
                            ui.end_row();
                        } else {
                            ui.separator();
                        }
                        self.navigation(ui, true, inline_groove);
                    });
                } else {
                    ui.horizontal(|ui| {
                        self.generate_button(ui);
                        ui.separator();
                        self.input_bar(ui, bpm, playhead);
                        ui.separator();
                        self.devices(ui);
                        ui.separator();
                        self.voice_and_files(ui, bpm);
                    });
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(!self.recording(), |ui| self.tools(ui, false, true, bpm));
                    });
                    ui.horizontal(|ui| self.navigation(ui, false, true));
                }
                let status = ui.available_height() >= 208. || !self.message.is_empty();
                self.canvas(ui, playhead.or(song), status, popup_open);
                self.play_keys(ui);
                if status {
                    ui.horizontal(|ui| self.status(ui));
                }
            });
    }

    fn generate_button(&mut self, ui: &mut Ui) {
        if ui
            .add_enabled(
                !self.recording() && self.view.drag.is_none(),
                Button::new(egui::RichText::new("Generate").strong().color(BG)).fill(MINT),
            )
            .on_hover_text("Try chords, an arpeggio or a bass line before changing the piano roll")
            .clicked()
        {
            self.generator = Some(super::generate::Generator::new(&self.pattern));
        }
        ui.add_enabled_ui(!self.recording() && self.view.drag.is_none(), |ui| {
            self.steps_menu(ui);
        });
    }

    fn voice_and_files(&mut self, ui: &mut Ui, bpm: f64) {
        let voice = ui.colored_label(TEXT_DIM, "Voice");
        ui.add_enabled_ui(!self.recording(), |ui| {
            let before = self.pattern.clone();
            ComboBox::from_id_salt("voice")
                .width(84.)
                .selected_text(format!("{:?}", self.pattern.tone))
                .show_ui(ui, |ui| {
                    for tone in Tone::presets() {
                        if ui
                            .selectable_value(&mut self.pattern.tone, tone, format!("{tone:?}"))
                            .clicked()
                        {
                            self.trigger(60, self.view.velocity);
                        }
                    }
                })
                .response
                .labelled_by(voice.id);
            self.checkpoint(before);
            ui.separator();
            if ui
                .button("Import")
                .on_hover_text(format!(
                    "Replace with notes from a .mid file ({MAX_BARS} bars max)"
                ))
                .clicked()
            {
                let before = self.pattern.clone();
                if let Err(e) = self.import() {
                    self.message = e;
                }
                self.checkpoint(before);
            }
            if ui
                .add_enabled(!self.pattern.notes.is_empty(), Button::new("Export"))
                .on_hover_text("Save notes as a MIDI file")
                .clicked()
                && let Err(e) = self.export(bpm)
            {
                self.message = e;
            }
        });
    }

    fn status(&mut self, ui: &mut Ui) {
        ui.colored_label(MINT, format!("{} notes", self.pattern.notes.len()));
        ui.separator();
        if self.message.is_empty()
            && ui.available_width() > 320.
            && let Some(n) = self.view.selected.and_then(|i| self.pattern.notes.get(i))
        {
            ui.monospace(format!(
                "{}   t {}   len {}   vel {}",
                pitch(n.key),
                n.start,
                n.duration,
                n.velocity
            ));
            ui.separator();
        }
        if !self.message.is_empty() {
            if ui.small_button("Dismiss").clicked() {
                self.message.clear();
            }
            ui.add(egui::Label::new(egui::RichText::new(&self.message).color(WARNING)).truncate())
                .on_hover_text(&self.message);
        } else if self.recording() {
            ui.colored_label(ACCENT_B, "Recording   /   Loop overdub");
        } else {
            ui.add(egui::Label::new("Right-click note for actions   /   Alt+click to erase   /   Drag end to resize   /   Drag below for velocity").truncate());
        }
    }

    fn tools(&mut self, ui: &mut Ui, compact: bool, inline_groove: bool, bpm: f64) {
        if !compact {
            ui.colored_label(MINT, "Edit");
        }
        if ui
            .add_enabled(!self.undo.is_empty(), Button::new("Undo"))
            .on_hover_text("Undo the last piano roll edit")
            .clicked()
        {
            self.history(false);
        }
        if ui
            .add_enabled(!self.redo.is_empty(), Button::new("Redo"))
            .on_hover_text("Redo a piano roll edit")
            .clicked()
        {
            self.history(true);
        }
        ui.separator();
        let before = self.pattern.clone();
        let p = &mut self.pattern;
        let grid = ui.colored_label(MINT, "Grid");
        let step = STEPS.iter().find(|s| s.0 == p.step).map_or("", |s| s.1);
        ComboBox::from_id_salt("grid")
            .width(76.)
            .selected_text(step)
            .show_ui(ui, |ui| {
                for (t, name) in STEPS {
                    ui.selectable_value(&mut p.step, t, name);
                }
            })
            .response
            .labelled_by(grid.id)
            .on_hover_text("Snap drawing, moving, resizing and quantizing to this division");
        self.checkpoint(before);
        if compact {
            ui.menu_button("Edit", |ui| {
                ui.set_width(300.);
                ui.add_enabled_ui(self.view.drag.is_none(), |ui| self.chord_menu(ui, bpm));
                if !inline_groove {
                    ui.horizontal(|ui| {
                        self.groove_button(ui);
                        self.paint_button(ui);
                        if self.groove.is_some() {
                            ui.close();
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| self.pitch_tools(ui, true));
            })
            .response
            .on_hover_text(if inline_groove {
                "Quantize, scale, transpose and clear"
            } else {
                "Groove, velocity painting, quantize, scale, transpose and clear"
            });
        } else {
            ui.add_enabled_ui(self.view.drag.is_none(), |ui| self.chord_menu(ui, bpm));
            self.pitch_tools(ui, false);
        }
    }

    fn pitch_tools(&mut self, ui: &mut Ui, compact: bool) {
        if self.recording() && ui.is_enabled() {
            return;
        }
        let before = self.pattern.clone();
        let p = &mut self.pattern;
        if ui
            .add_enabled(
                !p.notes.is_empty(),
                Button::new(egui::RichText::new("Quantize").color(LILAC)),
            )
            .on_hover_text("Align all starts to the nearest grid division")
            .clicked()
        {
            p.quantize();
        }
        ui.separator();
        ComboBox::from_id_salt("root")
            .width(48.)
            .selected_text(NAMES[p.root as usize])
            .show_ui(ui, |ui| {
                for (i, name) in NAMES.iter().enumerate() {
                    ui.selectable_value(&mut p.root, i as u8, *name);
                }
            })
            .response
            .on_hover_text("Root note");
        ComboBox::from_id_salt("scale")
            .width(108.)
            .selected_text(format!("{:?}", p.scale))
            .show_ui(ui, |ui| {
                for scale in [
                    Scale::Chromatic,
                    Scale::Major,
                    Scale::Minor,
                    Scale::Dorian,
                    Scale::Pentatonic,
                ] {
                    ui.selectable_value(&mut p.scale, scale, format!("{scale:?}"));
                }
            })
            .response
            .on_hover_text("Scale");
        if ui
            .add_enabled(
                !p.notes.is_empty() && p.scale != Scale::Chromatic,
                Button::new("Fit"),
            )
            .on_hover_text("Move every pitch to the nearest highlighted scale degree")
            .on_disabled_hover_text("Choose a non-chromatic scale with notes in the roll")
            .clicked()
        {
            p.conform();
        }
        if compact {
            ui.end_row();
            ui.label("Transpose");
        } else {
            ui.separator();
            ui.colored_label(MINT, "Transpose");
        }
        ui.menu_button(if self.view.lock { "Locked" } else { "Scale" }, |ui| {
            ui.checkbox(&mut self.view.lock, "Lock to scale");
            ui.checkbox(&mut self.view.fold, "Fold to scale");
            let outside = p.notes.iter().filter(|n| !p.in_scale(n.key)).count();
            if outside > 0 {
                ui.colored_label(
                    scale::OUTSIDE,
                    format!("{outside} outside key · Fit to include"),
                );
            }
            for delta in [-1, 1] {
                if ui.button(format!("{delta:+} degree")).clicked()
                    && let Err(e) = scale::transpose(p, delta)
                {
                    self.message = e.into();
                }
            }
        });
        for semitones in [-12, -1, 1, 12] {
            if ui
                .add_enabled(
                    !self.view.lock
                        || p.notes.iter().all(|n| {
                            n.key
                                .checked_add_signed(semitones)
                                .is_some_and(|k| k < 128 && p.in_scale(k))
                        }),
                    Button::new(format!("{semitones:+}")),
                )
                .on_hover_text("Transpose all notes by semitones")
                .clicked()
            {
                if let Err(e) = p.transpose(semitones) {
                    self.message = e;
                } else {
                    self.view.low = self
                        .view
                        .low
                        .saturating_add_signed(semitones)
                        .min(128 - self.view.rows);
                }
            }
        }
        ui.separator();
        if ui
            .add_enabled(!p.notes.is_empty(), Button::new("Clear"))
            .on_hover_text("Remove all notes from the piano roll")
            .clicked()
        {
            p.notes.clear();
            self.view.selected = None;
        }
        self.checkpoint(before);
    }

    fn navigation(&mut self, ui: &mut Ui, compact: bool, inline_groove: bool) {
        if inline_groove {
            self.groove_button(ui);
            ui.separator();
        }
        ui.colored_label(MINT, "Bars");
        let min = self
            .pattern
            .notes
            .iter()
            .map(|n| (n.start + n.duration).div_ceil(BAR))
            .max()
            .unwrap_or(1);
        let before = self.pattern.clone();
        ui.add_enabled_ui(!self.recording(), |ui| {
            ComboBox::from_id_salt("bars")
                .width(52.)
                .selected_text(self.pattern.bars.to_string())
                .show_ui(ui, |ui| {
                    for bars in min..=MAX_BARS {
                        ui.selectable_value(&mut self.pattern.bars, bars, bars.to_string());
                    }
                })
                .response
                .on_hover_text("Length cannot trim existing notes");
        });
        self.checkpoint(before);
        self.pages(ui, compact);
        if inline_groove {
            self.paint_button(ui);
        }
        let v = &mut self.view;
        if compact {
            ui.add(
                egui::DragValue::new(&mut v.velocity)
                    .range(1..=127)
                    .prefix("Vel "),
            )
            .on_hover_text("Velocity for new notes");
            return;
        }
        let velocity = ui.colored_label(TEXT_DIM, "New velocity");
        ui.add(egui::Slider::new(&mut v.velocity, 1..=127))
            .labelled_by(velocity.id);
        ui.separator();
        ui.colored_label(LILAC, "960 PPQ");
    }

    fn paint_button(&mut self, ui: &mut Ui) {
        if ui
            .add_enabled(
                !self.recording() && self.view.drag.is_none(),
                Button::new("Paint velocity").selected(self.view.paint_velocity),
            )
            .on_hover_text("Sweep across the velocity lane to shape all notes under the stroke")
            .clicked()
        {
            self.view.paint_velocity = !self.view.paint_velocity;
        }
    }

    fn pages(&mut self, ui: &mut Ui, compact: bool) {
        let v = &mut self.view;
        ui.separator();
        if !compact {
            ui.colored_label(MINT, "Zoom");
        }
        let zoom = if v.zoom {
            Button::new(egui::RichText::new("1 bar").strong().color(BG))
                .selected(true)
                .fill(MINT)
        } else {
            Button::new("1 bar")
        };
        if ui
            .add(zoom)
            .on_hover_text("Zoom to one bar instead of two")
            .clicked()
        {
            v.zoom = !v.zoom;
        }
        let visible = self.pattern.bars.min(if v.zoom { 1 } else { 2 });
        let end = self.pattern.bars - visible;
        v.bar = v.bar.min(end);
        if ui
            .add_enabled(v.bar > 0, Button::new("<"))
            .on_hover_text("Previous bar")
            .clicked()
        {
            v.bar -= 1;
        }
        ui.monospace(format!("{:02}–{:02}", v.bar + 1, v.bar + visible))
            .on_hover_text("Visible bars");
        if ui
            .add_enabled(v.bar < end, Button::new(">"))
            .on_hover_text("Next bar")
            .clicked()
        {
            v.bar += 1;
        }
        ui.separator();
        let step = v.rows.min(12);
        let unit = if step == 12 { "Oct" } else { "Page" };
        if ui
            .add_enabled(v.low > 0, Button::new(format!("{unit} -")))
            .on_hover_text("Show lower pitches")
            .clicked()
        {
            v.low = v.low.saturating_sub(step);
        }
        if ui
            .add_enabled(v.low < 128 - v.rows, Button::new(format!("{unit} +")))
            .on_hover_text("Show higher pitches")
            .clicked()
        {
            v.low = (v.low + step).min(128 - v.rows);
        }
        ui.separator();
    }

    fn canvas(&mut self, ui: &mut Ui, head: Option<u32>, status: bool, popup_open: bool) {
        let footer = if status { 32. } else { 0. };
        let size = vec2(
            ui.available_width().max(200.),
            (ui.available_height() - footer).clamp(140., 690.),
        );
        let (area, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let ruler = (size.y * 0.09).clamp(16., 22.);
        let velocity = (size.y * 0.18).clamp(32., 58.);
        let rect = Rect::from_min_max(area.min + vec2(54., ruler), area.max - vec2(0., velocity));
        // Preserve the middle pitch when docking; don't compress labels into tiny keys.
        let rows = (rect.height() / 11.).floor().clamp(8., ROWS as f32) as u8;
        let v = &mut self.view;
        v.low = match v.low {
            0 => 0,
            low if low + v.rows == 128 => 128 - rows,
            low => (low + v.rows / 2).saturating_sub(rows / 2).min(128 - rows),
        };
        v.rows = rows;
        let grid = Grid {
            rect,
            lane: Rect::from_min_max(rect.left_bottom() + vec2(0., 5.), area.max - vec2(0., 5.)),
            start: self.view.bar * BAR,
            ticks: BAR
                * if self.view.zoom || self.pattern.bars == 1 {
                    1
                } else {
                    2
                },
            pitches: scale::rows(
                &self.pattern,
                self.view.low,
                rows,
                self.view.fold && self.groove.is_none(),
            ),
        };
        if self.groove.is_some() {
            self.paint(&ui.painter_at(area), area, &grid, head);
            return;
        }
        let blocked = popup_open
            || egui::Popup::is_any_open(ui.ctx())
            || ui.ctx().text_edit_focused()
            || !ui.is_enabled()
            || !ui.memory(|m| m.allows_interaction(ui.layer_id()));
        if !blocked && let Some(p) = response.hover_pos() {
            let cursor = if p.x < rect.left() {
                CursorIcon::PointingHand
            } else if grid.lane.contains(p) && self.view.paint_velocity {
                CursorIcon::Crosshair
            } else if grid.lane.contains(p) {
                CursorIcon::ResizeVertical
            } else if let Some(i) = grid.hit(p, &self.pattern.notes) {
                if !status && !self.recording() && self.view.drag.is_none() {
                    response
                        .clone()
                        .on_hover_text("Right-click for note actions · Alt+click to erase");
                }
                if ui.input(|i| i.modifiers == egui::Modifiers::ALT) {
                    CursorIcon::PointingHand
                } else if grid.resize(p, self.pattern.notes[i]) {
                    CursorIcon::ResizeHorizontal
                } else {
                    CursorIcon::Grab
                }
            } else {
                CursorIcon::Crosshair
            };
            ui.ctx().set_cursor_icon(cursor);
            if self.view.drag.is_none() && ui.clip_rect().contains_rect(area) {
                let wheel = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
                if wheel.abs() > 1. {
                    self.view.low = self
                        .view
                        .low
                        .saturating_add_signed(wheel.signum() as i8)
                        .min(128 - rows);
                }
            }
        }
        let primary = egui::PointerButton::Primary;
        let owns_press = response.is_pointer_button_down_on() || response.clicked_by(primary);
        self.note_menu(ui, &response, &grid, blocked);
        if let Some(p) = response.interact_pointer_pos() {
            if !blocked
                && owns_press
                && self.view.drag.is_none()
                && response.contains_pointer()
                && response.interact_rect.contains(p)
                && ui.input(|i| i.pointer.primary_pressed() && !i.modifiers.alt)
            {
                self.begin(&grid, p);
            }
            if owns_press || response.drag_stopped_by(primary) {
                self.update_drag(&grid, p);
            }
        }
        if !owns_press || !ui.input(|i| i.focused && i.pointer.primary_down()) {
            self.finish_drag();
        }
        self.paint(
            &ui.painter_at(area),
            area,
            &grid,
            self.record_head().or(head),
        );
    }

    pub(super) fn finish_drag(&mut self) {
        if let Some(d) = self.view.drag.take() {
            self.checkpoint(d.before);
        }
    }

    fn paint(&self, p: &Painter, area: Rect, g: &Grid, head: Option<u32>) {
        let pattern = self
            .groove
            .as_ref()
            .and_then(|edit| edit.candidate.as_ref().ok())
            .unwrap_or(&self.pattern);
        let text = |pos, value: &str, color| {
            p.text(
                pos,
                Align2::LEFT_CENTER,
                value,
                FontId::monospace(10.),
                color,
            );
        };
        p.rect_filled(area, 6., PANEL);
        let ruler_y = (area.top() + g.rect.top()) / 2.;
        text(pos2(area.left() + 8., ruler_y), "PITCH", LILAC);
        let lane_label = if self.view.paint_velocity && self.groove.is_none() {
            "PAINT"
        } else {
            "VEL"
        };
        text(pos2(area.left() + 8., g.lane.center().y), lane_label, MINT);
        for &key in &g.pitches {
            let y = g.y(key);
            let black = matches!(key % 12, 1 | 3 | 6 | 8 | 10);
            let row = Rect::from_min_size(pos2(g.rect.left(), y), vec2(g.rect.width(), g.height()));
            let root = key % 12 == pattern.root;
            let fill = if root {
                Color32::from_rgb(42, 37, 67)
            } else if !pattern.in_scale(key) {
                BG
            } else if black {
                PANEL
            } else {
                RAISED
            };
            p.rect_filled(row, 0., fill);
            let cap = Rect::from_min_size(pos2(area.left(), y), vec2(51., g.height() - 1.));
            p.rect_filled(
                cap,
                2.,
                if root {
                    LILAC
                } else if black {
                    BG
                } else {
                    Color32::from_rgb(185, 194, 214)
                },
            );
            text(
                cap.left_center() + vec2(8., 0.),
                &pitch(key),
                if root || !black { BG } else { TEXT },
            );
            if root {
                p.circle_filled(cap.right_center() - vec2(7., 0.), 2., ACCENT_A);
            }
        }
        let step = self.pattern.step.min(960);
        for dt in (0..g.ticks).step_by(step as usize) {
            let tick = g.start + dt;
            let x = g.x(tick);
            let bar = tick.is_multiple_of(BAR);
            let beat = tick.is_multiple_of(960);
            let color = if bar {
                LILAC.gamma_multiply(0.65)
            } else if beat {
                TEXT_DIM.gamma_multiply(0.46)
            } else {
                STROKE
            };
            p.vline(x, g.rect.top()..=area.bottom(), Stroke::new(1., color));
            if bar || (beat && g.x(960) - g.x(0) >= 34.) {
                let label = format!("{}.{}", tick / BAR + 1, (tick / 960) % 4 + 1);
                text(
                    pos2(x + 5., ruler_y),
                    &label,
                    if bar { LILAC } else { TEXT_DIM },
                );
            }
        }
        p.hline(g.rect.x_range(), g.rect.bottom(), Stroke::new(1., STROKE));
        let notes = p.with_clip_rect(g.rect);
        let lane = p.with_clip_rect(g.lane.expand(3.));
        if self.groove.is_some() {
            for &n in &self.pattern.notes {
                notes.rect_stroke(
                    g.bounds(n),
                    2.,
                    Stroke::new(1., TEXT_DIM),
                    egui::StrokeKind::Inside,
                );
                let y = g.lane.bottom() - n.velocity as f32 * g.lane.height() / 127.;
                lane.circle_stroke(pos2(g.x(n.start), y), 4., Stroke::new(1., TEXT_DIM));
            }
        }
        for (i, &n) in pattern.notes.iter().enumerate() {
            if n.start >= g.start + g.ticks || n.start + n.duration <= g.start {
                continue;
            }
            let selected = self.groove.is_none() && self.view.selected == Some(i);
            let color = if !pattern.in_scale(n.key) {
                scale::OUTSIDE
            } else if selected {
                MINT
            } else if head.is_some_and(|t| (n.start..n.start + n.duration).contains(&t)) {
                WARNING
            } else {
                LILAC
            };
            let r = g.bounds(n).shrink(1.);
            if r.intersects(g.rect) {
                notes.rect_filled(
                    r,
                    3.,
                    color.gamma_multiply(0.62 + n.velocity as f32 * 0.003),
                );
                notes.rect_filled(Rect::from_min_size(r.min, vec2(2., r.height())), 1., color);
                if r.width() > 40. {
                    notes.text(
                        r.left_center() + vec2(5., 0.),
                        Align2::LEFT_CENTER,
                        pitch(n.key),
                        FontId::monospace(10.),
                        BG,
                    );
                }
                if r.width() > 10. {
                    notes.vline(
                        r.right() - 3.,
                        r.top() + 3.0..=r.bottom() - 3.0,
                        Stroke::new(1., BG),
                    );
                }
            }
            let x = g.x(n.start);
            let y = g.lane.bottom() - n.velocity as f32 * g.lane.height() / 127.;
            lane.vline(x, y..=g.lane.bottom(), Stroke::new(3., color));
            lane.circle_filled(pos2(x, y), 3., color);
        }
        if let Some(tick) = head.filter(|t| (g.start..g.start + g.ticks).contains(t)) {
            let x = g.x(tick);
            let color = if self.recording() { ACCENT_B } else { MINT };
            p.vline(x, area.y_range(), Stroke::new(1.5, color));
            p.circle_filled(pos2(x, area.top() + 4.), 4., color);
        }
    }

    fn begin(&mut self, grid: &Grid, p: Pos2) {
        let key = scale::place(&self.pattern, grid.key(p.y), self.view.lock);
        if p.x < grid.rect.left() && grid.rect.y_range().contains(p.y) {
            self.trigger(key, self.view.velocity);
            return;
        }
        if self.recording() {
            return;
        }
        let before = self.pattern.clone();
        let (index, action) = if grid.rect.contains(p) {
            if let Some(i) = grid.hit(p, &self.pattern.notes) {
                let n = self.pattern.notes[i];
                self.trigger(n.key, n.velocity);
                (
                    i,
                    if grid.resize(p, n) {
                        Action::Resize
                    } else {
                        Action::Move
                    },
                )
            } else {
                if self.pattern.notes.len() == MAX_NOTES {
                    self.message = "Pattern full".into();
                    return;
                }
                let step = self.pattern.step;
                let start = (grid.tick(p.x) / step * step).min(self.length_ticks() - step);
                self.trigger(key, self.view.velocity);
                self.pattern.notes.push(Note {
                    start,
                    duration: step,
                    key,
                    velocity: self.view.velocity,
                });
                self.changed();
                (self.pattern.notes.len() - 1, Action::Draw)
            }
        } else if grid.lane.contains(p) && self.view.paint_velocity {
            self.view.drag = Some(Drag {
                before,
                gesture: Gesture::Paint { last: p },
            });
            return;
        } else if grid.lane.contains(p) {
            let Some((i, _)) = self
                .pattern
                .notes
                .iter()
                .enumerate()
                .filter(|(_, n)| (grid.x(n.start) - p.x).abs() < 10.)
                .min_by_key(|(i, n)| {
                    (
                        Some(*i) != self.view.selected,
                        (grid.x(n.start) - p.x).abs() as u32,
                    )
                })
            else {
                return;
            };
            (i, Action::Velocity)
        } else {
            return;
        };
        self.view.selected = Some(index);
        self.view.drag = Some(Drag {
            before,
            gesture: Gesture::Note {
                original: self.pattern.notes[index],
                origin: p,
                action,
                index,
            },
        });
    }

    fn update_drag(&mut self, grid: &Grid, p: Pos2) {
        if self.recording() {
            return;
        }
        let len = self.length_ticks();
        let Some(d) = &mut self.view.drag else {
            return;
        };
        let (mut n, origin, action, index) = match &mut d.gesture {
            Gesture::Paint { last } => {
                let changed = grid.stroke(&mut self.pattern.notes, *last, p);
                *last = p;
                if changed {
                    self.changed();
                }
                return;
            }
            Gesture::Note {
                original,
                origin,
                action,
                index,
            } => (*original, *origin, action, *index),
        };
        let step = self.pattern.step;
        match action {
            Action::Draw => {
                n.duration = ((grid.tick(p.x) / step + 1) * step)
                    .saturating_sub(n.start)
                    .clamp(step, len - n.start);
            }
            Action::Velocity => {
                n.velocity = grid.velocity(p.y);
            }
            _ if p.distance(origin) < 2. => {}
            Action::Resize => {
                n.duration = nearest(grid.tick(p.x), step)
                    .saturating_sub(n.start)
                    .clamp(1, len - n.start);
            }
            Action::Move => {
                let x = grid.x(n.start) + p.x - origin.x;
                n.start = nearest(grid.tick(x) + 1, step).min(len - n.duration);
                n.key = scale::place(&self.pattern, grid.key(p.y), self.view.lock);
            }
        }
        if let Some(old) = self.pattern.notes.get_mut(index)
            && *old != n
        {
            let sound = old.key != n.key;
            *old = n;
            self.changed();
            if sound {
                self.trigger(n.key, n.velocity);
            }
        }
    }
}

#[test]
fn song_head_paints_only_without_preview() {
    let ctx = egui::Context::default();
    rizz_ui::theme::install(&ctx);
    let mut roll = MidiStudio::default();
    let mut cursor = |preview, song| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 460.))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| roll.ui_with_song(ui, 120., preview, song));
        output.textures_delta.clear();
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Circle(c) if c.fill == MINT && c.radius == 4. => Some(c.center.x),
            _ => None,
        })
    };
    assert_eq!(cursor(None, None), None);
    let preview = cursor(Some(960), None).unwrap();
    assert!(cursor(None, Some(BAR)).unwrap() > preview);
    assert_eq!(cursor(Some(960), Some(BAR)), Some(preview));
}

#[test]
fn song_head_does_not_seed_overdub() {
    use egui_kittest::{Harness, kittest::Queryable};

    for size in [vec2(840., 320.), vec2(960., 460.)] {
        let mut h = Harness::builder()
            .with_context_setup(rizz_ui::theme::install)
            .with_size(size)
            .build_ui_state(
                |ui, roll: &mut MidiStudio| roll.ui_with_song(ui, 20., None, Some(BAR)),
                MidiStudio::default(),
            );
        h.get_by_label("Overdub").click();
        h.run_steps(3);
        assert!(h.state().record_head().is_some_and(|tick| tick < BAR));
    }
}
