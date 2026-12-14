use crate::Session;
use rizz_ui::UiModel;

#[derive(Default)]
pub(crate) struct Workbench {
    pub open: bool,
    pub tab: usize,
    message: String,
}

impl Workbench {
    pub(super) fn show(&mut self, ctx: &egui::Context, s: &mut Session) {
        if !self.open {
            return;
        }
        let mut open = true;
        egui::Window::new("Production tools")
            .open(&mut open)
            .default_width(690.)
            .default_height(460.)
            .resizable(true)
            .show(ctx, |ui| {
                let tabs = ["Print", "Plugin library", "Arrange", "Automation", "Stretch", "Rizz Rack"];
                let mut focus = None;
                let mut ids = tabs.map(|_|egui::Id::NULL);
                ui.horizontal_wrapped(|ui| {
                    for (i, title) in tabs.iter().enumerate() {
                        let button = ui.selectable_label(self.tab == i, *title);
                        ids[i] = button.id;
                        if button.clicked() {
                            self.tab = i;
                        }
                        if button.has_focus() {
                            let next = ui.input(|k| {
                                if k.key_pressed(egui::Key::ArrowRight) {
                                    Some((i + 1) % tabs.len())
                                } else if k.key_pressed(egui::Key::ArrowLeft) {
                                    Some((i + tabs.len() - 1) % tabs.len())
                                } else {
                                    None
                                }
                            });
                            if let Some(tab) = next {
                                self.tab = tab;
                                focus = Some(tab);
                            }
                        }
                    }
                });
                if let Some(i) = focus {
                    ui.memory_mut(|m| m.request_focus(ids[i]));
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt(self.tab)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.push_id(self.tab, |ui| match self.tab {
                            1 => s.library_ui(ui),
                            2 => s.arrange_ui(ui),
                            3 => {
                                let document = s.document().clone();
                                if let Some((instance,param)) = s.plugins.last_touched
                                    && let Some(device) = crate::plugins::slots(&document).find(|d|matches!(d.kind(),rizz_core::DeviceKind::Clap {instance:key,..} if *key==instance)).map(|slot|slot.id())
                                    && s.host().effect_automation_ids(instance).contains(&param)
                                    && ui.button("Use last touched effect control").clicked() {
                                    s.arm_lane(device,param);
                                }
                                s.lanes_ui(ui);
                            }
                            4 => s.stretch_ui(ui),
                            5 => s.rack_ui(ui),
                            _ => self.print(ui, s),
                        });
                    });
            });
        self.open = open;
    }

    fn print(&mut self, ui: &mut egui::Ui, s: &mut Session) {
        let Some(id) = s.selection().track else {
            ui.label("Select a track in the arrangement.");
            return;
        };
        let Some(track) = s.document().track(id) else {
            return;
        };
        let frozen = rizz_engine::freeze::is_frozen(track);
        ui.heading(track.name());
        ui.label("Print clips and insert effects to a new stereo file. Mixer settings, sends and the master chain stay live.");
        ui.label("Freeze stores the originals in the project. Bounce replaces the track contents and can be undone in this session.");
        ui.add_enabled_ui(!s.read_only() && !s.busy(), |ui| {
            let action = if frozen {
                ui.button("Restore frozen track")
                    .clicked()
                    .then(|| s.set_frozen(id, false))
            } else if ui.button("Freeze chain").clicked() {
                Some(s.bounce(id, true))
            } else if ui.button("Bounce in place").clicked() {
                Some(s.bounce(id, false))
            } else {
                None
            };
            if let Some(result) = action {
                self.message = result.map_or_else(
                    |e| e,
                    |()| {
                        if frozen {
                            "Restored".into()
                        } else {
                            "Print requested. Keep the project unchanged until rendering finishes."
                                .into()
                        }
                    },
                );
            }
        });
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
    }
}
