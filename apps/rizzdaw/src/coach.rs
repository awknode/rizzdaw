//! Ideas is a local phrase picker. Only the Apply button can edit the session.
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Align, Context, Frame, Id, Key, Layout, Modal, TextEdit, Ui, vec2};
use rizz_core::{Document, TrackId};
use rizz_ui::model::UiModel;
use rizz_ui::theme::{self, Icon, signal};
use rizz_ui::widgets::Button;
use rizzdaw_cli::Staging;

use crate::Session;

mod chart;
mod load;
mod plan;
#[cfg(test)]
mod tests;

pub(crate) struct Coach {
    snapshot: Arc<Document>,
    selected: Option<TrackId>,
    chips: Vec<String>,
    request: String,
    focus: bool,
    preview: Option<Result<Box<plan::Proposals>, String>>,
    feedback: Option<Result<String, String>>,
}

impl Coach {
    pub fn open(session: &Session) -> Self {
        let snapshot = session.document().clone();
        let selected = session.selection().track;
        Self {
            chips: selected
                .map(|id| plan::suggestions(&snapshot, id))
                .unwrap_or_default(),
            snapshot,
            selected,
            request: String::new(),
            focus: true,
            preview: None,
            feedback: None,
        }
    }

    /// Return true to dismiss. The shell does not process global shortcuts
    /// while the modal is visible, including when the text box loses focus.
    pub fn show(&mut self, ctx: &Context, session: &mut Session) -> bool {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            return true;
        }
        let frame = Frame::NONE
            .fill(theme::PANEL)
            .stroke((1., theme::STROKE))
            .corner_radius(theme::RADIUS_PANEL)
            .inner_margin(20);
        let response = Modal::new(Id::unique("mix-ideas"))
            .backdrop_color(theme::BG)
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 64.).clamp(280., 520.));
                ui.spacing_mut().item_spacing = vec2(8., 8.);
                let mut close = false;
                ui.horizontal(|ui| {
                    ui.add(Icon::Sparkles.image(20., signal::AQUA));
                    ui.label(signal::title("Ideas").size(21.));
                    ui.label(signal::hint("Local mix assistant"));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = ui
                            .add(
                                Button::icon(Icon::X, "Close Ideas")
                                    .tooltip("Close  ·  Esc"),
                            )
                            .clicked();
                    });
                });
                ui.separator();
                if close {
                    return true;
                }
                let Some(id) = self
                    .selected
                    .filter(|id| self.snapshot.track(*id).is_some())
                else {
                    ui.horizontal(|ui| {
                        signal::section(ui, "TRACK", signal::AQUA);
                        ui.label(signal::title("No track selected"));
                    });
                    ui.label("Select a track in the arrangement, then reopen Ideas to preview a fade, pan move or filter sweep.");
                    return ui.add(signal::primary("Back to arrangement", signal::AQUA)).clicked();
                };
                if !Arc::ptr_eq(&self.snapshot, session.document())
                    || Some(id) != session.selection().track
                {
                    ui.colored_label(
                        theme::WARNING,
                        "The project or selection changed. Reopen Ideas for a fresh preview.",
                    );
                    return ui.add(Button::new("Back to arrangement")).clicked();
                }
                // The modal can retain the height of a previous short prompt.
                // Let the viewport grow with the preview, up to the screen limit.
                let limit = (ctx.content_rect().height() - 120.).max(140.);
                egui::ScrollArea::vertical()
                    .min_scrolled_height(limit)
                    .max_height(limit)
                    .show(ui, |ui| self.editor(ui, session, id))
                    .inner
            });
        response.inner || response.should_close()
    }

    fn load_recipe(&mut self, path: &Path, id: TrackId) {
        self.feedback = None;
        self.request.clear();
        self.preview = Some(
            load::load(path, &self.snapshot, id).map(|(request, plans)| {
                self.request = request;
                self.feedback = Some(Ok(
                    "Recipe loaded · Review the variation before applying.".into()
                ));
                Box::new(plans)
            }),
        );
    }

    fn editor(&mut self, ui: &mut Ui, session: &mut Session, id: TrackId) -> bool {
        ui.horizontal(|ui| {
            signal::section(ui, "TRACK", signal::AQUA);
            let name = self.snapshot.track(id).map_or("", |t| t.name());
            ui.add(egui::Label::new(signal::title(name)).wrap());
        });
        let mut loaded = false;
        let phrase = ui
            .horizontal(|ui| {
                let label = signal::section(ui, "PHRASE", signal::AQUA);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let load = Button::new("Load recipe…")
                        .tooltip("Preview a JSON recipe saved by Ideas for this track");
                    if ui.add(load).clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .set_title("Preview an Ideas recipe")
                            .add_filter("JSON recipe", &["json"])
                            .pick_file()
                    {
                        self.load_recipe(&path, id);
                        loaded = true;
                    }
                });
                label.id
            })
            .inner;
        let input = ui
            .add(
                TextEdit::singleline(&mut self.request)
                    .char_limit(160)
                    .hint_text(signal::hint("Type a phrase or choose one below"))
                    .desired_width(f32::INFINITY)
                    .margin(10),
            )
            .labelled_by(phrase);
        if std::mem::take(&mut self.focus) {
            input.request_focus();
        }
        let mut changed = input.changed();
        changed |= suggestions(ui, &self.chips, &mut self.request);
        ui.label(signal::hint(
            "For routing, type “make space for [track]” or “send to [bus]”.",
        ));
        if changed {
            self.feedback = None;
            self.preview = (!self.request.trim().is_empty())
                .then(|| plan::preview(&self.snapshot, id, &self.request).map(Box::new));
        }
        Frame::NONE
            .fill(theme::BG)
            .corner_radius(theme::RADIUS_PANEL)
            .inner_margin(12)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                match &mut self.preview {
                    None => {
                        ui.horizontal(|ui| {
                            signal::section(ui, "PREVIEW", signal::AQUA);
                            ui.label(signal::value("F1 / F2 / F3"));
                        });
                        ui.label(signal::field(
                            "Choose a phrase to compare three variations.",
                        ));
                        ui.label(signal::hint("Nothing changes until you apply."));
                    }
                    Some(Ok(proposals)) => {
                        let heading = match proposals.current().shape {
                            plan::Shape::Fade => "Volume fade",
                            plan::Shape::Pan => "Pan offset",
                            plan::Shape::Filter => "Low-pass sweep",
                            plan::Shape::Quieter => "Volume offset",
                            plan::Shape::Duck => "Maximum dip",
                            plan::Shape::Send => "Send level",
                        };
                        ui.horizontal(|ui| {
                            signal::section(ui, "PREVIEW", signal::AQUA);
                            ui.label(signal::title(heading));
                        });
                        if variations(ui, proposals) {
                            changed = true;
                            self.feedback = None;
                        }
                        let plan = proposals.current();
                        chart::draw(ui, plan);
                        ui.label(signal::field(&plan.summary));
                    }
                    Some(Err(why)) => {
                        ui.horizontal(|ui| {
                            signal::section(ui, "NO PREVIEW", theme::WARNING);
                        });
                        ui.colored_label(theme::WARNING, why.as_str());
                    }
                }
            });
        // Give each changed phrase, recipe or variation a frame of review first.
        changed |= loaded;
        if changed {
            ui.ctx().request_repaint();
        }
        let plan = self
            .preview
            .as_ref()
            .and_then(|p| p.as_ref().ok())
            .map(|p| p.current());
        let ready = !changed && plan.is_some();
        let mut done = false;
        ui.horizontal_wrapped(|ui| {
            let save = Button::new("Save recipe…")
                .tooltip("Save this variation to a new JSON file without applying it")
                .enabled(ready);
            if ui.add_enabled(ready, save).clicked()
                && let Some(plan) = plan
            {
                self.feedback = rfd::FileDialog::new()
                    .set_title("Save recipe to a new file")
                    .add_filter("JSON recipe", &["json"])
                    .set_file_name("recipe.json")
                    .save_file()
                    .map(|path| {
                        save_recipe(path, plan).map(|p| format!("Recipe saved · {}", p.display()))
                    });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let apply = signal::primary("Apply", signal::LILAC).min_size(vec2(96., 32.));
                if ui
                    .add_enabled(ready, apply)
                    .on_hover_text("Apply this variation · Ctrl+Z to undo")
                    .clicked()
                    && let Some(plan) = plan
                {
                    match session.set_mix_patch(id, plan.patch.clone()) {
                        Ok(()) => {
                            let name = self.snapshot.track(id).map_or("", |t| t.name());
                            session
                                .notices
                                .push(format!("Idea applied to {name}  ·  Ctrl+Z to undo"));
                            done = true;
                        }
                        Err(error) => self.feedback = Some(Err(error)),
                    }
                }
                if ui.available_width() > 110. {
                    ui.label(signal::hint("One undo step"));
                }
            });
        });
        match &self.feedback {
            Some(Ok(message)) => {
                ui.colored_label(theme::SUCCESS, message);
            }
            Some(Err(error)) => {
                ui.colored_label(theme::WARNING, error);
            }
            None => {}
        }
        done
    }
}

fn suggestions(ui: &mut Ui, chips: &[String], request: &mut String) -> bool {
    // Pair the two rows by parameter: volume, pan and filter. Routing
    // phrases include user-supplied names and can use the whole line.
    let mut changed = false;
    for row in chips.chunks(3) {
        ui.columns(row.len(), |columns| {
            for (ui, chip) in columns.iter_mut().zip(row) {
                let selected = chip.eq_ignore_ascii_case(request.trim());
                let mut button = egui::Button::new(signal::field(chip))
                    .min_size(vec2(ui.available_width(), 28.))
                    .wrap()
                    .selected(selected);
                if selected {
                    button = button
                        .fill(theme::lerp_color(theme::RAISED, signal::AQUA, 0.22))
                        .stroke((1., signal::AQUA));
                }
                if ui.add(button).clicked() {
                    request.clone_from(chip);
                    changed = true;
                }
            }
        });
    }
    changed
}

fn variations(ui: &mut Ui, proposals: &mut plan::Proposals) -> bool {
    let previous = proposals.active;
    let width = (ui.available_width() - 2. * ui.spacing().item_spacing.x) / 3.;
    ui.horizontal_wrapped(|ui| {
        for (i, key) in [Key::F1, Key::F2, Key::F3].into_iter().enumerate() {
            let choice = &proposals.choices[i];
            let button = Button::new(format!("F{}  ·  {}", i + 1, choice.label))
                .min_size(vec2(width, 32.))
                .selected(i == previous)
                .accent(signal::AQUA)
                .tooltip(&choice.summary);
            if ui.add(button).clicked()
                || ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key))
            {
                proposals.active = i;
            }
        }
    });
    previous != proposals.active
}

fn save_recipe(mut path: PathBuf, plan: &plan::Plan) -> Result<PathBuf, String> {
    if path.extension().is_none() {
        path.set_extension("json");
    }
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
    {
        return Err("Choose a new file with a .json extension.".into());
    }
    match publish(&path, plan.recipe.as_bytes()) {
        Ok(()) => Ok(path),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            Err("That file already exists. Choose a new recipe name.".into())
        }
        Err(e) => Err(format!("Could not save recipe · {e}")),
    }
}

// As in WAV export, link only the complete file. Even if the picker confirms
// replacement or another writer races us, the destination is never overwritten.
fn publish(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let stage = Staging::new(
        path.parent()
            .ok_or_else(|| io::Error::other("Invalid filename"))?,
    )?;
    let temp = stage.path().join("recipe.json");
    let mut file = File::create_new(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::hard_link(temp, path)
}
