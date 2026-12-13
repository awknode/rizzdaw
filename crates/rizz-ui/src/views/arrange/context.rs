//! A single popup for the lanes, independent of grip hit testing and scrolling.
use super::*;
use crate::keymap::shortcut_text;
use crate::model::take::TakeTarget;
use crate::model::visual::Music;
use egui::{Popup, Response, RichText};

pub(super) fn crossfade_toggle(doc: &crate::model::DocView, ids: &[ClipId]) -> Option<bool> {
    doc.tracks
        .iter()
        .flat_map(|t| t.crossings())
        .filter(|(_, a, b)| ids.contains(&a.id) || ids.contains(&b.id))
        .map(|(_, a, b)| b.crossfade_from != Some(a.id))
        .reduce(|a, b| a || b)
}

/// Independent duration and pitch, relative to the current audio clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stretch {
    pub clip: ClipId,
    pub percent: u16,
    pub semitones: i8,
}

pub(super) struct Trigger {
    pub clip: Option<ClipId>,
    pub hit: Response,
    pub take: TakeTarget,
}

#[derive(Clone)]
struct Target {
    clip: Option<ClipId>,
    take: TakeTarget,
    selection: Selection,
    stretch: Option<Stretch>,
}

impl ArrangeView {
    pub(super) fn clip_menu(
        &mut self,
        ui: &Ui,
        trigger: Option<Trigger>,
        lanes: &Response,
        model: &dyn UiModel,
        intents: &mut Intents,
        playhead: i64,
    ) {
        let id = lanes.id.with("clip_menu");
        let ctx = ui.ctx();
        // The shell gathers keyboard commands before rendering the lanes. The
        // popup owns those keystrokes, including on its dismissal frame.
        if Popup::is_id_open(ctx, id) {
            intents.commands.clear();
        }
        if !lanes.enabled()
            || self.shell_modal_open
            || ctx.text_edit_focused()
            || ui.memory(|m| m.top_modal_layer().is_some())
            || !matches!(self.drag, Drag::None)
            || self.marquee.is_some()
            || self.loop_drag.is_some()
            || !intents.commands.is_empty()
            || (ctx.any_popup_open() && !Popup::is_id_open(ctx, id))
        {
            Popup::close_id(ctx, id);
            return;
        }
        let doc = model.doc();
        let (mut target, popup) = if let Some(Trigger { clip, hit, take }) = &trigger {
            let mut selection = model.selection();
            if let Some(clip) = clip
                && !selection.contains(*clip)
            {
                let Some((ti, _)) = doc.find_clip(*clip) else {
                    return;
                };
                selection = Selection::single(*clip, doc.tracks[ti].id);
                intents.action(ModelAction::Select(selection.clone()));
            }
            let target = Target {
                clip: *clip,
                take: *take,
                selection,
                stretch: None,
            };
            ctx.data_mut(|d| d.insert_temp(id, target.clone()));
            (target, Popup::context_menu(hit))
        } else {
            let Some(target) = ctx.data(|d| d.get_temp::<Target>(id)) else {
                return;
            };
            if model.selection() != target.selection {
                Popup::close_id(ctx, id);
                return;
            }
            (
                target,
                Popup::menu(lanes).open_memory(None).at_pointer_fixed(),
            )
        };
        let mut split = false;
        for member in &target.selection.clips {
            let Some((ti, ci)) = doc.find_clip(*member) else {
                Popup::close_id(ctx, id);
                return;
            };
            let c = &doc.tracks[ti].clips[ci];
            split |= c.start < playhead && playhead < c.end();
        }
        // Resolve the original stable ID, never the row now under the menu.
        let lane = target.take.track.and_then(|id| doc.track_index(id));
        let clip = target
            .clip
            .and_then(|id| doc.find_clip(id))
            .filter(|(ti, _)| Some(*ti) == lane);
        if (target.take.track.is_some() && lane.is_none())
            || (target.clip.is_some() && clip.is_none())
        {
            Popup::close_id(ctx, id);
            return;
        }
        // Keep the popup open for the inline render controls. Other actions
        // explicitly close it on activation.
        let popup = popup.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        popup.id(id).show(|ui| {
            ui.set_width(238.);
            ui.spacing_mut().interact_size.y = 26.;
            let Some((ti, ci)) = clip else {
                self.record_items(
                    ui,
                    target.take,
                    lane.map(|i| (i, doc.tracks[i].name.as_str())),
                );
                return;
            };
            let track = &doc.tracks[ti];
            let clip = &track.clips[ci];
            let available = clip.media.is_some_and(|m| m < model.peaks().media.len());
            let (open, icon) = match self.previews.get(&clip.id).map(|p| p.music.as_ref()) {
                Some(Music::Roll { .. }) => ("Open in Piano Roll", Icon::Music),
                Some(Music::Beat { .. } | Music::Rhythm { .. }) => ("Open in Drums", Icon::Activity),
                None => ("Open in Sampler", Icon::AudioWaveform),
            };
            let name = if clip.name.is_empty() {
                &track.name
            } else {
                &clip.name
            };
            ui.add(egui::Label::new(theme::signal::title(name)).truncate())
                .on_hover_text(name);
            let count = target.selection.clips.len();
            let audio = !self.previews.contains_key(&clip.id);
            if let Some(settings) = &mut target.stretch {
                if !available || !audio {
                    ui.close();
                    return;
                }
                self.stretch_controls(ui, settings);
                ctx.data_mut(|d| d.insert_temp(id, target.clone()));
                return;
            }
            let editor = egui::Button::image_and_text(icon.image(15., ACCENT_A), open);
            if item(
                ui,
                editor,
                open,
                available,
                (count == 1).then_some(CommandId::EditSelectedClip),
            )
            .on_disabled_hover_text("Waiting for clip media")
            .clicked()
            {
                // Commands run *before* selection actions. Use the normal
                // follow-click path, which runs after selection has settled.
                intents.action(ModelAction::Select(Selection::single(clip.id, track.id)));
                self.clicked_clip = Some(clip.id);
                ui.close();
            }
            if audio
                && count == 1
                && ui
                    .add_enabled(available, egui::Button::new("Stretch & pitch…"))
                    .on_disabled_hover_text("Waiting for clip media")
                    .clicked()
            {
                target.stretch = Some(Stretch {
                    clip: clip.id,
                    percent: 100,
                    semitones: 0,
                });
                ctx.data_mut(|d| d.insert_temp(id, target.clone()));
            }
            // A take may completely cover the phrase it was layered over.
            // Let the user address either clip without moving the top one.
            let overlaps = |other: &&crate::model::ClipView| {
                other.start < clip.end() && clip.start < other.end()
            };
            if track.clips.iter().filter(overlaps).nth(1).is_some() {
                let enabled = crossfade_toggle(doc, &target.selection.clips);
                let label = if enabled == Some(false) { "Remove crossfade" } else { "Crossfade overlap" };
                if item(ui,egui::Button::new(label),label,enabled.is_some(),Some(CommandId::Crossfade))
                    .on_hover_text("Toggle equal-power transitions at selected clips' overlapping edges")
                    .on_disabled_hover_text("Partially overlap two audio clips. Stacked takes and three-way overlaps stay separate.")
                    .clicked() {
                    intents.command(CommandId::Crossfade);
                    ui.close();
                }
                ui.menu_button("Open layer…", |ui| {
                    ui.set_width(260.);
                    ui.weak("Overlapping clips on this track");
                    egui::ScrollArea::vertical()
                        .max_height(240.)
                        .show(ui, |ui| {
                            for (n, layer) in track.clips.iter().filter(overlaps).enumerate() {
                                let name = if layer.name.is_empty() {
                                    &track.name
                                } else {
                                    &layer.name
                                };
                                let pos =
                                    crate::app_shell::transport::format_bbt(layer.start as f64);
                                let caption = format!("{} · {name} · {}", n + 1, pos.trim());
                                let button = egui::Button::new(&caption)
                                    .truncate()
                                    .selected(layer.id == clip.id);
                                if ui
                                    .add_enabled(layer.media.is_some(), button)
                                    .on_hover_text(caption)
                                    .clicked()
                                {
                                    intents.action(ModelAction::Select(Selection::single(
                                        layer.id, track.id,
                                    )));
                                    self.clicked_clip = Some(layer.id);
                                    ui.close_kind(egui::UiKind::Menu);
                                }
                            }
                        });
                });
            }
            ui.separator();
            self.record_items(ui, target.take, Some((ti, &track.name)));
            ui.separator();
            if count > 1 {
                ui.label(RichText::new(format!("{count} clips selected")).color(TEXT_DIM));
            } else {
                let id = clip.id;
                if ui
                    .button("Linked copy")
                    .on_hover_text("Share the source, but keep trims, fades and gain independent.")
                    .clicked()
                {
                    intents.action(ModelAction::RepeatLinked {
                        clip: id,
                        copies: 1,
                    });
                    ui.close();
                }
                ui.menu_button("Repeat linked…", |ui| {
                    for copies in [2, 3, 4, 7, 8, 15] {
                        if ui.button(format!("Add {copies} copies")).clicked() {
                            intents.action(ModelAction::RepeatLinked { clip: id, copies });
                            ui.close_kind(egui::UiKind::Menu);
                        }
                    }
                });
                if model.is_linked(id)
                    && ui
                        .button("Unlink clip")
                        .on_hover_text("Keep this version and stop sharing source edits")
                        .clicked()
                {
                    intents.action(ModelAction::UnlinkClip(id));
                    ui.close();
                }
            }
            use CommandId::*;
            for (cmd, label) in [
                (LoopSelection, "Loop selection"),
                (Duplicate, "Duplicate"),
                (Split, "Split at playhead"),
                (Consolidate, "Consolidate clips"),
                (Copy, "Copy"),
                (Cut, "Cut"),
                (Delete, "Delete"),
            ] {
                if cmd == Consolidate && count < 2 {
                    continue;
                }
                if cmd == Copy || cmd == Delete {
                    ui.separator();
                }
                let button = match cmd {
                    LoopSelection => {
                        egui::Button::image_and_text(Icon::Repeat.image(15., ACCENT_B), label)
                    }
                    Delete => {
                        egui::Button::image_and_text(Icon::X.image(15., theme::DANGER), label)
                    }
                    _ => egui::Button::new(label),
                };
                let response = item(ui, button, label, cmd != Split || split, Some(cmd))
                    .on_disabled_hover_text("Move the playhead inside a selected clip");
                let response = if cmd == Consolidate {
                    response.on_hover_text("Join clips on one track. Keep matching synth notes editable or render audio to a new file, including gaps. Undo restores the originals.")
                } else {
                    response
                };
                if response.clicked() {
                    intents.command(cmd);
                    ui.close();
                }
            }
        });
    }

    fn stretch_controls(&mut self, ui: &mut Ui, settings: &mut Stretch) {
        ui.label("Stretch & pitch");
        ui.weak("Render a new file. Keep the original.");
        ui.separator();
        ui.spacing_mut().slider_width = 224.;
        let duration = ui.label(format!("Duration · {}%", settings.percent));
        ui.add(egui::Slider::new(&mut settings.percent, 50..=200).show_value(false))
            .labelled_by(duration.id);
        ui.horizontal(|ui| {
            for value in [50, 75, 100, 150, 200] {
                ui.selectable_value(&mut settings.percent, value, format!("{value}%"));
            }
        });
        let pitch = ui.label(format!("Pitch · {:+} semitones", settings.semitones));
        ui.add(egui::Slider::new(&mut settings.semitones, -12..=12).show_value(false))
            .labelled_by(pitch.id);
        ui.horizontal(|ui| {
            for value in [-12, -7, 0, 7, 12] {
                ui.selectable_value(&mut settings.semitones, value, format!("{value:+}"));
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            let changed = settings.percent != 100 || settings.semitones != 0;
            if ui
                .add_enabled(changed, egui::Button::new("Render clip"))
                .clicked()
            {
                self.stretch = Some(*settings);
                ui.close();
            }
            if ui.button("Cancel").clicked() {
                ui.close();
            }
        });
    }

    fn record_items(&mut self, ui: &mut Ui, take: TakeTarget, lane: Option<(usize, &str)>) {
        let at = take.at;
        let position = format!("Bar {} · Beat {}", at / 3840 + 1, at / 960 % 4 + 1);
        let offset = if at % 960 == 0 {
            String::new()
        } else {
            format!(" + {} ticks", at % 960)
        };
        ui.label(theme::signal::value(format!("{position}{offset}")).color(theme::signal::AQUA));
        if let Some((i, name)) = lane {
            let track = format!("Track {} · {name}", i + 1);
            theme::signal::summary(ui, &track);
        }
        let mut arm = |label: &str, track| {
            let button = egui::Button::image_and_text(Icon::Mic.image(15., theme::DANGER), label);
            if item(ui, button, label, true, None)
                .on_hover_text("Arm this position, then press Record to start")
                .clicked()
            {
                self.record_here = Some(TakeTarget { track, at });
                ui.close();
            }
        };
        if take.track.is_some() {
            arm("Overdub here", take.track);
        }
        arm("Record here on new track", None);
    }
}

fn item(
    ui: &mut Ui,
    mut button: egui::Button<'_>,
    label: &str,
    enabled: bool,
    cmd: Option<CommandId>,
) -> Response {
    let shortcut = cmd.and_then(shortcut_text);
    if let Some(key) = &shortcut {
        button = button.shortcut_text(RichText::new(key).font(theme::mono(11.)));
    }
    let response = ui.add_enabled(enabled, button);
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label);
        if let Some(key) = shortcut {
            node.set_keyboard_shortcut(key);
        }
    });
    response
}
