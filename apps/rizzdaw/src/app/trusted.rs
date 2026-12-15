//! This command is a one-project opt-in, never a preference. An ordinary
//! open (including Recents) keeps the compatibility playback path.
use super::*;
use crate::project::trusted::Pending;
use std::{thread::JoinHandle, time::Duration};

#[derive(Default)]
pub(super) struct Opener {
    request: Option<Pending>,
    draining: Option<JoinHandle<()>>,
}

impl Opener {
    pub(super) fn pending(&self) -> bool {
        self.request.is_some()
    }
}

impl RizzApp {
    fn ready_for_picker(&self) -> bool {
        self.project_ready() && !self.files.creating_song() && !self.link.preparing_preview()
    }

    pub(super) fn pick_trusted_project(&mut self) -> Result<(), String> {
        if !self.ready_for_picker() || self.session.is_dirty() || self.session.is_saving() {
            return Err("Save changes and finish pending work before trusted open".into());
        }
        if self.trusted.pending()
            || self
                .trusted
                .draining
                .as_ref()
                .is_some_and(|w| !w.is_finished())
        {
            return Err("Please wait for the previous Forge check to finish".into());
        }
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Open a trusted local project with live Forge instruments")
            .add_filter("Project", &["rizz", "json"])
            .pick_file()
        {
            self.trusted.request = Some(Pending::start(&self.session, path)?);
        }
        Ok(())
    }

    pub(super) fn poll_trusted_picker(&mut self, ctx: &egui::Context) {
        let Some(request) = self.trusted.request.take() else {
            return;
        };
        if !self.ready_for_picker() || ctx.input(|i| i.viewport().close_requested()) {
            self.trusted.draining = Some(request.retire());
            return;
        }
        let modal = egui::Modal::new("trusted-forge-check".into()).show(ctx, |ui| {
            ui.heading("Checking Forge instruments and audio…");
            ui.button("Cancel").clicked()
        });
        if !modal.inner && !modal.should_close() {
            match self.session.poll_trusted_open(&request) {
                Ok(false) => {
                    self.trusted.request = Some(request);
                    ctx.request_repaint_after(Duration::from_millis(32));
                    return;
                }
                Ok(true) => {
                    self.stop_for_comparison();
                    self.shell
                        .toasts_mut()
                        .push(Kind::Info, "Verified Forge project opened");
                }
                Err(message) => self.windows.error = Some(message),
            }
        }
        self.trusted.draining = Some(request.retire());
        ctx.request_repaint();
    }
}
