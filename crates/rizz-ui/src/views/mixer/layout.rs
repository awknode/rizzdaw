//! Detached mixer: two independently scrolling banks and a fixed master.
use super::*;
use crate::model::TrackView;
use crate::vm::mixer::layout::{Bank, Channel, GAP, GRIP, Kind, Layout, MASTER, Size};
use std::collections::HashSet;

#[derive(Debug, Default)]
pub(super) struct State {
    pub widths: HashMap<TrackId, f32>,
    folded: HashSet<TrackId>,
    compact_sends: HashSet<TrackId>,
    pub rename: Option<(TrackId, String, String)>,
    jump: [Option<f32>; 2],
}

pub(super) struct Context<'a> {
    pub bank: &'a MixerData,
    pub reveal: bool,
    pub detached: Option<(Size, &'a TrackView)>,
}

impl MixerView {
    pub(super) fn inline_title(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        data: &MixerStripData,
        out: &mut Vec<MixerAction>,
    ) {
        let id = data.track_id;
        let header = Rect::from_min_size(rect.min + vec2(3., 2.), vec2(rect.width() - 6., 21.));
        if self
            .routes
            .as_ref()
            .and_then(|m| m.get(&id))
            .is_some_and(|r| r.bus == Bus::Group)
        {
            let folded = self.large_screen.folded.contains(&id);
            let button = Rect::from_min_size(header.min, vec2(20., 20.));
            let action = if folded { "Expand group" } else { "Fold group" };
            let toggle = ui
                .put(
                    button,
                    egui::Button::new(if folded { "+" } else { "−" }).small(),
                )
                .on_hover_text(action);
            if toggle.clicked() && !self.large_screen.folded.remove(&id) {
                self.large_screen.folded.insert(id);
            }
        }
        let title = Rect::from_min_max(header.min + vec2(22., 0.), header.max);
        let editing = self.large_screen.rename.as_ref().is_some_and(|r| r.0 == id);
        let begin = if editing {
            false
        } else {
            let response = ui
                .interact(title, ui.scope_id().with("edit-name"), Sense::click())
                .on_hover_text("Double-click to rename");
            if response.clicked() && !response.double_clicked() {
                out.push(MixerAction::SelectTrack(id));
            }
            response.double_clicked()
        };
        if begin {
            self.large_screen.rename = Some((id, data.name.clone(), data.name.clone()));
        }
        if let Some((owner, original, draft)) = &mut self.large_screen.rename
            && *owner == id
        {
            let field = ui.put(
                title,
                egui::TextEdit::singleline(draft)
                    .id(ui.scope_id().with("track-name"))
                    .char_limit(128)
                    .hint_text("Track name"),
            );
            if begin {
                field.request_focus();
            }
            let cancel = *original != data.name || ui.input(|i| i.key_pressed(egui::Key::Escape));
            if cancel || field.lost_focus() {
                if !cancel && draft.trim() != original && !draft.trim().is_empty() {
                    self.routing_edit = Some(RoutingEdit::Rename(id, draft.trim().to_owned()));
                }
                self.large_screen.rename = None;
            }
        }
    }

    pub(super) fn large_controls(&mut self, ui: &mut Ui, rect: Rect, track: &TrackView) -> f32 {
        let height = (rect.height() - 310.).clamp(55., 650.);
        let area = Rect::from_min_size(rect.min + vec2(5., 26.), vec2(rect.width() - 10., height));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(area)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.set_clip_rect(child.clip_rect().intersect(area));
        child.spacing_mut().slider_width = 78.;
        egui::ScrollArea::vertical()
            .id_salt("large-controls")
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                if let Some(strip) = self.strips.get(&track.id) {
                    let mut expanded = !self.large_screen.compact_sends.contains(&track.id);
                    if let Some(intent) = Self::send_rows(ui, strip, &mut expanded, true) {
                        self.routing_edit = Some(RoutingEdit::Intent(intent));
                    }
                    if expanded || strip.sends.len() <= 2 {
                        self.large_screen.compact_sends.remove(&track.id);
                    } else {
                        self.large_screen.compact_sends.insert(track.id);
                    }
                    ui.separator();
                    if let Some(intent) = Self::routing_controls(ui, strip) {
                        self.routing_edit = Some(RoutingEdit::Intent(intent));
                    }
                    ui.separator();
                }
                ui.weak(format!("Inserts · {}", track.devices.len()));
                for device in &track.devices {
                    ui.add_enabled(
                        device.enabled,
                        egui::Label::new(&device.kind_label).truncate(),
                    )
                    .on_hover_text(&device.kind_label);
                }
            });
        height + 5.
    }

    pub(crate) fn show_detached(
        &mut self,
        ui: &mut Ui,
        data: &MixerData,
        details: &[TrackView],
        size: &mut Size,
    ) -> Vec<MixerAction> {
        if data.tracks.is_empty()
            || data.tracks.len() != details.len()
            || data
                .tracks
                .iter()
                .zip(details)
                .any(|(strip, track)| strip.track_id != track.id)
        {
            return self.show(ui, data);
        }
        ui.horizontal(|ui| {
            ui.label("Strip width");
            if segmented(
                ui,
                "detached-strip-size",
                size,
                &[(Size::Small, "S"), (Size::Medium, "M"), (Size::Large, "L")],
            ) {
                self.large_screen.widths.clear();
            }
            self.return_menu(ui);
            self.meter_reset(ui);
        });
        let ids: HashSet<_> = data.tracks.iter().map(|s| s.track_id).collect();
        self.large_screen.widths.retain(|id, _| ids.contains(id));
        self.large_screen.folded.retain(|id| ids.contains(id));
        self.large_screen
            .compact_sends
            .retain(|id| ids.contains(id));
        self.levels
            .retain(|id, _| id.is_none_or(|id| ids.contains(&id)));
        let selected = data.tracks.iter().find(|t| t.selected).map(|t| t.track_id);
        let reveal = selected != self.selected;
        self.selected = selected;
        let channels: Vec<_> = data
            .tracks
            .iter()
            .map(|t| {
                let route = self.routes.as_ref().and_then(|rs| rs.get(&t.track_id));
                Channel {
                    id: t.track_id,
                    kind: match route.map(|r| r.bus) {
                        Some(Bus::Group) => Kind::Group,
                        Some(Bus::Room | Bus::Echo | Bus::Empty) => Kind::Return,
                        _ => Kind::Source,
                    },
                    output: route.and_then(|r| r.output),
                    width: self
                        .large_screen
                        .widths
                        .get(&t.track_id)
                        .copied()
                        .unwrap_or(size.width()),
                }
            })
            .collect();
        let layout = Layout::arrange(&channels, &self.large_screen.folded, ui.available_width());
        if let Some((id, _, _)) = &self.large_screen.rename
            && !layout
                .tracks
                .indices
                .iter()
                .chain(&layout.returns.indices)
                .any(|&i| channels[i].id == *id)
        {
            self.large_screen.rename = None;
        }
        let height = (ui.available_height() - 48.).max(200.);
        let mut out = Vec::new();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            ui.add_space(GAP);
            for (side, bank) in [&layout.tracks, &layout.returns].into_iter().enumerate() {
                if bank.indices.is_empty() {
                    ui.add_space(bank.viewport);
                    continue;
                }
                ui.allocate_ui_with_layout(
                    vec2(bank.viewport, height + 40.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(bank.viewport);
                        let mut scroll = egui::ScrollArea::horizontal()
                            .id_salt(("bank", side))
                            // Reserve the independent overview below the bank.
                            // The outer layout also includes this footer.
                            .max_height(height + 12.)
                            .auto_shrink([false, false]);
                        if let Some(x) = self.large_screen.jump[side].take() {
                            scroll = scroll.horizontal_scroll_offset(x);
                        }
                        let area = scroll.show(ui, |ui| {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.;
                                for &i in &bank.indices {
                                    let t = &data.tracks[i];
                                    ui.push_id(t.track_id, |ui| {
                                        self.strip(
                                            ui,
                                            t,
                                            height,
                                            Context {
                                                bank: data,
                                                reveal,
                                                detached: Some((*size, &details[i])),
                                            },
                                            &mut out,
                                        );
                                    });
                                }
                            });
                        });
                        if bank.overflow() > 0. {
                            self.large_screen.jump[side] = minimap(
                                ui,
                                bank,
                                area.state.clamped_offset().x,
                                &channels,
                                data,
                                side,
                            );
                        }
                    },
                );
                ui.add_space(GAP);
            }
            self.master_strip(ui, &data.master, vec2(MASTER, height), &mut out);
        });
        out
    }
}

fn minimap(
    ui: &mut Ui,
    bank: &Bank,
    offset: f32,
    channels: &[Channel],
    data: &MixerData,
    side: usize,
) -> Option<f32> {
    let (area, response) =
        ui.allocate_exact_size(vec2(bank.viewport, 20.), Sense::click_and_drag());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::ScrollBar,
            ui.is_enabled(),
            if side == 0 {
                "Track overview"
            } else {
                "Return overview"
            },
        )
    });
    let mut x = area.left();
    for &i in &bank.indices {
        let width = (channels[i].width + GRIP) * area.width() / bank.content;
        let tile = Rect::from_min_size(egui::pos2(x, area.top() + 3.), vec2(width, 14.));
        ui.painter().rect_filled(
            tile.shrink(0.5),
            1.,
            data.tracks[i].color.gamma_multiply(0.6),
        );
        x += width;
    }
    let (left, right) = bank.thumb(offset);
    let thumb = Rect::from_min_max(
        area.min + vec2(left * area.width(), 0.),
        egui::pos2(area.left() + right * area.width(), area.bottom()),
    );
    ui.painter()
        .rect_stroke(thumb, 2., Stroke::new(1.5, TEXT), StrokeKind::Inside);
    let response = response.on_hover_text("Drag to scroll this bank");
    if (response.clicked() || response.dragged())
        && let Some(p) = response.interact_pointer_pos()
    {
        ui.ctx().request_repaint();
        return Some(bank.center_on((p.x - area.left()) / area.width()));
    }
    None
}
