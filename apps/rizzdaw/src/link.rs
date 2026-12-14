//! Native-only Agent Link. Consent is in memory, scoped to one editor epoch.
mod pairing;
mod proposals;
mod protocol;
mod server;
#[cfg(test)]
mod tests;

use std::time::Duration;

use egui::{Context, Key, Modifiers, Ui};
use rizz_ui::UiModel;
use rizz_ui::theme::{DANGER, SUCCESS, WARNING, signal};

use crate::Session;
use server::Server;

#[derive(Default)]
pub(crate) struct Link {
    server: Option<Server>,
    dialog: Option<Dialog>,
    paused: bool,
    // Don't queue more renders while a revoked worker is winding down, even
    // across disconnect/re-pair. The UI never waits for a render thread.
    renderer: std::sync::Weak<std::sync::atomic::AtomicBool>,
}

struct Dialog {
    allow: bool,
    proposals: bool,
    focus: bool,
    error: Option<&'static str>,
}

fn permission(ui: &mut Ui, server: &Server) {
    if server.allow {
        signal::tag(ui, "Transport allowed", WARNING);
    } else if server.review.is_none() {
        signal::tag(ui, "Status only", SUCCESS);
    }
    if server.review.is_some() {
        signal::tag(ui, "Clip proposals", WARNING);
    }
}

fn expiry(ui: &mut Ui, server: &Server) {
    ui.label(signal::value(format!("{} min left", server.minutes_left())));
}

impl Dialog {
    fn initial_focus(&mut self, response: &egui::Response) {
        if std::mem::take(&mut self.focus) {
            response.request_focus();
        }
    }

    fn permissions(&mut self, ui: &mut Ui, server: Option<&Server>) {
        ui.horizontal_wrapped(|ui| {
            signal::section(ui, "PERMISSIONS", signal::AQUA);
            if let Some(server) = server {
                permission(ui, server);
            }
        });
        ui.label("A trusted tool on this computer can read playback status, tempo, sample rate and track count. It can’t edit or record.");
        if server.is_none_or(|server| server.allow) {
            signal::inset().show(ui, |ui| {
                ui.set_width(ui.available_width());
                if server.is_none() {
                    let check = ui.checkbox(&mut self.allow, signal::field("Allow transport"));
                    self.initial_focus(&check);
                }
                ui.label("Transport lets the tool play, pause, stop and move the playhead.");
                ui.colored_label(WARNING, "Playback can start without another prompt.");
            });
        }
        if server.is_none_or(|server| server.review.is_some()) {
            signal::inset().show(ui, |ui| {
                ui.set_width(ui.available_width());
                if server.is_none() {
                    ui.checkbox(&mut self.proposals, signal::field("Allow clip gain proposals"));
                }
                ui.label("Share selected clip and track IDs and gains. Only you can accept a gain change in the arrangement.");
            });
        }
    }

    fn pairing_file(ui: &mut Ui, server: Option<&Server>) {
        ui.horizontal_wrapped(|ui| {
            signal::section(ui, "PRIVATE PAIRING FILE", signal::LILAC);
            if let Some(server) = server {
                expiry(ui, server);
            } else {
                ui.label(signal::value("Expires in 30 min"));
            }
        });
        if server.is_none() {
            ui.label("Save a new file in the suggested folder, then select it in your tool.");
        }
        ui.colored_label(
            WARNING,
            "Keep the file private. Anyone with it on this computer can use the link.",
        );
        ui.label(signal::hint("Switching projects or disconnecting ends access early. You can delete the file once access ends."));
    }
}

impl Link {
    pub(crate) fn preparing_preview(&self) -> bool {
        self.server
            .as_ref()
            .and_then(|s| s.review.as_ref())
            .is_some_and(proposals::Review::preparing_preview)
    }

    pub(crate) fn cancel_preview(&mut self) {
        if let Some(review) = self.server.as_mut().and_then(|s| s.review.as_mut()) {
            review.cancel_preview();
        }
    }

    pub fn open(&mut self) {
        self.dialog = Some(Dialog {
            allow: false,
            proposals: false,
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
        let Some(server) = &mut self.server else {
            return;
        };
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
                    ui.style_mut().interaction.selectable_labels = false;
                    ui.label(signal::field("Agent Link"));
                    permission(ui, server);
                    expiry(ui, server);
                    disconnect |= ui.button(signal::field("Disconnect")).clicked();
                    ui.label(signal::value("Ctrl+Alt+D"));
                    // Local input pauses requests. Keep the action in place
                    // between pressing and releasing the pointer.
                    if self.paused {
                        ui.label(signal::field("Requests paused").color(WARNING));
                    }
                });
                if let Some(review) = &mut server.review {
                    review.show(ui, session);
                }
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
            let screen = ctx.content_rect();
            ui.set_width((screen.width() - 48.).clamp(160., 440.));
            ui.style_mut().interaction.selectable_labels = false;
            ui.spacing_mut().item_spacing.y = 6.;
            ui.horizontal_wrapped(|ui| {
                ui.heading(signal::title("Agent Link"));
                if self.server.is_some() {
                    ui.label(signal::field("Active").color(SUCCESS));
                }
            });
            egui::ScrollArea::vertical()
                .max_height((screen.height() - 180.).max(100.))
                .show(ui, |ui| {
                    dialog.permissions(ui, self.server.as_ref());
                    ui.add_space(6.);
                    Dialog::pairing_file(ui, self.server.as_ref());
                });
            ui.separator();
            if self.server.is_some() {
                ui.label("Disconnect to revoke access. Start again to change permissions.");
                ui.horizontal_wrapped(|ui| {
                    let button = ui.add(signal::primary("Disconnect", signal::LILAC));
                    dialog.initial_focus(&button);
                    disconnect = button.clicked();
                    ui.label(signal::value("Ctrl+Alt+D"));
                    close = ui.button("Close").clicked();
                });
            } else {
                if let Some(error) = dialog.error {
                    ui.colored_label(DANGER, error);
                }
                ui.horizontal_wrapped(|ui| {
                    let label = if dialog.proposals && dialog.allow {
                        "Start with transport and proposals…"
                    } else if dialog.proposals {
                        "Start with proposals…"
                    } else if dialog.allow {
                        "Start with transport…"
                    } else {
                        "Start · Status only…"
                    };
                    start = ui.add(signal::primary(label, signal::LILAC)).clicked();
                    close = ui.button("Cancel").clicked();
                });
            }
        });
        if disconnect {
            self.disconnect();
        } else if close || result.should_close() {
            self.dialog = None;
        } else if start {
            match pair(session, dialog.allow, dialog.proposals) {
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
        let blocked = !arrangement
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
        self.paused = blocked || local_action(ctx);
        if let Some(review) = &mut server.review {
            review.decide(session, !blocked);
        }
        server.poll(session, !self.paused);
        // Local and remote transport commands for this frame are now visible.
        let active = server.active(session);
        if let Some(review) = &mut server.review {
            review.poll_preview(session, active && !blocked, &mut self.renderer);
        }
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

fn pair(session: &Session, allow: bool, proposals: bool) -> Result<Option<Server>, &'static str> {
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
    path.map(|p| Server::start(session, &p, allow, proposals))
        .transpose()
}
