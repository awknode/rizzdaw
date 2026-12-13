//! Full or floating Mix Map. Only explicit edits cross the Session boundary.
mod automation;
mod graph;
mod inspector;
pub(crate) use inspector::Routing;
mod map;
#[cfg(test)]
mod tests;

use crate::Session;
use egui::{
    Align, Align2, Button, Color32, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, pos2, vec2,
};
use graph::{Graph, Node, Route, View};
use rizz_core::{ConstantTempoMap, Samples, TimeMap, TrackId, edit::EditCommand};
use rizz_engine::mix::{Patch, Role};
use rizz_ui::{
    model::{ModelAction as Action, TransportCmd, UiModel},
    theme::{self, BG, Icon, PANEL, RAISED, STROKE, TEXT},
};

const TEAL: Color32 = Color32::from_rgb(92, 232, 210);
const PINK: Color32 = Color32::from_rgb(255, 125, 177);
const LILAC: Color32 = Color32::from_rgb(183, 156, 255);
const GOLD: Color32 = Color32::from_rgb(255, 193, 109);
const DIM: Color32 = Color32::from_rgb(164, 176, 198);
const EDGE: Color32 = Color32::from_rgb(57, 65, 86);

#[derive(Default)]
pub(crate) struct Canvas {
    visible: bool,
    floating: bool,
    focused: bool,
    selected: Option<TrackId>,
    rename: Option<String>,
    view: View,
    init: bool,
    error: Option<String>,
    moving: Option<(TrackId, Pos2)>,
    cable: Option<(TrackId, Route)>,
    removing: Option<TrackId>,
    details: bool,
    reveal: bool,
}

fn playhead(session: &Session) -> i64 {
    let e = session.engine();
    ConstantTempoMap::new(session.document().tempo(), e.sample_rate).map_or(0, |map| {
        map.samples_to_ticks(Samples(e.position_samples))
            .get()
            .max(0)
    })
}

fn section(ui: &mut Ui, rect: Rect, layout: Layout) -> Ui {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child
}

fn tool(icon: Icon, title: &str, color: Color32) -> Button<'static> {
    Button::image_and_text(
        icon.image(16., color),
        RichText::new(title).color(color).font(theme::semibold(13.)),
    )
    .min_size(vec2(0., 32.))
}

impl Canvas {
    pub(crate) fn open(&mut self) {
        *self = Self {
            visible: true,
            focused: true,
            init: true,
            ..Default::default()
        };
    }
    pub(crate) fn visible(&self) -> bool {
        self.visible
    }

    pub(crate) fn floating(&self) -> bool {
        self.visible && self.floating
    }

    fn layer() -> egui::LayerId {
        egui::LayerId::new(egui::Order::Middle, egui::Id::unique("mix-map-window"))
    }

    /// Query before shell shortcuts, including on the press that changes focus.
    pub(crate) fn owns_keyboard(&self, ctx: &egui::Context) -> bool {
        if !self.visible || ctx.memory(|m| m.top_modal_layer().is_some()) {
            return false;
        }
        if !self.floating() {
            return true;
        }
        let press = ctx.input(|i| i.pointer.interact_pos().filter(|_| i.pointer.any_pressed()));
        let layer = if let Some(pos) = press {
            ctx.layer_id_at(pos)
        } else {
            ctx.memory(|m| m.focused())
                .and_then(|id| ctx.read_response(id))
                .map(|r| r.layer_id)
        };
        match layer {
            // Picking from a popup keeps its parent editor active.
            Some(layer) if layer.order != egui::Order::Foreground => layer == Self::layer(),
            _ => self.focused,
        }
    }

    fn result<T>(&mut self, r: Result<T, String>) {
        self.error = r.err();
    }

    fn select(&mut self, id: Option<TrackId>) {
        self.rename = None;
        self.selected = id;
        self.removing = None;
        self.error = None;
    }

    pub(crate) fn ui(&mut self, root: &mut Ui, session: &mut Session) {
        let bounds = root
            .available_rect_before_wrap()
            .intersect(root.clip_rect());
        if !self.visible || !bounds.is_positive() {
            return;
        }
        self.focused = self.owns_keyboard(root.ctx());
        if self.floating() {
            let size = vec2(944., 540.).min(bounds.size());
            let title = RichText::new("Mix Map").color(if self.focused { TEAL } else { DIM });
            egui::Window::new(title)
                .id(Self::layer().id)
                .collapsible(false)
                .drag_area(egui::WindowDrag::TitleBar)
                .resizable(true)
                .constrain_to(bounds)
                .default_pos(bounds.center() - size * 0.5)
                .default_size(size)
                .min_size(vec2(524., 380.).min(bounds.size()))
                .show(root.ctx(), |ui| self.content(ui, session));
        } else {
            self.content(root, session);
        }
    }

    fn content(&mut self, root: &mut Ui, session: &mut Session) {
        let ctx = root.ctx().clone();
        let screen = root.available_rect_before_wrap();
        root.allocate_rect(screen, Sense::hover());
        let mut ui = root.new_child(UiBuilder::new().id_salt("mix-map").max_rect(screen));
        ui.set_clip_rect(screen.intersect(root.clip_rect()));
        ui.spacing_mut().item_spacing = vec2(8., 7.);
        ui.spacing_mut().button_padding = vec2(10., 5.);
        ui.visuals_mut().widgets.inactive.bg_fill = RAISED;
        ui.visuals_mut().widgets.inactive.weak_bg_fill = RAISED;
        ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1., EDGE);
        ui.visuals_mut().widgets.inactive.fg_stroke.color = TEXT;
        ui.visuals_mut().widgets.hovered.bg_stroke = Stroke::new(1., TEAL);
        ui.painter().rect_filled(screen, 0, BG);
        let small = screen.width() < 850.;
        let (head, body) =
            screen.split_top_bottom_at_y(screen.top() + if small { 100. } else { 64. });
        ui.painter().rect_filled(head, 0, PANEL);
        ui.painter()
            .hline(head.x_range(), head.bottom(), (1., STROKE));
        self.header(
            &mut section(
                &mut ui,
                head.shrink2(vec2(16., 5.)),
                Layout::top_down(Align::Min),
            ),
            session,
            small,
        );
        let mut g = match Graph::read(session) {
            Ok(g) => g,
            Err(e) => {
                section(&mut ui, body.shrink(24.), Layout::top_down(Align::Min))
                    .colored_label(GOLD, e);
                return;
            }
        };
        if self.init || g.find(self.selected).is_none() {
            self.select(
                session
                    .selection()
                    .track
                    .filter(|&id| g.find(Some(id)).is_some())
                    .or(g.nodes[0].id),
            );
            self.init = false;
            self.view.zoom = 0.;
        }
        let selected = g.find(self.selected).unwrap_or(0);
        let (area, panel) = body.split_left_right_at_x(if small {
            if self.details {
                body.left()
            } else {
                body.right()
            }
        } else {
            body.right() - 350.
        });
        if area.is_positive() {
            self.map(&mut ui, session, &mut g, selected, area);
        }
        if panel.is_positive() {
            ui.painter().rect_filled(panel, 0, PANEL);
            ui.painter()
                .vline(panel.left(), panel.y_range(), (1., STROKE));
            let inner = panel.shrink2(vec2(20., 16.));
            let mut content = section(&mut ui, inner, Layout::top_down(Align::Min));
            egui::ScrollArea::vertical()
                .id_salt(("details", self.selected))
                .auto_shrink([false, false])
                .show(&mut content, |ui| {
                    ui.set_width((inner.width() - 10.).max(270.));
                    self.inspector(ui, session, &g, g.find(self.selected).unwrap_or(selected));
                });
        }
        if let Some(msg) = self.error.clone() {
            let r = Rect::from_min_size(
                body.left_top() + vec2(12., 8.),
                vec2((body.width() - 24.).min(690.), 46.),
            );
            ui.painter().rect(
                r,
                8,
                Color32::from_rgb(55, 33, 43),
                (1., PINK),
                StrokeKind::Inside,
            );
            let mut notice = section(&mut ui, r.shrink(8.), Layout::right_to_left(Align::Center));
            if notice.button("Dismiss").clicked() {
                self.error = None;
            }
            notice
                .add(egui::Label::new(RichText::new(&msg).color(TEXT)).truncate())
                .on_hover_text(&msg);
        }
        if ctx.input(|i| i.pointer.any_released() || !i.focused) {
            self.cable = None;
            self.moving = None;
        }
        if session.engine().playing {
            ctx.request_repaint();
        }
    }

    fn header(&mut self, ui: &mut Ui, session: &mut Session, small: bool) {
        let playing = session.engine().playing;
        if self.focused
            && self.rename.is_some()
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.rename = None;
            self.error = None;
        }
        let free = self.focused
            && !egui::Popup::is_any_open(ui.ctx())
            && !ui.ctx().egui_wants_keyboard_input();
        let key = |mods, key| free && ui.input_mut(|i| i.consume_key(mods, key));
        let escape = key(egui::Modifiers::NONE, egui::Key::Escape);
        if escape && (self.cable.is_some() || self.moving.is_some()) {
            self.cable = None;
            self.moving = None;
        } else if escape && small && self.details {
            self.details = false;
        } else if escape {
            self.visible = false;
        }
        let mut undo = key(egui::Modifiers::COMMAND, egui::Key::Z);
        let mut redo = key(egui::Modifiers::COMMAND, egui::Key::Y);
        let mut play = key(egui::Modifiers::NONE, egui::Key::Space);
        let wide = ui.available_width() > 1140.;
        let mut close = false;
        let mut toggle = false;
        let mut add = None;
        let mut details = false;
        let mut line = |ui: &mut Ui, first: bool| {
            ui.horizontal_centered(|ui| {
                if first {
                    close = ui
                        .add(tool(Icon::X, "Back", TEXT))
                        .on_hover_text("Back to the song · Esc")
                        .clicked();
                    toggle = ui
                        .add(if self.floating() {
                            tool(Icon::ZoomIn, "Expand", TEAL)
                        } else {
                            tool(Icon::PanelBottom, "Float", TEAL)
                        })
                        .on_hover_text(if self.floating() {
                            "Fill the workspace with Mix Map"
                        } else {
                            "Show over the song · Drag the title to move or the edges to resize"
                        })
                        .clicked();
                    if !self.floating() && ui.available_width() > 655. {
                        ui.add_space(6.);
                        ui.label(
                            RichText::new("Mix Map")
                                .font(theme::semibold(21.))
                                .color(TEXT),
                        );
                        ui.add_space(10.);
                    }
                    play |= ui
                        .add(if playing {
                            tool(Icon::Square, "Stop", BG).fill(PINK)
                        } else {
                            tool(Icon::Play, "Play", BG).fill(TEAL)
                        })
                        .on_hover_text("Play or stop your song · Space")
                        .clicked();
                    if wide {
                        let t = playhead(session);
                        ui.label(
                            RichText::new(format!(
                                "{:02}.{}  /  {:.1} BPM",
                                1 + t / 3840,
                                1 + t % 3840 / 960,
                                session.doc().tempo_bpm
                            ))
                            .font(theme::mono(13.))
                            .color(DIM),
                        )
                        .on_hover_text("Bar and beat / tempo");
                        if session.audio.null {
                            ui.colored_label(GOLD, "Silent preview")
                                .on_hover_text("Null audio device");
                        }
                        ui.add_space(6.);
                    }
                    undo |= ui
                        .add_enabled(session.can_undo(), tool(Icon::Undo, "Undo", TEXT))
                        .on_hover_text("Undo · Ctrl+Z")
                        .clicked();
                    redo |= ui
                        .add_enabled(session.can_redo(), tool(Icon::Redo, "Redo", TEXT))
                        .on_hover_text("Redo · Ctrl+Y")
                        .clicked();
                }
                if !small || !first {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if small {
                            details = ui
                                .button(if self.details { "Map" } else { "Details" })
                                .clicked();
                        }
                        for (role, title, c, hint) in [
                            (
                                Role::Room,
                                "Room",
                                TEAL,
                                "Add a room. Send it a copy to make a sound feel spacious.",
                            ),
                            (
                                Role::Echo,
                                "Echo",
                                PINK,
                                "Add an echo. Send it a copy to hear rhythmic repeats.",
                            ),
                            (
                                Role::Group,
                                "Group",
                                LILAC,
                                "Add a group to control several tracks together.",
                            ),
                        ] {
                            if ui
                                .add_enabled(
                                    !session.read_only(),
                                    tool(Icon::Plus, title, c)
                                        .fill(theme::lerp_color(PANEL, c, 0.09))
                                        .stroke((1., theme::lerp_color(PANEL, c, 0.33))),
                                )
                                .on_hover_text(hint)
                                .clicked()
                            {
                                add = Some(role);
                            }
                        }
                    });
                }
            });
        };
        if small {
            let (a, b) = ui
                .max_rect()
                .split_top_bottom_at_y(ui.max_rect().center().y);
            line(&mut section(ui, a, Layout::top_down(Align::Min)), true);
            line(&mut section(ui, b, Layout::top_down(Align::Min)), false);
        } else {
            line(ui, true);
        }
        if close {
            self.visible = false;
        }
        if toggle {
            self.floating = !self.floating;
            self.focused = true;
            ui.ctx().request_repaint();
        }
        if details {
            self.details = !self.details;
        }
        if play {
            self.result(session.apply(Action::Transport(if playing {
                TransportCmd::Stop
            } else {
                TransportCmd::Play
            })));
        }
        if undo || redo {
            self.result(session.apply(if undo { Action::Undo } else { Action::Redo }));
        }
        if let Some(role) = add {
            match session.add_mix_bus(role) {
                Ok(id) => {
                    self.init = false;
                    self.select(Some(id));
                    self.view.zoom = 0.;
                    self.details = false;
                    self.reveal = true;
                }
                Err(e) => self.error = Some(e),
            }
        }
    }
}
