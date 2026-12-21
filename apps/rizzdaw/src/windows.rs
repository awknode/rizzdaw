//! Non-RT platform dialogs and app-specific settings.

use crate::Session;
use rizz_audio_io::{AudioSettings, DeviceInfo, IoState};
use rizz_core::DeviceKind;
use rizz_ui::UiModel;
mod forge;
#[cfg(test)]
pub(crate) use forge::tests::{settle as settle_forge, synth as forge_synth};
mod workbench;

#[derive(Default)]
pub(crate) struct Windows {
    pub export: crate::export::ExportDialog,
    pub error: Option<String>,
    pub plugins: bool,
    pub workbench: workbench::Workbench,
    pub forge: forge::Panel,
    settings_open: bool,
    devices: Vec<DeviceInfo>,
    audio: AudioSettings,
}

impl Windows {
    pub fn settings(&mut self, s: &Session) {
        self.audio = s.settings.audio.clone();
        self.settings_open = true;
        match s.audio.io.output_devices() {
            Ok(d) => self.devices = d,
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub fn audio_banner(&mut self, ui: &mut egui::Ui, s: &mut Session) {
        if matches!(s.audio.io.state(), IoState::Lost { .. }) {
            egui::Panel::top("audio-loss").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(rizz_ui::theme::WARNING, "Audio device lost —");
                    if ui.button("Reconnect").clicked()
                        && let Err(e) = s.audio.io.reconnect()
                    {
                        self.error = Some(e.to_string());
                    }
                    if ui.button("Choose device").clicked() {
                        self.settings(s);
                    }
                })
            });
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, s: &mut Session) {
        self.export.show(ctx, s);
        self.workbench.show(ctx, s);
        self.forge.show(ctx, s);
        egui::Window::new("Settings")
            .open(&mut self.settings_open)
            .vscroll(true)
            .show(ctx, |ui| {
                ui.heading("Audio");
                let status = s.engine();
                ui.label(format!(
                    "Actual: {} Hz · {} frames",
                    status.sample_rate, status.block_size
                ));
                let audio = &mut self.audio;
                ui.add_enabled_ui(!s.audio.null, |ui| {
                    egui::ComboBox::from_label("Output")
                        .selected_text(audio.device_name.as_deref().unwrap_or("System default"))
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(audio.follows_default(), "System default")
                                .clicked()
                            {
                                *audio = AudioSettings::default();
                            }
                            for d in &self.devices {
                                if ui
                                    .selectable_label(
                                        audio.device_id.as_ref() == Some(&d.id),
                                        &d.name,
                                    )
                                    .clicked()
                                {
                                    audio.device_id = Some(d.id.clone());
                                    audio.device_name = Some(d.name.clone());
                                    audio.sample_rate = None;
                                }
                            }
                        });
                    let device = self.devices.iter().find(|d| {
                        audio
                            .device_id
                            .as_ref()
                            .map_or(d.is_default, |id| id == &d.id)
                    });
                    ui.horizontal(|ui| {
                        ui.label("Rate");
                        ui.selectable_value(&mut audio.sample_rate, None, "Default");
                        if let Some(d) = device {
                            for rate in &d.sample_rates {
                                ui.selectable_value(
                                    &mut audio.sample_rate,
                                    Some(*rate),
                                    format!("{rate} Hz"),
                                );
                            }
                        }
                    });
                    let mut buffer = audio.requested_buffer();
                    if ui
                        .add(egui::Slider::new(&mut buffer, 64..=2048).text("Buffer (frames)"))
                        .changed()
                    {
                        audio.buffer_size = Some(buffer);
                    }
                    if ui.button("Apply audio settings").clicked() {
                        s.settings.audio = audio.clone();
                        if let Err(e) = s.audio.io.open(audio.clone()) {
                            s.audio.transport(rizz_ui::model::TransportCmd::Stop);
                            self.error = Some(e.to_string());
                        }
                    }
                });
                ui.separator();
                ui.add(
                    egui::Slider::new(&mut s.settings.autosave_seconds, 30..=600)
                        .text("Autosave (seconds)"),
                );
                ui.heading("Plugins");
                s.settings.plugin_folders.retain(|p| {
                    !ui.horizontal(|ui| {
                        ui.label(p.display().to_string());
                        ui.button("Remove").clicked()
                    })
                    .inner
                });
                if ui.button("Add CLAP or VST3 folder…").clicked()
                    && let Some(dir) = rfd::FileDialog::new().pick_folder()
                {
                    s.settings.plugin_folders.push(dir);
                }
                if s.host().scan_running() {
                    ui.label("Scanning…");
                } else {
                    if ui.button("Scan plugins").clicked() {
                        s.plugins.scan(&s.settings.plugin_folders);
                    }
                    for failure in s.host().registry().failed() {
                        ui.label(format!("{}: {}", failure.path.display(), failure.reason));
                    }
                    if ui.button("Retry failed").clicked() {
                        s.plugins.host.retry_all_failed();
                        s.plugins.scan(&s.settings.plugin_folders);
                    }
                }
            });
        let mut drag = None;
        egui::Window::new("Plugin controls")
            .open(&mut self.plugins)
            .vscroll(true)
            .show(ctx, |ui| {
                if let Err(e) = plugin_controls(ui, s, &mut drag, &mut self.workbench) {
                    self.error = Some(e);
                }
            });
        // Closing or collapsing the window also ends a drag.
        s.plugins.slider_drag(drag);
        if let Some(path) = s.recovery_path().map(ToOwned::to_owned) {
            egui::Modal::new(egui::Id::unique("recovery")).show(ctx, |ui| {
                ui.heading("Recover project?");
                ui.label(format!("An autosave is available: {}", path.display()));
                ui.label(
                    "If the original project cannot be verified, Restore opens an unsaved copy.",
                );
                ui.horizontal(|ui| {
                    let result = if ui.button("Restore").clicked() {
                        self.forge
                            .guard_replacement(s)
                            .and_then(|()| s.restore_recovery())
                    } else if ui.button("Discard").clicked() {
                        s.discard_recovery()
                    } else if ui.button("Open folder").clicked() {
                        open_folder(path.parent().unwrap_or(&path))
                    } else {
                        Ok(())
                    };
                    if let Err(e) = result {
                        self.error = Some(e);
                    }
                });
            });
        } else if let Some(id) = s.media.missing.last().copied()
            && let Some(media) = s.document().media().get(&id).cloned()
        {
            egui::Modal::new(egui::Id::unique("missing")).show(ctx, |ui| {
                ui.heading("Locate missing media");
                ui.label(media.path_absolute());
                ui.label(
                    "Select the original audio. Its content hash will be checked before playback.",
                );
                if ui.button("Locate…").clicked()
                    && let Some(path) = rfd::FileDialog::new().pick_file()
                {
                    s.media.missing.pop();
                    s.media.locate(path, media, &s.audio);
                } else if ui.button("Leave offline").clicked() {
                    s.media.missing.pop();
                }
            });
        }
        if let Some(e) = self.error.clone() {
            egui::Modal::new(egui::Id::unique("app-error")).show(ctx, |ui| {
                ui.heading("Could not complete the operation");
                ui.label(e);
                if ui.button("OK").clicked() {
                    self.error = None;
                }
            });
        }
    }
}

fn open_folder(dir: &std::path::Path) -> Result<(), String> {
    let tool = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(tool)
        .arg(dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn plugin_controls(
    ui: &mut egui::Ui,
    s: &mut Session,
    drag: &mut Option<rizz_core::PluginInstanceId>,
    workbench: &mut workbench::Workbench,
) -> Result<(), String> {
    let doc = s.document().clone();
    let mut any = false;
    for (owner, chain) in doc
        .tracks()
        .iter()
        .map(|t| (t.name(), t.devices()))
        .chain([("Master", doc.master().devices())])
    {
        for slot in chain {
            let DeviceKind::Clap {
                instance,
                plugin_name,
                ..
            } = slot.kind()
            else {
                continue;
            };
            let instance = *instance;
            any = true;
            ui.heading(format!("{owner} — {plugin_name}"));
            if s.host().is_missing(instance) {
                ui.label(if s.plugins.failed_restore(instance) {
                    "Plugin rejected its saved state — original state preserved"
                } else {
                    "Missing plugin — state preserved"
                });
                if ui.button("Retry restore").clicked() {
                    s.retry_plugin_restore(instance)?;
                }
                continue;
            }
            if s.host().has_editor(instance) {
                if s.host().is_editor_open(instance) {
                    if ui.button("Close editor").clicked() {
                        s.host().close_editor(instance);
                    }
                } else if ui.button("Open editor").clicked() {
                    s.host()
                        .open_editor(instance, owner, None)
                        .map_err(|e| e.to_string())?;
                }
            }
            let automation = s.host().effect_automation_ids(instance);
            for p in s
                .host()
                .generic_params(instance)
                .map_err(|e| e.to_string())?
            {
                let mut value = if slot.enabled() {
                    p.value
                } else {
                    // Bypassed processors don't receive events until retirement.
                    s.plugins.requested_value(instance, p.info.id).or(p.value)
                }
                .unwrap_or_default();
                let slider = ui.add_enabled(
                    p.is_editable() && !s.read_only(),
                    egui::Slider::new(&mut value, p.info.min..=p.info.max).text(&p.info.name),
                );
                if slider.dragged() {
                    *drag = Some(instance);
                }
                if automation.contains(&p.info.id)
                    && p.is_editable()
                    && !p.info.is_stepped
                    && !p.info.is_hidden
                {
                    slider.context_menu(|ui| {
                        if ui.button("Create automation lane").clicked() {
                            s.arm_lane(slot.id(), p.info.id);
                            workbench.tab = 3;
                            workbench.open = true;
                            ui.close();
                        }
                    });
                }
                if slider.changed() {
                    s.set_plugin_param(instance, p.info.id, value)?;
                }
                if let Some(text) = p.value_text {
                    ui.weak(text);
                }
            }
        }
    }
    if !any {
        ui.label("Add a plugin from the browser or device picker.");
    }
    Ok(())
}
