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

    fn busy(&self) -> bool {
        self.pending() || self.draining.as_ref().is_some_and(|w| !w.is_finished())
    }
}

impl RizzApp {
    fn ready_for_picker(&self) -> bool {
        self.project_ready()
            && !self.files.creating_song()
            && !self.link.preparing_preview()
            && self.windows.forge.guard_replacement(&self.session).is_ok()
    }

    pub(super) fn pick_trusted_project(&mut self) -> Result<(), String> {
        if !self.ready_for_picker() || self.session.is_dirty() || self.session.is_saving() {
            return Err("Save changes and finish pending work before trusted open".into());
        }
        if self.trusted.busy() {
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
        let modal = egui::Modal::new(egui::Id::unique("trusted-forge-check")).show(ctx, |ui| {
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

#[cfg(test)]
#[test]
fn modal_cancels_pending_and_late_result_cannot_replace_session() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let ctx = egui::Context::default();
    let mut app = RizzApp::null_audio(&ctx, root.path()).unwrap();
    let before = app.session.document().clone();
    let epoch = app.session.studio_epoch();
    let (release, wait) = std::sync::mpsc::channel();
    let path = root.path().join("replacement.rizz");
    rizz_persist::save_atomic(
        &path,
        &crate::project::untitled(),
        &Default::default(),
        &crate::project::DspCodec,
        &Default::default(),
    )
    .unwrap();
    app.trusted.request = Some(
        Pending::start_with(&app.session, move || {
            let loaded = crate::project::load(&path)?;
            wait.recv().map_err(|e| e.to_string())?;
            Ok(crate::project::trusted::Verified {
                path,
                origin_hash: "test".into(),
                loaded,
            })
        })
        .unwrap(),
    );
    assert!(app.trusted.busy());
    assert!(!app.link_available());
    app.shell.show_about = true;
    let mut output = ctx.run_ui(Default::default(), |_| app.poll_trusted_picker(&ctx));
    output.textures_delta.clear();
    assert!(!app.trusted.pending());
    app.shell.show_about = false;
    assert!(
        app.trusted.busy(),
        "cancelled worker must drain before a second picker"
    );
    release.send(()).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while app.trusted.busy() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    let mut output = ctx.run_ui(Default::default(), |_| app.poll_trusted_picker(&ctx));
    output.textures_delta.clear();
    assert_eq!(app.session.studio_epoch(), epoch);
    assert!(std::sync::Arc::ptr_eq(&before, app.session.document()));
    assert!(app.session.project_path().is_none());
    assert!(app.windows.error.is_none());
}
