//! A single popup for the lanes, independent of grip hit testing and scrolling.
use super::*;
use crate::keymap::shortcut_text;
use crate::model::take::TakeTarget;
use crate::model::visual::Music;
use egui::{Popup, Response, RichText};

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
        let (target, popup) = if let Some(Trigger { clip, hit, take }) = &trigger {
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
                Some(Music::Beat { .. }) => ("Open in Drums", Icon::Activity),
                None => ("Open in Sampler", Icon::AudioWaveform),
            };
            let name = if clip.name.is_empty() {
                &track.name
            } else {
                &clip.name
            };
            ui.add(egui::Label::new(RichText::new(name).strong().color(ACCENT_A)).truncate());
            let count = target.selection.clips.len();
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
            // A take may completely cover the phrase it was layered over.
            // Let the user address either clip without moving the top one.
            let overlaps = |other: &&crate::model::ClipView| {
                other.start < clip.end() && clip.start < other.end()
            };
            if track.clips.iter().filter(overlaps).nth(1).is_some() {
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
            }
            use CommandId::*;
            for (cmd, label) in [
                (LoopSelection, "Loop selection"),
                (Duplicate, "Duplicate"),
                (Split, "Split at playhead"),
                (Copy, "Copy"),
                (Cut, "Cut"),
                (Delete, "Delete"),
            ] {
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
                if item(ui, button, label, cmd != Split || split, Some(cmd))
                    .on_disabled_hover_text("Move the playhead inside a selected clip")
                    .clicked()
                {
                    intents.command(cmd);
                    ui.close();
                }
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
        ui.label(
            RichText::new(format!("{position}{offset}"))
                .strong()
                .color(ACCENT_A),
        );
        if let Some((i, name)) = lane {
            let track = format!("Track {} · {name}", i + 1);
            ui.add(egui::Label::new(RichText::new(track).color(TEXT_DIM)).truncate());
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
