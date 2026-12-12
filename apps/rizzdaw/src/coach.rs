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

mod plan;
#[cfg(test)]
mod tests;

pub(crate) struct Coach {
    snapshot: Arc<Document>,
    selected: Option<TrackId>,
    chips: Vec<String>,
    request: String,
    focus: bool,
    preview: Option<Result<plan::Plan, String>>,
    feedback: Option<Result<PathBuf, String>>,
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
                self.editor(ui, session, id)
            });
        response.inner || response.should_close()
    }

    fn editor(&mut self, ui: &mut Ui, session: &mut Session, id: TrackId) -> bool {
        let name = self.snapshot.track(id).map_or("", |t| t.name());
        ui.label(
            RichText::new(format!("What would you like to try on “{name}”?"))
                .font(theme::semibold(theme::FONT_HEADING)),
        );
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
                .then(|| plan::preview(&self.snapshot, id, &self.request));
        }
        Frame::NONE
            .fill(theme::BG)
            .corner_radius(theme::RADIUS_PANEL)
            .inner_margin(14)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.set_min_height(62.);
                ui.label(
                    RichText::new("CHANGE PREVIEW")
                        .font(theme::mono(12.))
                        .color(theme::WARNING),
                );
                match &self.preview {
                    None => ui.label(
                        "Try a phrase to see what would change. Nothing happens until you apply.",
                    ),
                    Some(Ok(plan)) => ui.label(&plan.summary),
                    Some(Err(why)) => ui.colored_label(theme::WARNING, why),
                };
            });
        // A changed input must get a frame of review before it is actionable.
        let ready = !changed && matches!(self.preview, Some(Ok(_)));
        let mut done = false;
        ui.horizontal_wrapped(|ui| {
            let save = Button::new("Save recipe…")
                .tooltip("Save this agent action to a new JSON file without applying it")
                .enabled(ready);
            if ui.add_enabled(ready, save).clicked()
                && let Some(Ok(plan)) = &self.preview
            {
                self.feedback = rfd::FileDialog::new()
                    .set_title("Save recipe to a new file")
                    .add_filter("JSON recipe", &["json"])
                    .set_file_name("recipe.json")
                    .save_file()
                    .map(|path| save_recipe(path, plan));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let apply = Button::new("Apply")
                    .with_icon(Icon::Check)
                    .kind(ButtonKind::Primary)
                    .enabled(ready);
                if ui.add_enabled(ready, apply).clicked()
                    && let Some(Ok(plan)) = &self.preview
                {
                    match session.set_mix_patch(id, plan.patch.clone()) {
                        Ok(()) => {
                            session
                                .notices
                                .push(format!("Idea applied to {name}  ·  Ctrl+Z to undo"));
                            done = true;
                        }
                        Err(error) => self.feedback = Some(Err(error)),
                    }
                }
                ui.colored_label(theme::TEXT_DIM, "One undo step");
            });
        });
        match &self.feedback {
            Some(Ok(path)) => {
                ui.colored_label(theme::SUCCESS, format!("Recipe saved · {}", path.display()));
            }
            Some(Err(error)) => {
                ui.colored_label(theme::WARNING, error);
            }
            None => {}
        }
        done
    }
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
