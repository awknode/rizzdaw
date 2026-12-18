use super::{Studio, Tab, cursor, follow, print, selected_source};
use crate::Session;
use egui::{Button, Frame, Label, RichText, Ui, vec2};
use rizz_ui::{
    model::UiModel,
    theme::{self, Icon, SUCCESS, TEXT_DIM, WARNING, signal},
};

mod controls;
mod destination;
mod freeze;
#[cfg(test)]
mod tests;

#[test]
fn variations_keys_preview_without_writing_and_cancel_stops_audio() {
    use egui_kittest::{Harness, kittest::Queryable};
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut session = Session::new(&crate::AppOptions {
        paths: Some(crate::AppPaths::under(dir.path())),
        null_audio: true,
        ..Default::default()
    })
    .unwrap();
    let mut studio = Studio::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        session.tick().unwrap();
        studio.poll(&mut session);
        if !session.busy() && !studio.busy() {
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    studio.switch(Some(Tab::Midi));
    let mut data = studio.midi.save();
    data["notes"] = serde_json::json!([{"key":60,"velocity":96,"start":0,"duration":480}]);
    studio.midi.restore(&data).unwrap();
    let mut h = Harness::builder()
        .with_context_setup(theme::install)
        .with_size(vec2(1280., 720.))
        .build_ui_state(
            |ui, (studio, session): &mut (Studio, Session)| studio.ui(ui, session),
            (studio, session),
        );
    h.run_steps(3);
    h.get_by_label("Variations").click();
    h.run_steps(3);
    h.get_by_label("Apply variation");
    for (i, key) in [egui::Key::F1, egui::Key::F2, egui::Key::F3]
        .into_iter()
        .enumerate()
    {
        h.key_press(key);
        h.run_steps(3);
        let studio = &h.state().0;
        assert_eq!(studio.variations.unwrap().index, i);
        assert!(studio.timeline.is_some());
        assert_eq!(studio.midi.save(), data);
    }
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(h.state().0.variations.is_none());
    assert!(h.state().0.timeline.is_none());
    assert_eq!(h.state().0.midi.save(), data);
}
use controls::{AQUA, LILAC, LOCKED, action, badge, choice};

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
        let saved = h.get_by_label("Saved at Bar 1 · Beat 1").rect();
        let backing = h.get_by_label("Play along").rect();
        assert!(backing.right() < send.left());
        assert!(send.bottom() < h.get_by_label("Record").rect().top());
        assert!(folder.top() > h.get_by_label("Add as new track").rect().bottom());
        assert!(folder.top() > h.get_by_label("Save input preferences").rect().bottom());
        assert!(folder.right() < saved.left() && saved.bottom() < size.y);
    }
}

impl Studio {
    pub fn ui(&mut self, root: &mut Ui, session: &mut Session) {
        self.drums.drop_target = None;
        if self.epoch != Some(session.studio_epoch()) {
            root.label("Finishing previous Studio job…");
            root.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
            return;
        }
        let ctx = root.ctx().clone();
        if self.variations.is_some_and(|v| {
            !self.variation_current(v, session) || !root.is_enabled() || !ctx.input(|i| i.focused)
        }) {
            self.stop();
            self.variations = None;
        }
        self.preview_shortcut(root, session);
        if self.dialog_open() {
            self.midi.set_editor_focus(false);
        }
        if self.automation.is_some() {
            self.parameter_editor(&ctx, session);
            return;
        }
        if self.track_tone.is_some() {
            self.tone_browser(&ctx, session);
            return;
        }
        if let Some((path, ..)) = &self.replace_sample {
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
                    } else if !self.dialog_open() && self.live.is_none() {
                        let bpm = session.doc().tempo_bpm;
                        let head = self.head();
                        let song = self.song_head(session);
                        match self.tab {
                            Some(Tab::Midi) if self.variations.is_some()=>self.compare_panel(ui,session),
                            Some(Tab::Midi) => {
                                let groove = self.midi.groove_generation();
                                self.midi.set_editor_focus(self.editor_focus);
                                self.midi.ui_with_song(ui, bpm, head, song);
                                if groove != self.midi.groove_generation() && self.timeline.is_some() {
                                    self.stop();
                                }
                            }
                            Some(Tab::Sampler) => {
                                self.sampler.ui(ui, bpm, head.or(song));
                                let drop = self.sampler.timeline_drop.take();
                                let drums = self.sampler.take_drum_request();
                                if (drop.is_some() || drums) && self.exclusive() {
                                    self.status = "Wait for Studio to finish".into();
                                } else if let Some(id) = drop {
                                    self.status = self.add_sampler_clip(session, id).err().unwrap_or_default();
                                } else if drums {
                                    self.status = self.slice_to_drums(session.engine().sample_rate).err().unwrap_or_else(|| "Sampler slices · Print to keep audio · Undo restores prior rack".into());
                                }
                            }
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

    pub(super) fn variation_current(&self, v: super::Compare, session: &Session) -> bool {
        self.tab == Some(Tab::Midi)
            && self.editor_focus
            && self.midi.variations_ready()
            && self.preview_available()
            && self.protected.is_none()
            && !session.read_only()
            && !session.busy()
            && self.epoch == Some(session.studio_epoch())
            && self.revision() == v.revision
            && session.doc().tempo_bpm == v.bpm
    }

    fn compare_panel(&mut self, ui: &mut Ui, session: &Session) {
        let Some(mut v) = self.variations else {
            return;
        };
        let ctx = ui.ctx();
        let enabled = self.variation_current(v, session)
            && ui.is_enabled()
            && ctx.input(|i| i.focused)
            && !ctx.text_edit_focused()
            && !ctx.any_popup_open()
            && !egui::Popup::is_any_open(ctx)
            && ctx.memory(|m| m.top_modal_layer().is_none() && m.allows_interaction(ui.layer_id()));
        ui.add_enabled_ui(enabled, |ui| {
            ui.heading("Compare variations");
            ui.label("Choose a take to audition it. Apply replaces the draft in one undo step.");
            ui.horizontal_wrapped(|ui| {
                for (index, (key, label)) in [
                    (egui::Key::F1, "F1 · Rhythm"),
                    (egui::Key::F2, "F2 · Octave"),
                    (egui::Key::F3, "F3 · Density"),
                ]
                .into_iter()
                .enumerate()
                {
                    let pressed =
                        enabled && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
                    if ui.selectable_label(index == v.index, label).clicked() || pressed {
                        if v.index != index {
                            v.seed = 0;
                        }
                        v.index = index;
                        self.variations = Some(v);
                        if let Err(e) = self.preview(session) {
                            self.status = e;
                        }
                    }
                }
                let distinct = v.seed != 0
                    || self
                        .midi
                        .variation_preview(v.revision.0, v.index, 1)
                        .is_ok();
                if ui
                    .add_enabled(distinct, Button::new("Alternate"))
                    .on_disabled_hover_text("No distinct alternate for this pattern")
                    .clicked()
                {
                    self.stop();
                    v.seed ^= 1;
                    self.variations = Some(v);
                }
            });
            let result = self.midi.variation_preview(v.revision.0, v.index, v.seed);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(result.is_ok(), Button::new("Apply variation"))
                    .clicked()
                {
                    self.stop();
                    self.variations = None;
                    if let Err(e) = self.midi.apply_variation(v.revision.0, v.index, v.seed) {
                        self.status = e;
                    }
                }
                if ui.button("Cancel").clicked() {
                    self.stop();
                    self.variations = None;
                }
            });
            match result {
                Ok(roll) => {
                    let notes = roll.notes();
                    ui.label(format!(
                        "{} notes · take {} · start / duration / key / velocity",
                        notes.len(),
                        v.seed + 1
                    ));
                    for (start, duration, key, velocity) in notes.into_iter().take(12) {
                        ui.monospace(format!(
                            "{start:6}    {duration:6}    {key:3}    {velocity:3}"
                        ));
                    }
                }
                Err(message) => {
                    ui.colored_label(WARNING, message);
                }
            }
        });
    }

    fn preview_available(&self) -> bool {
        !self.exclusive() && self.discovery.is_none() && !self.sampler.clip_pending()
    }

    fn preview_shortcut(&mut self, ui: &Ui, session: &Session) {
        let ctx = ui.ctx();
        if !self.editor_focus || ctx.text_edit_focused() {
            return;
        }
        // Consume repeats and blocked presses too: egui otherwise treats Space
        // as a click on the focused button or drum step, regardless of Ctrl.
        let mut toggle = false;
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                if let egui::Event::Key {
                    key: egui::Key::Space,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } = event
                    && (modifiers.ctrl || modifiers.command)
                    && !modifiers.alt
                    && !modifiers.shift
                {
                    toggle |= !repeat;
                    return false;
                }
                true
            });
        });
        if !toggle
            || !ui.is_enabled()
            || !ctx.input(|i| i.focused)
            || ctx.any_popup_open()
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer().is_some())
            || !self.preview_available()
            || session.busy()
            || session.read_only()
            || self.protected.is_some()
            || matches!(self.tab, None | Some(Tab::Record))
            || (self.tab == Some(Tab::Drums) && self.drums.protected.is_some())
        {
            return;
        }
        if self.timeline.is_some() {
            self.stop();
        } else if let Err(e) = self.preview(session) {
            self.status = e;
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
                        .map_or_else(|e| e, |()| "Saved instrument patch cleared".into());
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
            ui.label("No compatible CLAP or VST3 instruments. Scan plugin folders in Settings.");
        }
        egui::ScrollArea::vertical()
            .max_height(220.)
            .show(ui, |ui| {
                for (key, plugin) in instruments {
                    let details = format!("{}\n{}", plugin.id, key.path.display());
                    let suffix = if plugin.id.starts_with("vst3:") {
                        " · VST3"
                    } else {
                        ""
                    };
                    let mode = if ui
                        .button(format!("Print {} · {}{suffix}", plugin.name, plugin.vendor))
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
            controls::style(ui, width < 720.);
                for (tab, name, icon) in [
                    (Tab::Midi, "Piano roll", Icon::Keyboard),
                    (Tab::Sampler, "Sampler", Icon::AudioWaveform),
                    (Tab::Drums, "Drums", Icon::Activity),
                    (Tab::Record, "Record audio", Icon::Mic),
                ] {
                    let active = self.tab == Some(tab);
                    if ui.add_enabled(!self.exclusive(), choice(name, (width >= 520.).then_some(icon), active))
                        .on_disabled_hover_text(LOCKED).clicked() && !active
                    {
                        self.switch(Some(tab));
                    }
                }
            if self.tab==Some(Tab::Midi) && self.variations.is_none() {
                let v=super::Compare{revision:self.revision(),bpm:session.doc().tempo_bpm,index:0,seed:0};
                if ui.add_enabled(self.variation_current(v,session),Button::new("Variations"))
                    .on_hover_text("Compare rhythm, octave and density · F1–F3").clicked(){
                    self.stop();self.variations=Some(v);
                }
            }
            if self.recorder.active() || self.midi.recording() {
                badge(ui, "TAKE ACTIVE", theme::ACCENT_B);
            } else if self.busy() {
                ui.spinner();
            } else if self.timeline.is_some() {
                badge(ui, "Playing", AQUA)
                    .on_hover_text("Preview again to hear edits");
            }
            if self.tab == Some(Tab::Record) {
                self.destination_summary(ui, session);
                return;
            }
            if let Some(info) = self.feedback(session) {
                if ui.available_size_before_wrap().x < 350. {
                    ui.end_row();
                } else {
                    ui.separator();
                }
                let color = if info.attention { WARNING } else { SUCCESS };
                tip(badge(ui, info.state, color), info.hint);
                if self.borrowed() && tip(
                    ui.add_enabled(!self.exclusive(), action("Return to draft", Some(Icon::Undo), None)).on_disabled_hover_text(LOCKED),
                    "Restore your previous draft and its undo history. The first edit here replaces that draft.",
                ).clicked() {
                    self.return_to_draft();
                    return;
                }
                let details = format!("{}\n{}", info.title, info.hint);
                tip(ui.add(Label::new(signal::field(info.title)).truncate()), &details);
                return;
            }
            if width >= 880. {
                ui.separator();
                ui.label(signal::value(format!("{:.2} BPM",session.doc().tempo_bpm)));
                ui.separator();
                ui.label(signal::field(crate::capture::position(cursor(session))));
                if session.audio.null {
                    badge(ui, "Null audio · silent", WARNING);
                }
            }
            if width >= 840. {
                ui.separator();
                badge(ui, "Draft", AQUA);
                if !session.selection().clips.is_empty() {
                    ui.label(signal::hint("Selected"));
                    let source = follow::selected_title(session);
                    ui.add(Label::new(signal::field(&source)).truncate()).on_hover_text(source);
                }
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
                // Keep a long output path out of the controls without losing the original.
                if let Some((verb, path)) = self.status.split_once(" · ")
                    && matches!(verb, "Added new track" | "Added overdub")
                {
                    badge(ui, verb, SUCCESS);
                    if ui.button("Copy path").on_hover_text(path).clicked() {
                        ui.ctx().copy_text(path.to_owned());
                    }
                } else {
                    ui.add(Label::new(signal::field(&self.status)).truncate())
                        .on_hover_text(&self.status);
                }
            });
        }
        if session.read_only()
            || self.protected.is_some()
            || self.tab == Some(Tab::Record)
            || (self.tab == Some(Tab::Drums) && self.drums.protected.is_some())
        {
            return;
        }
        if self.variations.is_some() {
            ui.horizontal_wrapped(|ui| self.audition_controls(ui, session, false));
            return;
        }
        if self.tab == Some(Tab::Midi) && self.midi.groove_generation().is_some() {
            ui.horizontal_wrapped(|ui| {
                self.audition_controls(ui, session, false);
                ui.colored_label(AQUA, "Groove preview · Commit to edit draft");
            });
            return;
        }
        if self.tab == Some(Tab::Midi) && !self.sampled {
            self.live_controls(ui, session);
            if self.live.is_some() {
                return;
            }
        }
        if ui.available_width() < 840. && self.feedback(session).is_none() {
            let label = self.source_label(session);
            ui.add(Label::new(&label).truncate()).on_hover_text(label);
        }
        Frame::new()
            .fill(theme::BG)
            .inner_margin(3)
            .corner_radius(6)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let width = ui.available_width();
                    let (wide, output_width) = match self.tab {
                        Some(Tab::Midi) if !self.sampled => (1480., 416.),
                        Some(Tab::Drums) => (1080., 256.),
                        _ => (970., 198.),
                    };
                    let spacious = width >= wide;
                    controls::style(ui, width < 1100.);
                    if spacious {
                        signal::section(ui, "SOURCE", TEXT_DIM);
                    }
                    self.sources(ui, session);
                    if self.tab != Some(Tab::Midi) || self.sampled {
                        self.freeze_control(ui, session);
                    }
                    if ui.available_size_before_wrap().x < 226. {
                        ui.end_row();
                    } else {
                        ui.separator();
                    }
                    if spacious {
                        signal::section(ui, "AUDITION", AQUA);
                    }
                    self.audition_controls(ui, session, spacious);
                    if ui.available_size_before_wrap().x < output_width {
                        ui.end_row();
                    } else {
                        ui.separator();
                    }
                    if spacious {
                        signal::section(ui, "OUTPUT", LILAC);
                    }
                    self.commit_controls(ui, session, spacious);
                    if ui.available_size_before_wrap().x > 172. {
                        let hint = match self.tab {
                            _ if self.borrowed() => "Edits replace draft",
                            Some(Tab::Midi) if !self.sampled && self.can_update(session) => {
                                "Update edits in place"
                            }
                            Some(Tab::Midi) if !self.sampled => "Add to a new track",
                            Some(Tab::Drums) if self.drum_target(session).is_ok() => {
                                "Update edits in place"
                            }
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
            Some(Tab::Drums) => {
                ui.add_enabled_ui(available, |ui| self.drums.files(ui, &mut self.status))
                    .response
                    .on_disabled_hover_text(LOCKED);
            }
            Some(Tab::Midi) => {
                for (sampled, label) in [(false, "Synth"), (true, "Use sampler")] {
                    if ui
                        .add_enabled(available, choice(label, None, self.sampled == sampled))
                        .on_disabled_hover_text(LOCKED)
                        .clicked()
                        && self.sampled != sampled
                    {
                        self.sampled = sampled;
                        self.stop();
                    }
                }
                if ui
                    .add_enabled(
                        available && self.can_load(session),
                        Button::new("Load selected MIDI"),
                    )
                    .on_hover_text(
                        "Replace the piano roll draft with the selected clip's full pattern",
                    )
                    .on_disabled_hover_text(if available {
                        "Select one MIDI clip in Arrange first"
                    } else {
                        LOCKED
                    })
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
                    .on_disabled_hover_text(if available { "Select an audio clip in Arrange first" } else { LOCKED })
                    .clicked()
                    && let Some(path) = source
                {
                    self.open_sample(path, session);
                }
                if let Some(path) = self.last_take.clone()
                    && ui
                        .add_enabled(available, Button::new("Load last take"))
                        .on_disabled_hover_text(LOCKED)
                        .clicked()
                {
                    self.open_sample(path, session);
                }
            }
            _ => {}
        }
    }

    fn audition_controls(&mut self, ui: &mut Ui, session: &Session, icons: bool) {
        let available = self.preview_available();
        let playing = self.timeline.is_some();
        if tip(ui.add_enabled(available, action("Preview", icons.then_some(Icon::Play), (!playing).then_some(AQUA))),
            "Play a snapshot of the draft. Preview again after editing. Ctrl+Space toggles preview in Studio.")
            .on_disabled_hover_text(LOCKED)
            .clicked()
            && let Err(e) = self.preview(session)
        {
            self.status = e;
        }
        if tip(
            ui.add_enabled(
                playing,
                action(
                    "Stop preview",
                    icons.then_some(Icon::Square),
                    playing.then_some(AQUA),
                ),
            ),
            "Stop the draft preview · Ctrl+Space in Studio",
        )
        .on_disabled_hover_text("No draft preview is playing")
        .clicked()
        {
            self.stop();
        }
        ui.add_enabled(
            available && !playing,
            egui::Checkbox::new(&mut self.repeating, "Repeat"),
        )
        .on_disabled_hover_text(if playing {
            "Stop preview to change repeat"
        } else {
            LOCKED
        });
    }

    fn commit_controls(&mut self, ui: &mut Ui, session: &mut Session, icons: bool) {
        let available = !self.exclusive();
        let synth = self.tab == Some(Tab::Midi) && !self.sampled;
        let drum_update = self.drum_target(session);
        let can_update_beat = drum_update.is_ok();
        if self.tab == Some(Tab::Drums) {
            let hint = drum_update.err().unwrap_or(
                "Apply this beat to the selected drum clip in place, keeping its trims and mix.",
            );
            if tip(
                ui.add_enabled(
                    can_update_beat,
                    action(
                        "Update drum clip",
                        icons.then_some(Icon::Check),
                        can_update_beat.then_some(LILAC),
                    ),
                ),
                hint,
            )
            .on_disabled_hover_text(hint)
            .clicked()
                && let Err(e) = self.update_drums(session)
            {
                self.status = e;
            }
        }
        if synth {
            self.tone_button(ui, session);
            let update = self.can_update(session);
            if tip(ui.add_enabled(available, action("Add MIDI clip", icons.then_some(Icon::Plus), (!update).then_some(LILAC))),
                "Add an editable synth pattern on a new track at the cursor. The original clip stays unchanged.")
                .on_disabled_hover_text(LOCKED)
                .clicked()
                && let Err(e) = self.submit_midi(session, false)
            {
                self.status = e;
            }
            let update_tip = if !available {
                LOCKED
            } else if update {
                "Apply this draft to the selected MIDI clip in place. Keep the same bar count for a trimmed clip."
            } else {
                "Select the loaded MIDI clip, or open a different one from Arrange."
            };
            if tip(
                ui.add_enabled(
                    available && update,
                    action(
                        "Update MIDI clip",
                        icons.then_some(Icon::Check),
                        update.then_some(LILAC),
                    ),
                ),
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
            ui.add_enabled(
                available,
                action(
                    "Print audio",
                    icons.then_some(Icon::FileAudio),
                    (!synth && !can_update_beat).then_some(LILAC),
                ),
            ),
            "Print audio to a new track at the cursor. The selected clip stays unchanged.",
        )
        .on_disabled_hover_text(LOCKED)
        .clicked()
            && let Err(e) = self.print(session)
        {
            self.status = e;
        }
        if self.tab == Some(Tab::Drums) && ui.add_enabled(available && !session.busy(),Button::new("Print stems"))
            .on_hover_text("Give every active pad a separate track and mixer channel at the cursor. Undo removes the whole group.").clicked() {
            match self.drums.update_sample(session.engine().sample_rate)
                .and_then(|sample|session.drum_stems(&self.drums.rack,cursor(session),sample)) {
                Ok(n)=>{self.status.clear();session.notices.push(format!("Printing {n} pad tracks…"));}
                Err(e)=>self.status=e,
            }
        }
        if self.tab == Some(Tab::Midi) {
            ui.add_enabled_ui(available && self.discovery.is_none(), |ui| {
                let vst = crate::instrument::candidates(session.host().cache())
                    .any(|(_, p)| p.id.starts_with("vst3:"));
                if self.sampled {
                    ui.menu_button(
                        if vst {
                            "Live plugins…"
                        } else {
                            "Live CLAP…"
                        },
                        |ui| self.live_menu(ui, session),
                    );
                }
                ui.menu_button(
                    if vst {
                        "Print plugins…"
                    } else {
                        "Print CLAP…"
                    },
                    |ui| self.clap_menu(ui, session),
                );
            })
            .response
            .on_disabled_hover_text(LOCKED);
        }
    }

    fn capture(&mut self, ui: &mut Ui, session: &mut Session) {
        let folder = session.paths.local.join("Takes");
        let active = self.recorder.active();
        let mut send = false;
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!self.busy(), |ui| {
                self.destination_picker(ui, session);
                if !session.audio.null {
                    self.recorder.punch_options(ui, session.doc().loop_range);
                    let hint = "Pre-render the arrangement with built-in effects (external plugins bypassed). Count-in plays the lead-in; each pass repeats on the default output. Hardware latency still applies.";
                    let backing = ui.checkbox(&mut self.backing, "Play along");
                    tip(backing, hint);
                }
            });
            if let Some(path) = &self.last_take {
                send = ui.add_enabled(!self.busy(), Button::new("Send last take to sampler"))
                    .on_hover_text(path.display().to_string()).clicked();
            }
        });
        if send && let Some(path) = self.last_take.clone() {
            self.open_sample(path, session);
            return;
        }
        if session.audio.null {
            ui.colored_label(
                WARNING,
                "Input disabled under null audio. Restart with an audio device to record.",
            );
        } else {
            let target = self.take_target(session);
            let valid = target.track.is_none_or(|id| Self::can_overdub(session, id));
            if !valid {
                ui.colored_label(
                    WARNING,
                    "Track removed or frozen. Choose a new destination.",
                );
            }
            if active
                && ui.is_enabled()
                && ui.input(|i| i.focused)
                && !ui.ctx().text_edit_focused()
                && !egui::Popup::is_any_open(ui.ctx())
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space))
            {
                self.recorder.stop();
            }
            let enabled = valid && !self.busy() && !session.busy();
            self.guard_meter(session, enabled && ui.is_enabled());
            let playing = self.backing && session.engine().playing;
            if playing && !active {
                ui.colored_label(WARNING, "Stop playback before recording with Play along.");
            }
            ui.add_enabled_ui(active || (enabled && !playing), |ui| {
                let backing = (self.backing && !active).then(|| crate::capture::Backing {
                    doc: session.document().clone(),
                    cache: session.audio.cache.clone(),
                    rate: session.audio.rate(),
                });
                self.recorder
                    .timeline_ui(ui, &folder, session.doc().tempo_bpm, target.at, backing);
            });
            if self.recorder.metering() && self.meter_selection.is_none() {
                self.meter_selection = Some(session.selection());
            }
            if !active && self.recorder.active() {
                self.latch_take(session, target);
            }
        }
    }
}
