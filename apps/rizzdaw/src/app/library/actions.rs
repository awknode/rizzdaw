//! One host boundary for native browser activations and asynchronous songs.
use crate::{RizzApp, Session, midi::Tone};
use rizz_core::{Document, edit::DeviceTarget};
use rizz_ui::{
    app_shell::docks::{
        LibraryAction, LibraryMailbox, LibraryTarget, MidiDestination, MidiPlacement, MidiSource,
        SoundKind,
    },
    model::UiModel,
    toasts::Kind,
};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    time::Duration,
};

pub(super) struct PendingStyle {
    id: &'static str,
    generation: Option<u64>,
    epoch: u64,
    path: Option<PathBuf>,
    original: Arc<Document>,
    result: mpsc::Receiver<Result<PathBuf, String>>,
}

pub(super) struct PendingForge {
    original: std::sync::Weak<Document>,
    generation: u64,
    epoch: u64,
    path: Option<PathBuf>,
    track: rizz_core::TrackId,
    preset: &'static str,
}

impl PendingForge {
    fn current(&self, session: &Session) -> bool {
        self.epoch == session.studio_epoch()
            && Some(self.generation) == session.edit_generation()
            && self.path.as_deref() == session.project_path()
            && self.original.ptr_eq(&Arc::downgrade(session.document()))
            && session.document().track(self.track).is_some()
    }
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

fn create(root: PathBuf, cli: PathBuf, style: crate::Starter) -> Result<PathBuf, String> {
    if !cli.is_file() {
        return Err("Install rizzdaw-cli beside the app to create a style song".into());
    }
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let folder = root.join(format!("{} {}", style.title(), uuid::Uuid::new_v4()));
    let status = std::process::Command::new(cli)
        .args(style.command())
        .arg(&folder)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    let path = folder.join("Song.rizz");
    if !status.success() || !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err(format!("Unable to create {}", style.title()));
    }
    Ok(path)
}

impl RizzApp {
    /// Drain once after `library_actions`. This requests a draft only; the
    /// Forge editor owns verified admission, rendering and publication.
    pub fn take_forge_preset(&mut self) -> Option<(rizz_core::TrackId, &'static str)> {
        let request = self.files.forge.take()?;
        (request.current(&self.session) && self.forge_browser_ready())
            .then_some((request.track, request.preset))
    }

    fn forge_browser_ready(&self) -> bool {
        !self.session.read_only()
            && !self.session.is_saving()
            && !self.session.media.importing()
            && self.session.recovery_path().is_none()
            && self.files.style.is_none()
    }

    /// Drain once after the workspace paints. A locked frame discards input
    /// and postpones opening generated projects until the next safe frame.
    pub fn library_actions(&mut self, ctx: &egui::Context, blocked: bool) {
        let action = LibraryMailbox::take(ctx);
        let midi = MidiPlacement::take(ctx);
        let escape = self.files.escape_pressed(ctx);
        let cancel_drag = || {
            if egui::DragAndDrop::payload::<MidiSource>(ctx).is_some() {
                egui::DragAndDrop::clear_payload(ctx);
            }
        };
        if escape {
            cancel_drag();
        }
        let superseded = action.is_some() || midi.is_some() || escape;
        if superseded || self.files.style.is_some() {
            self.windows.forge.cancel_requested();
        }
        if superseded
            || self
                .files
                .forge
                .as_ref()
                .is_some_and(|p| !p.current(&self.session))
        {
            self.files.forge = None;
        }
        let epoch = self.session.studio_epoch();
        if self
            .files
            .epoch
            .replace(epoch)
            .is_some_and(|previous| previous != epoch)
        {
            self.files.forge = None;
            self.files.stop();
            self.files.view.wave = None;
            cancel_drag();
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
            cancel_drag();
            self.files.forge = None;
            self.windows.forge.cancel_requested();
            return;
        }
        if let Some(placement) = midi {
            if !escape
                && action.is_none()
                && let Err(error) = self.browser_midi(ctx, placement)
            {
                self.shell.toasts_mut().push(Kind::Error, error);
            }
            return;
        }
        // The projected device order can change while the workspace handles
        // input. Reuse the pre-paint document stamp, even for an end drop
        // where an equal-length reorder would leave the anchor unchanged.
        if let Some(drop) = action
            && matches!(drop.target, LibraryTarget::Slot(..))
            && self
                .files
                .view
                .queue_activation(drop)
                .and_then(|queued| queued.resolve(epoch, self.session.edit_generation()))
                .is_none()
        {
            self.shell
                .toasts_mut()
                .push(Kind::Error, "Project changed; drop again");
            return;
        }
        if let Some(LibraryAction {
            kind: SoundKind::MusicRack(_) | SoundKind::Forge(_),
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

    fn browser_midi(
        &mut self,
        ctx: &egui::Context,
        placement: MidiPlacement,
    ) -> Result<(), String> {
        let MidiPlacement {
            source,
            destination,
        } = placement;
        let (target, tick) = match destination {
            MidiDestination::NewTrack => (None, None),
            MidiDestination::Selected(None) => {
                return Err("Select a destination track or use + to create one".into());
            }
            MidiDestination::Selected(Some(id)) => {
                if self.session.selection().track != Some(id) {
                    return Err("MIDI selection changed. Try again.".into());
                }
                (Some(id), None)
            }
            MidiDestination::Lane(id, at) => (Some(id), Some(at)),
            MidiDestination::Conflict => return Err("Choose one MIDI destination at a time".into()),
        };
        if source.epoch != self.session.studio_epoch()
            || Some(source.generation) != self.session.edit_generation()
            || !source
                .catalog
                .ptr_eq(&Arc::downgrade(&self.files.view.samples))
            || !self
                .files
                .view
                .samples
                .iter()
                .any(|item| item.kind == SoundKind::Midi && item.path == source.path)
        {
            return Err("MIDI source or destination changed. Try again.".into());
        }
        if target.is_some_and(|id| self.session.rack_draft_pending(ctx, id)) {
            return Err("Apply or revert the pending rack draft first".into());
        }
        let at = tick.unwrap_or_else(|| crate::studio::cursor(&self.session));
        self.files.stop();
        self.files
            .place_midi(&mut self.session, &source.path, at, target)
    }

    fn dispatch_library(&mut self, action: Option<LibraryAction>) -> Result<(), String> {
        if let Some(pending) = &self.files.style {
            let result = pending.result.try_recv();
            if !matches!(result, Err(mpsc::TryRecvError::Empty)) {
                let id = pending.id;
                let same = Arc::ptr_eq(&pending.original, self.session.document())
                    && pending.epoch == self.session.studio_epoch()
                    && pending.generation == self.session.edit_generation()
                    && pending.path.as_deref() == self.session.project_path();
                self.files.style = None;
                let path = result.map_err(|_| "Style worker interrupted")??;
                if !same
                    || clean(&self.session).is_err()
                    || action.is_some()
                    || self.windows.forge.guard_replacement(&self.session).is_err()
                {
                    return Err(format!(
                        "Project changed; open the new song manually: {}",
                        path.display()
                    ));
                }
                self.session.open(path)?;
                self.remember_native(SoundKind::Style(id));
                return Ok(());
            }
        }
        let Some(LibraryAction { kind, target }) = action else {
            return Ok(());
        };
        self.files.forge = None;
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
                let SoundKind::Style(id) = kind else {
                    return Err("Unknown style".into());
                };
                let style = crate::Starter::lookup(id).ok_or("Unknown style")?;
                self.windows.forge.guard_replacement(&self.session)?;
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
                    let _ = send.send(create(root, cli, style));
                });
                self.files.style = Some(PendingStyle {
                    id,
                    epoch: self.session.studio_epoch(),
                    generation: self.session.edit_generation(),
                    path: self.session.project_path().map(PathBuf::from),
                    original: self.session.document().clone(),
                    result,
                });
                return Ok(());
            }
        };
        match (kind, target, slot) {
            (SoundKind::Forge(name), DeviceTarget::Track(id), None) => {
                if !self.forge_browser_ready() {
                    return Err("Finish pending work before opening Forge".into());
                }
                if !self.files.view.samples.iter().any(|s| s.kind == kind)
                    || rizz_dsp::forge::presets::find(name).is_none()
                {
                    return Err("Forge preset no longer in catalog".into());
                }
                let doc = self.session.document();
                let track = doc.track(id).ok_or("Missing Forge destination track")?;
                rizz_engine::freeze::ensure_editable(track)?;
                if let Some(raw) = track.passthrough().as_json() {
                    let fields: serde_json::Value =
                        serde_json::from_str(raw).map_err(|_| "Unreadable track metadata")?;
                    if fields.get("org.rizzdaw.forge").is_some() {
                        return Err(
                            "Open the verified Forge project before editing this track".into()
                        );
                    }
                }
                self.files.forge = Some(PendingForge {
                    original: Arc::downgrade(doc),
                    generation: self
                        .session
                        .edit_generation()
                        .ok_or("Finish the current edit before opening Forge")?,
                    epoch: self.session.studio_epoch(),
                    path: self.session.project_path().map(ToOwned::to_owned),
                    track: id,
                    preset: name,
                });
                // The panel still has to admit the track and load the preset.
                return Ok(());
            }
            (SoundKind::Forge(_), _, _) => return Err("Drop Forge presets onto a track".into()),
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

    pub(in crate::app) fn remember_native(&mut self, kind: SoundKind) {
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
