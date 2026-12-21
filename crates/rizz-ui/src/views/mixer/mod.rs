//! Mixer view: one channel strip per track plus a distinct master strip
//! (R-UI-03; meter display for R-DSP-06).
//!
//! The view is pure: it receives immutable snapshots and returns edit commands.
//! It does not know whether ids belong to a mock or a real document, and it
//! does not touch undo state. Continuous fader/pan drags are wrapped in one
//! gesture edge pair so the consumer can create exactly one undo entry.

#[cfg(test)]
mod interaction;
mod layout;
mod levels;
mod routing;
mod sends;

use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, vec2};
pub use routing::{Bus, Route, RoutingEdit};
use std::collections::HashMap;

use rizz_core::edit::{EditCommand, TrackMix};
use rizz_core::ids::TrackId;

use super::{EditEvent, GestureTracker, StereoMeterData, core_db};
use crate::theme::Icon;
use crate::theme::{
    self, ACCENT_A, RADIUS_PANEL, RAISED, STROKE, TEXT, TEXT_DIM, WARNING, lerp_color,
};
use crate::widgets::tabs::segmented;
use crate::widgets::{Button, DoubleClick, Fader, Knob};

/// One track strip as the mixer sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct MixerStripData {
    /// Stable document track id.
    pub track_id: TrackId,
    /// Display name.
    pub name: String,
    /// Track colour.
    pub color: Color32,
    /// Fader in dB (`-inf` allowed, maximum +6 dB in the core contract).
    pub volume_db: f32,
    /// Pan in `[-1, 1]`.
    pub pan: f32,
    /// Mute state.
    pub mute: bool,
    /// Solo state.
    pub solo: bool,
    /// Latest stereo meter snapshot (linear amplitudes).
    pub meter: StereoMeterData,
    /// Whether the track is selected in the application.
    pub selected: bool,
}

/// The master strip as the mixer sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MasterStripData {
    /// Master fader in dB.
    pub volume_db: f32,
    /// Latest stereo meter snapshot.
    pub meter: StereoMeterData,
}

/// Complete mixer input snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct MixerData {
    /// Track strips in display order.
    pub tracks: Vec<MixerStripData>,
    /// Master strip.
    pub master: MasterStripData,
}

/// User intent emitted by [`MixerView`].
#[derive(Debug, Clone, PartialEq)]
pub enum MixerAction {
    /// Starts one continuous-edit undo gesture.
    BeginGesture(String),
    /// A pure document edit.
    Command(EditCommand),
    /// Ends the current continuous-edit gesture.
    EndGesture,
    /// Select a track strip. T-22 maps this to the application's canonical
    /// selection; the mixer does not own selection state.
    SelectTrack(TrackId),
    /// Clear the track selection to target the master.
    SelectMaster,
}

impl From<EditEvent> for MixerAction {
    fn from(e: EditEvent) -> Self {
        match e {
            EditEvent::BeginGesture(label) => Self::BeginGesture(label),
            EditEvent::Command(cmd) => Self::Command(cmd),
            EditEvent::EndGesture => Self::EndGesture,
        }
    }
}

/// Width and meter state are keyed by identity, independent of track order.
#[derive(Debug, Default)]
pub struct MixerView {
    large_screen: layout::State,
    gestures: GestureTracker,
    widths: HashMap<TrackId, f32>,
    expanded: bool,
    levels: HashMap<Option<TrackId>, levels::Levels>,
    pub(crate) reduction: HashMap<Option<TrackId>, f32>,
    pub(crate) strips: HashMap<TrackId, crate::vm::mixer::Strip>,
    pub(crate) revision: Option<u64>,
    pub(crate) routes: Option<HashMap<TrackId, Route>>,
    pub(crate) routing_edit: Option<RoutingEdit>,
    selected: Option<TrackId>,
}

impl MixerView {
    /// Creates a mixer view.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A viewport transition invalidates widget IDs, not strip or meter state.
    pub(crate) fn cancel_gesture(&mut self) {
        self.gestures = GestureTracker::default();
        self.large_screen.rename = None;
        self.large_screen.rename = None;
    }

    pub(crate) fn toolbar(&mut self, ui: &mut Ui, full: &mut bool) {
        ui.spacing_mut().item_spacing.x = 6.;
        let label = if *full { "Dock mixer" } else { "Full mixer" };
        if ui
            .add(
                Button::new(label)
                    .with_icon(Icon::PanelBottom)
                    .min_size(vec2(0., 26.)),
            )
            .clicked()
        {
            *full = !*full;
        }
        if ui.available_width() > 168.
            && segmented(
                ui,
                "strip-size",
                &mut self.expanded,
                &[(false, "Narrow"), (true, "Expanded")],
            )
        {
            self.widths.clear();
        }
        self.return_menu(ui);
        self.meter_reset(ui);
    }

    fn return_menu(&mut self, ui: &mut Ui) {
        if self.routes.is_some() && ui.available_width() > 100. {
            ui.menu_button("+ Return", |ui| {
                for (label, bus) in [
                    ("Reverb return", Bus::Room),
                    ("Delay return", Bus::Echo),
                    ("Empty return", Bus::Empty),
                    ("Group", Bus::Group),
                    ("Room return", Bus::Room),
                    ("Echo return", Bus::Echo),
                ] {
                    if ui.button(label).clicked() {
                        self.routing_edit = Some(RoutingEdit::Add(bus));
                        ui.close();
                    }
                }
                ui.separator();
                ui.label("Recipes · selected track");
                let Some((routes, source, strip)) = self.routes.as_ref().and_then(|routes| {
                    let id = self.selected?;
                    let route = routes.get(&id)?;
                    (route.bus == Bus::Track).then_some((routes, id, self.strips.get(&id)?))
                }) else {
                    ui.weak("Select a source track first");
                    return;
                };
                for &(name, label, hint) in crate::vm::mixer::RECIPES {
                    let apply = if matches!(name, "ghost_kick_pump" | "kick_bass_duck") {
                        ui.push_id((strip.revision, source, name), |ui| {
                            let menu = ui.menu_button(label, |ui| {
                                routing::duck_preview(ui, name, strip, routes)
                            });
                            menu.response.on_hover_text(hint);
                            menu.inner == Some(true)
                        })
                        .inner
                    } else {
                        ui.button(label).on_hover_text(hint).clicked()
                    };
                    if apply {
                        self.routing_edit = Some(RoutingEdit::Recipe {
                            name,
                            source,
                            revision: strip.revision,
                        });
                        ui.close();
                    }
                }
            });
        }
    }

    fn meter_reset(&mut self, ui: &mut Ui) {
        if ui.available_width() > 106.
            && ui
                .button("Clear peaks")
                .on_hover_text(
                    "Reset all held levels and clip lights; keep the engine clipping count",
                )
                .clicked()
        {
            self.levels.clear();
        }
    }

    /// Draws the complete mixer, including horizontal scrolling.
    ///
    /// The returned actions are in input order. Consumers should forward
    /// gesture edges to the undo stack and apply every [`EditCommand`] both to
    /// the document and (for fast parameter/mix paths) to the engine adapter.
    pub fn show(&mut self, ui: &mut Ui, data: &MixerData) -> Vec<MixerAction> {
        self.large_screen.rename = None;
        let mut out = Vec::new();
        let ids: std::collections::HashSet<_> = data.tracks.iter().map(|t| t.track_id).collect();
        self.widths.retain(|id, _| ids.contains(id));
        self.levels
            .retain(|id, _| id.is_none_or(|id| ids.contains(&id)));
        let selected = data.tracks.iter().find(|t| t.selected).map(|t| t.track_id);
        let reveal = self.selected != selected;
        self.selected = selected;
        let strip_h = (ui.available_height() - 8.).max(160.);
        let master_w = if ui.available_width() > 640. {
            144.
        } else {
            110.
        };
        let scroll_w = (ui.available_width() - master_w - 36.).max(80.);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            ui.add_space(12.0);
            ui.allocate_ui(vec2(scroll_w, strip_h), |ui| {
                if data.tracks.is_empty() {
                    crate::toasts::empty_state(
                        ui,
                        ui.max_rect(),
                        Icon::SlidersHorizontal,
                        "No tracks yet",
                        "Import audio to create a channel strip",
                    );
                    return;
                }
                egui::ScrollArea::horizontal()
                    .id_salt("mixer-bank")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.;
                            for strip in &data.tracks {
                                ui.push_id(strip.track_id, |ui| {
                                    self.strip(
                                        ui,
                                        strip,
                                        strip_h,
                                        layout::Context {
                                            bank: data,
                                            reveal,
                                            detached: None,
                                        },
                                        &mut out,
                                    );
                                });
                            }
                        });
                    });
            });
            ui.add_space(12.0);
            self.master_strip(ui, &data.master, vec2(master_w, strip_h), &mut out);
        });
        out
    }

    fn strip(
        &mut self,
        ui: &mut Ui,
        data: &MixerStripData,
        height: f32,
        context: layout::Context<'_>,
        out: &mut Vec<MixerAction>,
    ) {
        let layout::Context {
            bank,
            reveal,
            detached,
        } = context;
        let (widths, normal, minimum, maximum) = if let Some((size, _)) = detached {
            (
                &mut self.large_screen.widths,
                size.width(),
                if size == crate::vm::mixer::layout::Size::Large {
                    228.
                } else {
                    86.
                },
                340.,
            )
        } else {
            (
                &mut self.widths,
                if self.expanded { 148. } else { 90. },
                86.,
                210.,
            )
        };
        let w = widths.get(&data.track_id).copied().unwrap_or(normal);
        let (rect, frame_response) = ui.allocate_exact_size(Vec2::new(w, height), Sense::click());
        if reveal && data.selected {
            frame_response.scroll_to_me(None);
        }
        let (grip, drag) = ui.allocate_exact_size(vec2(8., height), Sense::click_and_drag());
        let drag = drag
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .on_hover_text("Drag to resize this channel · double-click to restore");
        if drag.double_clicked() {
            widths.remove(&data.track_id);
        } else if drag.dragged() {
            widths.insert(
                data.track_id,
                (w + drag.drag_delta().x).clamp(minimum, maximum),
            );
        }
        let tint = if drag.hovered() || drag.dragged() {
            theme::ACCENT_B
        } else {
            STROKE
        };
        ui.painter().vline(
            grip.center().x,
            grip.center().y - 16. ..=grip.center().y + 16.,
            Stroke::new(2., tint),
        );
        frame_response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::ListItem, true, format!("Channel {}", data.name))
        });
        ui.ctx()
            .accesskit_node_builder(frame_response.id, |n| n.set_selected(data.selected));
        if frame_response.clicked() {
            out.push(MixerAction::SelectTrack(data.track_id));
        }
        paint_strip_frame(
            ui,
            rect,
            data.name.as_str(),
            data.color,
            self.routes
                .as_ref()
                .and_then(|routes| routes.get(&data.track_id))
                .map_or(Icon::AudioWaveform, |r| r.bus.icon()),
            data.selected,
            &frame_response,
        );
        if frame_response.has_focus() {
            theme::paint_focus_ring(ui.painter(), rect, RADIUS_PANEL);
        }
        let mut y = rect.top() + 25.;
        if let Some((size, details)) = detached {
            self.inline_title(ui, rect, data, out);
            if size == crate::vm::mixer::layout::Size::Large {
                y += self.large_controls(ui, rect, details);
            }
        }
        if !matches!(detached, Some((crate::vm::mixer::layout::Size::Large, _)))
            && let Some(routes) = &self.routes
        {
            y += routing::send(
                ui,
                rect,
                data,
                bank,
                routes,
                self.strips.get(&data.track_id),
                &mut self.routing_edit,
            );
        }
        let compact = height < 260. || w < 110.;

        // Pan knob: double-click resets it through the shared Knob widget.
        let mut pan = data.pan;
        let size = if compact {
            Vec2::new(64.0, 28.0)
        } else {
            Vec2::new(56.0, 66.0)
        };
        let kr = Rect::from_min_size(Pos2::new(rect.center().x - size.x * 0.5, y), size);
        let knob = Knob::new(&mut pan, -1.0..=1.0, format!("{} pan", data.name));
        let knob = knob.caption("Pan");
        let pan_response = ui.put(
            kr,
            knob.default_value(0.0)
                .bipolar(true)
                .diameter(if compact { 28.0 } else { 32.0 })
                .inline(compact)
                .double_click(DoubleClick::Reset)
                .format(format_pan),
        );
        let pan_cmd = (pan.to_bits() != data.pan.to_bits()).then(|| EditCommand::SetTrackMix {
            track: data.track_id,
            mix: TrackMix::Pan(pan.clamp(-1.0, 1.0)),
        });
        let mut edits = Vec::new();
        self.gestures
            .command(&mut edits, &pan_response, "Track Pan", pan_cmd);
        out.extend(edits.into_iter().map(MixerAction::from));
        y = kr.bottom() + 4.0;

        // Fader + meter.
        let bottom_reserved = if height >= 236. { 55. } else { 34. };
        let fader_h =
            (rect.bottom() - bottom_reserved - y - 22.0).max(if compact { 48.0 } else { 64.0 });
        let mut volume = data.volume_db;
        let fr = Rect::from_min_size(
            Pos2::new(rect.left() + 4.0 + (w - 86.) * 0.24, y),
            Vec2::new(52.0, fader_h + 22.0),
        );
        let fader_response = ui.put(
            fr,
            Fader::new(&mut volume, format!("{} volume", data.name)).height(fader_h),
        );
        let volume_cmd = (volume.to_bits() != data.volume_db.to_bits())
            .then(|| core_db(volume))
            .flatten()
            .map(|volume_db| EditCommand::SetTrackMix {
                track: data.track_id,
                mix: TrackMix::Volume(volume_db),
            });
        let mut edits = Vec::new();
        self.gestures
            .command(&mut edits, &fader_response, "Track Volume", volume_cmd);
        out.extend(edits.into_iter().map(MixerAction::from));

        self.meter(
            ui,
            Some(data.track_id),
            &data.name,
            data.meter,
            rect,
            fr,
            !data.mute,
        );

        // M/S buttons.
        let by = rect.bottom() - 18.0;
        let bm =
            Rect::from_center_size(Pos2::new(rect.center().x - 15.0, by), Vec2::new(26.0, 20.0));
        let bs =
            Rect::from_center_size(Pos2::new(rect.center().x + 15.0, by), Vec2::new(26.0, 20.0));
        let mute_response = ui.put(
            bm,
            Button::new("M")
                .min_size(bm.size())
                .selected(data.mute)
                .accent(WARNING)
                .full_name(format!("Mute {}", data.name)),
        );
        if mute_response.clicked() {
            out.push(MixerAction::Command(EditCommand::SetTrackMix {
                track: data.track_id,
                mix: TrackMix::Mute(!data.mute),
            }));
        }
        let solo_response = ui.put(
            bs,
            Button::new("S")
                .min_size(bs.size())
                .selected(data.solo)
                .accent(theme::SUCCESS)
                .full_name(format!("Solo {}", data.name)),
        );
        if solo_response.clicked() {
            out.push(MixerAction::Command(EditCommand::SetTrackMix {
                track: data.track_id,
                mix: TrackMix::Solo(!data.solo),
            }));
        }
    }

    fn master_strip(
        &mut self,
        ui: &mut Ui,
        data: &MasterStripData,
        size: Vec2,
        out: &mut Vec<MixerAction>,
    ) {
        let (rect, row) = ui.allocate_exact_size(size, Sense::click());
        row.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::ListItem,
                true,
                self.selected.is_none(),
                "Master output",
            )
        });
        if row.clicked() {
            out.push(MixerAction::SelectMaster);
        }
        paint_strip_frame(
            ui,
            rect,
            "Master",
            ACCENT_A,
            Icon::Headphones,
            self.selected.is_none(),
            &row,
        );
        let y = rect.top() + 32.;
        let fader_h = rect.bottom() - y - if size.y >= 236. { 100. } else { 60. };
        let mut volume = data.volume_db;
        let fr = Rect::from_min_size(
            Pos2::new(rect.left() + 8.0, y),
            Vec2::new(52.0, fader_h + 22.0),
        );
        let response = ui.put(fr, Fader::new(&mut volume, "Master volume").height(fader_h));
        let cmd = (volume.to_bits() != data.volume_db.to_bits())
            .then(|| core_db(volume))
            .flatten()
            .map(|volume_db| EditCommand::SetMasterVolume { volume_db });
        let mut edits = Vec::new();
        self.gestures
            .command(&mut edits, &response, "Master Volume", cmd);
        out.extend(edits.into_iter().map(MixerAction::from));

        self.meter(ui, None, "Master", data.meter, rect, fr, true);
    }
}

/// Unit-aware pan formatting used by mixer strips.
#[must_use]
pub fn format_pan(v: f32) -> String {
    if v.abs() < 0.005 {
        "C".to_owned()
    } else if v < 0.0 {
        format!("{:.0}L", -v * 100.0)
    } else {
        format!("{:.0}R", v * 100.0)
    }
}

fn paint_strip_frame(
    ui: &Ui,
    rect: Rect,
    name: &str,
    color: Color32,
    icon: Icon,
    selected: bool,
    row: &egui::Response,
) {
    let master = icon == Icon::Headphones;
    let p = ui.painter();
    let stroke = if selected {
        lerp_color(ACCENT_A, theme::ACCENT_B, 0.35)
    } else if row.hovered() {
        lerp_color(STROKE, color, 0.6)
    } else {
        STROKE
    };
    p.rect(
        rect,
        RADIUS_PANEL,
        lerp_color(
            RAISED,
            color,
            if master {
                0.12
            } else if selected {
                0.09
            } else {
                0.025
            },
        ),
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    if selected {
        p.rect_stroke(
            rect.expand(1.0),
            RADIUS_PANEL,
            Stroke::new(1.0, stroke.gamma_multiply(0.65)),
            StrokeKind::Outside,
        );
    }
    let bar = Rect::from_min_size(
        rect.min + Vec2::new(10.0, 0.0),
        Vec2::new(rect.width() - 20.0, 2.0),
    );
    if master {
        theme::paint_gradient(p, bar, 1, 1.0);
    } else {
        p.rect_filled(bar, 1, color);
    }
    let center = Pos2::new(rect.left() + 15., rect.top() + 14.0);
    icon.paint(
        ui,
        Rect::from_center_size(center, Vec2::splat(14.)),
        14.,
        lerp_color(color, TEXT, 0.32),
    );
    let font = theme::medium(theme::FONT_SMALL + 1.0);
    let ink = if master {
        TEXT
    } else {
        lerp_color(TEXT, color, 0.08)
    };
    let slot = Rect::from_min_size(rect.min + vec2(26., 5.), vec2(rect.width() - 32., 18.));
    super::track_title(ui, row, slot, Align2::LEFT_CENTER, name, font, ink);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pan_formatting_is_center_left_right() {
        assert_eq!(format_pan(0.0), "C");
        assert_eq!(format_pan(-0.5), "50L");
        assert_eq!(format_pan(0.25), "25R");
    }

    #[test]
    fn mixer_data_is_plain_snapshot_data() {
        let d = MixerData {
            tracks: vec![MixerStripData {
                track_id: TrackId::from_u128(1),
                name: "Kick".to_owned(),
                color: Color32::RED,
                volume_db: -3.0,
                pan: 0.0,
                mute: false,
                solo: false,
                meter: StereoMeterData::default(),
                selected: true,
            }],
            master: MasterStripData {
                volume_db: 0.0,
                meter: StereoMeterData::default(),
            },
        };
        assert_eq!(d.tracks.len(), 1);
        assert!(d.tracks[0].selected);
    }
}
