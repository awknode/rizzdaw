//! Presentation belongs to the workspace, not to the project-scoped editor.
use super::{CommandId, RizzApp, Workspace};
use egui::{Context, Event, Frame, Key, LayerId, Rect, Ui, UiBuilder, Vec2, vec2};
use rizz_ui::{
    keymap, theme,
    widgets::{Button, ButtonKind},
};

#[cfg(test)]
mod shortcuts;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Host {
    focused: bool,
    last: Option<(LayerId, Rect)>,
    available: Vec2,
    resize: bool,
    text_edit: bool,
}

impl Host {
    pub(super) fn focus(&mut self) {
        self.focused = true;
        self.last = None;
    }

    fn size_changed(&self, ctx: &Context, rect: Rect) -> bool {
        self.last.is_some_and(|(_, old)| old.size() != rect.size())
            && ctx.input(|i| i.pointer.primary_down() || i.pointer.primary_released())
    }

    fn owns_keyboard(&mut self, ctx: &Context) -> bool {
        if let Some((layer, rect)) = self.last
            && !ctx.any_popup_open()
            && !egui::Popup::is_any_open(ctx)
        {
            if ctx.input(|i| i.pointer.any_pressed()) {
                self.focused = ctx.rect_contains_pointer(layer, rect);
            } else if let Some(id) = ctx.memory(|m| m.focused())
                && let Some(widget) = ctx.read_response(id)
            {
                self.focused = widget.layer_id == layer && rect.contains(widget.rect.center());
            }
        }
        self.focused
    }
}

impl RizzApp {
    pub(super) fn workspace(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let exclusive = self.studio.exclusive();
        let blocked = !exclusive
            && (self.shell.palette_open()
                || self.shell.unsaved_dialog_open()
                || self.shell.show_shortcuts
                || self.shell.show_about
                || self.windows.error.is_some()
                || self.session.recovery_path().is_some()
                || !self.session.media.missing.is_empty()
                || self.after_save.is_some()
                || !self.session.requests.is_empty()
                || ctx.input(|i| i.viewport().close_requested())
                || ctx.memory(|m| m.top_modal_layer().is_some()));
        if blocked || exclusive {
            // Host dialogs can precede egui's modal layer by a frame. Don't
            // let their shortcuts reach the arrangement behind the dialog.
            let _ = keymap::pressed_tool(&ctx);
        }
        if !self.studio.visible() {
            self.arrangement(
                ui,
                Workspace {
                    editor_focus: blocked,
                    host_blocked: blocked,
                    ..Workspace::default()
                },
            );
            return;
        }
        let focused = exclusive || (!blocked && self.host.owns_keyboard(&ctx));
        let docked = !self.shell.layout.studio_floating;
        self.studio.set_editor_focus(focused);

        // The context tracks popups painted this pass. Before painting Studio
        // we also need the menu retained from the previous frame, so Esc
        // dismisses the menu instead of closing its entire editor.
        let shortcuts = focused
            && !exclusive
            && !ctx.any_popup_open()
            && !egui::Popup::is_any_open(&ctx)
            && !ctx.text_edit_focused();
        let escape = shortcuts
            && !self.host.text_edit
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        self.host.text_edit = ctx.text_edit_focused();
        let global = shortcuts.then(|| global_shortcut(&ctx)).flatten();
        scoped_keys(&ctx, focused, || self.show_studio(ui, focused, blocked));
        let locked = exclusive || self.studio.exclusive();
        if !locked {
            if escape {
                self.studio.switch(None);
            }
            if let Some(command) = global {
                self.command(command);
            }
        }

        // egui handles normal widget hit-testing. An OS drop is raw input,
        // however, and must not import into a lane behind a floating editor.
        if let Some((layer, rect)) = self.host.last
            && ctx.rect_contains_pointer(layer, rect)
        {
            ctx.input_mut(|i| i.raw.dropped_files.clear());
        }
        let policy = Workspace {
            replace_dock: docked,
            editor_focus: focused || blocked,
            host_blocked: blocked,
            locked,
        };
        scoped_keys(&ctx, !focused, || self.arrangement(ui, policy));
    }

    fn show_studio(&mut self, ui: &mut Ui, focused: bool, blocked: bool) {
        let bounds = ui.available_rect_before_wrap();
        let apply_size = std::mem::take(&mut self.host.resize)
            || self.host.available != bounds.size()
            || self.host.last.is_none();
        self.host.available = bounds.size();
        let ctx = ui.ctx().clone();
        let response = if self.shell.layout.studio_floating {
            let limit = bounds.size().max(Vec2::ZERO);
            let min = vec2(560., 260.).min(limit);
            let size = Vec2::from(self.shell.layout.studio_size).clamp(min, limit);
            let window = egui::Window::new("Studio")
                .id(egui::Id::unique("studio-window"))
                .title_bar(false)
                .collapsible(false)
                .constrain_to(bounds)
                .default_pos(bounds.right_bottom() - size - vec2(16., 32.))
                .default_size(size)
                .min_size(min)
                .max_size(limit)
                .frame(Frame::window(ui.style()).fill(theme::PANEL).inner_margin(3));
            let window = if apply_size {
                window.min_size(size).max_size(size)
            } else {
                window
            };
            let Some(shown) = window.show(&ctx, |ui| self.studio_content(ui, focused, blocked))
            else {
                return;
            };
            if !apply_size && self.host.size_changed(&ctx, shown.response.rect) {
                self.shell.layout.studio_size = shown.response.rect.size().into();
            }
            shown.response
        } else {
            let h = bounds.height().max(0.);
            // Keep room above for the two toolbars, banners and timeline.
            let max = (h - 278.).max(h * 0.42).min(h * 0.8);
            let min = 264_f32.min(max);
            let height = (h * self.shell.layout.studio_fraction).clamp(min, max);
            let panel = egui::Panel::bottom("studio-drawer")
                .resizable(true)
                .frame(Frame::NONE.fill(theme::PANEL))
                .default_size(height)
                .size_range(min..=max);
            let panel = if apply_size {
                panel.exact_size(height)
            } else {
                panel
            };
            let shown = panel.show(ui, |ui| self.studio_content(ui, focused, blocked));
            if !apply_size && h > 0. && self.host.size_changed(&ctx, shown.response.rect) {
                self.shell.layout.studio_fraction = shown.response.rect.height() / h;
            }
            shown.response
        };
        self.host.last = Some((response.layer_id, response.rect));
    }

    fn studio_content(&mut self, ui: &mut Ui, focused: bool, blocked: bool) {
        // Isolate minimum sizes: a large tab must not force the window off screen.
        let rect = ui.available_rect_before_wrap();
        ui.allocate_space(rect.size());
        let mut body = ui.new_child(UiBuilder::new().max_rect(rect));
        body.shrink_clip_rect(rect);
        if blocked {
            body.disable();
        }
        if let Some(action) = header(
            &mut body,
            self.shell.layout.studio_floating,
            focused,
            self.studio.exclusive(),
        ) {
            let layout = &mut self.shell.layout;
            match action {
                Action::Close => self.studio.switch(None),
                Action::Move => {
                    layout.studio_floating = !layout.studio_floating;
                    self.host.resize = true;
                }
                Action::Size(large) => {
                    if layout.studio_floating {
                        layout.studio_size = if large { [1220., 620.] } else { [960., 330.] };
                    } else {
                        layout.studio_fraction = if large { 0.7 } else { 0.36 };
                    }
                    self.host.resize = true;
                }
            }
            body.ctx().request_repaint();
        }
        if self.studio.visible() {
            self.studio.ui(&mut body, &mut self.session);
            self.sample_drop(&mut body, blocked || self.studio.sample_unavailable());
        }
    }
}

fn global_shortcut(ctx: &Context) -> Option<CommandId> {
    let tool = keymap::pressed_tool(ctx);
    [
        CommandId::SaveAs,
        CommandId::Save,
        CommandId::CommandPalette,
        CommandId::PlayStop,
    ]
    .into_iter()
    .find(|&id| {
        if id == CommandId::PlayStop && ctx.egui_wants_keyboard_input() {
            return false;
        }
        keymap::spec(id)
            .shortcut
            .is_some_and(|sc| ctx.input_mut(|i| i.consume_shortcut(&sc)))
    })
    .or(tool)
}

// Even widgets outside the command map can read raw keys. Leave releases
// visible (held notes), and preserve pointer events and drag modifiers.
pub(super) fn scoped_keys(ctx: &Context, enabled: bool, draw: impl FnOnce()) {
    if enabled {
        return draw();
    }
    let events = ctx.input_mut(|i| {
        let all = std::mem::take(&mut i.events);
        i.events.extend(
            all.iter()
                .filter(|e| {
                    !matches!(
                        e,
                        Event::Key { pressed: true, .. }
                            | Event::Copy
                            | Event::Cut
                            | Event::Paste(_)
                            | Event::Text(_)
                            | Event::Ime(_)
                    )
                })
                .cloned(),
        );
        all
    });
    draw();
    ctx.input_mut(|i| i.events = events);
}

enum Action {
    Move,
    Close,
    Size(bool),
}

fn header(ui: &mut Ui, floating: bool, focused: bool, exclusive: bool) -> Option<Action> {
    let mut action = None;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), egui::Sense::hover());
    let accent = if exclusive {
        theme::WARNING
    } else if focused {
        theme::TRACK_COLORS[8]
    } else {
        theme::TEXT_DIM
    };
    let p = ui.painter();
    p.rect_filled(rect, 0, theme::RAISED);
    p.rect_filled(
        Rect::from_min_size(rect.min, vec2(3., rect.height())),
        0,
        accent,
    );
    if !floating {
        p.rect_filled(
            Rect::from_center_size(rect.center_top() + vec2(0., 3.), vec2(56., 3.)),
            2,
            theme::TEXT_DIM,
        );
    }
    p.hline(rect.x_range(), rect.bottom() - 0.5, (1., theme::STROKE));
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink2(vec2(6., 0.)))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    row.spacing_mut().item_spacing.x = 4.;
    let close = if rect.width() >= 720. {
        Button::new("Close Studio")
            .with_icon(theme::Icon::X)
            .kind(ButtonKind::Ghost)
    } else {
        Button::icon(theme::Icon::X, "Close Studio")
    }
    .enabled(!exclusive)
    .min_size(vec2(28., 26.))
    .tooltip(if exclusive {
        "Finish the take, job or dialog first"
    } else {
        "Close Studio · keep the draft in this project"
    })
    .shortcut((focused && !exclusive).then(|| "Esc".to_owned()));
    if row.add(close).clicked() {
        action = Some(Action::Close);
    }
    row.separator();
    let mode = if floating { "Dock" } else { "Float" };
    if row
        .add(
            Button::new(mode)
                .with_icon(theme::Icon::PanelBottom)
                .min_size(vec2(0., 26.))
                .tooltip(if floating {
                    "Return to the bottom drawer"
                } else {
                    "Move Studio above the Mixer and resize it from any edge"
                }),
        )
        .clicked()
    {
        action = Some(Action::Move);
    }
    if row.available_width() > 260. {
        row.separator();
        for (title, large) in [("Expand", true), ("Compact", false)] {
            if row
                .add(
                    Button::new(title)
                        .kind(ButtonKind::Ghost)
                        .min_size(vec2(0., 26.))
                        .tooltip(if floating {
                            "Resize Studio · drag the header to move"
                        } else {
                            "Resize Studio · or drag the top edge"
                        }),
                )
                .clicked()
            {
                action = Some(Action::Size(large));
            }
        }
    }
    let left = row.available_rect_before_wrap().shrink2(vec2(7., 0.));
    let mut info = ui.new_child(
        UiBuilder::new()
            .max_rect(left)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    info.shrink_clip_rect(left);
    info.spacing_mut().item_spacing.x = 10.;
    if info.available_width() > 50. {
        info.label(
            egui::RichText::new("Studio")
                .font(theme::medium(15.))
                .color(theme::TEXT),
        );
    }
    let label = if exclusive {
        "Studio busy · edits locked"
    } else if focused {
        "Studio keys"
    } else {
        "Arrangement keys"
    };
    let status_width = info
        .painter()
        .layout_no_wrap(label.into(), theme::mono(11.), accent)
        .size()
        .x
        + 36.;
    if info.available_width() >= status_width {
        Frame::NONE
            .fill(theme::PANEL)
            .corner_radius(5)
            .inner_margin(egui::Margin::symmetric(7, 4))
            .show(&mut info, |ui| {
                ui.spacing_mut().item_spacing.x = 5.;
                let (icon, _) = ui.allocate_exact_size(Vec2::splat(14.), egui::Sense::hover());
                theme::Icon::Keyboard.paint(ui, icon, 14., accent);
                ui.label(
                    egui::RichText::new(label)
                        .font(theme::mono(11.))
                        .color(accent),
                );
            })
            .response
            .on_hover_text(if exclusive {
                "Finish the take, job or dialog before switching tools"
            } else {
                "Click in Studio or the arrangement to send editing keys there"
            });
    }
    if info.available_width() > 220. && !exclusive {
        let first = keymap::shortcut_text(CommandId::MidiStudio).unwrap_or_default();
        let last = keymap::shortcut_text(CommandId::Ideas).unwrap_or_default();
        let hint = if focused {
            format!("{first}–{last} tools   ·   Esc close")
        } else {
            format!("{first}–{last} tools")
        };
        info.label(
            egui::RichText::new(hint)
                .font(theme::mono(11.))
                .color(theme::TEXT_DIM),
        );
    }
    action
}
