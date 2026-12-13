//! Read the current selection, never a second editable copy of the project.
//! Numeric drafts are local to focused fields; Enter commits one property.
mod clips;
#[cfg(test)]
mod tests;

use super::{CommandId, EditCommand, ModelAction, RizzApp, Session, TrackId, UiModel, Workspace};
use crate::canvas::Routing;
use egui::{Align, Button, Color32, Frame, Label, Layout, TextEdit, Ui, vec2};
use rizz_core::{Db, Track, edit::TrackMix};
use rizz_engine::mix::Patch;
use rizz_ui::{
    app_shell::Intents,
    model::color32,
    theme::{
        self, Icon,
        signal::{self, AQUA, LILAC},
    },
    toasts::Kind,
};
use std::sync::Arc;

enum Change {
    Clips(Vec<EditCommand>),
    Mix(TrackId, TrackMix),
    Rename(TrackId, String),
    Route(TrackId, Patch),
}

impl Change {
    fn apply(self, session: &mut Session) -> Result<(), String> {
        match self {
            Self::Clips(cmds) => session.edit_clip_properties(&cmds),
            Self::Rename(id, name) => session.rename_mix_track(id, &name),
            Self::Route(id, patch) => session.set_mix_patch(id, patch),
            Self::Mix(track, mix) => session
                .apply(ModelAction::Edit(EditCommand::SetTrackMix { track, mix }))
                .map(|_| ()),
        }
    }
}

impl RizzApp {
    pub(super) fn inspect_workspace(&mut self, ui: &mut Ui, workspace: Workspace) {
        if !self.shell.layout.inspector_open {
            self.shell.ui_in_workspace(ui, &mut self.session, workspace);
            return;
        }
        let selection = self.session.selection();
        let doc = self.session.document().clone();
        let track = selection
            .track
            .and_then(|id| doc.tracks().iter().find(|t| t.id() == id));
        let routing = track
            .filter(|_| selection.clips.is_empty())
            .map(|_| Routing::read(&self.session));
        let locked = workspace.locked || self.session.read_only();
        let mut change = Ok(None);
        self.shell.ui_with_inspector(ui, &mut self.session, workspace, |ui, intents| {
            ui.spacing_mut().item_spacing = vec2(6., 5.);
            ui.spacing_mut().interact_size.y = 24.;
            let id = ui.scope_id().with((doc.meta().id, selection.track, &selection.clips));
            Frame::new().inner_margin(10.).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(Icon::SlidersHorizontal.image(16., AQUA));
                    ui.label(signal::title("Inspector"));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(rizz_ui::widgets::Button::icon(Icon::X, "Close inspector").shortcut(rizz_ui::keymap::shortcut_text(CommandId::ToggleInspector))).clicked() {
                            intents.command(CommandId::ToggleInspector);
                        }
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
                    ui.push_id(id, |ui| {
                        if locked { ui.disable(); }
                        if !selection.clips.is_empty() {
                            change = clips::show(ui, &doc, &selection.clips, intents);
                        } else if let (Some(track), Some(routes)) = (track, routing.as_ref()) {
                            change = track_panel(ui, track, routes, intents);
                        } else {
                            signal::inset().show(ui, |ui| {
                                ui.horizontal(|ui| { signal::section(ui, "SELECTION", AQUA); });
                                ui.label(signal::field("Select a clip or track"));
                                ui.label(signal::hint("Click a clip for timing, gain and fades. Shift-click to edit several together."));
                                ui.label(signal::hint("Choose a track header to adjust its mix and routing."));
                            });
                        }
                    });
                });
            });
        });
        if !locked
            && let Err(error) = change.and_then(|change| {
                if let Some(change) = change {
                    if !Arc::ptr_eq(&doc, self.session.document())
                        || selection != self.session.selection()
                    {
                        return Err("Selection or project changed. Try the edit again.".into());
                    }
                    change.apply(&mut self.session)?;
                    ui.ctx().request_repaint();
                }
                Ok(())
            })
        {
            self.shell.toasts_mut().push(Kind::Error, error);
        }
    }
}

fn title(ui: &mut Ui, kind: &str, name: &str, color: Color32) {
    ui.horizontal(|ui| {
        signal::tag(ui, kind, AQUA);
        let (dot, _) = ui.allocate_exact_size(vec2(10., 10.), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), 5., color);
        ui.add(Label::new(signal::title(name)).truncate())
            .on_hover_text(name);
    });
    ui.label(signal::hint("Enter to apply  ·  Esc to cancel"));
}

/// Keep an uncommitted draft only for the lifetime of the field's focus.
/// The selection-scoped ID prevents typing from spilling into the next clip.
fn field(ui: &mut Ui, label: &str, value: String, unit: &str, hint: &str) -> Option<String> {
    ui.horizontal(|ui| {
        let name = ui.add_sized(
            [74., 24.],
            Label::new(signal::field(label)).halign(Align::Min),
        );
        let id = ui.scope_id().with(label);
        let mut draft = ui
            .data(|d| d.get_temp::<String>(id))
            .unwrap_or_else(|| value.clone());
        let width = ui.available_width() - if unit.is_empty() { 0. } else { 44. };
        let edit = TextEdit::singleline(&mut draft)
            .id(id)
            .desired_width(width)
            .char_limit(128)
            .hint_text("Mixed");
        let edit = if unit.is_empty() {
            edit
        } else {
            edit.font(theme::mono(12.))
        };
        let response = ui.add(edit).labelled_by(name.id).on_hover_text(hint);
        if !unit.is_empty() {
            ui.label(signal::hint(unit));
        }
        if response.has_focus() {
            ui.data_mut(|d| d.insert_temp(id, draft));
            None
        } else {
            ui.data_mut(|d| d.remove::<String>(id));
            (response.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                && draft != value)
                .then(|| draft.trim().to_owned())
        }
    })
    .inner
}

fn db(text: &str, max: f32) -> Result<Db, String> {
    text.parse::<f32>()
        .ok()
        .filter(|v| *v <= max)
        .and_then(Db::new)
        .ok_or_else(|| format!("Enter a level up to +{max} dB, or -inf for silence"))
}

fn track_panel(
    ui: &mut Ui,
    track: &Track,
    routing: &Result<Routing, String>,
    intents: &mut Intents,
) -> Result<Option<Change>, String> {
    let id = track.id();
    title(ui, "TRACK", track.name(), color32(track.color()));
    let mut change = None;
    signal::inset()
        .show(ui, |ui| -> Result<(), String> {
            ui.horizontal(|ui| {
                signal::section(ui, "MIX", LILAC);
                ui.label(signal::value(format!("{} clips", track.clips().len())));
            });
            if let Some(s) = field(ui, "Name", track.name().into(), "", "Rename this track") {
                change = Some(Change::Rename(id, s));
            }
            if let Some(s) = field(
                ui,
                "Volume",
                track.volume_db().get().to_string(),
                "dB",
                "0 dB is unity · maximum +6 dB",
            ) {
                change = Some(Change::Mix(id, TrackMix::Volume(db(&s, 6.)?)));
            }
            if let Some(s) = field(
                ui,
                "Pan",
                (track.pan() * 100.).to_string(),
                "%",
                "−100 left · 0 centre · +100 right",
            ) {
                let pan = s
                    .parse::<f32>()
                    .ok()
                    .filter(|v| (-100.0..=100.).contains(v))
                    .ok_or("Pan ranges from −100 to +100%")?;
                change = Some(Change::Mix(id, TrackMix::Pan(pan / 100.)));
            }
            ui.columns(2, |cols| {
                for (col, (label, on, mix)) in cols.iter_mut().zip([
                    ("Mute", track.mute(), TrackMix::Mute(!track.mute())),
                    ("Solo", track.solo(), TrackMix::Solo(!track.solo())),
                ]) {
                    if col
                        .add_sized(
                            [col.available_width(), 26.],
                            Button::new(label).selected(on),
                        )
                        .clicked()
                    {
                        change = Some(Change::Mix(id, mix));
                    }
                }
            });
            Ok(())
        })
        .inner?;
    ui.horizontal(|ui| {
        if ui
            .button(format!("Devices  ·  {}", track.devices().len()))
            .clicked()
        {
            intents.command(CommandId::ShowDevices);
        }
        if ui.button("Mixer").clicked() {
            intents.command(CommandId::ShowMixer);
        }
    });
    signal::inset().show(ui, |ui| {
        ui.horizontal(|ui| {
            signal::section(ui, "ROUTING", LILAC);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button("Mix Map")
                    .on_hover_text("Add groups, effects or automation")
                    .clicked()
                {
                    intents.command(CommandId::MixMap);
                }
            });
        });
        match routing {
            Ok(routes) => {
                if let Some(patch) = routes.show(ui, id) {
                    change = Some(Change::Route(id, patch));
                }
            }
            Err(error) => {
                ui.colored_label(theme::WARNING, error);
            }
        }
    });
    Ok(change)
}
