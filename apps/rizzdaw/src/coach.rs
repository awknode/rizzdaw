//! Ideas is a local phrase picker. Only the Apply button can edit the session.
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Align, Context, Frame, Id, Key, Layout, Modal, RichText, TextEdit, Ui, vec2};
use rizz_core::{Document, TrackId};
use rizz_ui::model::UiModel;
use rizz_ui::theme::{self, Icon};
use rizz_ui::widgets::{Button, ButtonKind};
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
                ui.spacing_mut().item_spacing = vec2(8., 10.);
                let mut close = false;
                ui.horizontal(|ui| {
                    ui.add(Icon::Sparkles.image(20., theme::WARNING));
                    ui.label(RichText::new("Ideas").font(theme::semibold(21.)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = ui
                            .add(
                                Button::icon(Icon::X, "Close Ideas")
                                    .kind(ButtonKind::Ghost)
                                    .tooltip("Close  ·  Esc"),
                            )
                            .clicked();
                        ui.label(
                            RichText::new("LOCAL  /  MIX ASSISTANT")
                                .font(theme::mono(11.))
                                .color(theme::TEXT_DIM),
                        );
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
                    ui.label(
                        "Select a track in the arrangement, then open Ideas to shape its mix.",
                    );
                    return ui.add(Button::new("Back to arrangement")).clicked();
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
        let mut loaded = false;
        ui.horizontal_wrapped(|ui| {
            let name = self.snapshot.track(id).map_or("", |t| t.name());
            ui.label(
                RichText::new(format!("What would you like to try on “{name}”?"))
                    .font(theme::semibold(theme::FONT_HEADING)),
            );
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
        let input = ui.add(
            TextEdit::singleline(&mut self.request)
                .char_limit(160)
                .hint_text("Type a phrase or choose one below")
                .desired_width(f32::INFINITY)
                .margin(10),
        );
        if std::mem::take(&mut self.focus) {
            input.request_focus();
        }
        let mut changed = input.changed();
        ui.horizontal_wrapped(|ui| {
            for chip in &self.chips {
                if ui
                    .add(
                        Button::new(chip)
                            .selected(chip.eq_ignore_ascii_case(self.request.trim()))
                            .accent(theme::WARNING),
                    )
                    .clicked()
                {
                    self.request.clone_from(chip);
                    changed = true;
                }
            }
        });
        ui.colored_label(
            theme::TEXT_DIM,
            "Use these phrases, “make space for [track]” or “send to [bus]”.",
        );
        if changed {
            self.feedback = None;
            self.preview = (!self.request.trim().is_empty())
                .then(|| plan::preview(&self.snapshot, id, &self.request).map(Box::new));
        }
        Frame::NONE
            .fill(theme::BG)
            .corner_radius(theme::RADIUS_PANEL)
            .inner_margin(14)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.set_min_height(62.);
                let heading = match &self.preview {
                    Some(Ok(p)) => match p.current().shape {
                        plan::Shape::Fade => "VOLUME  /  FADE LENGTH",
                        plan::Shape::Pan => "PAN  /  SWEEP LENGTH",
                        plan::Shape::Filter => "LOW-PASS  /  SWEEP LENGTH",
                        plan::Shape::Quieter => "VOLUME  /  OFFSET",
                        plan::Shape::Duck => "DUCKING  /  MAXIMUM DIP",
                        plan::Shape::Send => "SEND  /  COPY LEVEL",
                    },
                    _ => "CHANGE PREVIEW",
                };
                ui.label(
                    RichText::new(heading)
                        .font(theme::mono(12.))
                        .color(theme::WARNING),
                );
                match &mut self.preview {
                    None => {
                        ui.label("Choose a phrase, then compare three variations. Nothing changes until you apply.");
                    }
                    Some(Ok(proposals)) => {
                        if variations(ui, proposals) {
                            changed = true;
                            self.feedback = None;
                        }
                        let plan = proposals.current();
                        chart::draw(ui, plan);
                        ui.label(&plan.summary);
                    }
                    Some(Err(why)) => {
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
                .tooltip("Save this agent action to a new JSON file without applying it")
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
                let apply = Button::new("Apply")
                    .with_icon(Icon::Check)
                    .kind(ButtonKind::Primary)
                    .enabled(ready);
                if ui.add_enabled(ready, apply).clicked()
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
                    ui.colored_label(theme::TEXT_DIM, "One undo step");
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

fn variations(ui: &mut Ui, proposals: &mut plan::Proposals) -> bool {
    let previous = proposals.active;
    let width = (ui.available_width() - 2. * ui.spacing().item_spacing.x) / 3.;
    ui.horizontal_wrapped(|ui| {
        for (i, key) in [Key::F1, Key::F2, Key::F3].into_iter().enumerate() {
            let choice = &proposals.choices[i];
            let button = Button::new(format!("F{}  ·  {}", i + 1, choice.label))
                .min_size(vec2(width, 32.))
                .selected(i == previous)
                .accent(theme::WARNING)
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
