//! Native-only Agent Link. Consent is in memory, scoped to one editor epoch.
mod pairing;
mod protocol;
mod server;
#[cfg(test)]
mod tests;

use std::time::Duration;

use egui::{Context, Key, Modifiers, RichText, Ui};
use rizz_ui::UiModel;
use rizz_ui::theme::{DANGER, PANEL, SUCCESS, WARNING};

use crate::Session;
use server::Server;

#[derive(Default)]
pub(crate) struct Link {
    server: Option<Server>,
    dialog: Option<Dialog>,
    paused: bool,
}

struct Dialog {
    allow: bool,
    focus: bool,
    error: Option<&'static str>,
}

impl Link {
    pub fn open(&mut self) {
        self.dialog = Some(Dialog {
            allow: false,
            focus: true,
            error: None,
        });
    }

    pub fn dialog_open(&self) -> bool {
        self.dialog.is_some()
    }

    pub fn disconnect(&mut self) {
        self.server = None;
        self.dialog = None;
    }

    pub fn banner(&mut self, ui: &mut Ui, session: &mut Session) {
        let Some(server) = &self.server else { return };
        if !server.active(session) {
            self.disconnect();
            session
                .notices
                .push("Agent Link ended. The pairing file is no longer valid.".into());
            return;
        }
        let mut disconnect =
            ui.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::ALT, Key::D));
        egui::Panel::top("link-banner")
            .resizable(false)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        if server.allow { WARNING } else { SUCCESS },
                        RichText::new("Agent Link").strong(),
                    );
                    ui.label(if server.allow {
                        "Transport allowed"
                    } else {
                        "Status only"
                    });
                    if self.paused {
                        ui.colored_label(WARNING, "Requests paused");
                    }
                    ui.label(format!("{} min left", server.minutes_left()));
                    disconnect |= ui.button("Disconnect").clicked();
                    ui.weak("Ctrl+Alt+D");
                });
            });
        if disconnect {
            self.disconnect();
            session.notices.push("Agent Link disconnected.".into());
            ui.ctx().request_repaint();
        }
    }

    pub fn show(&mut self, ctx: &Context, session: &Session) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let mut close = false;
        let mut disconnect = false;
        let mut start = false;
        let result = egui::Modal::new(egui::Id::unique("agent-link")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 48.).clamp(160., 420.));
            ui.spacing_mut().item_spacing.y = 10.;
            ui.heading("Agent Link");
            if let Some(server) = &self.server {
                ui.label(if server.allow { "Transport allowed" } else { "Status only" });
                ui.label("Disconnect to revoke access. Start again to change permissions.");
                ui.horizontal(|ui| {
                    let button = ui.button("Disconnect");
                    if std::mem::take(&mut dialog.focus) { button.request_focus(); }
                    disconnect = button.clicked();
                    close = ui.button("Close").clicked();
                });
                return;
            }
            ui.label("Let a trusted tool on this computer check playback, tempo, sample rate and track count. It can’t edit or record.");
            egui::Frame::new().fill(PANEL).corner_radius(8).inner_margin(12).show(ui, |ui| {
                let check = ui.checkbox(&mut dialog.allow, "Allow transport");
                if std::mem::take(&mut dialog.focus) { check.request_focus(); }
                ui.label("Also let the tool play, pause, stop and move the playhead. Playback can start without another prompt.");
            });
            ui.label("Save a new file in the suggested folder and select it in your tool. Anyone with the file on this computer can use the link. Keep it private.");
            ui.label("Access ends in 30 minutes, when you switch projects or when you disconnect. You can then delete the file.");
            if let Some(error) = dialog.error { ui.colored_label(DANGER, error); }
            ui.horizontal_wrapped(|ui| {
                let label = if dialog.allow { "Start with transport…" } else { "Start · Status only…" };
                start = ui.button(RichText::new(label).strong()).clicked();
                close = ui.button("Cancel").clicked();
            });
        });
        if disconnect {
            self.disconnect();
        } else if close || result.should_close() {
            self.dialog = None;
        } else if start {
            match pair(session, dialog.allow) {
                Ok(Some(server)) => {
                    self.server = Some(server);
                    self.dialog = None;
                }
                Ok(None) => (),
                Err(message) => dialog.error = Some(message),
            }
        }
        if self.dialog.is_none() {
            ctx.request_repaint();
        }
    }

    pub fn poll(&mut self, ctx: &Context, session: &mut Session, arrangement: bool) {
        let Some(server) = &mut self.server else {
            return;
        };
        if !server.active(session) {
            self.disconnect();
            session
                .notices
                .push("Agent Link ended. The pairing file is no longer valid.".into());
            ctx.request_repaint();
            return;
        }
        // Modal ownership lags one pass in egui. Include windows/areas drawn
        // in this pass too (e.g. opening Export WAV in the dispatch frame).
        self.paused = !arrangement
            || local_action(ctx)
            || session.busy()
            || session.engine().fault_reset
            || matches!(
                session.audio.io.state(),
                rizz_audio_io::IoState::Lost { .. }
            )
            || ctx.any_popup_open()
            || ctx.memory(|m| {
                m.top_modal_layer().is_some()
                    || m.areas()
                        .visible_layer_ids()
                        .iter()
                        .any(|l| matches!(l.order, egui::Order::Middle | egui::Order::Foreground))
            });
        server.poll(session, !self.paused);
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

// Give local keyboard/pointer actions priority, including native file
// dialogs which can open and close inside a single pass.
fn local_action(ctx: &Context) -> bool {
    ctx.input(|i| {
        i.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key { .. }
                    | egui::Event::PointerButton { .. }
                    | egui::Event::AccessKitActionRequest(_)
            )
        })
    })
}

fn pair(session: &Session, allow: bool) -> Result<Option<Server>, &'static str> {
    let dir = pairing::directory(&session.paths)?;
    let path = rfd::FileDialog::new()
        .set_title("Save a private Agent Link pairing file")
        .set_directory(dir)
        .set_file_name(format!(
            "link-{}.json",
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        ))
        .add_filter("Agent Link", &["json"])
        .save_file();
    path.map(|p| Server::start(session, &p, allow)).transpose()
}
