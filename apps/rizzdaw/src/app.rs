//! Shared native and egui_kittest entry point.
use std::path::{Path, PathBuf};
use std::time::Instant;

mod comp;
mod inspector;
mod library;
mod mixer;
mod previews;
mod sample_drop;
mod trusted;
mod workspace;

use crate::canvas::Canvas;
use crate::coach::Coach;
use crate::link::Link;
use crate::studio::{Studio, Tab};
use crate::windows::Windows;
use crate::{AppOptions, AppPaths, SaveKind, Session};
use rizz_core::edit::{DeviceTarget, EditCommand};
use rizz_core::{ConstantTempoMap, DeviceKind, Rgb, Samples, TimeMap, TrackId};
use rizz_ui::RizzUi;
use rizz_ui::app_shell::Workspace;
use rizz_ui::app_shell::detached::{DetachedPreferences, Display};
use rizz_ui::app_shell::dialogs::GuardedAction;
use rizz_ui::app_shell::docks::{DockAction, DockInput, LibraryView};
use rizz_ui::app_shell::layout::BrowserTab;
use rizz_ui::app_shell::transport::AppMenu;
use rizz_ui::keymap::CommandId;
use rizz_ui::model::{ModelAction, Selection, UiModel};
use rizz_ui::toasts::Kind;
use rizz_ui::views::devices::{DeviceCardData, DeviceChainData, DevicePickerEntry};

pub struct RizzApp {
    pub(crate) link: Link,
    pub shell: RizzUi,
    pub session: Session,
    windows: Windows,
    previews: previews::Cache,
    studio: Studio,
    host: workspace::Host,
    canvas: Canvas,
    ideas: Option<Coach>,
    after_save: Option<GuardedAction>,
    files: library::Library,
    trusted: trusted::Opener,
    takes: comp::Preview,
    fx_copy: Option<rizzdaw_cli::chains::Chain>,
    last_display_scan: Option<Instant>,
}

impl RizzApp {
    pub fn new(ctx: &egui::Context, options: AppOptions) -> Result<Self, String> {
        let mut session = Session::new(&options)?;
        let mut shell = RizzUi::with_layout(ctx, session.settings.layout.clone());
        shell.dev_tools |= options.dev_gallery;
        shell.show_gallery = options.dev_gallery;
        shell.arrange.skip_welcome = options.no_start_dialog || options.project.is_some();
        shell.enable_app_menu();
        shell.set_detached_preferences(load_detached_preferences(&session.paths));
        let mut files = library::Library::new(session.settings.browser_dir.as_deref());
        files.view.favorites = session.settings.sound_favorites.clone().into();
        let mut recent = Vec::new();
        for path in &session.settings.sound_recent {
            if !path.is_empty() && !recent.contains(path) {
                recent.push(path.clone());
                if recent.len() == 64 {
                    break;
                }
            }
        }
        files.view.recent = recent.into();
        let mut studio = Studio::default();
        studio.poll(&mut session);
        Ok(Self {
            link: Link::default(),
            previews: previews::Cache::default(),
            studio,
            host: workspace::Host::default(),
            canvas: Canvas::default(),
            ideas: None,
            shell,
            session,
            windows: Windows::default(),
            after_save: None,
            files,
            trusted: Default::default(),
            takes: Default::default(),
            fx_copy: None,
            last_display_scan: None,
        })
    }

    /// Harness constructor: the same engine, null driver and real UI, using
    /// an isolated profile. Call `ui` with egui's root Ui on every frame.
    pub fn null_audio(ctx: &egui::Context, profile: impl AsRef<Path>) -> Result<Self, String> {
        Self::new(
            ctx,
            AppOptions {
                null_audio: true,
                paths: Some(AppPaths::under(profile)),
                ..Default::default()
            },
        )
    }

    fn in_arrangement(&self) -> bool {
        !self.studio.exclusive()
            && (!self.canvas.visible() || self.canvas.floating())
            && self.ideas.is_none()
            && !self.link.dialog_open()
    }

    pub fn command(&mut self, id: CommandId) {
        if self.in_arrangement() {
            self.shell.command(id, &mut self.session);
            self.shell.finish_mixer_transition(&mut self.session, false);
        }
    }

    pub fn open_wav_export(&mut self) {
        self.windows.export.open(&self.session);
    }

    fn stop_for_comparison(&mut self) {
        // Includes pending browser decodes and a draining take player.
        self.files.stop();
        self.takes = Default::default();
        if self.in_arrangement() {
            self.studio.stop_for_comparison();
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // Capture before banners, shortcuts or a drag target can consume Escape.
        self.files.capture_escape(&ctx);
        if !self.in_arrangement() || self.files.escape_pressed(&ctx) || !ctx.input(|i| i.focused) {
            self.windows.forge.cancel_requested();
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.link.disconnect();
        }
        self.link.banner(ui, &mut self.session);
        if self.link.preparing_preview() {
            // A new local preview action later in this pass takes priority.
            self.stop_for_comparison();
        }
        let was_available = self.link_available();
        // begin_frame can commit an already completed pattern render.
        self.files.guard_midi_publication(&ctx, &self.session);
        if let Err(e) = self.session.begin_frame() {
            self.windows.error = Some(e);
            self.after_save = None;
        }
        if let Err(error) = self.files.poll_midi(&ctx, self.session.studio_epoch()) {
            self.shell.toasts_mut().push(Kind::Info, error);
        }
        self.studio.poll(&mut self.session);
        for path in self.session.media.accepted_browser_audio.drain(..) {
            self.files.remember(&path);
        }
        for path in self.studio.take_browser_loads().into_iter().flatten() {
            if let Some(key) = path.to_str() {
                self.files.remember(key);
            }
        }
        self.shell.arrange.auditioning = self.takes.poll(
            &ctx,
            &self.session,
            self.in_arrangement() && !self.studio.record_panel_open(),
        );
        if self.in_arrangement()
            && !self.session.is_saving()
            && let Some(action) = self.after_save.take()
        {
            self.shell.resume_after_save(action, &mut self.session);
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            if let Err(message) = self.guard_close() {
                self.shell.toasts_mut().push(Kind::Error, message);
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else if !self.in_arrangement() || self.session.is_saving() {
                self.shell.revoke_close();
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else if !self.shell.request_close(&self.session) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else {
                // Nothing may create a new draft or change the document
                // after the last close check in this frame.
                if let Err(e) = self.session.end_frame() {
                    self.shell.revoke_close();
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    self.windows.error = Some(e);
                }
                return;
            }
        }
        for message in self.session.notices.drain(..) {
            self.shell.toasts_mut().push(Kind::Info, message);
        }
        let map_was_open = self.canvas.visible();
        let ideas_were_open = self.ideas.is_some();
        let link_was_open = self.link.dialog_open();
        let studio_was_open = self.studio.visible();
        if link_was_open || ideas_were_open || (map_was_open && !self.canvas.floating()) {
            let detached = self.shell.mixer_window_detached();
            self.shell.show_locked_mixer(&ctx, &mut self.session);
            if detached && !self.shell.mixer_window_detached() && studio_was_open {
                self.shell.layout.studio_floating = true;
            }
        }
        if self.link.dialog_open() {
            self.link.show(&ctx, &self.session);
        } else if let Some(ideas) = &mut self.ideas {
            if ideas.show(&ctx, &mut self.session) {
                self.ideas = None;
            }
        } else if map_was_open && !self.canvas.floating() {
            self.canvas.ui(ui, &mut self.session);
        } else if self.canvas.floating() && !self.studio.exclusive() {
            let focused = self.canvas.owns_keyboard(&ctx);
            self.canvas.ui(ui, &mut self.session);
            workspace::scoped_keys(&ctx, !focused, || self.workspace(ui));
        } else {
            self.workspace(ui);
        }
        self.studio
            .resume_audition(&mut self.session, || self.link.cancel_preview());
        self.studio.guard_meter(
            &self.session,
            self.in_arrangement() && ctx.input(|i| i.focused),
        );
        if map_was_open != self.canvas.visible()
            || ideas_were_open != self.ideas.is_some()
            || link_was_open != self.link.dialog_open()
            || studio_was_open != self.studio.visible()
        {
            self.studio.set_editor_focus(false);
            // A text field in the outgoing view must not swallow the next
            // key, even when a palette command opened the tool.
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
            ctx.request_repaint();
        }
        let browsing = self.in_arrangement()
            && !self.studio.record_panel_open()
            && !self.shell.unsaved_dialog_open()
            && self.shell.layout.browser_open
            && self.shell.layout.browser_tab == BrowserTab::Files;
        if let Err(error) = self.files.poll(&ctx, self.session.audio.null, browsing) {
            self.shell.toasts_mut().push(Kind::Info, error);
        }
        if self.session.settings.sound_recent != *self.files.view.recent {
            self.session
                .settings
                .sound_recent
                .clone_from(&self.files.view.recent);
        }
        self.poll_trusted_picker(&ctx);
        let available = was_available && self.link_available();
        self.link.poll(&ctx, &mut self.session, available);
        let start = Instant::now();
        if let Err(e) = self.session.end_frame() {
            self.windows.error = Some(e);
        }
        if (self.session.busy() && !self.session.waiting_on_plugins())
            || start.elapsed().as_millis() > 0
        {
            ctx.request_repaint();
        }
        ctx.request_repaint_after(self.session.poll_interval());
        self.persist_detached_preferences();
    }

    fn persist_detached_preferences(&mut self) {
        if let Some(prefs) = self.shell.take_detached_preferences_update() {
            save_detached_preferences(&self.session.paths, &prefs);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn sync_detached_displays(&mut self, frame: &eframe::Frame) {
        if !self.shell.mixer_window_detached() {
            self.last_display_scan = None;
            return;
        }
        if self
            .last_display_scan
            .is_some_and(|last| last.elapsed().as_secs() < 2)
        {
            return;
        }
        let Some(window) = frame.winit_window() else {
            return;
        };
        self.last_display_scan = Some(Instant::now());
        #[cfg(windows)]
        let work_areas = windows_work_areas();
        let displays: Vec<Display> = window
            .available_monitors()
            .map(|monitor| {
                let position = monitor.position();
                let size = monitor.size();
                let bounds = [
                    position.x as f32,
                    position.y as f32,
                    size.width as f32,
                    size.height as f32,
                ];
                let name = monitor.name();
                #[cfg(windows)]
                let work = work_areas
                    .iter()
                    .find(|(monitor, _)| *monitor == bounds)
                    .map_or(bounds, |(_, work)| *work);
                #[cfg(not(windows))]
                let work = bounds;
                Display {
                    name,
                    bounds,
                    work,
                    scale: monitor.scale_factor() as f32,
                }
            })
            .collect();
        let root_display = window.current_monitor().and_then(|monitor| {
            let position = monitor.position();
            let size = monitor.size();
            let bounds = [
                position.x as f32,
                position.y as f32,
                size.width as f32,
                size.height as f32,
            ];
            displays
                .iter()
                .position(|display| (0..4).all(|i| (display.bounds[i] - bounds[i]).abs() <= 0.5))
        });
        self.shell
            .set_detached_displays(displays, root_display, window.outer_position().is_ok());
    }

    fn link_available(&self) -> bool {
        !self.trusted.pending() && self.project_ready()
    }

    pub(crate) fn guard_replacement(&self) -> Result<(), String> {
        self.windows.forge.guard_replacement(&self.session)
    }

    fn guard_close(&mut self) -> Result<(), String> {
        self.guard_replacement()
            .inspect_err(|_| self.shell.revoke_close())
    }

    /// Welcome receives demo and generated paths asynchronously. Check the
    /// current local draft as well as the session before installing a song.
    pub fn open_welcome_project(&mut self, path: PathBuf) -> Result<(), String> {
        self.guard_replacement()?;
        self.session.open(path)
    }

    fn project_ready(&self) -> bool {
        self.in_arrangement()
            && !self.canvas.visible()
            && !self.studio.record_panel_open()
            && !self.shell.palette_open()
            && !self.shell.unsaved_dialog_open()
            && !self.shell.show_shortcuts
            && !self.shell.show_about
            && !self.shell.show_gallery
            && !self.windows.plugins
            && !self.windows.workbench.open
            && self.windows.error.is_none()
            && self.after_save.is_none()
            && self.session.requests.is_empty()
            && self.session.recovery_path().is_none()
            && self.session.media.missing.is_empty()
    }

    fn arrangement(&mut self, ui: &mut egui::Ui, workspace: Workspace) {
        let ctx = ui.ctx().clone();
        let guard = self.shell.pending_guard();
        self.shell.arrange.previews = self.previews.get(self.session.document());
        self.shell.arrange.take = self.studio.take_view(&self.session);
        self.shell.arrange.show_arm = true;
        self.shell.arrange.input_peaks = self.studio.input_peaks();
        self.shell.active_studio = self.studio.active_tab().map(|tab| match tab {
            Tab::Midi => CommandId::MidiStudio,
            Tab::Drums => CommandId::Drums,
            Tab::Sampler => CommandId::Sampler,
            Tab::Record => CommandId::Record,
        });
        self.files.view.null_audio = self.session.audio.null;
        self.files.view.midi_context = self.session.edit_generation().map(|generation| {
            (
                self.session.studio_epoch(),
                generation,
                self.session.selection().track,
            )
        });
        let tempo = self.session.document().tempo().get();
        if self.files.view.tempo != tempo {
            self.files.stop();
            self.files.view.tempo = tempo;
        }
        if self.session.plugins.take_routing_change() {
            self.shell.project_mixer_strips(None, Vec::new);
        }
        self.shell
            .project_mixer_strips(self.session.edit_generation(), || {
                self.session.mixer_strips()
            });
        self.shell
            .project_mixer_routes(self.session.document(), mixer::read);
        let input = dock_input(&self.session, self.files.view.clone());
        let audio = &mut self.session.audio;
        let status = audio.status();
        let playing =
            status.playing && !status.fault_reset && audio.plan.is_some() && !audio.rebuild;
        self.shell
            .project_bass_readings(audio.bass.poll(&input.chain.devices, playing));
        self.shell.project_docks(input);
        if !workspace.locked {
            self.windows.audio_banner(ui, &mut self.session);
        }
        let detached = self.shell.mixer_window_detached();
        self.inspect_workspace(ui, workspace);
        // The selector can change after this frame's worker poll.
        self.files.sync_tonic(&ctx);
        self.library_actions(&ctx, workspace.locked || workspace.host_blocked);
        if let Some((owner, preset)) = self.take_forge_preset() {
            self.windows
                .forge
                .choose_preset(&self.session, owner, preset);
            ctx.request_repaint();
        }
        self.shell
            .finish_mixer_transition(&mut self.session, workspace.locked);
        if detached && !self.shell.mixer_window_detached() && workspace.replace_dock {
            self.shell.layout.studio_floating = true;
        }
        if let Some(edit) = self.shell.take_mixer_edit()
            && !workspace.locked
            && let Err(error) = mixer::apply(&mut self.session, edit)
        {
            self.shell.toasts_mut().push(Kind::Error, error);
        }
        self.session.settings.layout = self.shell.layout.clone();
        if workspace.locked {
            self.shell.arrange.audition = None;
            self.shell.arrange.record_here = None;
            self.shell.arrange.toggle_arm = None;
            self.shell.arrange.stretch = None;
            return;
        }
        if let Some(request) = self.shell.arrange.stretch.take() {
            match self.session.stretch(request) {
                Ok(()) => self
                    .shell
                    .toasts_mut()
                    .push(Kind::Info, "Rendering audio clip…"),
                Err(e) => self.windows.error = Some(e),
            }
        }
        if let Some((id, at)) = self.shell.arrange.audition.take() {
            self.link.cancel_preview();
            self.files.stop();
            if self.studio.record_panel_open() {
                self.shell
                    .toasts_mut()
                    .push(Kind::Info, "Close Record to audition takes");
            } else if let Err(error) = self.takes.toggle(&self.session, id, at) {
                self.shell.toasts_mut().push(Kind::Info, error);
            }
            ctx.request_repaint();
        }
        if let Some(track) = self.shell.arrange.toggle_arm.take() {
            self.files.stop();
            self.studio.toggle_arm(&mut self.session, track);
            self.host.focus();
            ctx.request_repaint();
        }
        if let Some(target) = self.shell.arrange.record_here.take() {
            self.files.stop();
            self.studio.arm_take(&mut self.session, Some(target));
            self.host.focus();
            ctx.request_repaint();
        }
        if let Err(e) = self.actions(guard) {
            self.windows.error = Some(e);
        }
        if self.shell.take_close_confirmed() {
            if let Err(message) = self.guard_close() {
                self.shell.toasts_mut().push(Kind::Error, message);
            } else {
                self.link.disconnect();
                self.session.discard_on_close();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
        }
        self.windows.show(&ctx, &mut self.session);
        if let Some(name) = self.windows.forge.take_loaded() {
            self.remember_native(rizz_ui::app_shell::docks::SoundKind::Forge(name));
        }
    }

    fn actions(&mut self, guard: Option<GuardedAction>) -> Result<(), String> {
        for action in std::mem::take(&mut self.session.requests) {
            // Normalize before replacement checks. Only the origin of the
            // successful-use receipt differs from a palette project open.
            let (action, browser_song) = match action {
                ModelAction::OpenBrowserSong(path) => (ModelAction::OpenRecent(path), true),
                other => (other, false),
            };
            if matches!(
                &action,
                ModelAction::Command(CommandId::NewProject | CommandId::OpenProject)
                    | ModelAction::OpenRecent(_)
            ) {
                self.guard_replacement()?;
            }
            match action {
                ModelAction::Command(CommandId::NewProject) => self.session.new_confirmed()?,
                ModelAction::Command(CommandId::OpenProject) => {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Project", &["rizz", "json"])
                        .pick_file()
                    {
                        self.session.open_confirmed(&path)?;
                    }
                }
                ModelAction::OpenRecent(path) => {
                    self.files.stop();
                    self.session.open_confirmed(Path::new(&path))?;
                    if browser_song {
                        self.files.remember(&path);
                        self.session
                            .settings
                            .sound_recent
                            .clone_from(&self.files.view.recent);
                    }
                }
                ModelAction::Command(CommandId::Save | CommandId::SaveAs) => {
                    let path = if matches!(action, ModelAction::Command(CommandId::Save)) {
                        self.session.save_target().map(Path::to_owned)
                    } else {
                        None
                    };
                    if let Some(path) = path.or_else(|| {
                        save_dialog(false, save_dialog_default(self.session.project_path()))
                    }) {
                        self.session.save_as(path)?;
                        self.after_save = guard.clone();
                    }
                }
                ModelAction::Command(CommandId::ImportAudio) => {
                    if let Some(paths) = rfd::FileDialog::new()
                        .add_filter("Audio", &["wav", "flac", "ogg", "mp3"])
                        .pick_files()
                    {
                        self.session.apply(ModelAction::ImportFiles {
                            paths,
                            track: self.session.selection().track,
                            at_ticks: 0,
                        })?;
                    }
                }
                _ => (),
            }
        }
        for action in self.shell.take_dock_actions() {
            match action {
                DockAction::Insert(name) => {
                    self.session.apply(ModelAction::InsertDevice(name))?;
                }
                DockAction::ChooseFolder => {
                    self.files.stop();
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.files.refresh(Some(&dir));
                        self.session.settings.browser_dir = Some(dir);
                    }
                }
                DockAction::RefreshFolder => {
                    self.files
                        .refresh(self.session.settings.browser_dir.as_deref());
                }
                DockAction::Favorite(path) => {
                    self.files.favorite(path);
                    self.session
                        .settings
                        .sound_favorites
                        .clone_from(&self.files.view.favorites);
                }
                DockAction::SyncLoops(enabled) => {
                    self.files.stop();
                    self.files.view.sync = enabled;
                }
                DockAction::OpenSong(path) => {
                    self.files.stop();
                    self.shell.open_song(path, &mut self.session);
                }
                DockAction::LoadKit(path) => {
                    self.files.stop();
                    self.studio.load_kit(&self.session, Path::new(&path))?;
                    self.host.focus();
                    self.files.remember(&path);
                }
                DockAction::Preview(path) | DockAction::InspectSound(path) => {
                    self.link.cancel_preview();
                    self.files.preview(path, self.session.audio.null);
                }
                DockAction::StopPreview => self.files.stop(),
                DockAction::LoadSampler(path) => self.load_sampler(path.into(), true),
                DockAction::ExternalSampler(path) => self.load_sampler(path.into(), false),
                DockAction::AddSample(path) => {
                    self.files.stop();
                    let engine = self.session.engine();
                    let map =
                        ConstantTempoMap::new(self.session.document().tempo(), engine.sample_rate)
                            .map_err(|e| e.to_string())?;
                    let at_ticks = map
                        .samples_to_ticks(Samples(engine.position_samples))
                        .get()
                        .max(0);
                    self.session.apply(ModelAction::ImportBrowserAudio {
                        path,
                        track: self.session.selection().track,
                        at_ticks,
                    })?;
                }
                DockAction::Chain(cmd) => self.session.fx_chain(cmd, &mut self.fx_copy)?,
                DockAction::PluginControls => self.windows.plugins = true,
                DockAction::Presets(_) => self.windows.plugins = true,
            }
            self.session
                .settings
                .sound_recent
                .clone_from(&self.files.view.recent);
        }
        if let Some(action) = self.shell.take_app_menu() {
            match action {
                AppMenu::OpenTrustedForge => self.pick_trusted_project()?,
                AppMenu::Forge => self.windows.forge.open = true,
                AppMenu::MidiStudio => self.studio.switch(Some(Tab::Midi)),
                AppMenu::Drums => self.studio.switch(Some(Tab::Drums)),
                AppMenu::FollowClip(id) => {
                    if self.session.selection().clips == [id] {
                        self.files.stop();
                        self.studio.follow_clip(&mut self.session);
                    }
                }
                AppMenu::Sampler => self.studio.switch(Some(Tab::Sampler)),
                AppMenu::Record => {
                    self.files.stop();
                    self.studio.arm_take(&mut self.session, None);
                }
                AppMenu::Ideas => self.ideas = Some(Coach::open(&self.session)),
                AppMenu::AgentLink => self.link.open(),
                AppMenu::MixMap => {
                    self.files.stop();
                    self.canvas.open();
                }
                AppMenu::Settings => self.windows.settings(&self.session),
                AppMenu::ExportWav => self.open_wav_export(),
                AppMenu::Plugins => self.windows.plugins = true,
                AppMenu::Workbench => self.windows.workbench.open = true,
                AppMenu::AddTrack => {
                    let n = self.session.doc().tracks.len();
                    let id = TrackId::new();
                    let [r, g, b, _] = rizz_ui::theme::track_color(n).to_array();
                    self.session
                        .apply(ModelAction::Edit(EditCommand::AddTrack {
                            id,
                            index: None,
                            name: format!("Audio {}", n + 1),
                            color: Rgb { r, g, b },
                        }))?;
                    self.session.apply(ModelAction::Select(Selection {
                        track: Some(id),
                        clips: vec![],
                    }))?;
                }
                AppMenu::Collect | AppMenu::Export => {
                    let json = matches!(action, AppMenu::Export);
                    if let Some(path) =
                        save_dialog(json, save_dialog_default(self.session.project_path()))
                    {
                        self.session.save(
                            if json {
                                SaveKind::Json
                            } else {
                                SaveKind::Collect
                            },
                            path,
                        )?;
                    }
                }
            }
            if matches!(
                action,
                AppMenu::MidiStudio | AppMenu::Sampler | AppMenu::Record | AppMenu::Drums
            ) {
                self.host.focus();
            }
        }
        Ok(())
    }
}

impl eframe::App for RizzApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if let Some(t) = frame.info().cpu_usage {
            self.shell.record_frame_time(t);
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.sync_detached_displays(frame);
        self.ui(ui);
    }
}

impl Drop for RizzApp {
    fn drop(&mut self) {
        if let Some(prefs) = self.shell.flush_detached_preferences() {
            save_detached_preferences(&self.session.paths, &prefs);
        }
    }
}

fn detached_preferences_path(paths: &AppPaths) -> PathBuf {
    paths.local.join("detached-windows.json")
}

fn load_detached_preferences(paths: &AppPaths) -> DetachedPreferences {
    let mut prefs: DetachedPreferences = std::fs::read(detached_preferences_path(paths))
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default();
    prefs.sanitize();
    prefs
}

fn save_detached_preferences(paths: &AppPaths, prefs: &DetachedPreferences) {
    let path = detached_preferences_path(paths);
    if let Some(parent) = path.parent()
        && let Err(error) = std::fs::create_dir_all(parent)
    {
        tracing::warn!("Cannot create {}: {error}", parent.display());
        return;
    }
    let Ok(json) = serde_json::to_vec_pretty(prefs) else {
        return;
    };
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    if let Err(error) = std::fs::write(&temp, json).and_then(|()| std::fs::rename(&temp, &path)) {
        let _ = std::fs::remove_file(&temp);
        tracing::warn!("Cannot save detached window settings: {error}");
    }
}

#[cfg(windows)]
fn windows_work_areas() -> Vec<([f32; 4], [f32; 4])> {
    use std::ffi::c_void;

    #[derive(Default)]
    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        monitor: Rect,
        work: Rect,
        flags: u32,
    }
    type EnumProc = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut Rect, isize) -> i32;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumDisplayMonitors(
            hdc: *mut c_void,
            clip: *mut Rect,
            proc_: EnumProc,
            data: isize,
        ) -> i32;
        fn GetMonitorInfoW(hmon: *mut c_void, info: *mut MonitorInfo) -> i32;
    }
    unsafe extern "system" fn collect(
        hmon: *mut c_void,
        _hdc: *mut c_void,
        _rect: *mut Rect,
        data: isize,
    ) -> i32 {
        // SAFETY: EnumDisplayMonitors invokes this callback synchronously,
        // with the exclusive Vec pointer below and a live HMONITOR.
        let out = unsafe { &mut *(data as *mut Vec<([f32; 4], [f32; 4])>) };
        let mut info = MonitorInfo {
            cb_size: std::mem::size_of::<MonitorInfo>() as u32,
            monitor: Rect::default(),
            work: Rect::default(),
            flags: 0,
        };
        if unsafe { GetMonitorInfoW(hmon, &mut info) } != 0 {
            let rect = |r: &Rect| {
                [
                    r.left as f32,
                    r.top as f32,
                    (r.right - r.left) as f32,
                    (r.bottom - r.top) as f32,
                ]
            };
            out.push((rect(&info.monitor), rect(&info.work)));
        }
        1
    }
    let mut out = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            collect,
            &mut out as *mut _ as isize,
        );
    }
    out
}

fn save_dialog(json: bool, default: Option<String>) -> Option<PathBuf> {
    let ext = if json { "rizz.json" } else { "rizz" };
    let name = default.unwrap_or_else(|| "Untitled".into());
    rfd::FileDialog::new()
        .set_title(if json { "Export JSON" } else { "Save project" })
        .set_file_name(format!("{name}.{ext}"))
        .add_filter("RizzDAW", &[ext])
        .save_file()
        .map(|p| project_save_path(p, ext, json))
}

/// Suggests the current file stem when re-saving an opened project.
fn save_dialog_default(source: Option<&Path>) -> Option<String> {
    let stem = source?.file_stem()?.to_string_lossy().into_owned();
    // A `.rizz.json` source reports `x.rizz` as its stem; suggest `x` instead.
    Some(stem.strip_suffix(".rizz").unwrap_or(&stem).to_owned())
}

/// Keeps the container format and the file extension in agreement: a project
/// save is always the compressed `.rizz` container, so a typed `.json` suffix
/// (the debug-export extension) is rewritten instead of mislabelling the
/// bytes and producing a source that Ctrl+S can never adopt.
fn project_save_path(path: PathBuf, ext: &str, json: bool) -> PathBuf {
    if json {
        return if path.extension().is_some() {
            path
        } else {
            path.with_extension(ext)
        };
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = name
        .strip_suffix(".rizz.json")
        .or_else(|| name.strip_suffix(".json"));
    let path = match stem {
        Some(stem) => path.with_file_name(format!("{stem}.rizz")),
        None => path,
    };
    if path.extension().is_some() {
        path
    } else {
        path.with_extension(ext)
    }
}

fn dock_input(model: &Session, files: LibraryView) -> DockInput {
    let doc = model.document();
    let selected = model.selection().track;
    let (target, owner, slots) =
        if let Some(track) = doc.tracks().iter().find(|t| Some(t.id()) == selected) {
            (
                DeviceTarget::Track(track.id()),
                track.name(),
                track.devices(),
            )
        } else {
            (DeviceTarget::Master, "Master", doc.master().devices())
        };
    let plan = model.audio.plan.as_deref();
    let playing = model.audio.status().playing;
    // Keep the original three devices and scanned plugins at the top of
    // the insertion menu. The sidebar lists every native effect by name.
    let mut available_devices: Vec<_> = rizz_dsp::available_builtins()
        .take(3)
        .map(DevicePickerEntry::builtin)
        .collect();
    let mut plugins = Vec::new();
    for p in model.host().registry().plugins() {
        let name = if p.id.starts_with("vst3:") {
            format!("{} · VST3", p.name)
        } else {
            p.name.clone()
        };
        let insertable = p.is_effect && p.is_supported();
        plugins.push((name.clone(), insertable));
        if insertable {
            available_devices.push(DevicePickerEntry::clap(&p.id, &name));
        }
    }
    available_devices.extend(
        rizz_dsp::available_builtins()
            .skip(3)
            .map(DevicePickerEntry::builtin),
    );
    let devices = slots
        .iter()
        .map(|slot| {
            let id = slot.id();
            let mut card = match slot.kind() {
                DeviceKind::Builtin(kind) => {
                    let values: Vec<_> = slot
                        .params()
                        .iter()
                        .map(|(k, v)| (k.to_owned(), v))
                        .collect();
                    let mut card = DeviceCardData::builtin(id, *kind, &values);
                    if playing {
                        card.key_peak = plan.and_then(|p| p.device_key_peak(id));
                    }
                    if let Some(live) = plan.filter(|p| {
                        !model.audio.rebuild
                            && p.device_param_descs(id) == Some(rizz_dsp::builtin_params(*kind))
                    }) && let Some(block) = live.device_params(id)
                    {
                        for (i, param) in card.params.iter_mut().enumerate() {
                            param.value = block.get(i);
                            if slot.enabled() && live.has_modulation() {
                                param.modulation = live.modulation_range(id, param.desc.key);
                            }
                        }
                    }
                    card
                }
                DeviceKind::Clap {
                    plugin_name,
                    instance,
                    ..
                } => {
                    let (title, plugin_key_refusal) = if model.plugins.failed_restore(*instance) {
                        (format!("Restore failed: {plugin_name}"), None)
                    } else if model.host().is_missing(*instance) {
                        (format!("Missing plugin: {plugin_name}"), None)
                    } else {
                        (
                            plugin_name.clone(),
                            model.audio.plugin_key_refusal(id).map(str::to_owned),
                        )
                    };
                    DeviceCardData {
                        id,
                        type_id: "clap".into(),
                        title,
                        enabled: slot.enabled(),
                        params: vec![],
                        latency_samples: 0,
                        compressor: None,
                        key_peak: None,
                        plugin_key_refusal,
                    }
                }
            };
            card.enabled = slot.enabled();
            card.latency_samples = plan.and_then(|p| p.device_latency(id)).unwrap_or_default();
            if let Some(n) = plan.and_then(|p| p.device_nonfinite_count(id))
                && n != 0
            {
                card.title.push_str(&format!(" · {n} invalid samples"));
            }
            card
        })
        .collect();
    DockInput {
        chain: DeviceChainData {
            target,
            owner_name: Some(owner.into()),
            sample_rate: model.engine().sample_rate,
            devices,
            available_devices,
        },
        files,
        plugins,
        master_latency: plan.map_or(0, |p| p.master_latency()),
    }
}

#[cfg(test)]
mod save_path_tests {
    use super::project_save_path;
    use std::path::PathBuf;

    fn save(name: &str) -> PathBuf {
        project_save_path(PathBuf::from("songs").join(name), "rizz", false)
    }

    #[test]
    fn project_save_rewrites_json_suffix_to_container_extension() {
        assert_eq!(save("take.rizz.json"), PathBuf::from("songs/take.rizz"));
        assert_eq!(save("take.json"), PathBuf::from("songs/take.rizz"));
        assert_eq!(save("take"), PathBuf::from("songs/take.rizz"));
        assert_eq!(save("take.rizz"), PathBuf::from("songs/take.rizz"));
    }

    #[test]
    fn json_export_keeps_the_debug_extension() {
        let p = project_save_path(PathBuf::from("songs/dump"), "rizz.json", true);
        assert_eq!(p, PathBuf::from("songs/dump.rizz.json"));
        let explicit = project_save_path(PathBuf::from("songs/dump.rizz.json"), "rizz.json", true);
        assert_eq!(explicit, PathBuf::from("songs/dump.rizz.json"));
    }

    #[test]
    fn detached_window_preferences_round_trip_through_profile() {
        use super::{load_detached_preferences, save_detached_preferences};
        use crate::AppPaths;
        use rizz_ui::app_shell::detached::{DetachablePanel, DetachedPreferences, PanelPlacement};
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let paths = AppPaths::under(dir.path());
        let mut prefs = DetachedPreferences::default();
        assert!(!prefs.open_mixer_detached_on_launch);
        prefs.open_mixer_detached_on_launch = true;
        prefs.set_placement(
            DetachablePanel::Mixer,
            PanelPlacement {
                origin: Some([-120., 40.]),
                inner_size: [900., 380.],
                scale: 1.5,
                monitor_name: Some("Side".into()),
                monitor_bounds: Some([1920., 0., 2560., 1440.]),
                maximized: true,
                fullscreen: false,
            },
        );
        save_detached_preferences(&paths, &prefs);
        assert_eq!(load_detached_preferences(&paths), prefs);
    }
}

#[cfg(test)]
mod mix_tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};
    use rizzdaw_cli::Staging;

    #[test]
    fn root_error_blocks_focused_mixer_keys_and_fader_from_first_pass() {
        use egui::{Context, Event, Key, Modifiers, RawInput, Rect, ViewportId, pos2, vec2};
        use rizz_ui::app_shell::detached::DetachablePanel::Mixer;
        use std::cell::{Cell, RefCell};
        use std::rc::Rc;

        let dir = Staging::new(&std::env::temp_dir()).unwrap();
        let ctx = Context::default();
        ctx.set_embed_viewports(false);
        ctx.enable_accesskit();
        let mut app = RizzApp::null_audio(&ctx, dir.path()).unwrap();
        app.command(CommandId::ToggleMixerWindow);
        app.session
            .apply(ModelAction::SetMasterVolume(-4.))
            .unwrap();
        let queue = Rc::new(RefCell::new(Vec::new()));
        let events = queue.clone();
        let fader = Rc::new(Cell::new(None));
        let child_fader = fader.clone();
        Context::set_immediate_viewport_renderer(move |ctx, viewport| {
            assert_eq!(viewport.ids.this, Mixer.id());
            let mut raw = RawInput {
                viewport_id: Mixer.id(),
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1440., 360.))),
                focused: true,
                events: events.take(),
                ..Default::default()
            };
            let info = raw.viewports.entry(Mixer.id()).or_default();
            info.parent = Some(ViewportId::ROOT);
            info.focused = Some(true);
            let mut draw = viewport.viewport_ui_cb;
            let mut out = ctx.run_ui(raw, |ui| {
                assert!(ui.input(|i| i.focused && i.viewport().focused == Some(true)));
                draw(ui);
            });
            out.textures_delta.clear();
            let tree = out.platform_output.accesskit_update.unwrap();
            let (_, master) = tree
                .nodes
                .iter()
                .find(|(_, node)| node.label() == Some("Master volume"))
                .expect("master fader in focused mixer");
            let bounds = master.bounds().unwrap();
            child_fader.set(Some(pos2(
                bounds.x0.midpoint(bounds.x1) as f32,
                bounds.y0.midpoint(bounds.y1) as f32,
            )));
        });
        let frame = |app: &mut RizzApp, events| {
            queue.replace(events);
            let raw = RawInput {
                focused: false,
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1440., 900.))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| app.ui(ui));
            out.textures_delta.clear();
            assert!(queue.borrow().is_empty());
        };
        let keys = || {
            [(Key::Z, Modifiers::COMMAND), (Key::Space, Modifiers::NONE)]
                .into_iter()
                .flat_map(|(key, modifiers)| {
                    [true, false].map(|pressed| Event::Key {
                        key,
                        physical_key: None,
                        modifiers,
                        pressed,
                        repeat: false,
                    })
                })
                .collect::<Vec<_>>()
        };
        frame(&mut app, vec![]);
        let start = fader.get().unwrap();
        let drag = |app: &mut RizzApp| {
            // Require the same target for the locked and unlocked gestures.
            assert_eq!(fader.get(), Some(start));
            let end = start + vec2(0., 32.);
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(app, vec![Event::PointerMoved(start)]);
            frame(app, vec![button(start, true)]);
            frame(app, vec![Event::PointerMoved(start + vec2(0., 10.))]);
            frame(app, vec![Event::PointerMoved(end)]);
            frame(app, vec![button(end, false)]);
        };
        let depth = app.session.undo_len();
        app.windows.error = Some("Test host error".into());
        frame(&mut app, keys());
        drag(&mut app);
        assert_eq!(app.session.undo_len(), depth);
        assert_eq!(app.session.doc().master_volume_db, -4.);
        assert!(!app.session.engine().playing);
        app.windows.error = None;
        for _ in 0..3 {
            frame(&mut app, vec![]);
        }
        frame(&mut app, keys());
        assert_eq!(app.session.undo_len(), depth - 1);
        let deadline = Instant::now() + std::time::Duration::from_secs(2);
        while !app.session.engine().playing {
            assert!(Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(3));
            frame(&mut app, vec![]);
        }
        let original = app.session.doc().master_volume_db;
        assert_eq!(original, 0.);
        drag(&mut app);
        assert!(app.session.doc().master_volume_db < original);
        assert_eq!(app.session.undo_len(), depth);
        frame(&mut app, keys());
        assert_eq!(app.session.doc().master_volume_db, original);
        assert_eq!(app.session.undo_len(), depth - 1);
    }

    #[test]
    fn project_menu_opens_production_library_and_keeps_history_clean() {
        let dir = Staging::new(&std::env::temp_dir()).unwrap();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280., 720.))
            .build_ui_state(
                |ui, app: &mut Option<RizzApp>| {
                    app.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), dir.path()).unwrap())
                        .ui(ui);
                },
                None,
            );
        h.run_steps(4);
        h.get_by_label("Project").click();
        h.run_steps(4);
        h.get_by_label("Open trusted Forge project…");
        h.get_by_label("Forge instrument…");
        h.get_by_label("Production tools…").click();
        h.run_steps(5);
        h.get_by_label("Plugin library").click();
        h.run_steps(5);
        h.get_by_label("Chain & presets").click();
        h.run_steps(3);
        h.get_by_label("Empty chain · Insert an effect from Browse.");
        assert!(!h.state().as_ref().unwrap().session.is_dirty());
    }

    #[test]
    fn strip_and_palette_open_exclusive_mix_map() {
        for palette in [false, true] {
            let dir = Staging::new(&std::env::temp_dir()).unwrap();
            let mut h = Harness::builder()
                .with_size(egui::vec2(1280., 720.))
                .build_ui_state(
                    |ui, maybe: &mut Option<RizzApp>| {
                        maybe
                            .get_or_insert_with(|| {
                                RizzApp::null_audio(ui.ctx(), dir.path()).unwrap()
                            })
                            .ui(ui);
                    },
                    None,
                );
            h.run_steps(4);
            if palette {
                h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
                h.run_steps(3);
                h.event(egui::Event::Text("Mix Map".into()));
                h.run_steps(3);
                h.key_press(egui::Key::Enter);
            } else {
                h.get_by_label("Mix Map").click();
            }
            h.run_steps(3);
            let app = h.state_mut().as_mut().unwrap();
            assert!(app.canvas.visible());
            assert!(!app.studio.visible());
            app.command(CommandId::NewProject);
            assert!(app.session.requests.is_empty());
        }
    }
}
