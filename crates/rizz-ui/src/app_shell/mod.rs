//! The main window shell (SPEC §6.3) and the [`RizzUi`] entry point.
//!
//! ```text
//! ┌ transport bar (menus, transport, clock, tempo, CPU, scope, search) ┐
//! ├ banners (device lost, read-only, null audio)                       ┤
//! ├ browser │ ruler / track headers / arrange timeline                 ┤
//! ├ bottom dock: Mixer | Devices (resizable, collapsible, Tab)         ┤
//! └ status line: project • saved dot • rate/buffer • activity          ┘
//! ```
//!
//! **Repaint policy (R-PERF-03).** The shell never requests a continuous
//! repaint. It repaints only on input, while an animation runs (egui's
//! animation manager, the zoom easing, meter decay, toast fades), or while
//! the transport plays.

mod about;
pub mod arrange;
pub(crate) mod control_help;
pub mod detached;
pub mod dialogs;
pub mod docks;
pub mod layout;
pub mod spike;
mod studio;
pub mod transport;

use std::time::Instant;

use egui::{Align2, Color32, Context, Frame, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::dev::DevOverlay;
use crate::dev::gallery::{GalleryState, gallery_ui};
use crate::keymap::{self, COMMANDS, CommandId, Group};
use crate::model::{ModelAction, TransportCmd, UiModel};
use crate::palette::{self, CommandPalette, PaletteItem};
use crate::theme::{self, Icon, PANEL, STROKE, SUCCESS, TEXT, TEXT_DIM, Theme, WARNING};
use crate::toasts::{self, Kind, Toasts};
use arrange::ArrangeView;
use dialogs::{GuardedAction, UnsavedChoice, UnsavedDialog};
use docks::DockState;
pub use layout::LayoutState;
use layout::{BROWSER_WIDTH, DOCK_HEIGHT, DockTab};
use transport::TransportBar;

/// User intents collected while drawing one frame; the shell dispatches them
/// after the views are drawn.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Intents {
    /// Commands (from buttons, menus, palette, shortcuts).
    pub commands: Vec<CommandId>,
    /// Direct model actions (fader moves, seeks, ...).
    pub actions: Vec<ModelAction>,
}

impl Intents {
    /// Queues a command.
    pub fn command(&mut self, id: CommandId) {
        self.commands.push(id);
    }
    /// Queues a model action.
    pub fn action(&mut self, a: ModelAction) {
        self.actions.push(a);
    }
}

/// Height of the status line.
pub const STATUS_HEIGHT: f32 = 26.0;

/// Host-owned presentation and input policy for one frame only.
#[derive(Clone, Copy, Default)]
pub struct Workspace {
    /// A lower editor occupies the dock without changing its saved state.
    pub replace_dock: bool,
    /// Another editor owns shortcuts; the shell still accepts pointer input.
    pub editor_focus: bool,
    /// A root dialog may own input before egui has installed its modal layer.
    pub host_blocked: bool,
    /// A take, worker or nested dialog requires a read-only backdrop.
    pub locked: bool,
}

/// The embeddable RizzDAW UI.
///
/// ```no_run
/// # use rizz_ui::{RizzUi, model::MockModel};
/// # fn demo(ui: &mut egui::Ui, rizz: &mut RizzUi, model: &mut MockModel) {
/// rizz.ui(ui, model); // once per frame, from eframe::App::ui
/// # }
/// ```
pub struct RizzUi {
    /// Persisted layout (save [`LayoutState::to_json`] in the app settings).
    pub layout: LayoutState,
    /// Developer tools (F12 overlay, style gallery): debug builds or
    /// `--dev-gallery` only (§2.3, §6.6).
    pub dev_tools: bool,
    /// Developer overlay state.
    pub dev: DevOverlay,
    /// Arrange view state.
    pub arrange: ArrangeView,
    /// Studio tool currently visible in the host, or `None` when closed.
    pub active_studio: Option<CommandId>,
    /// The arrange rect of the last frame; tests use it to compute
    /// deterministic hit positions inside a full-shell harness.
    #[doc(hidden)]
    pub last_central_rect: egui::Rect,
    transport: TransportBar,
    docks: DockState,
    palette: CommandPalette,
    toasts: Toasts,
    unsaved: UnsavedDialog,
    /// Help → Shortcuts is open.
    pub show_shortcuts: bool,
    /// Help → About RizzDAW is open.
    pub show_about: bool,
    /// The style gallery window is open.
    pub show_gallery: bool,
    gallery: GalleryState,
    allow_close: bool,
    close_confirmed: bool,
    ctx: Context,
}

impl RizzUi {
    /// Creates the UI with the default layout and installs the theme.
    #[must_use]
    pub fn new(ctx: &Context) -> Self {
        Self::with_layout(ctx, LayoutState::default())
    }

    /// Creates the UI with a restored layout.
    #[must_use]
    pub fn with_layout(ctx: &Context, mut layout: LayoutState) -> Self {
        layout.sanitize();
        theme::install_with(ctx, layout.settings);
        let arrange = ArrangeView::with_track_height(layout.track_height);
        Self {
            layout,
            dev_tools: cfg!(debug_assertions),
            last_central_rect: egui::Rect::NOTHING,
            dev: DevOverlay::default(),
            arrange,
            active_studio: None,
            transport: TransportBar::default(),
            docks: DockState::default(),
            palette: CommandPalette::default(),
            toasts: Toasts::default(),
            unsaved: UnsavedDialog::default(),
            show_shortcuts: false,
            show_about: false,
            show_gallery: false,
            gallery: GalleryState::default(),
            allow_close: false,
            close_confirmed: false,
            ctx: ctx.clone(),
        }
    }

    /// The toast stack (the app can push its own toasts).
    pub fn toasts_mut(&mut self) -> &mut Toasts {
        &mut self.toasts
    }

    /// Whether the command palette is open.
    #[must_use]
    pub fn palette_open(&self) -> bool {
        self.palette.open
    }

    /// Whether the unsaved-changes dialog is open.
    #[must_use]
    pub fn unsaved_dialog_open(&self) -> bool {
        self.unsaved.is_open()
    }

    /// Records the host's CPU frame time (eframe `Frame::info().cpu_usage`).
    pub fn record_frame_time(&mut self, cpu_seconds: f32) {
        self.dev.frame.record(cpu_seconds * 1000.0);
    }

    /// Call when the window close button is pressed. Returns `true` if the
    /// window may close now. Otherwise the unsaved-changes dialog opens, and
    /// [`Self::take_close_confirmed`] turns `true` once the user decides to
    /// close (R-UI-09).
    pub fn request_close(&mut self, model: &dyn UiModel) -> bool {
        if std::mem::take(&mut self.allow_close) || !model.is_dirty() {
            return true;
        }
        if !self.unsaved.is_open() {
            self.unsaved.open(GuardedAction::Close, &model.doc().title);
        }
        false
    }

    /// Returns `true` once after the user confirmed closing in the dialog.
    pub fn take_close_confirmed(&mut self) -> bool {
        std::mem::take(&mut self.close_confirmed)
    }

    /// A host-only draft or operation vetoed this close. A subsequent
    /// request must ask about any unsaved work again.
    pub fn revoke_close(&mut self) {
        self.allow_close = false;
        self.close_confirmed = false;
    }

    /// Draws one frame of the whole UI into `ui` (the root `Ui` from
    /// `eframe::App::ui`).
    pub fn ui(&mut self, ui: &mut Ui, model: &mut dyn UiModel) {
        self.ui_in_workspace(ui, model, Workspace::default());
    }

    /// Draw the shell alongside an editor hosted by the native application.
    pub fn ui_in_workspace(&mut self, ui: &mut Ui, model: &mut dyn UiModel, workspace: Workspace) {
        self.ui_with_inspector(ui, model, workspace, |_, _| {});
    }

    /// Native workspace, with a selection inspector supplied by the host.
    /// The shell owns layout, keyboard focus and dispatch like the other docks.
    pub fn ui_with_inspector(
        &mut self,
        ui: &mut Ui,
        model: &mut dyn UiModel,
        workspace: Workspace,
        inspector: impl FnOnce(&mut Ui, &mut Intents),
    ) {
        // Close the old owner before dispatching commands or entering a
        // read-only backdrop which discards ordinary widget intents.
        if (workspace.locked
            || workspace.replace_dock
            || !self.layout.dock_open
            || self.layout.dock_tab != DockTab::Devices)
            && self.docks.device_view.interrupt_filter()
        {
            let result = model.apply(ModelAction::EndGesture);
            self.report(result);
        }
        if workspace.locked {
            ui.disable();
        }
        let t0 = Instant::now();
        let ctx = ui.ctx().clone();
        model.advance(f64::from(ctx.input(|i| i.stable_dt).min(0.1)));
        if model.engine().playing {
            // Playback animates the playhead, meters and scope.
            ctx.request_repaint();
        }

        let mut intents = Intents::default();
        let modal_open =
            self.palette.open || self.unsaved.is_open() || self.show_shortcuts || self.show_about;
        if modal_open && !workspace.locked {
            let sc = keymap::spec(CommandId::CommandPalette).shortcut;
            if let Some(sc) = sc
                && !self.unsaved.is_open()
                && !self.show_about
                && ctx.input_mut(|i| i.consume_shortcut(&sc))
            {
                intents.command(CommandId::CommandPalette);
            }
        } else if !workspace.editor_focus
            && !workspace.locked
            && !self.docks.results.owns_activation(&ctx)
            && !self.arrange.editing_folder()
            && !ctx.text_edit_focused()
            && !ctx.any_popup_open()
            && !egui::Popup::is_any_open(&ctx)
        {
            // Let text inputs and menus handle their own keys before the timeline.
            intents.commands.extend(keymap::pressed_commands(&ctx));
        }

        // ---- Layout -----------------------------------------------------------
        let dev_tools = self.dev_tools;
        let native = self.transport.native;
        // Backing playback is independent of the engine. Display the same
        // pass-relative input clock as the take ghost without seeking audio.
        self.transport.take_tick = self.arrange.take.as_ref().and_then(|take| {
            matches!(take.phase, "Recording" | "Finalizing")
                .then(|| take.target.at.saturating_add(take.length))
        });
        let mut waveform_only = self.layout.waveform_only;
        egui::Panel::top("rizz-transport")
            .exact_size(transport::HEIGHT)
            .frame(Frame::NONE)
            .show_separator_line(false)
            .show(ui, |ui| {
                self.transport
                    .show_with_menu(ui, model, &mut intents, |ui, intents| {
                        ui.scope(|ui| {
                            menus(ui, intents, dev_tools, native, model, &mut waveform_only)
                        });
                    });
            });
        if native {
            let sample = studio::strip(
                ui,
                model,
                &mut intents,
                self.active_studio,
                &mut waveform_only,
                self.layout.inspector_open,
            );
            // A View popup can outlive the frame that opened it.
            if !workspace.locked && !modal_open {
                self.layout.waveform_only = waveform_only;
                if let Some((path, browser)) = sample
                    && !ctx.any_popup_open()
                {
                    if let Ok(name) = path.into_os_string().into_string() {
                        self.docks.actions.push(if browser {
                            docks::DockAction::LoadSampler(name)
                        } else {
                            docks::DockAction::ExternalSampler(name)
                        });
                    } else {
                        self.toasts.push(
                            Kind::Info,
                            "Rename this WAV with a Unicode file name to load it in Sampler",
                        );
                    }
                }
            }
        }
        let banners = model.banners();
        if !banners.is_empty() {
            egui::Panel::top("rizz-banners")
                .frame(Frame::NONE)
                .show_separator_line(false)
                .resizable(false)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for b in &banners {
                        if toasts::banner(ui, b) {
                            let (_, text, _) = toasts::banner_content(b);
                            self.toasts
                                .push(Kind::Info, format!("{text} (handled by the app)"));
                        }
                    }
                });
        }
        egui::Panel::bottom("rizz-status")
            .exact_size(STATUS_HEIGHT)
            .frame(Frame::NONE)
            .show_separator_line(false)
            .show(ui, |ui| self.status_line(ui, model, &mut intents));

        self.docks.full_mixer &= self.layout.dock_open
            && self.layout.dock_tab == DockTab::Mixer
            && !workspace.replace_dock;
        let full_mixer = self.docks.full_mixer;
        if native && self.layout.inspector_open && !full_mixer {
            let (min, max) = layout::INSPECTOR_WIDTH;
            let panel = egui::Panel::right("rizz-inspector")
                .frame(Frame::NONE.fill(theme::BG))
                .resizable(true)
                .default_size(self.layout.inspector_width)
                .size_range(min..=max)
                .show(ui, |ui| {
                    ui.take_available_width();
                    if modal_open {
                        ui.disable();
                    }
                    inspector(ui, &mut intents);
                });
            let width = panel.response.rect.width();
            if width >= min && ctx.input(|i| i.pointer.primary_down()) {
                self.layout.inspector_width = width.min(max);
            }
        }
        if !workspace.replace_dock && !full_mixer {
            let mut dock_open = self.layout.dock_open;
            let dock = egui::Panel::bottom("rizz-dock")
                .frame(Frame::NONE)
                .resizable(true)
                .show_separator_line(false)
                .default_size(self.layout.dock_height)
                .size_range(DOCK_HEIGHT.0..=DOCK_HEIGHT.1)
                .show_collapsible(ui, &mut dock_open, |ui| {
                    docks::bottom_dock(ui, &mut self.layout, &mut self.docks, model, &mut intents);
                });
            self.layout.dock_open = dock_open;
            if let Some(r) = dock {
                let h = r.response.rect.height();
                if h >= DOCK_HEIGHT.0 && ctx.input(|i| i.pointer.primary_down()) {
                    self.layout.dock_height = h;
                }
            }
        }
        if !full_mixer {
            let mut browser_open = self.layout.browser_open;
            let browser = egui::Panel::left("rizz-browser")
                .frame(Frame::NONE)
                .resizable(true)
                .show_separator_line(false)
                .default_size(self.layout.browser_width)
                .size_range(BROWSER_WIDTH.0..=BROWSER_WIDTH.1)
                .show_collapsible(ui, &mut browser_open, |ui| {
                    docks::browser(ui, &mut self.layout, &mut self.docks, model);
                    let r = ui.max_rect();
                    ui.painter().vline(
                        theme::snap(ui.painter(), r.right() - 0.5),
                        r.y_range(),
                        Stroke::new(1.0, STROKE),
                    );
                });
            self.layout.browser_open = browser_open;
            if let Some(r) = browser {
                let w = r.response.rect.width();
                if w >= BROWSER_WIDTH.0 && ctx.input(|i| i.pointer.primary_down()) {
                    self.layout.browser_width = w;
                }
            }
        }
        let mut central = Rect::NOTHING;
        egui::CentralPanel::no_frame().show(ui, |ui| {
            if full_mixer {
                docks::bottom_dock(ui, &mut self.layout, &mut self.docks, model, &mut intents);
                return;
            }
            central = ui.max_rect();
            self.arrange.waveform_only = self.layout.waveform_only;
            self.arrange.overview_open = self.layout.overview_open;
            self.arrange.shell_modal_open = modal_open;
            self.arrange
                .show_workspace(ui, central, model, &mut intents, self.transport.native);
        });
        self.layout.track_height = self.arrange.track_height;
        self.last_central_rect = central;

        self.show_mixer_window(
            &ctx,
            model,
            &mut intents,
            modal_open || workspace.host_blocked || workspace.locked,
        );

        // Disabled widgets alone cannot guard raw drops or deferred actions.
        if workspace.locked {
            return;
        }

        // ---- Overlays -----------------------------------------------------------
        control_help::finish(
            &ctx,
            modal_open || workspace.host_blocked || workspace.editor_focus,
        );
        if self.palette.open {
            let mut entries = palette::entries(&model.recent_files(), &model.insertable_devices());
            if !self.transport.native {
                entries.retain(
                    |e| !matches!(e.item, PaletteItem::Command(id) if matches!(id, CommandId::EditSelectedClip | CommandId::ToggleOverview | CommandId::ToggleInspector) || studio::tool(id).is_some()),
                );
            }
            if !self.dev_tools {
                entries.retain(|e| {
                    !matches!(
                        e.item,
                        PaletteItem::Command(CommandId::StyleGallery | CommandId::ToggleDevOverlay)
                    )
                });
            }
            match self.palette.show(&ctx, &entries) {
                Some(PaletteItem::Command(id)) => intents.command(id),
                Some(PaletteItem::RecentFile(f)) => self.guard(GuardedAction::OpenRecent(f), model),
                Some(PaletteItem::Device(d)) => intents.action(ModelAction::InsertDevice(d)),
                None => {}
            }
        }
        if self.show_shortcuts {
            self.show_shortcuts = if native {
                dialogs::shortcuts_window_native(&ctx)
            } else {
                dialogs::shortcuts_window(&ctx)
            };
        }
        if self.show_about {
            self.show_about = !self.unsaved.is_open() && about::show(&ctx);
        }
        if self.show_gallery {
            let mut open = true;
            egui::Window::new("Style Gallery")
                .open(&mut open)
                .default_size([980.0, 720.0])
                .vscroll(true)
                .show(&ctx, |ui| gallery_ui(ui, &mut self.gallery));
            self.show_gallery = open;
        }
        if let Some((choice, action)) = self.unsaved.show(&ctx) {
            self.resolve_guard(choice, action, model);
        }

        // ---- Dispatch -------------------------------------------------------------
        for c in intents.commands {
            if workspace.replace_dock
                && matches!(
                    c,
                    CommandId::ShowMixer | CommandId::ShowDevices | CommandId::ToggleBottomDock
                )
            {
                self.layout.studio_floating = true;
                self.layout.dock_open = true;
                if c == CommandId::ToggleBottomDock {
                    continue;
                }
            }
            self.command(c, model);
        }
        for a in intents.actions {
            let r = model.apply(a);
            self.report(r);
        }

        let toast_area = if central == Rect::NOTHING {
            ctx.content_rect()
        } else {
            central
        };
        self.toasts.show(&ctx, toast_area);
        self.dev.capture_causes(&ctx);
        self.dev.build.record(t0.elapsed().as_secs_f32() * 1000.0);
        if self.dev_tools {
            let status = model.engine();
            self.dev.show(&ctx, &status);
        }
    }

    fn report(&mut self, r: crate::model::ActionResult) {
        match r {
            Ok(Some(msg)) => self.toasts.push(Kind::Success, msg),
            Ok(None) => {}
            Err(e) => self.toasts.push(Kind::Error, e),
        }
    }

    fn guard(&mut self, action: GuardedAction, model: &mut dyn UiModel) {
        if model.is_dirty() {
            self.unsaved.open(action, &model.doc().title);
        } else {
            self.run_guarded(action, model);
        }
    }

    fn resolve_guard(
        &mut self,
        choice: UnsavedChoice,
        action: GuardedAction,
        model: &mut dyn UiModel,
    ) {
        match choice {
            UnsavedChoice::Cancel => {}
            UnsavedChoice::Save => {
                let r = model.apply(ModelAction::Command(CommandId::Save));
                let ok = r.is_ok();
                self.report(r);
                if ok && !model.is_dirty() {
                    self.run_guarded(action, model);
                }
            }
            UnsavedChoice::DontSave => self.run_guarded(action, model),
        }
    }

    fn run_guarded(&mut self, action: GuardedAction, model: &mut dyn UiModel) {
        let r = match action {
            GuardedAction::New => model.apply(ModelAction::Command(CommandId::NewProject)),
            GuardedAction::Open => model.apply(ModelAction::Command(CommandId::OpenProject)),
            GuardedAction::OpenRecent(f) => model.apply(ModelAction::OpenRecent(f)),
            GuardedAction::OpenBrowserSong(f) => model.apply(ModelAction::OpenBrowserSong(f)),
            GuardedAction::Close => {
                self.allow_close = true;
                self.close_confirmed = true;
                Ok(None)
            }
        };
        if r.is_ok() {
            self.arrange = ArrangeView::with_track_height(self.layout.track_height);
        }
        self.report(r);
    }

    /// Executes a command (also used by the palette and menus).
    pub fn command(&mut self, c: CommandId, model: &mut dyn UiModel) {
        if let Some(tool) = studio::tool(c) {
            if self.transport.native {
                self.transport.request = Some(tool);
            }
            return;
        }
        if let Some(edit) = studio::loop_edit(c, model) {
            self.report(edit.map_err(str::to_owned).and_then(|a| model.apply(a)));
            return;
        }
        let end = model.doc().end_ticks() as f64;
        if self.arrange.command(c, end) {
            return;
        }
        let transport = |cmd| ModelAction::Transport(cmd);
        match c {
            CommandId::EditSelectedClip => self.edit_selected_clip(model),
            CommandId::CommandPalette => self.palette.toggle(),
            CommandId::ToggleBottomDock if self.docks.full_mixer => self.docks.full_mixer = false,
            CommandId::ToggleBottomDock => self.layout.dock_open = !self.layout.dock_open,
            CommandId::ToggleBrowser => self.layout.browser_open = !self.layout.browser_open,
            CommandId::ToggleOverview => self.layout.overview_open = !self.layout.overview_open,
            CommandId::ToggleInspector => self.layout.inspector_open = !self.layout.inspector_open,
            CommandId::ToggleMixerWindow => self.toggle_mixer_window(),
            CommandId::ShowMixer => {
                self.layout.dock_open = true;
                self.layout.dock_tab = DockTab::Mixer;
            }
            CommandId::ShowDevices => {
                self.layout.dock_open = true;
                self.layout.dock_tab = DockTab::Devices;
            }
            CommandId::ToggleReduceMotion => {
                self.layout.settings.reduce_motion = !self.layout.settings.reduce_motion;
                self.gallery.reduce_motion = self.layout.settings.reduce_motion;
                Theme::set_settings(&self.ctx, self.layout.settings);
                let on = if self.layout.settings.reduce_motion {
                    "on"
                } else {
                    "off"
                };
                self.toasts.push(Kind::Info, format!("Reduce motion {on}"));
            }
            CommandId::ShowShortcuts => self.show_shortcuts = true,
            CommandId::About => self.show_about = true,
            CommandId::ToggleDevOverlay => {
                if self.dev_tools {
                    self.dev.open = !self.dev.open;
                }
            }
            CommandId::StyleGallery => {
                if self.dev_tools {
                    self.show_gallery = !self.show_gallery;
                }
            }
            CommandId::NewProject => self.guard(GuardedAction::New, model),
            CommandId::OpenProject => self.guard(GuardedAction::Open, model),
            CommandId::PlayStop => {
                let cmd = if model.engine().playing {
                    TransportCmd::Stop
                } else {
                    TransportCmd::Play
                };
                let r = model.apply(transport(cmd));
                self.report(r);
            }
            CommandId::ReturnToStart | CommandId::GoToStart => {
                let r = model.apply(transport(TransportCmd::Seek(rizz_core::Ticks(0))));
                self.report(r);
            }
            CommandId::GoToEnd => {
                let r = model.apply(transport(TransportCmd::Seek(rizz_core::Ticks(
                    model.doc().end_ticks(),
                ))));
                self.report(r);
            }
            CommandId::ToggleLoop => {
                let d = model.doc();
                let range = d.loop_range.unwrap_or((0, 4 * 3840));
                let cmd = TransportCmd::SetLoop(
                    Some((rizz_core::Ticks(range.0), rizz_core::Ticks(range.1))),
                    !d.loop_enabled,
                );
                let r = model.apply(transport(cmd));
                self.report(r);
            }
            other => {
                let actions = match self.arrange.checked_command_actions(other, model) {
                    Ok(actions) => actions,
                    Err(hint) => return self.toasts.push(Kind::Info, hint),
                };
                if let Some(actions) = actions {
                    for a in actions {
                        let r = model.apply(a);
                        self.report(r);
                    }
                    self.arrange.request_reveal();
                    self.ctx.request_repaint();
                } else {
                    let r = model.apply(ModelAction::Command(other));
                    self.report(r);
                }
            }
        }
    }

    fn status_line(&mut self, ui: &mut Ui, model: &dyn UiModel, intents: &mut Intents) {
        let rect = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(rect, 0, PANEL);
        p.hline(
            rect.x_range(),
            theme::snap(&p, rect.top() + 0.5),
            Stroke::new(1.0, STROKE),
        );
        let doc = model.doc();
        let dirty = model.is_dirty();
        let mut x = rect.left() + 14.0;
        let cy = rect.center().y;
        p.circle_filled(
            Pos2::new(x + 3.0, cy),
            3.5,
            if dirty { WARNING } else { SUCCESS },
        );
        x += 14.0;
        let g = p.layout_no_wrap(
            doc.title.clone(),
            theme::medium(theme::FONT_SMALL + 1.0),
            TEXT,
        );
        let w = g.size().x;
        p.galley(Pos2::new(x, cy - g.size().y * 0.5), g, TEXT);
        x += w + 10.0;
        let state = if dirty {
            "Unsaved changes"
        } else {
            "All changes saved"
        };
        let (_, resp) = ui.allocate_exact_size(Vec2::ZERO, Sense::hover());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Status, true, state));
        p.text(
            Pos2::new(x, cy),
            Align2::LEFT_CENTER,
            state,
            theme::body(theme::FONT_SMALL),
            TEXT_DIM,
        );
        x += 130.0;
        let act = model.activity();
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_max(
                    Pos2::new(x, rect.top()),
                    Pos2::new(rect.center().x + 200.0, rect.bottom()),
                ))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        if act.saving {
            toasts::activity_indicator(&mut child, "Saving…");
        }
        if act.decoding > 0 {
            let s = if act.decoding == 1 { "" } else { "s" };
            toasts::activity_indicator(&mut child, &format!("Decoding {} file{s}…", act.decoding));
        }
        let st = model.engine();
        let latency_ms = f64::from(st.block_size) / f64::from(st.sample_rate.max(1)) * 1000.0;
        let right = format!(
            "{:.1} kHz  ·  {} samples  ·  {:.1} ms",
            f64::from(st.sample_rate) / 1000.0,
            st.block_size,
            latency_ms
        );
        let kb = Rect::from_center_size(Pos2::new(rect.right() - 20.0, cy), Vec2::new(26.0, 22.0));
        if ui
            .put(
                kb,
                crate::widgets::Button::icon(Icon::Keyboard, "Keyboard shortcuts")
                    .min_size(kb.size()),
            )
            .clicked()
        {
            intents.command(CommandId::ShowShortcuts);
        }
        p.text(
            Pos2::new(kb.left() - 10.0, cy),
            Align2::RIGHT_CENTER,
            right,
            theme::mono(10.5),
            TEXT_DIM,
        );
    }
}

/// The File / Edit / View / Help menus, generated from the command table.
/// Undo/redo rows show the document labels ("Undo Move Clip", R-DOC-02).
fn menus(
    ui: &mut Ui,
    intents: &mut Intents,
    dev_tools: bool,
    native: bool,
    model: &dyn UiModel,
    waveform_only: &mut bool,
) {
    // Quiet chrome: menu titles have no frame until hovered.
    let w = &mut ui.style_mut().visuals.widgets;
    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
    w.inactive.bg_stroke = Stroke::NONE;
    for g in [Group::File, Group::Edit, Group::View, Group::Help] {
        ui.menu_button(
            egui::RichText::new(g.label())
                .font(theme::medium(theme::FONT_BODY))
                .color(TEXT_DIM),
            |ui| {
                ui.set_min_width(240.0);
                if native && g == Group::Help && ui.button("Guided tour").clicked() {
                    crate::vm::welcome::replay(ui.ctx());
                    ui.close();
                }
                for c in COMMANDS.iter().filter(|c| c.group == g) {
                    if !native
                        && matches!(
                            c.id,
                            CommandId::AgentLink
                                | CommandId::EditSelectedClip
                                | CommandId::ToggleOverview
                                | CommandId::ToggleInspector
                        )
                    {
                        continue;
                    }
                    if !dev_tools
                        && matches!(c.id, CommandId::StyleGallery | CommandId::ToggleDevOverlay)
                    {
                        continue;
                    }
                    let sc = c
                        .shortcut
                        .as_ref()
                        .map(keymap::format_shortcut)
                        .unwrap_or_default();
                    let (label, enabled) = match c.id {
                        CommandId::Undo => (
                            model
                                .undo_label()
                                .map_or_else(|| "Undo".to_owned(), |l| format!("Undo {l}")),
                            model.can_undo(),
                        ),
                        CommandId::Redo => (
                            model
                                .redo_label()
                                .map_or_else(|| "Redo".to_owned(), |l| format!("Redo {l}")),
                            model.can_redo(),
                        ),
                        _ => (c.label.to_owned(), true),
                    };
                    if ui
                        .add_enabled(
                            enabled,
                            egui::Button::new(label)
                                .shortcut_text(egui::RichText::new(sc).font(theme::mono(10.5))),
                        )
                        .clicked()
                    {
                        intents.command(c.id);
                        ui.close();
                    }
                }
                if native && g == Group::View {
                    ui.separator();
                    studio::preview_menu(ui, waveform_only);
                }
            },
        );
    }
}
