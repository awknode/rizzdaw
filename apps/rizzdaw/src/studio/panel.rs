use super::{Studio, Tab, cursor, follow, print, selected_source};
use crate::Session;
use egui::{Button, Frame, Label, RichText, Ui, vec2};
use rizz_ui::{
    model::UiModel,
    theme::{self, RAISED, SUCCESS, TEXT_DIM, WARNING},
};

fn tip(response: egui::Response, text: &str) -> egui::Response {
    response
        .ctx
        .accesskit_node_builder(response.id, |n| n.set_description(text));
    response.on_hover_text(text)
}

#[test]
fn recording_controls_clear_the_take_footer() {
    use egui_kittest::{Harness, kittest::Queryable};
    for size in [vec2(1280., 720.), vec2(1440., 900.)] {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let mut session = Session::new(&crate::AppOptions {
            paths: Some(crate::AppPaths::under(dir.path())),
            null_audio: true,
            ..Default::default()
        })
        .unwrap();
        let mut studio = Studio::default();
        studio.poll(&mut session);
        studio.switch(Some(Tab::Record));
        session.audio.null = false; // Draw the hardware panel without opening any streams.
        studio
            .recorder
            .simulate_passes(&dir.path().join("long".repeat(100)).join("Take.wav"));
        let (path, _) = studio.recorder.take_finished().unwrap().unwrap();
        studio.status = format!("Added new track · {}", path.display());
        studio.last_take = Some(path);
        let mut h = Harness::builder()
            .with_context_setup(rizz_ui::theme::install)
            .with_size(size)
            .build_ui(|ui| studio.ui(ui, &mut session));
        h.run_steps(4);
        let send = h.get_by_label("Send last take to sampler").rect();
        let folder = h.get_by_label("Takes folder").rect();
        let saved = h.get_by_label("Saved at tick 0").rect();
        let backing = h
            .get_by_label(
                "Play arrangement on capture start · approximate timing, no latency compensation",
            )
            .rect();
        assert!(backing.right() < send.left());
        assert!(send.bottom() < h.get_by_label("Record").rect().top());
        assert!(folder.top() > h.get_by_label("Add as new track").rect().bottom());
        assert!(folder.top() > h.get_by_label("Save input preferences").rect().bottom());
        assert!(folder.right() < saved.left() && saved.bottom() < size.y);
    }
}

impl Studio {
    pub fn ui(&mut self, root: &mut Ui, session: &mut Session) {
        if self.epoch != Some(session.studio_epoch()) {
            root.label("Finishing previous Studio job…");
            root.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
            return;
        }
        let ctx = root.ctx().clone();
        if self.dialog_open() {
            self.midi.set_editor_focus(false);
        }
        if self.automation.is_some() {
            self.parameter_editor(&ctx, session);
            return;
        }
        if let Some((path, _)) = &self.replace_sample {
            let prompt = egui::Modal::new(egui::Id::unique("replace_sample")).show(&ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 50.).clamp(240., 420.));
                ui.heading("Replace sampler draft?");
                ui.label("Loading a new source resets the slices, sound and beat. The original file and arrangement stay unchanged.");
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                ui.add(Label::new(RichText::new(name).strong()).truncate())
                    .on_hover_text(path.display().to_string());
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        ui.close();
                    }
                    ui.button("Replace sample").clicked()
                }).inner
            });
            if prompt.inner {
                self.confirm_sample(session);
            } else if prompt.should_close() {
                self.replace_sample = None;
            }
            return;
        }
        if self.replace_draft.is_some() {
            let prompt = egui::Modal::new(egui::Id::unique("replace_midi_draft")).show(&ctx, |ui| {
                ui.heading("Replace piano roll draft?");
                ui.label("Loading the selected MIDI clip discards this draft and its Undo/Redo history.");
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        ui.close();
                    } else if ui.button("Replace draft").clicked()
                        && let Err(e) = self.confirm_load(session)
                    {
                        self.status = e;
                    }
                });
            });
            if prompt.should_close() {
                self.replace_draft = None;
            }
            self.sync(session);
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
            return;
        }
        root.push_id("studio", |ui| {
            ui.shrink_clip_rect(ui.available_rect_before_wrap());
            ui.spacing_mut().item_spacing = vec2(6., 3.);
            ui.spacing_mut().button_padding = vec2(6., 2.);
            ui.spacing_mut().interact_size.y = 24.;
            self.tabs(ui, session);
            let pin_tools = ui.available_width() >= 900. && ui.available_height() >= 180.;
            if pin_tools {
                self.tools(ui, session);
            }
            egui::ScrollArea::both()
                .id_salt(("editor", self.tab))
                .min_scrolled_height(0.)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if !pin_tools {
                        self.tools(ui, session);
                    }
                    if let Some(reason) = &self.protected {
                        ui.colored_label(
                            WARNING,
                            format!("Studio draft protected · {reason} · Original data retained"),
                        );
                    } else if session.read_only() {
                        ui.colored_label(
                            WARNING,
                            "Read-only project · Editing, printing and recording disabled",
                        );
                    } else if !self.dialog_open() {
                        let bpm = session.doc().tempo_bpm;
                        let head = self.head();
                        let song = self.song_head(session);
                        match self.tab {
                            Some(Tab::Midi) => {
                                self.midi.set_editor_focus(self.editor_focus);
                                self.midi.ui_with_song(ui, bpm, head, song);
                            }
                            Some(Tab::Sampler) => self.sampler.ui(ui, bpm, head.or(song)),
                            Some(Tab::Drums) => self.drum_editor(ui, session, head.or(song)),
                            Some(Tab::Record) => self.capture(ui, session),
                            None => {}
                        }
                    }
                });
        });
        self.triggers(session);
        self.sync(session);
        if self.exclusive() || self.timeline.is_some() || self.tab == Some(Tab::Midi) {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }

    fn clap_menu(&mut self, ui: &mut Ui, session: &mut Session) {
        ui.set_max_width(340.);
        ui.label("Print these notes to a stereo track at the cursor. Preview stays unchanged. Discovery and printing run native code in a separate process. Choose only instruments and projects you trust.");
        ui.separator();
        let scanning = session.host().scan_running();
        let remember = match print::Patch::saved(session.studio_data()) {
            Ok(None) => {
                ui.label("Remember one default patch with this project (up to 256 KiB).");
                true
            }
            Err(reason) => {
                ui.colored_label(WARNING, reason);
                false
            }
            Ok(Some(patch)) => {
                ui.strong("Saved patch");
                if !scanning {
                    if let Some((key, plugin)) =
                        crate::instrument::candidates(session.host().cache())
                            .find(|(key, p)| patch.matches(key, &p.id))
                    {
                        ui.label(format!("{} · {}", plugin.name, plugin.vendor));
                        if ui
                            .button("Print using saved patch")
                            .on_hover_text(format!("{}\n{}", plugin.id, key.path.display()))
                            .clicked()
                        {
                            ui.close();
                            if let Err(e) = patch
                                .recall(key, &plugin.id)
                                .and_then(|mode| self.print_clap(session, key, &plugin.id, mode))
                            {
                                self.status = e;
                            }
                            return;
                        }
                        if ui
                            .button("Discover saved patch parameters…")
                            .on_hover_text(
                                "Load this saved patch and list its automatable controls",
                            )
                            .clicked()
                        {
                            ui.close();
                            if let Err(e) = self.discover(session, key, plugin, Some(&patch)) {
                                self.status = e;
                            }
                            return;
                        }
                    } else {
                        ui.colored_label(
                            WARNING,
                            "No matching instrument · Check your plugin scan",
                        );
                        ui.add(Label::new(patch.id).truncate());
                    }
                }
                if ui.button("Clear saved patch").on_hover_text("Free this slot to remember another patch. Printed audio stays in the arrangement.").clicked() {
                    self.status = self.update_patch(session, None)
                        .map_or_else(|e| e, |()| "Saved CLAP patch cleared".into());
                    ui.close();
                    return;
                }
                false
            }
        };
        ui.separator();
        if scanning {
            ui.label("Scanning plugins…");
            return;
        }
        ui.strong("Default patches");
        let mut instruments = crate::instrument::candidates(session.host().cache()).peekable();
        if instruments.peek().is_none() {
            ui.label(
                "No scanned CLAP instruments with zero audio inputs and mono or stereo output.",
            );
        }
        egui::ScrollArea::vertical()
            .max_height(220.)
            .show(ui, |ui| {
                for (key, plugin) in instruments {
                    let details = format!("{}\n{}", plugin.id, key.path.display());
                    let mode = if ui
                        .button(format!("Print {} · {}", plugin.name, plugin.vendor))
                        .on_hover_text(&details)
                        .clicked()
                    {
                        print::Mode::Default
                    } else if remember
                        && ui
                            .button("Print and remember patch")
                            .on_hover_text(&details)
                            .clicked()
                    {
                        print::Mode::Remember
                    } else if ui
                        .button(format!("Discover parameters · {}…", plugin.name))
                        .on_hover_text(format!(
                            "Open the step editor for this default patch\n{details}"
                        ))
                        .clicked()
                    {
                        ui.close();
                        if let Err(e) = self.discover(session, key, plugin, None) {
                            self.status = e;
                        }
                        break;
                    } else {
                        ui.separator();
                        continue;
                    };
                    ui.close();
                    if let Err(e) = self.print_clap(session, key, &plugin.id, mode) {
                        self.status = e;
                    }
                    break;
                }
            });
    }

    pub(super) fn tabs(&mut self, ui: &mut Ui, session: &Session) {
        let width = ui.available_width();
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!self.exclusive(), |ui| {
                for (tab, name) in [
                    (Tab::Midi, "Piano roll"),
                    (Tab::Sampler, "Sampler"),
                    (Tab::Drums, "Drums"),
                    (Tab::Record, "Record audio"),
                ] {
                    if ui.selectable_label(self.tab == Some(tab), name).clicked()
                        && self.tab != Some(tab)
                    {
                        self.switch(Some(tab));
                    }
                }
            });
            if self.recorder.active() || self.midi.recording() {
                ui.colored_label(theme::ACCENT_B, "TAKE ACTIVE");
            } else if self.busy() {
                ui.spinner();
            } else if self.timeline.is_some() {
                ui.colored_label(SUCCESS, "Playing")
                    .on_hover_text("Preview again to hear edits");
            }
            if let Some(info) = self.feedback(session) {
                if ui.available_size_before_wrap().x < 350. {
                    ui.end_row();
                } else {
                    ui.separator();
                }
                let color = if info.attention { WARNING } else { SUCCESS };
                tip(ui.label(RichText::new(info.state).strong().color(color)), info.hint);
                if self.borrowed() && tip(
                    ui.add_enabled(!self.exclusive(), Button::new("Return to draft")),
                    "Restore your previous draft and its undo history. The first edit here replaces that draft.",
                ).clicked() {
                    self.return_to_draft();
                    return;
                }
                let details = format!("{}\n{}", info.title, info.hint);
                tip(ui.add(Label::new(RichText::new(info.title).strong()).truncate()), &details);
                return;
            }
            if width >= 720. {
                ui.separator();
                ui.monospace(format!(
                    "{:.2} BPM  /  Tick {}",
                    session.doc().tempo_bpm,
                    cursor(session)
                ));
                if session.audio.null {
                    ui.colored_label(WARNING, "Null audio · silent");
                }
            }
            if width >= 840. {
                ui.separator();
                let source = self.source_label(session);
                ui.add(Label::new(RichText::new(&source).strong()).truncate())
                    .on_hover_text(source);
            }
        });
    }

    fn source_label(&self, session: &Session) -> String {
        let selected = follow::selected_title(session);
        match self.tab {
            Some(Tab::Midi) => format!("Piano roll draft  /  Selected: {selected}"),
            Some(Tab::Sampler) => format!("Sampler draft  /  Selected: {selected}"),
            Some(Tab::Drums) => format!("Drum draft  /  Selected: {selected}"),
            _ => "Record to a new track at the cursor".into(),
        }
    }

    pub(super) fn tools(&mut self, ui: &mut Ui, session: &mut Session) {
        if !self.status.is_empty() {
            ui.horizontal(|ui| {
                if ui.small_button("Dismiss notice").clicked() {
                    self.status.clear();
                }
                ui.add(Label::new(&self.status).truncate())
                    .on_hover_text(&self.status);
            });
        }
        if session.read_only()
            || self.protected.is_some()
            || self.tab == Some(Tab::Record)
            || (self.tab == Some(Tab::Drums) && self.drums.protected.is_some())
        {
            return;
        }
        if ui.available_width() < 840. && self.feedback(session).is_none() {
            let label = self.source_label(session);
            ui.add(Label::new(&label).truncate()).on_hover_text(label);
        }
        Frame::new()
            .fill(RAISED)
            .inner_margin(3)
            .corner_radius(6)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    self.sources(ui, session);
                    ui.separator();
                    self.audition_controls(ui, session);
                    ui.separator();
                    self.commit_controls(ui, session);
                    if ui.available_size_before_wrap().x > 172. {
                        let hint = match self.tab {
                            _ if self.borrowed() => "Edits replace draft",
                            Some(Tab::Midi) if !self.sampled && self.can_update(session) => {
                                "Update edits in place"
                            }
                            Some(Tab::Midi) if !self.sampled => "Add to a new track",
                            _ => "Print to a new track",
                        };
                        ui.add(Label::new(RichText::new(hint).color(TEXT_DIM)).truncate());
                    }
                });
            });
    }

    fn sources(&mut self, ui: &mut Ui, session: &Session) {
        let available = !self.exclusive();
        match self.tab {
            Some(Tab::Drums) => self.drums.files(ui, &mut self.status),
            Some(Tab::Midi) => {
                ui.add_enabled_ui(available, |ui| {
                    let before = self.sampled;
                    ui.selectable_value(&mut self.sampled, false, "Synth");
                    ui.selectable_value(&mut self.sampled, true, "Use sampler");
                    if before != self.sampled {
                        self.stop();
                    }
                });
                if ui
                    .add_enabled(
                        available && self.can_load(session),
                        Button::new("Load selected MIDI"),
                    )
                    .on_hover_text(
                        "Replace the piano roll draft with the selected clip's full pattern",
                    )
                    .on_disabled_hover_text("Select one MIDI clip in Arrange first")
                    .clicked()
                {
                    self.open_selected_midi(session);
                }
            }
            Some(Tab::Sampler) => {
                let source = selected_source(session);
                if tip(ui.add_enabled(
                        available && source.is_some(),
                        Button::new("Load selected clip"),
                    ), "Load the whole source file. Open the clip from Arrange to use its trimmed range instead.")
                    .on_disabled_hover_text("Select an audio clip in Arrange first")
                    .clicked()
                    && let Some(path) = source
                {
                    self.open_sample(path, session);
                }
                if let Some(path) = self.last_take.clone()
                    && ui
                        .add_enabled(available, Button::new("Load last take"))
                        .clicked()
                {
                    self.open_sample(path, session);
                }
            }
            _ => {}
        }
    }

    fn audition_controls(&mut self, ui: &mut Ui, session: &Session) {
        if ui
            .button("Preview")
            .on_hover_text("Play a snapshot of the draft. Preview again after editing.")
            .clicked()
            && let Err(e) = self.preview(session)
        {
            self.status = e;
        }
        if ui.button("Stop preview").clicked() {
            self.stop();
        }
        ui.add_enabled_ui(self.timeline.is_none(), |ui| {
            ui.checkbox(&mut self.repeating, "Repeat");
        });
    }

    fn commit_controls(&mut self, ui: &mut Ui, session: &mut Session) {
        let available = !self.exclusive();
        let synth = self.tab == Some(Tab::Midi) && !self.sampled;
        if synth {
            let update = available && self.can_update(session);
            if tip(ui.add_enabled(available, Button::new("Add MIDI clip").selected(!update)),
                "Add an editable synth pattern on a new track at the cursor. The original clip stays unchanged.")
                .clicked()
                && let Err(e) = self.submit_midi(session, false)
            {
                self.status = e;
            }
            let update_tip = if update {
                "Apply this draft to the selected MIDI clip in place. Keep the same bar count for a trimmed clip."
            } else {
                "Select the loaded MIDI clip, or open a different one from Arrange."
            };
            if tip(
                ui.add_enabled(update, Button::new("Update MIDI clip").selected(update)),
                update_tip,
            )
            .on_disabled_hover_text(update_tip)
            .clicked()
                && let Err(e) = self.submit_midi(session, true)
            {
                self.status = e;
            }
        }
        if tip(
            ui.add_enabled(available, Button::new("Print audio").selected(!synth)),
            "Print audio to a new track at the cursor. The selected clip stays unchanged.",
        )
        .clicked()
            && let Err(e) = self.print(session)
        {
            self.status = e;
        }
        if self.tab == Some(Tab::Midi) {
            ui.add_enabled_ui(available && self.discovery.is_none(), |ui| {
                ui.menu_button("Print CLAP…", |ui| self.clap_menu(ui, session));
            });
        }
    }

    fn capture(&mut self, ui: &mut Ui, session: &Session) {
        let folder = session.paths.local.join("Takes");
        if session.audio.null {
            ui.colored_label(
                WARNING,
                "Input disabled under null audio. Restart with an audio device to record.",
            );
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!self.recorder.active(), |ui| {
                    ui.checkbox(&mut self.backing, "Play arrangement on capture start · approximate timing, no latency compensation");
                });
                if let Some(path) = &self.last_take
                    && ui.add_enabled(!self.busy(), Button::new("Send last take to sampler"))
                        .on_hover_text(path.display().to_string())
                        .clicked()
                {
                    self.open_sample(path.clone(), session);
                }
            });
            ui.add_enabled_ui(self.importing.is_none(), |ui| {
                self.recorder
                    .ui(ui, &folder, session.doc().tempo_bpm, cursor(session));
            });
        }
    }
}
