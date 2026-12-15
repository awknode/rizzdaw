//! Effect library window content. Uses the session's scan service, plugin
//! lifecycle and document history, including the ordinary track selection.
use super::*;
use rizz_core::DeviceSlot;
use rizz_plugin::PluginDescriptor;

mod catalog;
mod state;
#[cfg(test)]
mod tests;
use catalog::{Favourites, Filter, Source, supported};
use state::{Plan, Snapshot};

impl Session {
    /// Validate the complete browser drop before publishing a single undo record.
    pub(crate) fn apply_browser_insert(
        &mut self,
        kind: rizz_ui::app_shell::docks::SoundKind,
        target: DeviceTarget,
        slot: Option<(usize, Option<rizz_core::DeviceId>)>,
    ) -> Result<(), String> {
        if self.read_only
            || self.waiting.is_some()
            || self.is_saving()
            || self.editor.undo_stack().in_gesture()
        {
            return Err("Finish the pending edit or open a writable project".into());
        }
        let doc = self.document();
        let devices = match target {
            DeviceTarget::Track(id) => doc.track(id).ok_or("Track removed")?.devices(),
            DeviceTarget::Master => doc.master().devices(),
        };
        let (index, next) = slot.unwrap_or((devices.len(), None));
        if index > devices.len() || devices.get(index).map(|d| d.id()) != next {
            return Err("Device order changed; drop again".into());
        }
        let commands = kind
            .insert_at(target, index)
            .ok_or("Cannot insert this item here")?;
        for command in &commands {
            self.check_frozen(&ModelAction::Edit(command.clone()))?;
        }
        self.editor
            .edit_batch(&commands)
            .map_err(|e| e.to_string())?;
        self.audio.cancel_playback();
        self.audio.rebuild = true;
        Ok(())
    }
}

#[derive(Default, PartialEq)]
enum Page {
    #[default]
    Browse,
    Chain,
    Health,
}

#[derive(Default)]
pub(super) struct Library {
    page: Page,
    filter: Filter,
    favourites: Favourites,
    ab: [Option<Snapshot>; 2],
    copied: Vec<Snapshot>,
    review: Option<Plan>,
    message: String,
}

fn target(s: &Session) -> DeviceTarget {
    s.selection()
        .track
        .map_or(DeviceTarget::Master, DeviceTarget::Track)
}

fn slots(s: &Session) -> Result<&[Arc<DeviceSlot>], String> {
    Ok(match target(s) {
        DeviceTarget::Master => s.document().master().devices(),
        DeviceTarget::Track(id) => s.document().track(id).ok_or("Track removed")?.devices(),
    })
}

fn label(slot: &DeviceSlot) -> &str {
    match slot.kind() {
        DeviceKind::Builtin(k) => k.label(),
        DeviceKind::Clap { plugin_name, .. } => plugin_name,
    }
}

impl Session {
    pub(crate) fn library_ui(&mut self, ui: &mut egui::Ui) {
        let mut library = std::mem::take(&mut self.library);
        if let Err(error) = library.show(self, ui) {
            library.message = error;
        }
        self.library = library;
    }
}

impl Library {
    pub(super) fn clear_project(&mut self) {
        self.review = None;
        self.ab = [None, None];
        self.copied.clear();
        self.message.clear();
    }

    fn show(&mut self, s: &mut Session, ui: &mut egui::Ui) -> Result<(), String> {
        let original = s.selection().track;
        let mut track = original;
        let name = original
            .and_then(|id| s.document().track(id))
            .map_or("Master", |t| t.name());
        if let Some(plan) = &self.review {
            ui.heading(&plan.title);
            ui.label(format!("Destination: {name}"));
            ui.label("Only continue if you trust these plugins and the source of their settings. They run inside RizzDAW, including while checking state.");
            egui::ScrollArea::vertical()
                .id_salt("review")
                .max_height(240.)
                .show(ui, |ui| {
                    for (d, key) in &plan.modules {
                        ui.strong(format!("{} · {} {}", d.name, d.vendor, d.version));
                        ui.label(&d.id);
                        ui.monospace(key.path.display().to_string());
                    }
                });
            if ui.button("Cancel").clicked() {
                self.review = None;
            } else if ui.button("Trust and continue").clicked()
                && let Some(plan) = self.review.take()
            {
                self.message = plan.commit(s)?;
            }
            return Ok(());
        }
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_label("Destination")
                .selected_text(name)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut track, None, "Master");
                    for (i, t) in s.document().tracks().iter().enumerate() {
                        ui.selectable_value(
                            &mut track,
                            Some(t.id()),
                            format!("{} · {}", i + 1, t.name()),
                        );
                    }
                });
            if s.read_only() {
                ui.label("Read-only project");
            }
            if s.host().scan_running() {
                ui.spinner();
                ui.label(s.host().scan_progress().map_or_else(
                    || "Scanning…".into(),
                    |p| format!("Scanning {}/{}", p.completed, p.total),
                ));
            }
        });
        if track != original {
            s.apply(ModelAction::Select(Selection {
                track,
                ..Default::default()
            }))?;
            self.message.clear();
        }
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.page, Page::Browse, "Browse");
            ui.selectable_value(&mut self.page, Page::Chain, "Chain & presets");
            ui.selectable_value(
                &mut self.page,
                Page::Health,
                format!("Scan & quarantine ({})", s.host().registry().failed().len()),
            );
        });
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        ui.separator();
        let plan = match self.page {
            Page::Browse => self.browse(s, ui)?,
            Page::Chain => self.chain(s, ui)?,
            Page::Health => return self.health(s, ui),
        };
        if let Some(plan) = plan {
            if plan.modules.is_empty() {
                self.message = plan.commit(s)?;
            } else {
                self.message.clear();
                self.review = Some(plan);
            }
        }
        Ok(())
    }

    fn health(&mut self, s: &mut Session, ui: &mut egui::Ui) -> Result<(), String> {
        ui.label("Scanning runs native code in child processes. Only scan trusted folders. Manage folders in Settings.");
        let scanning = s.host().scan_running();
        let mut scan = ui
            .add_enabled(!scanning, egui::Button::new("Rescan plugins"))
            .clicked();
        if scanning && ui.button("Cancel scan").clicked() {
            s.plugins.host.cancel_scan();
        }
        ui.small("Failed probes are skipped until changed or retried. For missing or rejected project effects, see Chain & presets.");
        let mut retry = None;
        egui::ScrollArea::vertical()
            .id_salt("quarantine")
            .max_height(300.)
            .show(ui, |ui| {
                for failure in s.host().registry().failed() {
                    ui.separator();
                    ui.label(failure.path.display().to_string());
                    ui.label(&failure.reason);
                    if ui
                        .add_enabled(!scanning, egui::Button::new("Retry scan"))
                        .clicked()
                    {
                        retry = Some(failure.path.clone());
                        scan = true;
                    }
                }
            });
        if scan {
            if !s.plugins.scanner.is_file() {
                return Err("Scanner missing · Install rizzdaw-cli beside RizzDAW".into());
            }
            if let Some(path) = retry
                && !s.plugins.host.retry_failed(&path)
            {
                return Err("Failure list changed · Review again".into());
            }
            s.plugins.scan(&s.settings.plugin_folders);
            self.message.clear();
        }
        Ok(())
    }

    fn chain(&mut self, s: &Session, ui: &mut egui::Ui) -> Result<Option<Plan>, String> {
        let chain = slots(s)?;
        let (copy, paste) = ui
            .horizontal_wrapped(|ui| {
                let copy = ui
                    .add_enabled(!chain.is_empty(), egui::Button::new("Copy chain"))
                    .clicked();
                let paste = ui
                    .add_enabled(
                        !self.copied.is_empty(),
                        egui::Button::new(format!("Append copy ({})", self.copied.len())),
                    )
                    .clicked();
                if ui.button("Clear A/B & copy").clicked() {
                    self.clear_project();
                }
                (copy, paste)
            })
            .inner;
        if copy {
            self.copied = state::copy_chain(s)?;
            self.message = "Chain copied · Choose a destination and append".into();
        }
        if paste {
            return Plan::append(s, &self.copied).map(Some);
        }
        ui.small("A/B and copies last until project close. Save a new preset file to keep settings. Plugin state can contain private data.");
        if chain.is_empty() {
            ui.label("Empty chain · Insert an effect from Browse.");
        }
        egui::ScrollArea::vertical()
            .id_salt("chain")
            .max_height(365.)
            .show(ui, |ui| {
                for (index, slot) in chain.iter().enumerate() {
                    ui.separator();
                    let bypass = if slot.enabled() { "" } else { " · Bypassed" };
                    ui.strong(format!("{} · {}{bypass}", index + 1, label(slot)));
                    if let DeviceKind::Clap {
                        instance,
                        plugin_id,
                        ..
                    } = slot.kind()
                    {
                        ui.small(plugin_id);
                        if s.host().is_instrument(*instance)
                            || s.host()
                                .registry()
                                .plugins()
                                .iter()
                                .any(|d| d.id == *plugin_id && d.is_instrument)
                        {
                            ui.label("Instrument · Use Live plugins in the piano roll");
                            continue;
                        }
                        if s.host().is_missing(*instance) {
                            let reason = if s.plugins.failed_restore(*instance) {
                                "State rejected"
                            } else {
                                "Missing plugin"
                            };
                            ui.label(format!("{reason} · Original state preserved"));
                            if ui.button("Retry restore…").clicked() {
                                return Plan::retry(s, slot).map(Some);
                            }
                            continue;
                        }
                    }
                    if let Some(plan) = ui
                        .push_id(slot.id(), |ui| self.controls(s, ui, slot))
                        .inner?
                    {
                        return Ok(Some(plan));
                    }
                }
                Ok(None)
            })
            .inner
    }

    fn controls(
        &mut self,
        s: &Session,
        ui: &mut egui::Ui,
        slot: &DeviceSlot,
    ) -> Result<Option<Plan>, String> {
        let dialog = || rfd::FileDialog::new().add_filter("RizzDAW preset", &["rizzpreset"]);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Save preset…").clicked() {
                let snap = Snapshot::capture(s, slot)?;
                if let Some(mut path) = dialog().set_file_name("effect.rizzpreset").save_file() {
                    if path.extension().is_none() {
                        path.set_extension("rizzpreset");
                    }
                    snap.save(&path)?;
                    self.message = format!("Preset saved · {}", path.display());
                }
            }
            if ui.button("Load preset…").clicked()
                && let Some(path) = dialog().pick_file()
            {
                return Plan::recall(
                    s,
                    slot,
                    &Snapshot::read(&path)?,
                    &path.display().to_string(),
                )
                .map(Some);
            }
            for (i, name) in ["A", "B"].into_iter().enumerate() {
                if ui.button(format!("Capture {name}")).clicked() {
                    self.ab[i] = Some(Snapshot::capture(s, slot)?);
                    self.message = format!("{name} · {} captured", label(slot));
                }
                if ui
                    .add_enabled(
                        self.ab[i].is_some(),
                        egui::Button::new(format!("Recall {name}")),
                    )
                    .on_hover_text(self.ab[i].as_ref().map_or("Empty", Snapshot::name))
                    .clicked()
                    && let Some(snapshot) = &self.ab[i]
                {
                    return Plan::recall(s, slot, snapshot, name).map(Some);
                }
            }
            Ok(None)
        })
        .inner
    }
}
