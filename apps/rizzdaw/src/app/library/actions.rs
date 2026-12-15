//! One host boundary for native browser activations and asynchronous songs.
use crate::{RizzApp, Session, midi::Tone};
use rizz_core::{Document, edit::DeviceTarget};
use rizz_ui::{
    app_shell::docks::{LibraryAction, LibraryTarget, SoundKind},
    model::UiModel,
    toasts::Kind,
};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    time::Duration,
};

pub(super) struct PendingStyle {
    original: Arc<Document>,
    result: mpsc::Receiver<Result<PathBuf, String>>,
}

fn clean(session: &Session) -> Result<(), String> {
    if session.is_dirty()
        || session.is_saving()
        || session.read_only()
        || session.recovery_path().is_some()
        || session.busy()
    {
        return Err("Save your work and finish pending operations before creating a song".into());
    }
    Ok(())
}

fn create(root: PathBuf, cli: PathBuf) -> Result<PathBuf, String> {
    if !cli.is_file() {
        return Err("Install rizzdaw-cli beside the app to create a style song".into());
    }
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let folder = root.join(format!("Glass Orchard {}", uuid::Uuid::new_v4()));
    let status = std::process::Command::new(cli)
        .args([
            "new-song", "--style", "minimal", "--key", "Dm", "--bars", "8", "--seed", "7", "--out",
        ])
        .arg(&folder)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    let path = folder.join("Song.rizz");
    if !status.success() || !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err("Unable to create Glass Orchard".into());
    }
    Ok(path)
}

impl RizzApp {
    /// Drain once after the workspace paints. A locked frame discards input
    /// and postpones opening generated projects until the next safe frame.
    pub fn library_actions(&mut self, ctx: &egui::Context, blocked: bool) {
        let action = LibraryAction::take(ctx);
        let epoch = self.session.studio_epoch();
        if self
            .files
            .epoch
            .replace(epoch)
            .is_some_and(|previous| previous != epoch)
        {
            self.files.stop();
            self.files.view.wave = None;
            if egui::DragAndDrop::payload::<SoundKind>(ctx).is_some() {
                egui::DragAndDrop::clear_payload(ctx);
            }
            return;
        }
        if blocked
            || !ctx.input(|i| i.focused)
            || self.shell.show_shortcuts
            || self.shell.show_about
            || ctx.text_edit_focused()
            || ctx.any_popup_open()
            || ctx.memory(|m| m.top_modal_layer().is_some())
            || self.shell.unsaved_dialog_open()
            || self.shell.palette_open()
        {
            return;
        }
        if let Some(LibraryAction {
            kind: SoundKind::MusicRack(_),
            target,
        }) = action
        {
            let track = match target {
                LibraryTarget::Selected => self.session.selection().track,
                LibraryTarget::Track(id) => Some(id),
                _ => None,
            };
            if track.is_some_and(|id| self.session.rack_draft_pending(ctx, id)) {
                self.shell
                    .toasts_mut()
                    .push(Kind::Error, "Apply or revert the pending rack draft first");
                return;
            }
        }
        if let Err(error) = self.dispatch_library(action) {
            self.shell.toasts_mut().push(Kind::Error, error);
        }
        if self.files.style.is_some() {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
    }

    fn dispatch_library(&mut self, action: Option<LibraryAction>) -> Result<(), String> {
        if let Some(pending) = &self.files.style {
            let result = pending.result.try_recv();
            if !matches!(result, Err(mpsc::TryRecvError::Empty)) {
                let same = Arc::ptr_eq(&pending.original, self.session.document());
                self.files.style = None;
                let path = result.map_err(|_| "Style worker interrupted")??;
                if !same || clean(&self.session).is_err() || action.is_some() {
                    return Err(format!(
                        "Project changed; open the new song manually: {}",
                        path.display()
                    ));
                }
                self.session.open(path)?;
                self.remember_native(SoundKind::Style("minimal"));
                return Ok(());
            }
        }
        let Some(LibraryAction { kind, target }) = action else {
            return Ok(());
        };
        self.files.stop();
        if matches!(kind, SoundKind::MusicRack(_) | SoundKind::DrumKit(_)) {
            if self.session.read_only()
                || self.session.is_saving()
                || self.session.media.importing()
                || self.session.recovery_path().is_some()
                || self.files.style.is_some()
            {
                return Err("Finish pending work before loading a rack".into());
            }
            if !self.files.view.samples.iter().any(|s| s.kind == kind) {
                return Err("Rack no longer in catalog".into());
            }
        }
        if let (SoundKind::DrumKit(name), LibraryTarget::Selected) = (kind, &target) {
            // Use the guarded importer and its beat-undo history, including
            // the same bounded JSON validation as indexed kit files.
            let kit = super::racks::kit(name)?;
            let temp =
                rizzdaw_cli::Staging::new(&std::env::temp_dir()).map_err(|e| e.to_string())?;
            let path = temp.path().join("kit.json");
            std::fs::write(&path, serde_json::to_vec(&kit).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            self.studio.load_kit(&self.session, &path)?;
            self.remember_native(kind);
            return Ok(());
        }
        let (target, slot) = match target {
            LibraryTarget::Selected => (
                DeviceTarget::Track(
                    self.session
                        .selection()
                        .track
                        .ok_or("Select a destination track")?,
                ),
                None,
            ),
            LibraryTarget::Track(track) => (DeviceTarget::Track(track), None),
            LibraryTarget::Slot(target, index, next) => (target, Some((index, next))),
            LibraryTarget::NewSong => {
                if kind != SoundKind::Style("minimal") {
                    return Err("Unknown style".into());
                }
                clean(&self.session)?;
                if self.files.style.is_some() {
                    return Err("A song is already being created".into());
                }
                let cli = std::env::current_exe()
                    .map_err(|e| e.to_string())?
                    .with_file_name(format!("rizzdaw-cli{}", std::env::consts::EXE_SUFFIX));
                let root = self.session.paths.local.join("Style songs");
                let (send, result) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = send.send(create(root, cli));
                });
                self.files.style = Some(PendingStyle {
                    original: self.session.document().clone(),
                    result,
                });
                return Ok(());
            }
        };
        match (kind, target, slot) {
            (SoundKind::MusicRack(name), DeviceTarget::Track(id), None) => {
                let rack = super::racks::music(name)?;
                let track = self.session.document().track(id).ok_or("Missing track")?;
                if rizz_engine::mix::MusicRack::read(track)?.is_some()
                    || track.native_instrument().is_some()
                    || crate::session::track_tone::assigned(self.session.document(), id)?.is_some()
                    || track
                        .passthrough()
                        .as_json()
                        .is_some_and(|s| s.contains("org.rizzdaw.forge"))
                {
                    return Err(
                        "Track already has a rack or instrument · choose another track".into(),
                    );
                }
                self.session.commit_rack(id, Some(&rack))?;
            }
            (SoundKind::Inspire(name), DeviceTarget::Track(id), None) => self
                .session
                .set_track_tone(id, Some(Tone::named(name).ok_or("Unknown Inspire preset")?))?,
            _ => self.session.apply_browser_insert(kind, target, slot)?,
        }
        self.remember_native(kind);
        Ok(())
    }

    fn remember_native(&mut self, kind: SoundKind) {
        if let Some(item) = self.files.view.samples.iter().find(|s| s.kind == kind) {
            let path = item.path.clone();
            self.files.remember(&path);
            self.session
                .settings
                .sound_recent
                .clone_from(&self.files.view.recent);
        }
    }
}

#[cfg(test)]
mod tests;
